<div align="center">

<img src="docs/icon.png" width="128" alt="Kashkol icon">

# Kashkol (کشکول)

A small ebook library for macOS. Books stay plain files in one folder.

<img src="docs/all-books.webp" alt="Library">

<img src="docs/reader.webp" width="49%" alt="Reading Dracula"> <img src="docs/reader-urdu.webp" width="49%" alt="Reading Ghalib in Nastaliq">

</div>

- Reads EPUB, FB2, MOBI (CREngine) and PDF (PDFKit), with highlights and notes
- Searches inside all books, and understands calibre's search words
- Sends books to KOReader over Wi-Fi, and syncs reading progress and highlights back
- Does the same over KOReader's SSH server, without connecting from the e-reader each time, and backs up its settings, highlights and statistics once a day
- Sends books to other e-readers by USB or email
- Lets browsers, phones and OPDS reading apps on your home network read the library, password protected and read only
- Imports calibre libraries
- Cleans and checks EPUBs, resizes covers, counts pages
- Lets AI agents read the library and suggest changes, through the MCP server `kashkol-mcp`

## Build

Needs macOS 15, Xcode, Rust and `brew install xcodegen`.

    app/build.sh    # makes dist/Kashkol.app

Run the commands on this page in this folder.

## Test

    cargo test --workspace

`KOREADER_CALIBRE_PLUGIN=/path/to/calibre.koplugin` also tests against KOReader's own client, which needs `luajit`. `DROPBEAR=/path/to/dropbear` tests SSH against the server KOReader has, where the folder has `dropbear` and `dropbearkey`.

## License

GPL v3. Third-party code: [vendor/README.md](../vendor/README.md). The books shown are in the public domain, most from [Standard Ebooks](https://standardebooks.org).
