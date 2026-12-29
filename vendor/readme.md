# Third-party code

This folder holds only the files that Kashkol needs. They are compiled by `macos/crates/crengine/build.rs`.

| Folder | Version | From | License |
|---|---|---|---|
| crengine | 3bf141c8f963 (2026-12-20) | github.com/koreader/crengine | GPL 2 or later, see below |
| freetype | 2.15.0 | github.com/freetype/freetype | FreeType License or GPL 2 |
| harfbuzz | 15.2.0 | github.com/harfbuzz/harfbuzz | Old MIT |
| fribidi | 1.0.18 | github.com/fribidi/fribidi | LGPL 2.1 or later |
| libunibreak | 7.0 | github.com/adah1972/libunibreak | zlib |
| utf8proc | 2.12.0 | github.com/JuliaStrings/utf8proc | MIT |
| xxhash | 0.8.4 | github.com/Cyan4973/xxHash | BSD 2-Clause |
| nanosvg | ea6a6aca0094 | github.com/memononen/nanosvg | zlib |
| srell | as in koreader-base | akenotsuki.com/misc/srell | BSD 2-Clause |

Versions match KOReader's, so that a place in a book is the same on both. Update them together.

KOReader's copy of CREngine says "GNU GPL license, version 2" in its README. Most of its source files name no
version. CoolReader, the project it comes from, says "either version 2 of the License, or (at your option) any
later version" in its README and source files. Kashkol uses CREngine under GPL 3 on that basis.

## Libraries fetched by Cargo and the Kindle build

The Rust libraries are under the MIT, Apache 2.0, ISC, BSD, zlib, Unicode or MPL 2.0 (UniFFI, in the Mac app)
licences, and the root certificates in `webpki-roots` under CDLA-Permissive-2.0. MuPDF, fetched by
`kindle/crates/mupdf/fetch.sh`, is AGPL v3, and SQLite is in the public domain. The licence texts that go into the
Kindle package are listed in `kindle/crates/ui/licences/package.txt`, with those in `kindle/crates/ui/licences/rust/`.

## Changes

- `crengine/src/lvimg.cpp`: `LVImageIOSource`, macOS decodes all pictures but
  SVG, in place of libpng, libjpeg, libwebp and the engine's own GIF code.
- `crengine/src/lvtextfm.cpp`, `crengine/include/lvdocviewprops.h`:
  `KASHKOL_DEFAULT_INK`, the text colour can change without a new layout.
- `crengine/include/crsetup.h`: made from `crsetup.h.cmake`, without old Word,
  CHM and Markdown support.
- `fribidi/lib/fribidi-config.h`: made from `fribidi-config.h.in`.
- `freetype/kashkol/ftmodule.h`: only the font formats in use.
