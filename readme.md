<div align="center">

<img src="macos/docs/kashkol-logo.png" width="128" alt="Kashkol logo">

# Kashkol (کشکول)

**An e-book reader for your Kindle, to carry every book worth keeping.**

For jailbroken Kindles. Written in Rust. Free, with no account and no ads.

<img src="docs/kashkol-mac-kindle.webp" width="830" alt="Kashkol on a Mac and on a Kindle: the same library of books">

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/charts/everyday-dark.svg">
<img src="docs/charts/everyday-light.svg" width="720" alt="Bar chart of typical waiting times in Kashkol on a Paperwhite 4. Quick settings 0.22 seconds, turn a page 0.25, scroll the library 0.49, wake to your page 0.50, open a book 0.69.">
</picture>

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/charts/memory-dark.svg">
<img src="docs/charts/memory-light.svg" width="720" alt="Bar chart of memory on a Paperwhite 4. Free on the Kindle 207 MB. Kashkol: most ever used 32 MB, reading a book 20 MB, library with covers 18 MB.">
</picture>

</div>

<details>
<summary>How this was measured</summary>

Medians from Kashkol's own log on one Paperwhite 4, in two days of normal use.

- **Times** run from the touch, or from waking, until the picture goes to the screen. The e-ink refresh comes on top, as in every reader.
- **Few samples:** quick settings and opening a book were measured only 6 times each. Books opened in 0.6 to 1.8 seconds.
- **Starting** takes about 7 seconds from the tap to the library, because the Kindle's own interface is put aside first. The very first start took 16 seconds.
- **Memory** is what the app holds. "Free" is what the Kindle reports before Kashkol starts.
- **No comparison with other readers yet.** That needs the same books on the same Kindle.

</details>

## See it run

<div align="center">

<img src="docs/kindle-tour.webp" width="380" alt="Kashkol on a Kindle: scroll the library, open a book, turn pages, open quick settings, change the light, turn night mode on and off, highlight a sentence, make the text larger, see the reading statistics">

</div>

Recorded in the simulator, with sample books. It does not show the speed of a Kindle.

## The name

A *kashkol* is a dervish's bowl, and also a notebook of collected writing.

## On the Kindle

- **Kindle look.** Bars, lists, sheets and gestures follow the Kindle's own.
- **Large books.** Kashkol shows your chapter first. It prepares the rest while you read.
- **Languages.** English, Bangla and Urdu each have their own typeface. Bangla and Urdu letters join correctly.
- **Reading tools.** Highlights, notes, footnotes, dictionaries and Wikipedia.
- **Library.** Covers, collections, search, reading statistics and sleep screens.
- **calibre.** It sends books to the Kindle over Wi-Fi.
- **Your files.** Kashkol does not change the contents of your books or KOReader's data.

**[Gallery](docs/gallery.md)** · **[Documentation](docs/readme.md)**

## Install on a Kindle

**This is an early beta, tried on one Kindle only: a Paperwhite 4 with firmware 5.18.1.** Use it at your own risk.

You need:

- a jailbroken Kindle. Kashkol does not do this for you. See the [Kindle Modding Wiki](https://kindlemodding.org/)
- KUAL and KOReader on it
- the device passcode turned off

**[Download the beta](https://github.com/kabirnayeem99/kashkol/releases)** and follow the **[install guide](docs/install.md)**, or [build it yourself](docs/build.md).

### Which Kindles work

| Kindle | Status |
|---|---|
| **Paperwhite 4** | **Tested and verified** |
| **Paperwhite 5 and 6** | Experimental |
| **Basic**, 10th generation and later | Experimental |
| **Oasis 2 and 3** | Experimental |
| **Scribe** | Experimental |
| **Paperwhite 2 and 3**, **Voyage**, **Oasis 1**, **Basic** 7th and 8th generation | Experimental, may not start |

Experimental means that we did not test it on that Kindle. Kashkol tells you this at the start. Then you continue or exit. Page buttons, rotation and warm light do not work yet.

It does not run on the Colorsoft and Scribe Colorsoft yet, nor on the Touch, Paperwhite 1, Kindle 4 and older.

**Have an experimental one?** You can help: [open an issue](https://github.com/kabirnayeem99/kashkol/issues) with the model, the firmware and what worked. Please leave out the serial number.

## On the Mac

<div align="center">

<img src="docs/mac-tour.webp" width="720" alt="Kashkol on a Mac: scroll the library, filter, search, open a book, turn pages, make the text larger, change to sepia">

</div>

The Mac app reads EPUB, FB2, MOBI and PDF. It searches inside all your books at once, syncs with KOReader and imports from calibre. There is no download yet. [Build it](docs/build.md#macos-app) with Xcode and Rust.

## What comes next

- Support for more Kindles
- A finer Mac app
- Native apps for Linux and Windows
- Android, later

To ask for a feature, [open an issue](https://github.com/kabirnayeem99/kashkol/issues).

## Thanks

To [KOReader](https://github.com/koreader/koreader), [Verso](https://github.com/ShaderCompilation/Verso) and [everyone else](docs/acknowledgements.md).

[AGPL v3](LICENSE). Kashkol is not connected with Amazon. Kindle is a trademark of Amazon.
