//! Whom Kashkol owes: the "Credits and licences" page, and the groups of
//! docs/acknowledgements.md, which a test writes from here (`tests/credits.rs`).
//!
//! The licence texts are files in the installed package, in `licences/`; the
//! app reads one when its page asks for [`Key::LicenceText`](crate::data::Key)
//! and drops it when the page is left. `licences/package.txt` lists what goes
//! there. The Rust libraries are written by the same test from Cargo's own
//! record of what the program links.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: &'static str,
    /// What it is used for, in a few words.
    pub line: &'static str,
    /// Its own repository or site, or nothing where none is known.
    pub url: &'static str,
    /// The licence's short name, or nothing where none is claimed.
    pub licence: &'static str,
    /// The text's file in the package's `licences/`, or nothing.
    pub file: &'static str,
}

const fn link(name: &'static str, line: &'static str, url: &'static str) -> Entry {
    text(name, line, url, "", "")
}

const fn text(
    name: &'static str,
    line: &'static str,
    url: &'static str,
    licence: &'static str,
    file: &'static str,
) -> Entry {
    Entry {
        name,
        line,
        url,
        licence,
        file,
    }
}

pub const KOREADER: Entry = text(
    "KOReader",
    "Reading, places, highlights, dictionaries",
    "https://koreader.rocks",
    "AGPL 3",
    "agpl-3.0.txt",
);

const ENGINE: &[Entry] = &[
    text(
        "crengine",
        "Lays out book pages",
        "https://github.com/koreader/crengine",
        "GPL 2",
        "crengine.txt",
    ),
    link(
        "CoolReader",
        "Where crengine began",
        "https://github.com/buggins/coolreader",
    ),
    text(
        "MuPDF",
        "PDF pages and pictures inside books",
        "https://mupdf.com",
        "AGPL 3",
        "mupdf.txt",
    ),
    text(
        "URW base 35 fonts",
        "Fonts a PDF names but does not hold",
        "https://github.com/ArtifexSoftware/urw-base35-fonts",
        "AGPL 3",
        "mupdf.txt",
    ),
    text(
        "FreeType",
        "Draws letters",
        "https://freetype.org",
        "FTL",
        "freetype.txt",
    ),
    text(
        "HarfBuzz",
        "Joins Bengali and Urdu letters",
        "https://harfbuzz.github.io",
        "MIT",
        "harfbuzz.txt",
    ),
    text(
        "FriBidi",
        "Right-to-left text",
        "https://github.com/fribidi/fribidi",
        "LGPL 2.1",
        "fribidi.txt",
    ),
    text(
        "libunibreak",
        "Line breaks",
        "https://github.com/adah1972/libunibreak",
        "zlib",
        "libunibreak.txt",
    ),
    text(
        "utf8proc",
        "Unicode text",
        "https://github.com/JuliaStrings/utf8proc",
        "MIT",
        "utf8proc.txt",
    ),
    text(
        "xxHash",
        "Fingerprints of data",
        "https://github.com/Cyan4973/xxHash",
        "BSD 2-Clause",
        "xxhash.txt",
    ),
    text(
        "NanoSVG",
        "SVG pictures",
        "https://github.com/memononen/nanosvg",
        "zlib",
        "nanosvg.txt",
    ),
    text(
        "SRELL",
        "Search patterns",
        "https://www.akenotsuki.com/misc/srell/en/",
        "BSD 2-Clause",
        "srell.txt",
    ),
    text(
        "Qt image scaling",
        "Scales pictures",
        "https://www.qt.io",
        "BSD",
        "qimagescale.txt",
    ),
    text(
        "zlib",
        "Compressed data",
        "https://zlib.net",
        "zlib",
        "zlib.txt",
    ),
    text(
        "libwebp",
        "WebP pictures",
        "https://chromium.googlesource.com/webm/libwebp",
        "BSD 3-Clause",
        "libwebp.txt",
    ),
    text(
        "OpenJPEG",
        "JPEG 2000 pictures",
        "https://github.com/uclouvain/openjpeg",
        "BSD 2-Clause",
        "openjpeg.txt",
    ),
    text(
        "jbig2dec",
        "Scanned pages",
        "https://github.com/ArtifexSoftware/jbig2dec",
        "AGPL 3",
        "jbig2dec.txt",
    ),
    text(
        "libjpeg",
        "JPEG pictures",
        "https://ijg.org",
        "IJG",
        "libjpeg.txt",
    ),
];

