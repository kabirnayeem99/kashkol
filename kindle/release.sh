#!/bin/sh
# Makes the files of a release from a package of package.sh. It publishes
# nothing: it prints the command that would.
#
#   kindle/release.sh VERSION PACKAGE [OUT_FOLDER]
#
# OUT_FOLDER (default: the current folder) gets kashkol-kindle-VERSION.zip and
# SHA256SUMS. The same package gives the same zip.
set -eu
[ $# -ge 2 ] && [ $# -le 3 ] || {
    echo "usage: $0 VERSION PACKAGE [OUT_FOLDER]" >&2
    exit 2
}
here=$(CDPATH='' cd "$(dirname "$0")" && pwd -P)
repo=$(CDPATH='' cd "${here}/.." && pwd -P)

python3 -I -B - "${here}" "${repo}" "$1" "$2" "${3:-.}" <<'PYTHON'
import hashlib
import os
import re
import subprocess
import sys
import zipfile
from pathlib import Path

here, repo, version, package, out = sys.argv[1:]
sys.path.insert(0, here)
import install

if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?", version):
    sys.exit(f"{version} is not a version such as 0.1.0 or 0.1.0-beta.1")
try:
    files = install.read_package(package)
except install.Problem as problem:
    sys.exit(str(problem))

tag = f"v{version}"
source = f"https://github.com/{install.REPOSITORY}"
note = f"""Kashkol for Kindle {version}

Your Kindle must be jailbroken. You also need KUAL and KOReader.
Use Kashkol at your own risk.

INSTALL WITH THE SCRIPT (safe, also for updates)

Get https://raw.githubusercontent.com/{install.REPOSITORY}/main/kindle/install.py
Connect the Kindle. Then run:
    python3 install.py check
    python3 install.py install

INSTALL BY HAND (first installation only)

Do not choose "Replace" at any step. Replace deletes what is in the folder.

1. Connect the Kindle.
2. Look on the Kindle. If it has a folder "kashkol", stop. Use the script.
   That folder holds your reading data.
3. Open "1-copy-to-Kindle-root". Copy the folder "kashkol" to the Kindle.
4. Open "2-copy-into-extensions". Copy the folder "kashkol" into the
   Kindle's "extensions" folder.
5. Open "3-copy-into-documents". Copy the two files into the Kindle's
   "documents" folder.
6. Eject the Kindle.

START AND EXIT

Close KOReader. Turn off the device passcode. Open "Kashkol" in the library.
"Kashkol (no framework)" stops the Kindle interface until you exit. It uses
less memory and takes longer to start and to exit.
To leave Kashkol, open the library. Tap the three dots at the top right.
Tap "Exit Kashkol". Then tap "Exit to Kindle".
If the screen hangs, wait 3 minutes. If nothing happens, hold the power button
for about 40 seconds.

LICENCES AND SOURCE

Kashkol is GPL v3. Some of its parts are AGPL v3. The licence texts are in
kashkol/licences. The source of this version is the tag {tag}:
{source}/tree/{tag}
kindle/crates/mupdf/fetch.sh in the tag names and gets the source of MuPDF.
"""


def target(relative):
    for start, place in install.ZIP_PARTS.items():
        if relative == place:
            return start
        if place.endswith("/") and relative.startswith(place):
            return start + relative[len(place):]
    sys.exit(f"{relative} has no place in the zip")


entries = {install.ZIP_NOTE: note.encode()}
for relative in files:
    data = (Path(package) / relative).read_bytes()
    for private in (os.path.expanduser("~"), repo):
        if private.encode() in data:
            sys.exit(f"{relative} names a folder of this machine. No release was made.")
    entries[target(relative)] = data

folder = Path(out)
folder.mkdir(parents=True, exist_ok=True)
name = f"kashkol-kindle-{version}.zip"
with zipfile.ZipFile(folder / name, "w") as zipped:
    for entry in sorted(entries):
        info = zipfile.ZipInfo(entry, date_time=(1980, 1, 1, 0, 0, 0))
        info.create_system = 3
        program = entry.endswith(".sh") or "/bin/" in entry
        info.external_attr = (0o100755 if program else 0o100644) << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        zipped.writestr(info, entries[entry])
checksum = hashlib.sha256((folder / name).read_bytes()).hexdigest()
(folder / "SHA256SUMS").write_text(f"{checksum}  {name}\n")


def git(*arguments):
    done = subprocess.run(["git", "-C", repo, *arguments], capture_output=True, text=True)
    return done.stdout.strip()


print(f"Made {folder / name} ({len(files)} files) and {folder / 'SHA256SUMS'}.")
if git("status", "--porcelain", "--untracked-files=no"):
    print("WARNING: the repository has changes. The tag must be the source of the package.")
pre = " --prerelease" if "-" in version else ""
print("\nCheck that the package was built from this commit and that it is pushed. Then run:\n")
print(f"gh release create {tag} '{folder / name}' '{folder / 'SHA256SUMS'}' "
      f"--repo {install.REPOSITORY} --target {git('rev-parse', 'HEAD') or 'COMMIT'} "
      f"--title 'Kashkol for Kindle {version}' "
      f"--notes 'INSTALL.txt in the zip says how to install.'{pre}")
PYTHON
