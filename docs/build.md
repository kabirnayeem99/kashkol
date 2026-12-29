# Build, test and release

Run the commands in the repository's root.

The words the code and the screens use are listed in [the word list](glossary.md).

## Check the code

    ./check.sh

It checks the format, lint, types, sizes, words, licences, advisories and unused dependencies. It does not run the tests. If a tool is missing, it tells you how to install it. Run `./check.sh --help` to pick single checks.

    ./check.sh --format

formats all Rust (`cargo fmt`), shell scripts (`shfmt`) and Python (`ruff format`).

It finds shell scripts and Python files in git's list, so you do not register a new file. It ignores vendored code.

`shellcheck` and `shfmt` check the shell scripts (`brew install shellcheck shfmt`), with the settings in `.shellcheckrc` and `.editorconfig`. The scripts that run on the Kindle are also read by `dash -n`, or `busybox ash -n`.

Clippy checks every workspace and refuses every warning. The limits on the size of functions are for the Kindle's and the shared one only.

The `files`, `numbers`, `words` and `clippy` checks use a small Rust program in `quality/`, a workspace of its own, which `check.sh` builds first. `quality/` also holds the lists of the functions and files that are over the limits today. When you make one smaller, `./check.sh --shrink files clippy` records it. The lists only shrink: split new code instead of adding to them.

`quality/numbers.txt` counts the unnamed numbers in each Rust file of `kindle/`, `macos/` and `shared/` and each Swift file of the Mac app, and of each TypeScript file. Name a new number as a constant, or use the shared size and spacing constants. When a file has fewer, `./check.sh --shrink numbers` records it. To write a new list, delete the old one and count again:

    rm quality/numbers.txt
    cargo run --release --quiet --manifest-path quality/Cargo.toml -- numbers --new

A number has a name if it is in one of these places:

- Rust: a `const` or `static`
- Swift: a `static let`, or a `let` at the top of a file or a type
- TypeScript: a `static readonly`, or a `const` at the top of a file, up to where a function starts

The check does not count:

- 0, 1 and 2
- an index (`a[3]`, `a.3`), enum values, attributes, strings and comments
- `#[cfg(test)]` and `#[test]` items, `extern` blocks and `#[repr(C)]` items
- `tests/`, `examples/`, `*tests.rs` and `build.rs`
- files that say "do not edit" in their first three lines

You cannot exempt a single line.

    (cd quality && cargo test)

tests that program.

The `words` check refuses the words that [the word list](glossary.md) has replaced, in the names of Rust, Swift, TypeScript, Python and shell code and its files. It reads them from the list's table "Replaced words": add a row there to replace one more. Where a word is still right, such as `device` in calibre's protocol, `quality/words.txt` names the word, the file or folder, the name and the reason. `./check.sh --shrink words` deletes the lines that are no longer necessary. Do not add a line for a name you can choose.

The browser scripts of the web library are written in TypeScript, in `macos/crates/web/scripts`. There is no JavaScript in the repository, and the `typescript` check refuses any. `macos/crates/web/build.rs` makes the JavaScript for the browser at every build, with the Rust library oxc. You do not need `tsc` or Node to build the app. The `typescript` check needs both (`brew install typescript node`, Node 22.18 or later). It checks the types with the strict settings in `scripts/tsconfig.json` and, with `quality/typescript_rules.ts`, that there is no `any`, cast, non-null `!` or `@ts-` comment. That file is held to the same rules.

The Python here is helper tools for a computer. `ruff`, `mypy --strict` and `pyright` in strict mode check it as Python 3.9, with the settings in `pyproject.toml` (`brew install ruff mypy pyright`). Pillow, fontTools, freetype-py and skia-pathops need not be installed for this: `typings/` describes what the tools use of them. If a tool uses more, add it there.

To run this and all tests before each push, turn the hook on once in each clone (git 2.54 or later). A push then takes some minutes. If a check fails, git does not push:

    git config hook.kashkol.event pre-push
    git config hook.kashkol.command ./pre-push.sh

## Shared crates

`shared/` holds what both apps use. Each app builds these crates itself, with its own settings.

    (cd shared && cargo test --workspace)

With `KOREADER_SOURCE` they are also compared with KOReader's own code.

## macOS app

You need macOS 15, Xcode, Rust and `brew install xcodegen`.

    macos/app/build.sh    # makes macos/dist/Kashkol.app
    (cd macos && cargo test --workspace)

The test of where the web reader opens a book runs its script with Node.

`KOREADER_CALIBRE_PLUGIN=/path/to/calibre.koplugin` also tests against KOReader's own client, which needs `luajit`. `DROPBEAR=/path/to/dropbear` tests SSH against the server KOReader has, where the folder has `dropbear` and `dropbearkey`.