const KINDLE: &[Entry] = &[
    link(
        "FBInk",
        "Draws on the screen",
        "https://github.com/NiLuJe/FBInk",
    ),
    text(
        "Verso",
        "Which Kindle services can rest, scripts for KPM",
        "https://github.com/ShaderCompilation/Verso",
        "AGPL 3",
        "agpl-3.0.txt",
    ),
    link("KUAL", "Starts Kashkol", ""),
];

const WORDS: &[Entry] = &[
    link(
        "sdcv",
        "Dictionary lookup, in Rust",
        "https://github.com/Dushistov/sdcv",
    ),
    link(
        "Wikipedia",
        "Word articles, CC BY-SA",
        "https://www.wikipedia.org",
    ),
];

const DATA: &[Entry] = &[
    link("SQLite", "Library and statistics", "https://sqlite.org"),
    link(
        "rustls",
        "Secure connections",
        "https://github.com/rustls/rustls",
    ),
    link(
        "webpki-roots",
        "Root certificates",
        "https://github.com/rustls/webpki-roots",
    ),
    link(
        "calibre",
        "Sends books from computers",
        "https://calibre-ebook.com",
    ),
    link(
        "Hardcover",
        "Reading status, only if you switch it on",
        "https://hardcover.app",
    ),
    link(
        "Rust libraries",
        "The many smaller ones",
        "https://github.com/kabirnayeem99/kashkol/blob/main/kindle/crates/ui/src/credits_rust.rs",
    ),
];

const MAC: &[Entry] = &[
    link(
        "calibre plugins",
        "Book tools and checks",
        "https://github.com/kiwidude68/calibre_plugins",
    ),
    link("K2pdfopt", "PDF reflow", "https://www.willus.com/k2pdfopt/"),
    link(
        "SmartyPants",
        "Curly quotes",
        "https://daringfireball.net/projects/smartypants/",
    ),
    link(
        "UniFFI",
        "Rust from Swift",
        "https://github.com/mozilla/uniffi-rs",
    ),
    link(
        "ICU4X",
        "Word breaks",
        "https://github.com/unicode-org/icu4x",
    ),
    link("lopdf", "PDF files", "https://github.com/J-F-Liu/lopdf"),
];

const FONTS: &[Entry] = &[
    text(
        "Literata",
        "English text",
        "https://github.com/googlefonts/literata",
        "OFL 1.1",
        "literata.txt",
    ),
    text(
        "Tiro Bangla",
        "Bengali text",
        "https://github.com/TiroTypeworks/Indigo",
        "OFL 1.1",
        "tiro-bangla.txt",
    ),
    text(
        "Gulzar",
        "Urdu text, modified",
        "https://github.com/googlefonts/gulzar",
        "OFL 1.1",
        "gulzar.txt",
    ),
    text(
        "Noto Nastaliq Urdu",
        "Rare Urdu letters",
        "https://github.com/notofonts/nastaliq",
        "OFL 1.1",
        "noto-nastaliq.txt",
    ),
    link(
        "Aref Ruqaa",
        "The letter in the logo",
        "https://github.com/aliftype/aref-ruqaa",
    ),
    text(
        "Phosphor Icons",
        "Icons",
        "https://phosphoricons.com",
        "MIT",
        "phosphor.txt",
    ),
    link(
        "tex-hyphen",
        "Hyphenation patterns",
        "https://github.com/hyphenation/tex-hyphen",
    ),
];

const IDEAS: &[Entry] = &[
    link(
        "Inkwell",
        "Preparing the next page",
        "https://github.com/Dintan/inkwell",
    ),
    link(
        "inkread",
        "Clean screen refreshes",
        "https://github.com/j-raghavan/inkread",
    ),
    link(
        "CrossPoint Reader",
        "Fast taps, safe saving",
        "https://github.com/crosspoint-reader/crosspoint-reader",
    ),
    link(
        "Plato",
        "A Rust e-ink reader",
        "https://github.com/baskerville/plato",
    ),
    link(
        "Project: Title",
        "A library with covers",
        "https://github.com/joshuacant/ProjectTitle",
    ),
    link(
        "Bookshelf",
        "A home screen of books",
        "https://github.com/AndyHazz/bookshelf.koplugin",
    ),
];

