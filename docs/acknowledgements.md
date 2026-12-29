# Acknowledgements

**[KOReader](https://koreader.rocks)**: Reading, places, highlights, dictionaries

## Code from other projects

These parts are translated from the code of others, or follow it. Kashkol is a new program in Rust, but it owes these parts to them.

| Project, author, licence | What comes from it | Where it is |
|---|---|---|
| [KOReader](https://github.com/koreader/koreader), the KOReader contributors, AGPL-3.0 | The list of a folder of books and the details of a book, as its file browser does them | `kindle/crates/book-library`, `kindle/crates/book-meta`, `shared/crates/book-files` |
| KOReader | Reading records, places, highlights, notes, bookmarks, settings, history and export: `docsettings.lua`, `luasettings.lua`, `dump.lua`, `util.lua` and `readerannotation.lua`. The table parser follows the `luadata` crate of the KOReader fork | `kindle/crates/reading-data`, `shared/crates/reading-records`, `shared/crates/luadata`, `macos/crates/koreader` |
| KOReader | Reading statistics: the rules of `statistics.koplugin` | `kindle/crates/stats` |
| KOReader | Books from calibre: `calibre.koplugin` (`metadata.lua` and `wireless.lua`) | `kindle/crates/calibre`, `shared/crates/calibre-protocol`, `macos/crates/koreader` |
| KOReader | Dictionary lookup: the cleaning of the selected words, the results as it shows them, and the rules of the patch `2-lookup-fallback.lua` for Urdu base forms | `kindle/crates/lookup` |
| KOReader | Which links are footnotes: `isLinkToFootnote` in `cre.cpp` of koreader-base | `kindle/crates/engine/cpp/footnote.h` |
| KOReader | Text alignment, weights and engine settings, so that a place in a book stays the same | `kindle/crates/engine` |
| KOReader | How MuPDF is built, and its patches (koreader-base `6e4bc81a`) | `kindle/crates/mupdf` |
| KOReader | The choice of screen refreshes: `framebuffer_mxcfb.lua` | `kindle/crates/kashkol/src/device` |
| KOReader | Wi-Fi, sleep and waking: `device/kindle/device.lua` | `kindle/crates/kashkol/src/device`, `kindle/crates/kashkol/src/app` |
| KOReader | The order in which the start script stops and starts the Kindle's parts: `koreader.sh` | `kindle/launcher/kashkol.sh` |
| KOReader | Facts about each Kindle: lights, page buttons, rotation, touch, areas beside the page sensors, the settings that switch those sensors on | `kindle/crates/kashkol/src/device`, `kindle/launcher/kashkol.sh` |
| [sdcv](https://github.com/Dushistov/sdcv), its authors, GPL-2.0-or-later | The search in StarDict dictionaries, with the same results, written again in Rust | `kindle/crates/lookup/engine` |
| [Verso](https://github.com/ShaderCompilation/Verso), ShaderCompilation, AGPL-3.0 | Which books to lay out before they are opened, and the idea to do so | `kindle/crates/kashkol/src/ahead.rs` |
| Verso | Which Kindle services can rest | `kindle/launcher/kashkol.sh` |
| Verso | The scripts for the Kindle package manager, after its hook | `kindle/kpm` |
| Verso | The table of Kindle models, touch and page keys, refreshes of the newer displays, the page sensors and the automatic light | `kindle/crates/kashkol/src/device`, `kindle/launcher/kashkol.sh` |
| [FBInk](https://github.com/NiLuJe/FBInk), NiLuJe, GPL-3.0-or-later | The model numbers that a serial number stands for, and the platform of each model, which decides its processor | `kindle/kashkol_models.py`, `kindle/crates/kashkol/src/device/model.rs` |
| [calibre](https://github.com/kovidgoyal/calibre), Kovid Goyal, GPL-3.0 | The wireless connection: `devices/smart_device_app/driver.py` | `shared/crates/calibre-protocol`, `macos/crates/koreader` |
| [Modify ePub](https://github.com/kiwidude68/calibre_plugins), a calibre plugin by Grant Drake, GPL-3.0 | The clean-up of EPUB books | `macos/crates/epub` |
| [Quality Check](https://github.com/kiwidude68/calibre_plugins), a calibre plugin by Grant Drake, GPL-3.0 | The checks that find problems in books | `macos/crates/epub/src/quality` |
| [Count Pages](https://github.com/kiwidude68/calibre_plugins), a calibre plugin by Grant Drake, GPL-3.0 | The count of pages | `macos/crates/epub/src/stats.rs` |
| [SmartyPants](https://daringfireball.net/projects/smartypants/), John Gruber; Python port by Chad Miller, kept in calibre by Kovid Goyal, GPL-3.0 | Curly quotes and dashes | `macos/crates/epub/src/clean_up/smarten.rs` |
| K2pdfopt calibre plugin, Ahmed Zaki, GPL-3.0 | The options given to K2pdfopt | `macos/crates/tools/src/k2pdfopt.rs` |
| [crengine](https://github.com/koreader/crengine), Vadim Lopatin, CoolReader and KOReader contributors, GPL-2.0-or-later | The book engine itself, changed by `kindle/patches`. The reading of book details follows its rules | `vendor/crengine`, `kindle/crates/book-meta` |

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
