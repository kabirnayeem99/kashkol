# Install Kashkol on a Kindle

**Your Kindle must be jailbroken.** Kashkol does not jailbreak a Kindle and gives no instructions for it. See the [Kindle Modding Wiki](https://kindlemodding.org/). You also need KUAL and KOReader, and the device passcode off. Use Kashkol at your own risk. KOReader stays as it is.

The first download is a beta, on the [releases page](https://github.com/kabirnayeem99/kashkol/releases). You can also [build the package](build.md) yourself.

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

## Three ways to have it

| Way | You need | You get |
|---|---|---|
| Kindle library | The jailbreak's scriptlet support | `Kashkol` among your books |
| KUAL | [KUAL](https://kindlemodding.org/) | `Kashkol` in KUAL's menu |
| KPM | The Kindle package manager | Install, update, start and remove by a command |

The script, the zips and the KPM package all put in the entries for the library and for KUAL together. So choose how to install, and then start Kashkol from wherever you like.

## With the script

[`kindle/install.py`](../kindle/install.py) needs Python 3.9 or later on macOS or Linux, and a Kindle that appears as a USB drive. Get the source with `git clone --depth 1 https://github.com/kabirnayeem99/kashkol`. Connect the Kindle. Then run in that folder:

    python3 kindle/install.py check                    # changes nothing
    python3 kindle/install.py install dist             # shows the plan
    python3 kindle/install.py install dist --yes       # installs

The script is two files, `kindle/install.py` and `kindle/kashkol_package.py`. If you download them without the source, keep them in one folder. `python3 kindle/install.py install --help` shows the options of a command.

`dist` is a [package that you built](build.md). A release zip works in its place. Without either, `install` downloads the newest release. So far there is only a beta, so add `--pre`.

- A download is checked against its checksum. The script sends nothing about you or the Kindle. Add `--pre` for a pre-release.
- `check` reads the model code from the USB serial number. It does not keep or print the number.
- With `--yes`, it copies Kashkol's files and reading data to `~/kashkol-backups`. Then it copies each file, reads it back and compares it.
- macOS can list but not open names on a Kindle that hold the Bengali letters য়, ড় or ঢ় as one character each (U+09DF, U+09DC, U+09DD). The script names what it cannot read and marks the backup incomplete; it goes on only if that is reading data which the command does not replace or delete.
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

## With one zip

`kashkol-unpack-VERSION.zip` is unpacked straight onto the Kindle, for the first installation and for updates. Your reading data is not in it, so it stays as it is. Connect the Kindle. On a Mac or Linux, with the folder where the Kindle appears:

    unzip -o kashkol-unpack-VERSION.zip -d /Volumes/Kindle

On Windows, right-click the zip, choose "Extract All" and then the Kindle's drive. Eject the Kindle and open Kashkol.

**On a Mac, do not drag the folders in Finder.** It replaces the whole folder `documents`, and that holds your books.

## With KPM

**Not tried on a real Kindle yet, and this way does not get betas, so it finds nothing yet.** [KPM](https://github.com/KindleModding/KPM) is the package manager of the Kindle Modding community. The package needs firmware 5.16.3 or later. You still need KOReader.

In a terminal on the Kindle (kTerm or SSH), once:

    kpm add-repo https://github.com/kabirnayeem99/kashkol/releases/latest/download/kpm.json
    kpm install kashkol

After that:

    kpm launch kashkol
    kpm upgrade
    kpm uninstall kashkol

In the Kindle's search bar, put `;` before a command: `;kpm launch kashkol`. The search bar cannot add the repository.

Close Kashkol first: KPM changes nothing while it runs. `uninstall` keeps your reading data, settings, SSH keys, sleep pictures and your own fonts in the folder `kashkol`. It makes no backup.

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

To update, install again with the script, or run `kpm upgrade` if you installed with KPM. Or unpack a newer zip onto the Kindle. Do not update by copying folders: the `kashkol` folder holds your reading data.

To remove Kashkol, run `python3 kindle/install.py remove --yes`, or `kpm uninstall kashkol` if you installed with KPM. Both keep your reading data and SSH keys; the script's `--data` deletes them too. By hand, delete `kashkol`, `extensions/kashkol` and the two files in `documents`. This also deletes your reading data, so copy `kashkol/data` first if you want to keep it.

## SSH

SSH lets a computer on the same Wi-Fi log in to the Kindle. It is off until you turn it on. It accepts keys only: passwords are always refused. Kashkol has no SSH server of its own and runs the one that KOReader brings. An SSH login is `root` and can change anything on the Kindle.

1. On the computer, make a key if you have none: `ssh-keygen -t ed25519`.
2. On the Kindle, open Settings, then SSH. This makes the folder `kashkol/ssh`.
3. Connect the Kindle by USB and put your public key (the file that ends in `.pub`) into `kashkol/ssh/authorized_keys`, one key on each line.
4. Turn on Wi-Fi, then SSH. The page shows the address.
5. On the computer: `ssh -p 2222 root@192.168.1.20`, with the address from the page.

Without a file of its own, Kashkol reads the keys that KOReader allows, from `koreader/settings/SSH/authorized_keys`, and the page says so. It never changes that file. As soon as `kashkol/ssh/authorized_keys` exists, only it counts, also when it is empty. Turn SSH off and on after you make it.

To take a key's access away, remove its line, then turn SSH off. That also ends the sessions that are open.

The Kindle's own key is kept in `kashkol/ssh`. It is made at the first login, so the computer asks once whether to trust it. Do not share the files in that folder.

SSH also goes off when the Kindle sleeps, when Wi-Fi goes off, and when you allow USB. With "Turn off when the app closes" (on at first) it goes off when Kashkol ends.

## Your data

Books stay in `/mnt/us/books` and Kashkol does not change their contents. The first start copies your places, highlights and statistics from KOReader. After that, Kashkol keeps its own data in `kashkol/data` on the Kindle and does not change KOReader's files.
