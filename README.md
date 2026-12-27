<div align="center">

<img src="macos/docs/icon.png" width="128" alt="Kashkol icon">

# Kashkol (کشکول)

An ebook library. Books stay plain files.

<img src="macos/docs/all-books.webp" alt="Library">

<img src="docs/screens/paperwhite-library.png" width="32%" alt="Kashkol for Kindle: the library">
<img src="docs/screens/paperwhite-reading.png" width="32%" alt="Kashkol for Kindle: a page of a book">
<img src="docs/screens/paperwhite-statistics.png" width="32%" alt="Kashkol for Kindle: reading statistics">

</div>

- [Kashkol for macOS](macos/README.md)
- [Kashkol for Kindle](kindle/README.md), an e-reader for the Kindle Paperwhite 4, in early work

`vendor/` holds [third-party code](vendor/README.md).

## Large books. Short waits.

Kashkol for Kindle shows your chapter first. It prepares the other pages while you read.

| In a large book | Before | Chapter first | Less wait |
|---|---|---|---|
| Change the font size | 6–15 s | About 1 s or less | **83–93%** |
| Open 900 pages for the first time | 3–6 s | About 0.5 s | **83–92%** |
| Open 1,450 pages for the first time | 5–9 s | About 0.5 s | **90–94%** |

These times are estimates for the Kindle Paperwhite 4. "Before" is Kashkol without this function. The function is in development.

## License

GPL v3. Three libraries of the Kindle app are AGPL v3; the Mac app does not use them.