const PICTURES: &[Entry] = &[
    link(
        "Standard Ebooks",
        "Books and paintings shown",
        "https://standardebooks.org",
    ),
    link(
        "Urdu Wikisource",
        "Ghalib's verses shown",
        "https://ur.wikisource.org",
    ),
];

/// Licences with no name of their own in the groups: Kashkol's, and the GPL
/// under which crengine is used.
const OWN: &[Entry] = &[
    text(
        "Kashkol",
        "",
        "https://github.com/kabirnayeem99/kashkol",
        "AGPL 3",
        "agpl-3.0.txt",
    ),
    text("GNU GPL", "", "", "GPL 3", "gpl-3.0.txt"),
];

mod rust {
    use super::{Entry, text};
    const fn entry(
        name: &'static str,
        line: &'static str,
        licence: &'static str,
        file: &'static str,
    ) -> Entry {
        text(name, line, "", licence, file)
    }
    include!("credits_rust.rs");
}

/// The groups after KOReader, each with its heading.
const SLEEP: &[Entry] = &[
    text(
        "SVG Repo",
        "Books and moon on the sleep screen, changed",
        "https://www.svgrepo.com/page/licensing/#SVG%20Repo",
        "SVG Repo License",
        "sleep-pictures.txt",
    ),
    text(
        "soco-st: Coffee",
        "Model for the cup, drawn anew",
        "https://www.svgrepo.com/svg/493206/coffee",
        "CC BY",
        "sleep-pictures.txt",
    ),
    text(
        "joypixels: Emoji One",
        "Watermelon slice, changed",
        "https://www.svgrepo.com/svg/404298/watermelon",
        "CC BY 4.0, MIT",
        "sleep-pictures.txt",
    ),
    text(
        "Lantern 1",
        "Lantern, changed",
        "https://www.svgrepo.com/svg/479842/lantern-1",
        "Public domain",
        "sleep-pictures.txt",
    ),
];

pub const GROUPS: [(&str, &[Entry]); 9] = [
    ("Book engine and pictures", ENGINE),
    ("Kindle", KINDLE),
    ("Words", WORDS),
    ("Data and network", DATA),
    ("Mac app", MAC),
    ("Fonts and icons", FONTS),
    ("Ideas", IDEAS),
    ("Books in the pictures", PICTURES),
    ("Sleep pictures", SLEEP),
];

/// Where the source is, shown on About.
pub const SOURCE: &str = "github.com/kabirnayeem99/kashkol";

/// Who makes Kashkol, and where to find them.
pub const DEVELOPER: &str = "Naimul Kabir";
pub const DEVELOPER_SITE: &str = "kabirnayeem99.github.io";

/// What the licences ask to be said, under their list.
pub const CLOSING: &str =
    "This software is based in part on the work of the Independent JPEG Group.";

/// The entry numbered `i`: KOReader is 0, then the groups' in order, the two
/// of [`licensed`] that are in no group, and the Rust libraries.
pub fn get(i: usize) -> Option<&'static Entry> {
    let mut all = std::iter::once(&KOREADER)
        .chain(GROUPS.iter().flat_map(|g| g.1))
        .chain(OWN)
        .chain(rust::RUST);
    all.nth(i)
}

/// The entries with a licence text, with their numbers for [`get`]: Kashkol's
/// own first.
pub fn licensed() -> impl Iterator<Item = (usize, &'static Entry)> {
    let grouped = 1 + GROUPS.iter().map(|g| g.1.len()).sum::<usize>();
    let numbers = (grouped..grouped + OWN.len())
        .chain(0..grouped)
        .chain(grouped + OWN.len()..);
    numbers
        .map_while(|i| get(i).map(|e| (i, e)))
        .filter(|(_, e)| !e.file.is_empty())
}
