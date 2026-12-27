# Kashkol for Kindle

An e-reader for a jailbroken Kindle Paperwhite 4, started from its own
entries in the library or from KUAL. It shows
the books in `/mnt/us/books` with their covers, and opens them: tap the right of
a page for the next one, the left to go back, the top for the way out, and hold a
book in the list for its details. Books are never changed. The first
start copies your places, highlights and statistics from KOReader. After that,
Kashkol keeps its own data and does not change KOReader's files.

It needs KOReader installed (its `fbink` draws to the panel) and the device
passcode off.

## Build

You do not need to build if there is a release. To build, you need rustup, zig,
`cargo-zigbuild` and llvm. MuPDF's sources are fetched by
`crates/mupdf/fetch.sh`, which the script runs if they are not there. In the
repository's root, run:

    kindle/package.sh dist

## Install with the script

[`install.py`](install.py) needs Python 3.9 or later on macOS or Linux. It
works only if the Kindle appears as a USB drive. Connect the Kindle. Then run:

    python3 kindle/install.py check
    python3 kindle/install.py install
    python3 kindle/install.py install --yes

- `install` downloads the newest release from GitHub. It checks the checksum.
  It sends nothing about you or the Kindle. Add `--pre` for a pre-release.
- `install FILE.zip` installs a release zip. `install dist` installs a package
  that you built.
- `check` changes nothing. It reads the model code from the USB serial number.
  It does not keep or print the number.
- `install` without `--yes` shows the plan.
- With `--yes`, it copies Kashkol's files and reading data to
  `~/kashkol-backups`. Then it copies each file, reads it back and compares it.
- Add `--untested-model` for a Kindle that is not the main device.
- It writes only `kashkol/`, `extensions/kashkol/`, `documents/kashkol.sh` and
  `documents/kashkol-no-framework.sh`.
- It does not eject the Kindle and starts nothing.

To put a backup back, run `restore BACKUP_FOLDER`. To remove Kashkol, run
`remove`. Both need `--yes`. Both keep your reading data. Add `--data` to
restore or delete it too.

If a copy stops in the middle, connect the Kindle again and repeat the command.

Agents can use the
[skill](../skills/install-kashkol-on-kindle/SKILL.md) or the MCP server
[`install_mcp.py`](install_mcp.py).

## Install by hand

**Do not drag the folder `documents` or `extensions` to the Kindle, and do not
choose "Replace".** macOS replaces the whole folder. `documents` holds your
books. Use this way only for the first installation. For an update, use the
script, because the `kashkol` folder holds your reading data.

A release zip has numbered folders that name the target. Its `INSTALL.txt`
gives the steps. For a package that you built:

1. Build the package.
2. Connect the Kindle.
3. If the Kindle has a folder `kashkol`, stop. Use the script.
4. Copy the folder `dist/kashkol` to the root of the Kindle.
5. Copy the folder `dist/extensions/kashkol` into the Kindle's `extensions`.
6. Copy the two files in `dist/documents` into the Kindle's `documents`.
7. Eject the Kindle.

To remove Kashkol, delete those two folders and the two files in `documents`.
This also deletes your reading data in `kashkol/data`. Copy that folder first if you
want to keep it.

## Start and exit

1. Close KOReader. Turn off the device passcode.
2. Open an entry. The table shows the mode of each entry.
3. To leave, open the library. Tap the three dots at the top right.
4. Tap `Exit Kashkol`. Then tap `Exit to Kindle`.

| Where | Entry | Mode |
|---|---|---|
| Library | `Kashkol` | Normal. The Kindle interface waits. Use this one. |
| Library | `Kashkol (no framework)` | The Kindle interface stops until you exit. |
| KUAL | `Start Kashkol` | Normal. |
| KUAL | `Start Kashkol (no framework)` | The Kindle interface stops until you exit. |

The mode without the framework gives Kashkol more memory. It takes longer to
start and to exit. The library entries need the jailbreak's scriptlet support.

If the screen hangs, wait 3 minutes. Kashkol's guard then stops the program. If
nothing happens, hold the power button for about 40 seconds. The Kindle
restarts.

## Release

`kindle/release.sh VERSION PACKAGE OUT` makes the release zip and `SHA256SUMS`
from a package. The same package gives the same zip. It prints the
`gh release create` command and does not run it.

## Test

In this folder, with `shellcheck` installed:

    cargo test --workspace
    python3 -m unittest discover -s tests
    shellcheck launcher/kashkol.sh scriptlet/*.sh package.sh release.sh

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
