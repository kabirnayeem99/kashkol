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
| Paperwhite 4 (2018) | **Tested** |
| Paperwhite 2 (2013) | Experimental (old system, may not start) |
| Paperwhite 3 (2015) | Experimental (old system, may not start) |
| Voyage (2014) | Experimental (old system, may not start) |
| Oasis (2016), the first Oasis | Experimental (old system, may not start) |
| Basic (2014), 7th generation | Experimental (old system, may not start) |
| Basic 2 (2016), 8th generation | Experimental (old system, may not start) |
| Basic 3 (2019), 10th generation | Experimental |
| Oasis 2 (2017) | Experimental |
| Oasis 3 (2019) | Experimental |
| Paperwhite 5 (2021), also Signature Edition | Experimental |
| Paperwhite 6 (2024), also Signature Edition | Experimental |
| Paperwhite 7 (2026) | Experimental |
| Basic 4 (2022), 11th generation | Experimental |
| Basic 5 (2024) | Experimental |
| Scribe (2022) | Experimental |
| Scribe 2 (2024) | Experimental |
| Scribe 3 (2025) | Experimental |
| Scribe Colorsoft (2025) | Experimental |
| Colorsoft (2024), also Signature Edition | Experimental |
| Colorsoft 2 (2026) | Experimental |

**Experimental** means that the code for the model is there, but nobody has tried it on that model. If Kashkol does not start, hold the power button for about 40 seconds. The Kindle restarts and nothing permanent is changed.

Each release has a file for each group of models, with the models in its name. Take the one for yours. The [install guide](docs/install.md#supported-kindles) lists them.

It does not run on the Touch, the first Paperwhite, the Kindle 4, the Kindle Keyboard, the DX and older Kindles.

**Have an experimental one?** You can help: [open an issue](https://github.com/kabirnayeem99/kashkol/issues) with the model, the firmware and what worked. Please leave out the serial number.

## On the Mac

<div align="center">

<img src="docs/mac-tour.webp" width="720" alt="Kashkol on a Mac: scroll the library, filter, search, open a book, turn pages, make the text larger, change to sepia">

</div>

The Mac app reads EPUB, FB2, MOBI and PDF. It searches inside all your books at once, syncs with KOReader and imports from calibre.

**[Download the .dmg](https://github.com/kabirnayeem99/kashkol/releases)** for a Mac with Apple silicon and macOS 15 or later. Open it and drag Kashkol to Applications.

macOS blocks the first start, because Apple has not checked (notarised) the app. To allow it, open Kashkol once and close the message. Then open System Settings, then Privacy & Security, and click **Open Anyway**. You do this once for each version. The [install guide](docs/install.md#mac) has more, or [build it yourself](docs/build.md#macos-app).

## What comes next

- Tests on more Kindles
- A finer Mac app
- Native apps for Linux and Windows
- Android, later

To ask for a feature, [open an issue](https://github.com/kabirnayeem99/kashkol/issues).

## Thanks

To [KOReader](https://github.com/koreader/koreader), [Verso](https://github.com/ShaderCompilation/Verso) and [everyone else](docs/acknowledgements.md).

[AGPL v3](LICENSE). Kashkol is not connected with Amazon. Kindle is a trademark of Amazon.
