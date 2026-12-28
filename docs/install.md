# Install Kashkol on a Kindle

**Your Kindle must be jailbroken.** Kashkol does not jailbreak a Kindle and gives no instructions for it. See the [Kindle Modding Wiki](https://kindlemodding.org/). You also need KUAL and KOReader, and the device passcode off. Use Kashkol at your own risk. KOReader stays as it is.

There is no download yet. The first download will be on the [releases page](https://github.com/kabirnayeem99/kashkol/releases). Until then, [build the package](build.md) yourself.

## Supported Kindles

| Kindle | Support |
|---|---|
| Paperwhite 4 (2018, 10th generation), firmware 5.18.1 | **Main device.** Tested. |
| Paperwhite 5, 5 Signature Edition and 6, Basic (10th generation and later), Oasis 2 and 3, Scribe | **Experimental, not tried yet.** Should start. Page buttons, rotation and warm light do not work yet. |
| Paperwhite 2 and 3, Voyage, Oasis 1, Basic (7th and 8th generation) | **Experimental, not tried yet.** May not start, because the system on them is older than the program expects. |
| Colorsoft, Scribe Colorsoft | **Not supported yet.** Kashkol does not start and changes nothing. |
| Touch, Paperwhite 1, Kindle 4, Kindle Keyboard, DX and older | **Not supported.** The system or processor is too old. |

Experimental means that it may be unstable. Kashkol says so at the start and lets you continue or exit.

A Paperwhite 4 with other firmware is also not tested, but Kashkol shows no warning there. If you try another Kindle, [open an issue](https://github.com/kabirnayeem99/kashkol/issues) with the model, the firmware and what worked. Do not send the serial number.

## With the script

[`kindle/install.py`](../kindle/install.py) needs Python 3.9 or later on macOS or Linux, and a Kindle that appears as a USB drive. Get the source with `git clone --depth 1 https://github.com/kabirnayeem99/kashkol`. Connect the Kindle. Then run in that folder:

    python3 kindle/install.py check                    # changes nothing
    python3 kindle/install.py install dist             # shows the plan
    python3 kindle/install.py install dist --yes       # installs

The script is two files, `kindle/install.py` and `kindle/kashkol_package.py`. If you download them without the source, keep them in one folder. `python3 kindle/install.py install --help` shows the options of a command.

`dist` is a [package that you built](build.md). A release zip works in its place. Without either, `install` downloads the newest release, when there is one.

- A download is checked against its checksum. The script sends nothing about you or the Kindle. Add `--pre` for a pre-release.
- `check` reads the model code from the USB serial number. It does not keep or print the number.
- With `--yes`, it copies Kashkol's files and reading data to `~/kashkol-backups`. Then it copies each file, reads it back and compares it.
- Add `--untested-model` for a Kindle that is not the main device.
- It writes only `kashkol/`, `extensions/kashkol/`, `documents/kashkol.sh` and `documents/kashkol-no-framework.sh`.
- It does not eject the Kindle and starts nothing.
- If a copy stops in the middle, connect the Kindle again and repeat the command.
- `restore BACKUP_FOLDER --yes` puts a backup back.

## By hand

**Do not drag the folder `documents` or `extensions` to the Kindle, and do not choose "Replace".** macOS replaces the whole folder. `documents` holds your books. Use this way only for the first installation.

A release zip has numbered folders that name the target. Its `INSTALL.txt` gives the steps. For a package that you built:

1. Build the package.
2. Connect the Kindle.
3. If the Kindle has a folder `kashkol`, stop. Use the script.
4. Copy the folder `dist/kashkol` to the root of the Kindle.
5. Copy the folder `dist/extensions/kashkol` into the Kindle's `extensions`.
6. Copy the two files in `dist/documents` into the Kindle's `documents`.
7. Eject the Kindle.

## With an AI agent

Paste this line into your AI agent:

```text
Read https://raw.githubusercontent.com/kabirnayeem99/kashkol/main/skills/install-kashkol-on-kindle/SKILL.md and install Kashkol on my Kindle.
```

Or get the source and add this server to your MCP client:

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

## Start and exit

1. Close KOReader. Turn off the device passcode.
2. Open an entry. The table shows the mode of each entry.
3. To leave, open the library. Tap the three dots at the top right.
4. Tap `Exit Kashkol`. Then tap `Exit to Kindle`.

| Where | Entry | Mode |
|---|---|---|
| Library | `Kashkol` | Normal. The Kindle interface waits. Use this one. |
| Library | `Kashkol (no framework)` | The Kindle interface stops until you exit. |
| KUAL | `Start Kashkol` | Normal. |
| KUAL | `Start Kashkol (no framework)` | The Kindle interface stops until you exit. |

The mode without the framework gives Kashkol more memory. It takes longer to start and to exit. The library entries need the jailbreak's scriptlet support.

In a book, tap the right of a page for the next one, the left to go back, and the top for the way out. Hold a book in the list for its details. A PDF opens as its own pages: the Aa button chooses the whole page or its width, and whether white margins are cut.

## If the screen hangs

Wait 3 minutes. Kashkol's guard then stops the program. If nothing happens, hold the power button for about 40 seconds. The Kindle restarts.

## Update and remove

To update, install again with the script. Do not update by hand: the `kashkol` folder holds your reading data.

To remove Kashkol, run `python3 kindle/install.py remove --yes`. It keeps your reading data; `--data` deletes it too. By hand, delete `kashkol`, `extensions/kashkol` and the two files in `documents`. This also deletes your reading data, so copy `kashkol/data` first if you want to keep it.

## Your data

Books stay in `/mnt/us/books` and Kashkol does not change their contents. The first start copies your places, highlights and statistics from KOReader. After that, Kashkol keeps its own data in `kashkol/data` on the Kindle and does not change KOReader's files.
