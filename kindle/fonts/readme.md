# Kashkol Serif

The reading and interface font of Kashkol: Literata with the Bengali script of
Noto Serif Bengali, one TrueType file per style. Urdu is not merged in.

**This is a modified version** of both fonts, distributed under the SIL Open
Font License 1.1. It is not Literata or Noto Serif Bengali and is not endorsed
by their authors. Neither licence declares a Reserved Font Name.

- Copyright 2017 The Literata Project Authors
  (https://github.com/googlefonts/literata), see `OFL-Literata.txt`
- Copyright 2022 The Noto Project Authors
  (https://github.com/notofonts/bengali), see `OFL-NotoSerifBengali.txt`
  (the font file itself says 2025; the name table keeps that string)

## Build

    ./build-fonts path/to/fonts     # holds literata/ and notoserifbengali/

Needs Python and fontTools 4.68. The same input gives the same bytes.

## What is in it

| Style | Latin and everything else | Bengali |
|---|---|---|
| Regular | Literata Regular | Regular |
| Bold | Literata Bold | Bold |
| Italic | Literata Italic | Regular, upright |
| BoldItalic | Literata Bold Italic | Bold, upright |

- From Noto: U+0980-09FF, U+0964, U+0965, U+200C, U+200D, U+25CC and the glyphs
  they reach through GSUB and GPOS. Not the Vedic marks (U+0951-0952,
  U+1CD0-1CF7, U+A8F1).
- 1000 units per em. Bengali scale factor 1.00: its headline (622) sits between
  Literata's x-height (507) and cap height (701).
- Line box 1140 above, 500 below, no gap: 1.64 em against Literata's 1.485.
  The deepest word in a 51,000-word Bengali book list reaches 486 below the
  baseline. Artificial stacks (such as U+09DD + ra-phala + U+09C4) reach 754
  and would be cut by a renderer that clips to the line box.
- Kerning and figure styles also work under `bng2`/`beng`, so digits and
  punctuation inside a Bengali run look as they do elsewhere.
- Removed: TrueType hinting of the Bengali (no visible gain at 300 ppi;
  Literata has none), glyph names, `STAT`, vertical metrics, `meta`,
  stylistic-set menu names, extra name records.

## Using it

The app must still split text into script runs (Bengali / Latin) before
shaping, as with any font: HarfBuzz shapes one script at a time.
