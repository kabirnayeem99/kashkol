use std::path::{Path, PathBuf};

fn vendor(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../vendor")
        .join(path)
}

/// Warnings about other people's code are of no use here, and without
/// optimization the engine is unusably slow
fn build() -> cc::Build {
    let mut build = cc::Build::new();
    build.warnings(false).opt_level(2).define("NDEBUG", None);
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
            ],
        ))
        .compile("kashkol_freetype");
}

fn text_libraries() {
    build()
        .cpp(true)
        .std("c++17")
        .opt_level(3)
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
    // For the crate that calls the engine, as DEP_CRENGINE_INCLUDE
    let include = std::env::join_paths(&folders).expect("no colon in the path");
    println!("cargo:include={}", include.to_string_lossy());
    build.compile("kashkol_crengine");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../../vendor");
    engine();
    freetype();
    text_libraries();
    println!("cargo:rustc-link-lib=z");
    for framework in ["CoreFoundation", "CoreGraphics", "ImageIO"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
