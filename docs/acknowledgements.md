# Acknowledgements

**[KOReader](https://koreader.rocks)**: Reading, places, highlights, dictionaries

## Book engine and pictures

- [crengine](https://github.com/koreader/crengine): Lays out book pages
- [CoolReader](https://github.com/buggins/coolreader): Where crengine began
- [MuPDF](https://mupdf.com): PDF pages and pictures inside books
- [URW base 35 fonts](https://github.com/ArtifexSoftware/urw-base35-fonts): Fonts a PDF names but does not hold
- [FreeType](https://freetype.org): Draws letters
- [HarfBuzz](https://harfbuzz.github.io): Joins Bengali and Urdu letters
- [FriBidi](https://github.com/fribidi/fribidi): Right-to-left text
- [libunibreak](https://github.com/adah1972/libunibreak): Line breaks
- [utf8proc](https://github.com/JuliaStrings/utf8proc): Unicode text
- [xxHash](https://github.com/Cyan4973/xxHash): Fingerprints of data
- [NanoSVG](https://github.com/memononen/nanosvg): SVG pictures
- [SRELL](https://www.akenotsuki.com/misc/srell/en/): Search patterns
- [Qt image scaling](https://www.qt.io): Scales pictures
- [zlib](https://zlib.net): Compressed data
- [libwebp](https://chromium.googlesource.com/webm/libwebp): WebP pictures
- [OpenJPEG](https://github.com/uclouvain/openjpeg): JPEG 2000 pictures
- [jbig2dec](https://github.com/ArtifexSoftware/jbig2dec): Scanned pages
- [libjpeg](https://ijg.org): JPEG pictures

## Kindle

- [FBInk](https://github.com/NiLuJe/FBInk): Draws on the screen
- [Verso](https://github.com/ShaderCompilation/Verso): Which Kindle services can rest, scripts for KPM
- KUAL: Starts Kashkol

## Words

- [sdcv](https://github.com/Dushistov/sdcv): Dictionary lookup, in Rust
- [Wikipedia](https://www.wikipedia.org): Word articles, CC BY-SA

## Data and network

- [SQLite](https://sqlite.org): Library and statistics
- [rustls](https://github.com/rustls/rustls): Secure connections
- [webpki-roots](https://github.com/rustls/webpki-roots): Root certificates
- [calibre](https://calibre-ebook.com): Sends books from computers
- [Hardcover](https://hardcover.app): Reading status, only if you switch it on
- [Rust libraries](../kindle/crates/ui/src/credits_rust.rs): The many smaller ones

## Mac app

- [calibre plugins](https://github.com/kiwidude68/calibre_plugins): Book tools and checks
- [K2pdfopt](https://www.willus.com/k2pdfopt/): PDF reflow
- [SmartyPants](https://daringfireball.net/projects/smartypants/): Curly quotes
- [UniFFI](https://github.com/mozilla/uniffi-rs): Rust from Swift
- [ICU4X](https://github.com/unicode-org/icu4x): Word breaks
- [lopdf](https://github.com/J-F-Liu/lopdf): PDF files

## Fonts and icons

- [Literata](https://github.com/googlefonts/literata): English text
- [Tiro Bangla](https://github.com/TiroTypeworks/Indigo): Bengali text
- [Gulzar](https://github.com/googlefonts/gulzar): Urdu text, modified
- [Noto Nastaliq Urdu](https://github.com/notofonts/nastaliq): Rare Urdu letters
- [Aref Ruqaa](https://github.com/aliftype/aref-ruqaa): The letter in the logo
- [Phosphor Icons](https://phosphoricons.com): Icons
- [tex-hyphen](https://github.com/hyphenation/tex-hyphen): Hyphenation patterns

## Ideas

- [Inkwell](https://github.com/Dintan/inkwell): Preparing the next page
- [inkread](https://github.com/j-raghavan/inkread): Clean screen refreshes
- [CrossPoint Reader](https://github.com/crosspoint-reader/crosspoint-reader): Fast taps, safe saving
- [Plato](https://github.com/baskerville/plato): A Rust e-ink reader
- [Project: Title](https://github.com/joshuacant/ProjectTitle): A library with covers
- [Bookshelf](https://github.com/AndyHazz/bookshelf.koplugin): A home screen of books

## Books in the pictures

- [Standard Ebooks](https://standardebooks.org): Books and paintings shown
- [Urdu Wikisource](https://ur.wikisource.org): Ghalib's verses shown

## Sleep pictures

- [SVG Repo](https://www.svgrepo.com/page/licensing/#SVG%20Repo): Books and moon on the sleep screen, changed
- [soco-st: Coffee](https://www.svgrepo.com/svg/493206/coffee): Model for the cup, drawn anew
- [joypixels: Emoji One](https://www.svgrepo.com/svg/404298/watermelon): Watermelon slice, changed
- [Lantern 1](https://www.svgrepo.com/svg/479842/lantern-1): Lantern, changed

## Licences

Kashkol is [AGPL v3](../LICENSE). Third-party code keeps its own licence: see [vendor](../vendor/readme.md), the [texts in the Kindle package](../kindle/crates/ui/licences), the [fonts](../kindle/fonts/readme.md) (OFL 1.1) and the [icons](../kindle/crates/ui/icons/LICENSE-phosphor) (MIT). Parts of the Mac app that follow calibre and its plugins stay under [GPL v3](../kindle/crates/ui/licences/gpl-3.0.txt).

This software is based in part on the work of the Independent JPEG Group. Wikipedia articles are CC BY-SA. Kashkol is not connected with Amazon.
