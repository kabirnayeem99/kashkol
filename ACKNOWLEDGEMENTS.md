# Acknowledgements

Kashkol owes **KOReader** and its contributors the most: it shows what a good reader on a Kindle is, Kashkol follows how it keeps places, highlights, statistics and dictionaries, and lays out books with the same engine (AGPL 3).

- **Built on:** crengine, begun as CoolReader, with Qt image scaling; MuPDF; FBInk; FreeType; HarfBuzz; FriBidi; libunibreak; utf8proc; xxHash; NanoSVG; SRELL; libwebp; OpenJPEG; jbig2dec; zlib; libjpeg (this software is based in part on the work of the Independent JPEG Group); SQLite; sdcv, whose lookup is rewritten here in Rust.
- **Rust libraries:** `kindle/crates/ui/src/credits_rust.rs`, written from Cargo's record of what the program links.
- **Fonts and icons:** Literata, Noto Serif Bengali, Noto Nastaliq Urdu (OFL 1.1); Phosphor Icons (MIT).
- **Ideas from:** Inkwell, inkread, CrossPoint Reader, Plato, Project: Title.
- **Works with:** calibre, KUAL, Wikipedia (articles CC BY-SA).

## Books and paintings in the pictures

The books are in the public domain, most from [Standard Ebooks](https://standardebooks.org), and most covers show public domain paintings. The page of War and Peace is from the translation by Louise and Aylmer Maude. The verses of Ghalib are from [Urdu Wikisource](https://ur.wikisource.org).

## Licences

Kashkol is GPL v3 ([LICENSE](LICENSE)). Third-party code is in `vendor/`: see [vendor/README.md](vendor/README.md). Parts of the Kindle app are AGPL v3; the Mac app does not use them.

The Kindle app and launcher are GPL v3 (`GPL-3.0-only`), as are the crates `ui`, `wiki`, `ornament`, `categories`, `services`, `cards`, `engine` and `pagepng` in `kindle/crates`. The crates below follow KOReader's or its programs' code, or link MuPDF, and are AGPL v3, which section 13 of GPL v3 allows to be combined:

| Crates | Licence |
|---|---|
| `book-library`, `book-meta`, `luadata`, `lookup/engine` | `AGPL-3.0-only` |
| `lookup`, `stats`, `reading-data`, `calibre`, `mupdf` | `AGPL-3.0-or-later` |
| `ui/icons`, shapes from Phosphor Icons | `MIT` ([notice](kindle/crates/ui/icons/LICENSE-phosphor)) |

The libraries they use are under the MIT, Apache 2.0, ISC, BSD or zlib licences, apart from MuPDF, which is AGPL v3. The root certificates in `webpki-roots` are under CDLA-Permissive-2.0, and SQLite is in the public domain. The fonts are under the SIL Open Font License: see [fonts](kindle/fonts/README.md).

The licence texts that go into the Kindle package are listed in `kindle/crates/ui/licences/package.txt`, with those in `kindle/crates/ui/licences/rust/`. Kashkol is not connected with Amazon.
