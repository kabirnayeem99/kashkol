# Kashkol for Kindle

An e-reader for a jailbroken Kindle Paperwhite 4, started from its own
entry in the library or from KUAL. It shows
the books in `/mnt/us/books` with their covers, and opens them: tap the right of
a page for the next one, the left to go back, the top for the way out, and hold a
book in the list for its details. Books are never changed. The first
start copies your places, highlights and statistics from KOReader. After that,
Kashkol keeps its own data and does not change KOReader's files.

It needs KOReader installed (its `fbink` draws to the panel) and the device
passcode off.

## Build and install

Needs rustup, zig, `cargo-zigbuild` and llvm. MuPDF's sources are fetched by
`crates/mupdf/fetch.sh`, which the script runs if they are not there. Run from
the repository's root:

    kindle/package.sh dist

On the Kindle's storage, copy:

- `dist/kashkol` to the root,
- `dist/extensions/kashkol` to `extensions/kashkol` (the KUAL menu),
- `dist/documents/kashkol.sh` to `documents/kashkol.sh` (the library entry,
  which needs the jailbreak's scriptlet support).

The library entry starts the normal mode. Starting without the Kindle
interface is in KUAL only. To remove Kashkol, delete those two folders and
`documents/kashkol.sh`.

## Test

In this folder, with `shellcheck` installed:

    cargo test --workspace
    shellcheck launcher/kashkol.sh scriptlet/kashkol.sh package.sh

Some tests compare whole screens with `crates/kashkol/tests/golden`. After a
change that is meant, `KASHKOL_BLESS=1` rewrites those pictures.

`KOREADER_DIR=/path/to/koreader` with `luajit` also compares the book listing,
dictionary cleaning and reading statistics with KOReader's;
`KOREADER_SOURCE`, likewise, the reading data.

SQLite and the TLS library are C. To build the whole workspace for the Kindle,
install `zig` and `cargo-zigbuild`, then:

    cargo zigbuild --release --workspace --target armv7-unknown-linux-musleabihf

`cargo run -p kashkol -- --books DIR --fonts fonts --pictures OUT --script "tap 994 55"`
draws into PNG files instead of a screen.

## Licences

The app and launcher are GPL v3 (`GPL-3.0-only`), as are `crates/ui`,
`crates/wiki`, `crates/ornament`, `crates/categories`, `crates/services` and
`crates/cards`.
These follow KOReader's or its programs' code and are AGPL v3, which section 13
of GPL v3 allows to be combined:

| Crates | Licence |
|---|---|
| `book-library`, `book-meta`, `luadata`, `lookup/engine` | `AGPL-3.0-only` |
| `lookup`, `stats`, `reading-data`, `calibre` | `AGPL-3.0-or-later` |
| `ui/icons`, shapes from Phosphor Icons | `MIT` ([notice](crates/ui/icons/LICENSE-phosphor)) |

The libraries they use are under the MIT, Apache 2.0, ISC, BSD or zlib licences.
The root certificates in `webpki-roots` are under CDLA-Permissive-2.0, and
SQLite is in the public domain. The fonts are under the SIL Open Font License:
see [fonts](fonts/README.md).

## Credits

Kashkol owes KOReader and its contributors the most: it shows what a good
reader on a Kindle is, Kashkol follows how it keeps places, highlights,
statistics and dictionaries, and lays out books with the same engine
(AGPL 3).

- **Built on:** crengine, begun as CoolReader, with Qt image scaling; MuPDF;
  FBInk; FreeType; HarfBuzz; FriBidi; libunibreak; utf8proc; xxHash; NanoSVG;
  SRELL; libwebp; OpenJPEG; jbig2dec; zlib; libjpeg (this software is
  based in part on the work of the Independent JPEG Group); SQLite; sdcv, whose lookup is
  rewritten here in Rust.
- **Rust libraries:** `crates/ui/src/credits_rust.rs`, written from Cargo's
  record of what the program links.
- **Fonts and icons:** Literata, Noto Serif Bengali, Noto Nastaliq Urdu
  (OFL 1.1); Phosphor Icons (MIT).
- **Ideas from:** Inkwell, inkread, CrossPoint Reader, Plato, Project: Title.
- **Works with:** calibre, KUAL, Wikipedia (articles CC BY-SA).

The licence texts that go into the package are listed in
`crates/ui/licences/package.txt`, with those in `crates/ui/licences/rust/`.
Kashkol is not connected with Amazon.
