# Mutala

The reading and interface font of Kashkol: Literata with the Bengali script of
Tiro Bangla, one TrueType file per style. Urdu is not merged in. The name is
from the word for reading and study (مطالعہ).

**This is a modified version** of both fonts, distributed under the SIL Open
Font License 1.1. It is not Literata or Tiro Bangla and is not endorsed by their
authors. Neither licence declares a Reserved Font Name.

- Copyright 2017 The Literata Project Authors
  (https://github.com/googlefonts/literata), see `OFL-Literata.txt`
- Copyright 2020 The Indigo Project Authors
  (https://github.com/TiroTypeworks/Indigo), see `OFL-TiroBangla.txt`

## Build

    ./build-fonts path/to/fonts     # holds literata/ and tirobangla/

`tirobangla/` is `ofl/tirobangla` of the Google Fonts repository (version 1.52).
Needs Python 3.11 or later, fontTools 4.68, freetype-py 2.5.1 and skia-pathops 0.9.2, and no
uharfbuzz; the script stops otherwise. It needs no network. The same input gives the same bytes.

## What is in it

| Style | Latin and everything else | Bengali |
|---|---|---|
| Regular | Literata Regular | Tiro Bangla |
| Bold | Literata Bold | Tiro Bangla, made bolder |
| Italic | Literata Italic | Tiro Bangla Italic |
| BoldItalic | Literata Bold Italic | Tiro Bangla Italic, made bolder |

- From Tiro Bangla: U+0980-09FF, U+0964, U+0965, U+200C, U+200D, U+25CC and the
  glyphs they reach through GSUB and GPOS.
- 1000 units per em, scale 1.00: the headline (620) sits between Literata's
  x-height (507) and cap height (701).
- Line box 1140 above, 500 below, no gap. In a 51,000-word Bengali book list
  nothing reaches more than 429 below the baseline.
- Kerning and figure styles also work under `bng2`, so digits and punctuation
  inside a Bengali run look as they do elsewhere.
- Removed: TrueType hinting of the Bengali, glyph names, `STAT`, vertical
  metrics, `meta`, stylistic-set menu names, extra name records.

## What is changed in Tiro Bangla

No letter is redrawn, and the regular and italic outlines of Tiro's glyphs are
Tiro's. Three glyphs are added.

- **Bold.** Tiro Bangla has none. Its outlines are made heavier when the font is
  built (FreeType, 44 units across and 24 up). Letters get wider by as much, and
  the anchors that marks hang from move with them.
- **Danda and double danda.** Tiro gives them their space only in Bengali runs.
  Here the space is part of the glyphs, so that they stand the same after Latin
  digits, letters, quotes and brackets.

- **Three conjuncts** Tiro has no glyph for: ণ্ন (as in বিষণ্ন), ন্ক and ল্ভ. They
  are cut and joined from Tiro's own conjuncts when the font is built, in every
  style, by the fixed numbers in `build-fonts`; nothing is taken from another
  font. ণ্ন is the ণ of ণ্ণ over the ন of ন্ন. ন্ক is the ন of ন্ন over the ক of ল্ক,
  narrower. ল্ভ is the ল of ল্ব, a little smaller, within the ভ of ম্ভ.

## Using it

The app must still split text into script runs (Bengali / Latin) before
shaping, as with any font: HarfBuzz shapes one script at a time.
