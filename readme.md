<div align="center">

<img src="macos/docs/icon.png" width="128" alt="Kashkol icon">

# Kashkol (کشکول)

**Your books. Fast, calm and yours.**

A reader for Mac and jailbroken Kindles. No account needed, no ads.

<img src="docs/hero-mac-kindle.png" width="830" alt="Kashkol on a Mac and on a Kindle: the same library of books">

<img src="macos/docs/reader-tolstoy.webp" height="210" alt="Reading War and Peace on a Mac"> <img src="macos/docs/reader-ghazal.webp" height="210" alt="Reading Ghalib in Nastaliq on a Mac"> <img src="docs/screens/paperwhite-page.png" height="210" alt="A page of a book on a Kindle"> <img src="docs/screens/paperwhite-week.png" height="210" alt="Reading statistics on a Kindle">

</div>

## Mac app

- EPUB, FB2, MOBI and PDF
- Search inside all books
- Sync with KOReader
- Calibre library import

## Kindle app

### It feels like your Kindle

Kashkol keeps close to the look and the gestures of the Kindle you already know, so you find your way at once.

- The same calm look: simple bars, lists, sheets and line icons
- Tap or swipe to turn a page, hold a word to look it up
- Swipe down for light, Wi-Fi and other quick settings
- Your books, KOReader and the Kindle's own reader stay as they are

### Large books, short waits

Your chapter shows first, the rest gets ready while you read.

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/charts/speed-dark.svg">
<img src="docs/charts/speed-light.svg" width="720" alt="Bar chart of the waiting time on a Paperwhite 4. Start to library: KOReader 4 to 6 seconds, Kashkol 1.2 seconds. Open a book: KOReader 2 seconds, Kashkol 0.7 seconds.">
</picture>

A page turn takes about a quarter of a second.

<sub>Typical times (medians) from both apps' logs on one Kindle. Kashkol: 3 starts, 6 openings, 127 page turns. KOReader, with plugins: 356 openings, measured in whole seconds only; its bar for the start is the middle of 4 to 6 seconds. The books differ. Pausing the Kindle interface is not counted. The very first start takes longer.</sub>

### What it does

- Beautiful English, Bangla and Urdu
- Covers, search and collections
- Highlights, footnotes, dictionary and Wikipedia
- Reading statistics and sleep screens
- Books from calibre over Wi-Fi

**[See all screens in the gallery](docs/gallery.md)** · **[Read the documentation](docs/readme.md)**: user guide, installation, building and more.

## Install on a Kindle

Your Kindle must be jailbroken, with KUAL and KOReader. A first beta is on the [releases page](https://github.com/kabirnayeem99/kashkol/releases): see the [install guide](docs/install.md), or [build it](docs/build.md).

| Kindle | Status |
|---|---|
| Paperwhite 4 | Main device, tested |
| Paperwhite 5 and 6, Basic (10th generation and later), Oasis 2 and 3, Scribe | Experimental: should start, not tried yet |
| Paperwhite 2 and 3, Voyage, Oasis 1, Basic (7th and 8th generation) | Experimental: may not start, not tried yet |
| Colorsoft, Scribe Colorsoft | Not supported yet |
| Touch, Paperwhite 1, Kindle 4 and older | Not supported |

Kashkol is not connected with Amazon. Kindle is a trademark of Amazon.

## Thanks

Kashkol owes the most to KOReader and its contributors. Some of its code and ideas come from [Verso](https://github.com/ShaderCompilation/Verso), another reader for the Kindle. All the others are in the [acknowledgements](docs/acknowledgements.md).

[AGPL v3](LICENSE).
