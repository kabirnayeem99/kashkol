# Install Kashkol on a Kindle

For the Mac app, see [Mac](#mac).

**Your Kindle must be jailbroken.** Kashkol does not jailbreak a Kindle and gives no instructions for it. See the [Kindle Modding Wiki](https://kindlemodding.org/). You also need KUAL and KOReader, and the device passcode off. Use Kashkol at your own risk. KOReader stays as it is.

The first download is a beta, on the [releases page](https://github.com/kabirnayeem99/kashkol/releases). You can also [build the package](build.md) yourself.

## Supported Kindles

To find your model, open **Settings**, then **Device Options**, then **Device Info**.

| Kindle | Status | The file name ends in |
|---|---|---|
| Paperwhite 4 (2018) | **Tested** | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Paperwhite 2 (2013) | Experimental (old system, may not start) | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Paperwhite 3 (2015) | Experimental (old system, may not start) | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Voyage (2014) | Experimental (old system, may not start) | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Oasis (2016), the first Oasis | Experimental (old system, may not start) | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Basic (2014), 7th generation | Experimental (old system, may not start) | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Basic 2 (2016), 8th generation | Experimental (old system, may not start) | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Basic 3 (2019), 10th generation | Experimental | `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3` |
| Oasis 2 (2017) | Experimental | `oasis-2-3` |
| Oasis 3 (2019) | Experimental | `oasis-2-3` |
| Paperwhite 5 (2021), also Signature Edition | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Paperwhite 6 (2024), also Signature Edition | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Paperwhite 7 (2026) | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Basic 4 (2022), 11th generation | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Basic 5 (2024) | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Scribe (2022) | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Scribe 2 (2024) | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Scribe 3 (2025) | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Scribe Colorsoft (2025) | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Colorsoft (2024), also Signature Edition | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |
| Colorsoft 2 (2026) | Experimental | `paperwhite-5-6-7-basic-4-5-scribe-colorsoft` |

**Tested** means that we use Kashkol on this Kindle.

**Experimental** means that the code for this model is there, but nobody has tried it on this model. It can show the screen wrongly, miss touches or not start. If it does not start or the screen hangs, hold the power button for about 40 seconds. The Kindle restarts. Kashkol changes nothing permanent.

Kashkol does not run on the Touch, the first Paperwhite, the Kindle 4, the Kindle Keyboard, the DX and older Kindles.

Each release has one zip for each of the three file names, for example `kashkol-VERSION-kindle-oasis-2-3.zip`. Take only the file with your model in its name. The program is built for the processor of these models, and it does not run on another one. The first betas have one file, `kashkol-kindle-VERSION.zip`. It is for the Paperwhite 4 only.

A Paperwhite 4 with firmware other than 5.18.1 is not tested. If you try another Kindle, [open an issue](https://github.com/kabirnayeem99/kashkol/issues) with the model, the firmware and what worked. Do not send the serial number.

## Three ways to have it

| Way | You need | You get |
|---|---|---|
| Kindle library | The jailbreak's scriptlet support | `Kashkol` among your books |
| KUAL | [KUAL](https://kindlemodding.org/) | `Kashkol` in KUAL's menu |
| KPM | The Kindle package manager | Install, update, start and remove by a command |

Each way to install adds the entries for the library and for KUAL.

## With the script

[`kindle/install.py`](../kindle/install.py) needs Python 3.9 or later on macOS or Linux, and a Kindle that appears as a USB drive. Get the source with `git clone --depth 1 https://github.com/kabirnayeem99/kashkol`. Connect the Kindle. Then run in that folder:

    python3 kindle/install.py check                    # changes nothing
    python3 kindle/install.py install dist             # shows the plan
    python3 kindle/install.py install dist --yes       # installs

The script is three files, `kindle/install.py`, `kindle/kashkol_package.py` and `kindle/kashkol_models.py`. If you download them without the source, keep them in one folder. `python3 kindle/install.py install --help` shows the options of a command.

`dist` is a [package that you built](build.md) for your model's processor. A release zip works in its place. Without either, `install` downloads the newest release. So far there is only a beta, so add `--pre`.

- A download is checked against its checksum. The script sends nothing about you or the Kindle. Add `--pre` for a pre-release.
- `check` reads the model code from the USB serial number. It does not keep or print the number.
- With `--yes`, it copies Kashkol's files and reading data to `~/kashkol-backups`. Then it copies each file, reads it back and compares it.
- macOS cannot open some file names on a Kindle: those with the Bengali letters য়, ড় or ঢ় as one character (U+09DF, U+09DC, U+09DD). The script lists the names it cannot read and marks the backup incomplete. It continues only if the command does not replace or delete that data.
- The script reads your model and picks the file for it. It refuses a package for another processor.
- For an experimental Kindle, first check the model that the plan names. Then add `--model` with that exact name, for example `--model "Paperwhite 5 (2021)"`.
- If the script cannot read the model, it lists the models. Add `--model` with yours. It does not guess.
- It writes only `kashkol/`, `extensions/kashkol/`, `documents/kashkol.sh` and `documents/kashkol-no-framework.sh`.
- It does not eject the Kindle and starts nothing.
- If a copy stops in the middle, connect the Kindle again and repeat the command.
- `restore BACKUP_FOLDER --yes` puts a backup back.

## By hand

**Do not drag the folder `documents` or `extensions` to the Kindle, and do not choose "Replace".** macOS replaces the whole folder. `documents` holds your books. Use this way only for the first installation.

First find your model (see Supported Kindles) and take the zip with that model in its name. A release zip has numbered folders that name the target. Its `INSTALL.txt` gives the steps. For a package that you built:

1. Build the package [for your model](build.md#kindle-app).
2. Connect the Kindle.
3. If the Kindle has a folder `kashkol`, stop. Use the script.
4. Copy the folder `dist/kashkol` to the root of the Kindle.
5. Copy the folder `dist/extensions/kashkol` into the Kindle's `extensions`.
6. Copy the two files in `dist/documents` into the Kindle's `documents`.
7. Eject the Kindle.

## With one zip

`kashkol-unpack-VERSION-kindle-MODELS.zip` is unpacked straight onto the Kindle, for the first installation and for updates. Your reading data is not in it, so it stays as it is. Connect the Kindle. On a Mac or Linux, with the folder where the Kindle appears:

    unzip -o kashkol-unpack-VERSION-kindle-MODELS.zip -d /Volumes/Kindle

On Windows, right-click the zip, choose "Extract All" and then the Kindle's drive. Eject the Kindle and open Kashkol.

**On a Mac, do not drag the folders in Finder.** It replaces the whole folder `documents`, and that holds your books.

## With KPM

**This way does not work yet.** It does not get betas, and there is only a beta so far. We did not test it on a real Kindle. [KPM](https://github.com/KindleModding/KPM) is the package manager of the Kindle Modding community. The package needs firmware 5.16.3 or later. You still need KOReader.

Each processor has its own list. Use `cortex-a9` for the file names that end in `paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3`, `cortex-a7` for `oasis-2-3` and `cortex-a53` for `paperwhite-5-6-7-basic-4-5-scribe-colorsoft`. The package checks the model when it installs. On a wrong model it stops and changes nothing.

In a terminal on the Kindle (kTerm or SSH), once:

    kpm add-repo https://github.com/kabirnayeem99/kashkol/releases/latest/download/kpm-cortex-a9.json
    kpm install kashkol

After that:

    kpm launch kashkol
    kpm upgrade
    kpm uninstall kashkol

In the Kindle's search bar, put `;` before a command: `;kpm launch kashkol`. The search bar cannot add the repository.

Close Kashkol first: KPM changes nothing while it runs. `uninstall` keeps your reading data, settings, SSH keys, sleep pictures and your own fonts in the folder `kashkol`. It makes no backup.

## With an AI agent

The agent shows you the model that it found, and asks you to confirm it before it installs. This is also so for the Paperwhite 4.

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

In a book, tap the right of a page for the next page. Tap the left to go back. Tap the top for the toolbar. The [user guide](guide/readme.md) has the rest.

## If the screen hangs

Wait 3 minutes. Kashkol's guard then stops the program. If nothing happens, hold the power button for about 40 seconds. The Kindle restarts.

## Update and remove

To update, install again with the script, or run `kpm upgrade` if you installed with KPM. Or unpack a newer zip onto the Kindle. Do not update by copying folders: the `kashkol` folder holds your reading data.

To remove Kashkol, run `python3 kindle/install.py remove --yes`, or `kpm uninstall kashkol` if you installed with KPM. Both keep your reading data and SSH keys. With `--data`, the script deletes them too. By hand, delete `kashkol`, `extensions/kashkol` and the two files in `documents`. This also deletes your reading data, so copy `kashkol/data` first if you want to keep it.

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

## Mac

You need a Mac with Apple silicon (M1 or later) and macOS 15 or later. Kashkol does not run on a Mac with an Intel processor.

1. Get `Kashkol-VERSION-mac-apple-silicon.dmg` from the [releases page](https://github.com/kabirnayeem99/kashkol/releases).
2. Open it. Drag Kashkol to Applications, the folder in the bowl.
3. Eject the disk image.
4. Open Kashkol in Applications. macOS blocks it the first time. Close the message, but do not move the app to the Trash.
5. Open System Settings, then Privacy & Security. Scroll down to Security. Beside the message about Kashkol, click **Open Anyway**. Then confirm.

You do steps 4 and 5 once for each version.

### Why macOS blocks it

Apple checks an app (Apple calls this notarisation) only if its developer has a Developer ID. Kashkol has none, so Apple has not checked it, and macOS cannot say who made the app. If you do not want to allow it, [build it from the source](build.md#macos-app).

You can compare the file with `SHA256SUMS` on the same releases page. In the folder with both files:

    shasum -a 256 --check --ignore-missing SHA256SUMS

This shows that the download is complete and is the file on that page. It does not show who made it.

### Update or remove it on a Mac

To update, close Kashkol, then drag the new version to Applications and choose Replace. To remove it, move Kashkol from Applications to the Trash. Your books stay in the folder that you chose as the library.
