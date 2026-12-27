<div align="center">

<img src="macos/docs/icon.png" width="128" alt="Kashkol icon">

# Kashkol (کشکول)

An ebook library. Books stay plain files.

<img src="docs/hero-devices.png" width="830" alt="Kashkol on a Mac and on a Kindle: the same library of books">

<img src="docs/screens/paperwhite-library.png" width="24%" alt="Kashkol for Kindle: the library, with the book being read, 5 hours left in it, above the covers">
<img src="docs/screens/paperwhite-reading.png" width="24%" alt="Kashkol for Kindle: a page of a book">
<img src="docs/screens/paperwhite-week.png" width="24%" alt="Kashkol for Kindle: the pages read each day of the week">
<img src="docs/screens/paperwhite-sleep.png" width="24%" alt="Kashkol for Kindle: the sleep screen, a card with the pages read over the page">

</div>

- [Kashkol for macOS](macos/README.md)
- [Kashkol for Kindle](kindle/README.md), an e-reader for the Kindle Paperwhite 4, in early work

`vendor/` holds [third-party code](vendor/README.md).

## Install on a Kindle

**Your Kindle must be jailbroken.** Kashkol does not jailbreak a Kindle and gives no instructions for it. See the [Kindle Modding Wiki](https://kindlemodding.org/).

You also need KUAL and KOReader. Use Kashkol at your own risk. It is tested in a simulator. KOReader stays as it is.

### Supported Kindles

| Kindle | Support |
|---|---|
| Paperwhite 4 (2018, 10th generation), firmware 5.18.1 | **Main device.** In testing |
| Other jailbroken Kindles with a grey 8-bit screen on which KOReader runs | **Not tested.** Kashkol says so at the start and lets you continue or exit. |
| Colour Kindles, and screens Kashkol does not understand | **Not supported.** Kashkol does not start and changes nothing. |

A Paperwhite 4 with other firmware is also not tested, but Kashkol shows no warning there. If you try another Kindle, [open an issue](https://github.com/kabirnayeem99/kashkol/issues) with the model, the firmware and what worked. Do not send the serial number.

### Download

There is no download yet. The reasons:

- Kashkol is tested in a simulator only. The first test on a real Kindle is not done.
- Some screens do not have their final design yet.

The first download comes after the test on a real Kindle. You will find it on the [releases page](https://github.com/kabirnayeem99/kashkol/releases).

Until then, [build the package](kindle/README.md#build) yourself.

### By hand

[Copy three items to the Kindle](kindle/README.md#install-by-hand).

### With an agent skill

Paste this line into your AI agent:

```text
Read https://raw.githubusercontent.com/kabirnayeem99/kashkol/main/skills/install-kashkol-on-kindle/SKILL.md and install Kashkol on my Kindle.
```

### With MCP

Get the source with `git clone --depth 1 https://github.com/kabirnayeem99/kashkol`. Add this server to your MCP client:

```json
{
  "mcpServers": {
    "kashkol-kindle": {
      "command": "python3",
      "args": ["/path/to/kashkol/kindle/install_mcp.py"]
    }
  }
}
```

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