### The disk image

    macos/dmg/build.sh    # makes macos/dist/Kashkol-VERSION-mac-apple-silicon.dmg

It takes the app that `macos/app/build.sh` made. It checks the image, the signature of the app in it, and that this app is the same as the one you built. `--version 0.1.0-beta.1` names a beta, `--out FOLDER` puts the image in another place.

You need Python 3.9 or later. The script downloads three packages from PyPI into a temporary folder and deletes them at the end: `dmgbuild`, `ds_store` and `mac_alias`. Their versions and checksums are fixed in `macos/dmg/requirements.txt`. They write the layout of the window into the image, so Finder is not used and no window opens.

The app has an ad-hoc signature only. There is no Developer ID certificate, so Apple cannot notarise it and macOS blocks the first start. [The install guide](install.md#mac) tells people how to allow it. Keep that text as long as this is so.

`macos/dmg/draw_art.py` draws the picture of the window and the icon of the disk into `macos/dmg/art` (`brew install resvg`). `macos/dmg/layout.py` says where the icons stand, for the picture and for the window. Run `draw_art.py` after a change to one of the two.

## Kindle app

To build the package, you need rustup, zig, `cargo-zigbuild` and llvm. The script fetches MuPDF's sources if they are not there.

    kindle/package.sh dist

The program is built for one processor. Add `--processor` for a model that is not in the first group:

| `--processor` | Kindle models |
|---|---|
| `cortex-a9` (default) | Paperwhite 2, 3 and 4, Voyage, Oasis 1, Basic (2014), Basic 2 and 3 |
| `cortex-a7` | Oasis 2 and 3 |
| `cortex-a53` | Paperwhite 5, 6 and 7, Basic 4 and 5, all Scribes and Colorsofts |

`cortex-a7` and `cortex-a53` use the hardware division and the fused multiply-add of these processors. All three are 32-bit static programs. Each has its own folder below `kindle/target`, so one build does not undo another. `check-cpu.sh` checks each result.

To test:

    (cd kindle && cargo test --workspace)
    python3 -m unittest discover -s kindle/tests

To release, build one package for each processor. Then run `kindle/release.sh VERSION dist-a9 dist-a7 dist-a53 --out OUT`. For each package, it makes these files, with the models in their names:

- the zip for `install.py`
- a zip to unpack onto the Kindle
- a `.kpkg` for KPM
- `kpm-PROCESSOR.json`, the list that `kpm add-repo` reads (not for a pre-release)

With `--mac FILE`, it also takes the disk image of the Mac app. The image must have the same version in its name.

It also makes `SHA256SUMS`, with the disk image in it. The same packages give the same files. The scripts that KPM runs are in `kindle/kpm`. It prints the `gh release create` command and does not run it.

More on the Kindle tests:

- Some tests compare whole screens with `kindle/crates/kashkol/tests/golden`. After a change that is meant, `KASHKOL_BLESS=1` rewrites those pictures.
- `KOREADER_DIR=/path/to/koreader` with `luajit` also compares the book listing, dictionary cleaning and reading statistics with KOReader's. `KOREADER_SOURCE` does the same for the reading data.
- SQLite and the TLS library are C. To build the whole workspace for the Kindle, run in `kindle/`: `cargo zigbuild --release --workspace --target armv7-unknown-linux-musleabihf`
- To draw the screens into PNG files, run in `kindle/`: `cargo run -p kashkol -- --books DIR --fonts fonts --pictures OUT --script "tap 994 55"`

## Pictures in the documents

Renew the pictures after every change that can be seen on a screen, in the same commit.

- [The gallery](gallery.md) shows the Kindle pictures that the tests compare with, in `kindle/crates/ui/tests/golden` and `kindle/crates/kashkol/tests/golden`. `KASHKOL_BLESS=1` renews them, and the gallery with them. Add a new screen to `docs/gallery.md`.
- `docs/screens/*.png` are drawn with `--pictures`, as above.
- `docs/screens/mac/*.webp` come from the Swift tests: run them with `TEST_RUNNER_PICTURES=DIR` and turn the PNG files of the same names into WebP. `about` becomes `about-window`, `welcome` becomes `welcome-window` and `empty-dark` becomes `empty-library`. Give a changed picture a new name, because GitHub keeps old ones in its cache.
- After a change to the library or the Kindle's home screen, run `docs/hero.py` for the picture at the top of the readme.
- The bar charts of the readme come from `docs/charts.py`. Its figures are medians from a Kindle's log: change them there and run it.
