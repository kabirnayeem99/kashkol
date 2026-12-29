use std::path::{Path, PathBuf};

/// The patched copy of the repository's third-party sources
fn vendor(path: &str) -> PathBuf {
    out_dir().join("vendor").join(path)
}

fn out_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo"))
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("cannot create a folder");
    for entry in std::fs::read_dir(from).expect("cannot read vendor/") {
        let entry = entry.expect("cannot read vendor/");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("cannot copy a source file");
        }
    }
}

/// Copies what is compiled out of ../../../vendor and applies ../../patches to
/// the copy, as the Mac app uses the same sources unchanged
fn prepare_sources() {
    let kindle = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = out_dir().join("vendor");
    let _ = std::fs::remove_dir_all(&work);
    copy(&kindle.join("../vendor"), &work);
    let mut patches: Vec<PathBuf> = std::fs::read_dir(kindle.join("patches"))
        .expect("no patches folder")
        .map(|e| e.expect("cannot read the patches").path())
        .filter(|p| p.extension().is_some_and(|e| e == "patch"))
        .collect();
    patches.sort();
    for patch in patches {
        let done = std::process::Command::new("patch")
            .args([
                "-p1",
                "--forward",
                "--fuzz=0",
                "--no-backup-if-mismatch",
                "-d",
            ])
            .arg(&work)
            .arg("-i")
            .arg(patch.canonicalize().expect("a patch"))
            .status()
            .expect("the patch program is needed");
        assert!(
            done.success(),
            "{} no longer applies to vendor/",
            patch.display()
        );
    }
}

/// Warnings about other people's code are of no use here, and without
/// optimization the engine is unusably slow
fn build() -> cc::Build {
    let mut build = cc::Build::new();
    build
        .warnings(false)
        .opt_level(2)
        .define("NDEBUG", None)
        // The same rounding on every processor, so that pages are the same
        .flag("-ffp-contract=off")
        .cpp_set_stdlib("c++")
        .include(std::env::var("DEP_Z_INCLUDE").expect("set by libz-sys"));
    build
}

fn files(folder: &str, names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(|n| vendor(folder).join(n)).collect()
}

fn freetype() {
    build()
        .define("FT2_BUILD_LIBRARY", None)
        .define("FT_CONFIG_MODULES_H", "<kashkol/ftmodule.h>")
        .define("FT_CONFIG_OPTION_SYSTEM_ZLIB", None)
        .include(vendor("freetype"))
        .include(vendor("freetype/include"))
        .files(files(
            "freetype/src",
            &[
                "autofit/autofit.c",
                "base/ftbase.c",
                "base/ftbbox.c",
                "base/ftbitmap.c",
                "base/ftdebug.c",
                "base/ftglyph.c",
                "base/ftinit.c",
                "base/ftmm.c",
                "base/ftstroke.c",
                "base/ftsynth.c",
                "base/ftsystem.c",
                "cff/cff.c",
                "gzip/ftgzip.c",
                "psaux/psaux.c",
                "pshinter/pshinter.c",
                "psnames/psnames.c",
                "raster/raster.c",
                "sfnt/sfnt.c",
                "smooth/smooth.c",
                "truetype/truetype.c",
                "type1/type1.c",
                "base/ftfntfmt.c",
                "base/ftfstype.c",
            ],
        ))
        .compile("kashkol_freetype");
}

