# Build, test and release

Run the commands in the repository's root.

The words the code and the screens use are listed in [the word list](../kindle/glossary.md).

## Check the code

    ./check.sh

It runs the format, lint, type, size, licence, advisory and unused-dependency checks, but no tests. It names a missing tool and how to install it. Run `./check.sh --help` to pick single checks.

    ./check.sh --format

formats all Rust (`cargo fmt`), shell scripts (`shfmt`) and Python (`ruff format`).

It takes the shell scripts and Python files from git's list, by ending or first line: a new file is checked without being named anywhere. Vendored code is left alone.

`shellcheck` and `shfmt` check the shell scripts (`brew install shellcheck shfmt`), with the settings in `.shellcheckrc` and `.editorconfig`. The scripts that run on the Kindle are also read by `dash -n`, or `busybox ash -n`.

`quality/` holds the functions and files that are over the limits today. When you make one smaller, `./check.sh --shrink files clippy` records it. The lists only shrink: split new code instead of adding to them.

The Python here is helper tools for a computer. `ruff`, `mypy --strict` and `pyright` in strict mode check it as Python 3.9, with the settings in `pyproject.toml` (`brew install ruff mypy pyright`). Pillow, fontTools, freetype-py and skia-pathops need not be installed for this: `typings/` describes what the tools use of them. If a tool uses more, add it there.

To run this and all tests before each push, turn the hook on once in each clone (git 2.54 or later). A push then takes some minutes, and does not happen if anything fails:

    git config hook.kashkol.event pre-push
    git config hook.kashkol.command ./pre-push.sh

## macOS app

You need macOS 15, Xcode, Rust and `brew install xcodegen`.

    macos/app/build.sh    # makes macos/dist/Kashkol.app
    (cd macos && cargo test --workspace)

`KOREADER_CALIBRE_PLUGIN=/path/to/calibre.koplugin` also tests against KOReader's own client, which needs `luajit`. `DROPBEAR=/path/to/dropbear` tests SSH against the server KOReader has, where the folder has `dropbear` and `dropbearkey`.

## Kindle app

To build the package, you need rustup, zig, `cargo-zigbuild` and llvm. The script fetches MuPDF's sources if they are not there.

    kindle/package.sh dist

To test:

    (cd kindle && cargo test --workspace)
    python3 -m unittest discover -s kindle/tests

To release, `kindle/release.sh VERSION PACKAGE OUT` makes the release zip and `SHA256SUMS` from a package. The same package gives the same zip. It prints the `gh release create` command and does not run it.

More on the Kindle tests:

- Some tests compare whole screens with `kindle/crates/kashkol/tests/golden`. After a change that is meant, `KASHKOL_BLESS=1` rewrites those pictures.
- `KOREADER_DIR=/path/to/koreader` with `luajit` also compares the book listing, dictionary cleaning and reading statistics with KOReader's; `KOREADER_SOURCE`, likewise, the reading data.
- SQLite and the TLS library are C. To build the whole workspace for the Kindle, run in `kindle/`: `cargo zigbuild --release --workspace --target armv7-unknown-linux-musleabihf`
- To draw the screens into PNG files, run in `kindle/`: `cargo run -p kashkol -- --books DIR --fonts fonts --pictures OUT --script "tap 994 55"`
