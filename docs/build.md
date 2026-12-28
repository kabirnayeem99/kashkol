# Build, test and release

Run the commands in the repository's root.

## macOS app

You need macOS 15, Xcode, Rust and `brew install xcodegen`.

    macos/app/build.sh    # makes macos/dist/Kashkol.app
    (cd macos && cargo test --workspace)

`KOREADER_CALIBRE_PLUGIN=/path/to/calibre.koplugin` also tests against KOReader's own client, which needs `luajit`. `DROPBEAR=/path/to/dropbear` tests SSH against the server KOReader has, where the folder has `dropbear` and `dropbearkey`.

## Kindle app

To build the package, you need rustup, zig, `cargo-zigbuild` and llvm. The script fetches MuPDF's sources if they are not there.

    kindle/package.sh dist

To test, you also need `shellcheck`:

    (cd kindle && cargo test --workspace)
    python3 -m unittest discover -s kindle/tests
    shellcheck kindle/launcher/kashkol.sh kindle/scriptlet/*.sh kindle/package.sh kindle/release.sh

To release, `kindle/release.sh VERSION PACKAGE OUT` makes the release zip and `SHA256SUMS` from a package. The same package gives the same zip. It prints the `gh release create` command and does not run it.

More on the Kindle tests:

- Some tests compare whole screens with `kindle/crates/kashkol/tests/golden`. After a change that is meant, `KASHKOL_BLESS=1` rewrites those pictures.
- `KOREADER_DIR=/path/to/koreader` with `luajit` also compares the book listing, dictionary cleaning and reading statistics with KOReader's; `KOREADER_SOURCE`, likewise, the reading data.
- SQLite and the TLS library are C. To build the whole workspace for the Kindle, run in `kindle/`: `cargo zigbuild --release --workspace --target armv7-unknown-linux-musleabihf`
- To draw the screens into PNG files, run in `kindle/`: `cargo run -p kashkol -- --books DIR --fonts fonts --pictures OUT --script "tap 994 55"`
