---
name: install-kashkol-on-kindle
description: Install, update, restore or remove Kashkol on a jailbroken Kindle that is connected with USB. Use when a person asks to put Kashkol on their Kindle.
---

# Install Kashkol on a Kindle

## Rules

- Never jailbreak a Kindle. Never change its firmware.
- If the Kindle is not jailbroken, stop. Tell the person that Kashkol needs a jailbreak.
- If `check` prints `PROBLEM`, stop. Tell the person.
- Do not add `--yes` before the person has seen the plan and said yes.
- Always show the person the model that the script found, and ask them to confirm it. Do this also for a Paperwhite 4.
- Do not add `--model` or `--yes` before the person has confirmed the model.
- If the model is experimental, say that nobody has tried Kashkol on it.
- If the script cannot read the model, ask the person for it. Never guess. The Kindle shows it in Settings, Device Options, Device Info.
- Do not delete or edit books or KOReader's files.
- Write to the Kindle only with `install.py`.
- Do not eject the Kindle. Do not start anything on it.
- Send nothing about the Kindle, the books or the person to the web.

## Steps

You need Python 3.9 or later on macOS or Linux. You do not need build tools.

1. Get `install.py` and the two files that it needs into one new, empty folder. Do not clone the whole repository:
   `curl -fsSLO https://raw.githubusercontent.com/kabirnayeem99/kashkol/main/kindle/install.py`
   `curl -fsSLO https://raw.githubusercontent.com/kabirnayeem99/kashkol/main/kindle/kashkol_package.py`
   `curl -fsSLO https://raw.githubusercontent.com/kabirnayeem99/kashkol/main/kindle/kashkol_models.py`
2. Ask the person to connect the Kindle with a data cable.
3. In that folder, run `python3 install.py check`.
4. Explain the result: the model, the support state, the problems, the free space, and if Kashkol is already there.
5. Ask the person if the Kindle is jailbroken and has KUAL and KOReader. The check cannot prove the jailbreak.
6. Run `python3 install.py install`. It downloads the newest release for that model, shows the plan and changes nothing on the Kindle. If the model is not known, add `--model` with the name that the person gives.
7. Show the plan. Ask: "Your Kindle is a MODEL. Is that right? Do you want me to install Kashkol?"
8. After a clear yes, run the command that the plan names, with `--yes`, `--release` and `--model "MODEL"`.
9. Tell the person the backup folder.

If there is no release yet, tell the person. Build the package only if the person asks. Then follow [the build guide](https://github.com/kabirnayeem99/kashkol/blob/main/docs/build.md) and run `python3 install.py install PACKAGE_FOLDER`.

Use `--pre` only if the person asks for a pre-release.

## Tell the person

1. Eject the Kindle in Finder or in your file manager. Then remove the cable.
2. Close KOReader. Turn off the device passcode.
3. Open `Kashkol` in the Kindle's library. This is the normal mode. Use it first.
   The entry `Kashkol (no framework)` stops the Kindle interface until the person exits Kashkol.
4. To leave Kashkol, open the library. Tap the three dots at the top right.
5. Tap `Exit Kashkol`. Then tap `Exit to Kindle`.
6. If the screen hangs, wait 3 minutes. Kashkol's guard then stops the program.
7. If nothing happens, hold the power button for about 40 seconds. The Kindle restarts.

## Restore and remove

- Restore: `python3 install.py restore BACKUP_FOLDER`
- Remove: `python3 install.py remove`

Both show a plan first and need `--yes`. Both keep reading data. `--data` also restores or deletes reading data. Ask the person before you use `--data`.