fn text_libraries() {
    build()
        .cpp(true)
        .std("c++17")
        .define("HAVE_FREETYPE", "1")
        .include(vendor("freetype/include"))
        .file(vendor("harfbuzz/src/harfbuzz.cc"))
        .compile("kashkol_harfbuzz");
    build()
        .define("HAVE_STDLIB_H", "1")
        .define("HAVE_STRING_H", "1")
        .define("HAVE_MEMORY_H", "1")
        .define("HAVE_STRINGIZE", "1")
        .define("DONT_HAVE_FRIBIDI_UNICODE_VERSION_H", None)
        .include(vendor("fribidi/lib"))
        .files(files(
            "fribidi/lib",
            &[
                "fribidi.c",
                "fribidi-arabic.c",
                "fribidi-bidi.c",
                "fribidi-bidi-types.c",
                "fribidi-brackets.c",
                "fribidi-char-sets.c",
                "fribidi-char-sets-cap-rtl.c",
                "fribidi-char-sets-cp1255.c",
                "fribidi-char-sets-cp1256.c",
                "fribidi-char-sets-iso8859-6.c",
                "fribidi-char-sets-iso8859-8.c",
                "fribidi-char-sets-utf8.c",
                "fribidi-deprecated.c",
                "fribidi-joining.c",
                "fribidi-joining-types.c",
                "fribidi-mirroring.c",
                "fribidi-run.c",
                "fribidi-shape.c",
            ],
        ))
        .compile("kashkol_fribidi");
    build()
        .include(vendor("libunibreak"))
        .files(files(
            "libunibreak",
            &[
                "eastasianwidthdef.c",
                "emojidef.c",
                "graphemebreak.c",
                "linebreak.c",
                "linebreakdata.c",
                "linebreakdef.c",
                "unibreakbase.c",
                "unibreakdef.c",
                "wordbreak.c",
            ],
        ))
        .compile("kashkol_unibreak");
    build()
        .define("UTF8PROC_STATIC", None)
        .file(vendor("utf8proc/utf8proc.c"))
        .compile("kashkol_utf8proc");
}

/// The files of the bridge to the engine, in cpp/
const BRIDGE: [&str; 9] = [
    "contents",
    "layout",
    "link",
    "opening",
    "page",
    "page_style",
    "search",
    "selection",
    "setup",
];

fn engine() {
    const SOURCES: &[&str] = &[
        "qimagescale/qimagescale.cpp",
        "src/cp_stats.cpp",
        "src/crtxtenc.cpp",
        "src/docxfmt.cpp",
        "src/drawutil.cpp",
        "src/epubfmt.cpp",
        "src/fb3fmt.cpp",
        "src/hist.cpp",
        "src/hyphman.cpp",
        "src/lstridmap.cpp",
        "src/lvdocview.cpp",
        "src/lvdrawbuf.cpp",
        "src/lvfnt.cpp",
        "src/lvfntman.cpp",
        "src/lvimg.cpp",
        "src/lvmemman.cpp",
        "src/lvopc.cpp",
        "src/lvpagesplitter.cpp",
        "src/lvrend.cpp",
        "src/lvstream.cpp",
        "src/lvstring.cpp",
        "src/lvstsheet.cpp",
        "src/lvstyles.cpp",
        "src/lvtextfm.cpp",
        "src/lvtinydom.cpp",
        "src/lvxml.cpp",
        "src/mathml.cpp",
        "src/mdfmt.cpp",
        "src/odtfmt.cpp",
        "src/odxutil.cpp",
        "src/pdbfmt.cpp",
        "src/props.cpp",
        "src/renderutil.cpp",
        "src/rtfimp.cpp",
        "src/textlang.cpp",
        "src/txtselector.cpp",
        "src/chmfmt.cpp",
        "src/wordfmt.cpp",
    ];
    let mut build = build();
    build
        .cpp(true)
        .std("c++17")
        .define("UTF8PROC_STATIC", None)
        .define("XXH_INLINE_ALL", None)
        .files(files("crengine", SOURCES));
    let folders = [
        "crengine/include",
        "freetype/include",
        "harfbuzz/src",
        "fribidi/lib",
        "libunibreak",
        "utf8proc",
        "xxhash",
        "nanosvg",
        "srell",
    ]
    .map(vendor);
    build.includes(&folders);
    let mut bridge = self::build();
    bridge
        .cpp(true)
        .std("c++17")
        .define("UTF8PROC_STATIC", None)
        .includes(&folders)
        .files(BRIDGE.map(|name| format!("cpp/{name}.cpp")))
        .compile("kashkol_bridge");
    build.compile("kashkol_crengine");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../../vendor");
    println!("cargo:rerun-if-changed=../../patches");
    prepare_sources();
    println!("cargo:rerun-if-changed=cpp");
    engine();
    freetype();
    text_libraries();
}
