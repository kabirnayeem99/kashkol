# Book engine

The repository's crengine as a Rust crate for the Kindle: it opens an EPUB and
draws any page as 8 bit grey. `build.rs` compiles a copy of `vendor/` with
`kindle/patches` applied. Pictures and PDF pages come from `../mupdf`, whose
sources `../mupdf/fetch.sh` downloads first.

`build.sh` builds for the Kindle (Cortex-A9 with NEON), `check-cpu.sh` fails if
a program has instructions that processor lacks.

## Compiler settings

The C and C++ libraries are built with `-O2` and without link time
optimisation. Measured in December 2026 as instructions run under qemu, which
are not Kindle times; pages were byte-identical in every variant.

| Variant | Effect | Program size |
| --- | --- | --- |
| `-O3` | none: `zig cc` turns it into `-O2` | none |
| `-Xclang -O3` | 1 to 2 % fewer | +295 KB |
| `-flto=thin` | first open 2 % fewer, saved reopen 5 to 6 %, drawing 1 % | +607 KB |
| both | 1 to 5 % fewer | +768 KB |

Most of opening a book is HarfBuzz and FreeType shaping its words: about half
in English, three quarters in Bangla and 95 % in Urdu.
