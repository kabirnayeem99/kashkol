// SPDX-License-Identifier: AGPL-3.0-only
//! MuPDF 1.27.2 with the patches in patches/, with only PDF and pictures, and
//! the libwebp 1.6.0 it uses for WebP. FreeType is the one the book engine
//! builds.

use std::path::{Path, PathBuf};

/// The sources fetch.sh puts into source/, and the FreeType headers of the
/// repository's vendor/
fn root(path: &str) -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match path.strip_prefix("vendor/") {
        Some(rest) => here.join("../../../vendor").join(rest),
        None => here.join("source").join(path),
    }
}

fn build() -> cc::Build {
    let mut build = cc::Build::new();
    build
        .warnings(false)
        .opt_level(2)
        .define("NDEBUG", None)
        .flag("-ffp-contract=off")
        .include(std::env::var("DEP_Z_INCLUDE").expect("set by libz-sys"));
    build
}

/// The .c files of a folder, sorted
fn sources(folder: &str, skip: &[&str]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(root(folder))
        .expect(folder)
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.ends_with(".c") && !skip.iter().any(|s| name.contains(s))
        })
        .collect();
    all.sort();
    all
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=c");
    println!("cargo:rerun-if-changed=source");
    assert!(
        root("mupdf/include").is_dir(),
        "MuPDF's sources are missing, run kindle/crates/mupdf/fetch.sh"
    );

    let jpeg =
        "jaricom jcapimin jcapistd jcarith jccoefct jccolor jcdctmgr jchuff jcinit jcmainct \
        jcmarker jcmaster jcomapi jcparam jcprepct jcsample jdapimin jdapistd jdarith jdatadst \
        jdatasrc jdcoefct jdcolor jddctmgr jdhuff jdinput jdmainct jdmarker jdmaster jdmerge \
        jdpostct jdsample jdtrans jerror jfdctflt jfdctfst jfdctint jidctflt jidctfst jidctint \
        jmemmgr jquant1 jquant2 jutils";
    let jbig2 = "jbig2 jbig2_arith jbig2_arith_iaid jbig2_arith_int jbig2_generic jbig2_halftone \
        jbig2_huffman jbig2_hufftab jbig2_image jbig2_mmr jbig2_page jbig2_refinement \
        jbig2_segment jbig2_symbol_dict jbig2_text";
    let openjpeg = "bio cio dwt event function_list ht_dec image invert j2k jp2 mct mqc openjpeg \
        pi sparse_array t1 t2 tcd tgt thread";
    let named = |folder: &str, names: &str| -> Vec<PathBuf> {
        names
            .split_whitespace()
            .map(|n| root(folder).join(format!("{n}.c")))
            .collect()
    };

    let mut mupdf = build();
    // HarfBuzz is only used to lay out HTML, which is left out, as are its hooks
    mupdf.files(sources("mupdf/source/fitz", &["harfbuzz"]));
    mupdf.files(sources("mupdf/source/pdf", &[]));
    mupdf.file("c/kk_pictures.c");
    mupdf.file("c/kk_doc.c");
    mupdf.file("c/kk_fonts.c");
    // URW's standard fonts, for PDFs that name one without holding it
    let urw = "NimbusMonoPS-Regular NimbusMonoPS-Italic NimbusMonoPS-Bold NimbusMonoPS-BoldItalic \
        NimbusSans-Regular NimbusSans-Italic NimbusSans-Bold NimbusSans-BoldItalic \
        NimbusRoman-Regular NimbusRoman-Italic NimbusRoman-Bold NimbusRoman-BoldItalic \
        StandardSymbolsPS Dingbats";
    for name in urw.split_whitespace() {
        mupdf.file(root("mupdf/generated/resources/fonts/urw").join(format!("{name}.cff.c")));
    }
    for name in [
        "XPS",
        "SVG",
        "CBZ",
        "IMG",
        "HTML",
        "FB2",
        "MOBI",
        "EPUB",
        "OFFICE",
        "TXT",
        "HTML_ENGINE",
        "OCR_OUTPUT",
        "DOCX_OUTPUT",
        "ODT_OUTPUT",
        "ICC",
        "JS",
        "BARCODE",
        "BROTLI",
        "HYPHEN",
    ] {
        mupdf.define(&format!("FZ_ENABLE_{name}"), "0");
    }
    for name in ["TOFU", "TOFU_CJK", "NOBUILTINFONT", "NO_CJK"] {
        mupdf.define(name, None);
    }
    mupdf
        .define("FZ_PLOTTERS_CMYK", "0")
        .define("FZ_PLOTTERS_N", "0")
        .define("HAVE_WEBP", "1")
        .include(root("mupdf/include"))
        .include(root("mupdf/source/fitz"))
        .include(root("mupdf/source/pdf"))
        .include(root("vendor/freetype/include"))
        .include(root("mupdf/thirdparty/jbig2dec"))
        .include(root("mupdf/thirdparty/openjpeg/src/lib/openjp2"))
        .include(root("mupdf/thirdparty/libjpeg"))
        .include(root("mupdf/libjpeg-config"))
        .include(root("libwebp/src"))
        .define("OPJ_STATIC", None)
        .define("OPJ_HAVE_INTTYPES_H", None)
        .define("OPJ_HAVE_STDINT_H", None)
        .compile("kashkol_mupdf");

    build()
        .files(named("mupdf/thirdparty/libjpeg", jpeg))
        .include(root("mupdf/thirdparty/libjpeg"))
        .include(root("mupdf/libjpeg-config"))
        .compile("kashkol_jpeg");
    build()
        .files(named("mupdf/thirdparty/jbig2dec", jbig2))
        .include(root("mupdf/thirdparty/jbig2dec"))
        .include(root("mupdf/include"))
        .define("HAVE_STDINT_H", None)
        .define("JBIG_EXTERNAL_MEMENTO_H", "\"mupdf/memento.h\"")
        .compile("kashkol_jbig2");
    build()
        .files(named("mupdf/thirdparty/openjpeg/src/lib/openjp2", openjpeg))
        .include(root("mupdf/thirdparty/openjpeg/src/lib/openjp2"))
        .define("OPJ_STATIC", None)
        .define("OPJ_HAVE_INTTYPES_H", None)
        .define("OPJ_HAVE_STDINT_H", None)
        .define("MUTEX_pthread", "0")
        .compile("kashkol_openjpeg");

    // Decoding only
    let skip = ["enc", "cost", "ssim"];
    let mut webp = build();
    for folder in ["dec", "dsp", "utils", "demux"] {
        webp.files(sources(&format!("libwebp/src/{folder}"), &skip));
    }
    webp.include(root("libwebp"))
        .include(root("libwebp/src"))
        .compile("kashkol_webp");
}
