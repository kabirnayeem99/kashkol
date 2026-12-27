//! Whom Kashkol owes: the "Credits and licences" page's lines.
//!
//! The licence texts are files in the installed package, in `licences/`; the
//! app reads one when its page asks for [`Key::LicenceText`](crate::data::Key)
//! and drops it when the page is left. `licences/package.txt` lists what goes
//! there. The Rust libraries are written by a test from Cargo's own record of
//! what the program links (`tests/credits.rs`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: &'static str,
    /// What it gave us, in a line.
    pub line: &'static str,
    /// The licence's short name, or nothing where none is claimed.
    pub licence: &'static str,
    /// The text's file in the package's `licences/`, or nothing.
    pub file: &'static str,
}

const fn entry(
    name: &'static str,
    line: &'static str,
    licence: &'static str,
    file: &'static str,
) -> Entry {
    Entry {
        name,
        line,
        licence,
        file,
    }
}

pub const KOREADER: Entry = entry(
    "KOReader",
    "Kashkol owes it the most. It showed what a good reader on a Kindle is. Kashkol follows \
     how it and its contributors keep places, highlights, statistics and dictionaries, and \
     lays out books with the same engine.",
    "AGPL 3",
    "agpl-3.0.txt",
);

const BUILT_ON: &[Entry] = &[
    entry(
        "crengine",
        "Begun as CoolReader; lays out book pages",
        "GPL 2",
        "crengine.txt",
    ),
    entry(
        "Qt image scaling",
        "Scales pictures in books",
        "BSD",
        "qimagescale.txt",
    ),
    entry(
        "MuPDF",
        "Draws the pictures inside books",
        "AGPL 3",
        "mupdf.txt",
    ),
    entry(
        "FBInk",
        "Refreshes the screen, shows start-up messages",
        "",
        "",
    ),
    entry(
        "FreeType",
        "Draws the letters on book pages",
        "FTL",
        "freetype.txt",
    ),
    entry(
        "HarfBuzz",
        "Joins Bengali and Urdu letters",
        "MIT",
        "harfbuzz.txt",
    ),
    entry(
        "FriBidi",
        "Puts right-to-left text in order",
        "LGPL 2.1",
        "fribidi.txt",
    ),
    entry(
        "libunibreak",
        "Finds where a line may break",
        "zlib",
        "libunibreak.txt",
    ),
    entry("utf8proc", "Handles Unicode text", "MIT", "utf8proc.txt"),
    entry(
        "xxHash",
        "Quick fingerprints of data",
        "BSD 2-Clause",
        "xxhash.txt",
    ),
    entry(
        "NanoSVG",
        "Draws SVG pictures in books",
        "zlib",
        "nanosvg.txt",
    ),
    entry("SRELL", "Search patterns", "BSD 2-Clause", "srell.txt"),
    entry("zlib", "Unpacks compressed data", "zlib", "zlib.txt"),
    entry(
        "libwebp",
        "Reads WebP pictures",
        "BSD 3-Clause",
        "libwebp.txt",
    ),
    entry(
        "OpenJPEG",
        "Reads JPEG 2000 pictures",
        "BSD 2-Clause",
        "openjpeg.txt",
    ),
    entry("jbig2dec", "Reads scanned pages", "AGPL 3", "jbig2dec.txt"),
    entry(
        "libjpeg",
        "Reads JPEG pictures; based in part on the work of the Independent JPEG Group",
        "IJG",
        "libjpeg.txt",
    ),
    entry(
        "SQLite",
        "Keeps the library and statistics",
        "Public domain",
        "",
    ),
    entry("sdcv", "Dictionary lookup, rewritten in Rust", "", ""),
];

const FONTS: &[Entry] = &[
    entry(
        "Literata",
        "English text, on screens and pages",
        "OFL 1.1",
        "literata.txt",
    ),
    entry(
        "Noto Serif Bengali",
        "Bengali text",
        "OFL 1.1",
        "noto-bengali.txt",
    ),
    entry(
        "Noto Nastaliq Urdu",
        "Urdu text",
        "OFL 1.1",
        "noto-nastaliq.txt",
    ),
    entry("Phosphor Icons", "Icons", "MIT", "phosphor.txt"),
];

const IDEAS: &[Entry] = &[
    entry("Inkwell", "Ideas for preparing the next page", "", ""),
    entry("inkread", "Ideas for clean screen refreshes", "", ""),
    entry(
        "CrossPoint Reader",
        "Ideas for fast taps and safe saving",
        "",
        "",
    ),
    entry("Plato", "Ideas from a Rust reader for e-ink", "", ""),
    entry("Project: Title", "Ideas for a library with covers", "", ""),
];

const WORKS_WITH: &[Entry] = &[
    entry("calibre", "Sends books from your computer", "", ""),
    entry("KUAL", "Starts Kashkol from the Kindle", "", ""),
    entry(
        "Wikipedia",
        "Looks up a word when you ask; articles are CC BY-SA",
        "",
        "",
    ),
];

mod rust {
    use super::{Entry, entry};
    include!("credits_rust.rs");
}

/// The groups under KOReader's card, each with its heading.
pub const GROUPS: [(&str, &[Entry]); 5] = [
    ("Built on", BUILT_ON),
    ("Rust libraries", rust::RUST),
    ("Fonts and icons", FONTS),
    ("Ideas from", IDEAS),
    ("Works with", WORKS_WITH),
];

pub const CLOSING: &str = "Kashkol is free software under the GPL 3;\nsome parts are AGPL 3.\n\
     Not connected with Amazon.\ngithub.com/kabirnayeem99/kashkol";

/// The entry numbered `i`: KOReader is 0, then the groups' in order.
pub fn get(i: usize) -> Option<&'static Entry> {
    let mut all = std::iter::once(&KOREADER).chain(GROUPS.iter().flat_map(|g| g.1));
    all.nth(i)
}
