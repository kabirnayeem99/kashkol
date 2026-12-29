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
  metrics, `meta`, extra name records.
- Removed from Literata, to make the files smaller: ancient Greek
  (U+1F00-1FFF), the old and extended Cyrillic (U+0460-048F, U+0492-052F,
  U+1C80-1C8F, U+1D2B, U+2DE0-2DFF, U+A640-A69F) and the features `aalt`,
  `c2sc`, `case`, `cpsp`, `ordn`, `sinf`, `ss01`, `ss02` and `zero`. Latin (with
  the letters for transliteration), modern Greek, the Cyrillic of Russian and
  its neighbours, small capitals, fractions (also those written with U+2044)
  and the lining, old-style and tabular figures stay.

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

# Mutala Nastaliq

The Urdu font: Gulzar made larger, with a bold, more room between words and
quicker shaping, in `MutalaNastaliq-Regular.ttf` and `MutalaNastaliq-Bold.ttf`.

**This is a modified version** of Gulzar, distributed under the SIL Open Font
License 1.1. It is not Gulzar and is not endorsed by its authors. The licence
declares no Reserved Font Name.

- Copyright 2021 The Gulzar Project Authors
  (http://github.com/googlefonts/gulzar/), see `OFL-Gulzar.txt`

## Build

    ./build-urdu path/to/gulzar     # holds Gulzar-Regular.ttf and OFL.txt

The source is `ofl/gulzar` of the Google Fonts repository (version 1.000). Needs
Python 3.11 or later, fontTools 4.68, freetype-py 2.5.1 and uharfbuzz 0.57.0;
the script stops otherwise. It needs no network and no text of yours. The same
input gives the same bytes.

## What is changed in Gulzar

No letter is redrawn.

- **Size.** 1.2 times as large on the same 1000 units per em, so that the alif
  is as tall as Mutala's capitals.
- **Bold.** Gulzar has none. The outlines are made heavier when the font is
  built (FreeType, 36 units across and 18 up, about their old place). Advances
  and anchors stay.
- **Between words.** The space is 300 wide instead of 240. Gulzar's kerning
  does not see the space or the comma, and pulls the next word under the last
  letter as it would pull a letter of the same word. Between words no pull is
  now more than 80 units: the rules that pull see the space, and there use a
  limited copy. Inside words nothing moves.
- **Speed and size.** A text engine tries rules one by one, so long rule lists
  are sorted into trees, thousands of reverse substitution rules are joined into
  a few hundred, and lists of kerning pairs are turned into class tables. The
  same glyphs come out at the same places. Hinting and glyph names are removed.
- **Characters.** Only the Arabic script and the two spaces are kept: Latin
  letters, digits and punctuation come from another font. The zero-width space,
  non-joiner, joiner and direction marks (U+200B-U+200F) have an empty glyph, so
  that a text engine stays in this font within a word. The Arabic percent sign
  (U+066A) is Gulzar's percent sign, which it draws the Arabic way in Urdu text.
- **Alternates** that nothing turns on (`jalt`, `swsh`, `ss01` to `ss04`) are
  removed.
- **Line box** 2250 above, 850 below, no gap, instead of 1800 and 1440. Of
  148,465 words of running Urdu text (Wikipedia) 99.41% stay within it, and
  99.92% of those without the sign ﷺ, which reaches below. The highest ink is
  2987 and the lowest 1089.
