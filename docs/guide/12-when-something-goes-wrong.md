# 12. When something goes wrong

[Contents](readme.md) · Previous: [11. Kindle models, book formats and known limits](11-models-formats-limits.md)

This page lists the messages that Kashkol shows and what to do about each one. Find the words you see in the first column. The messages are the words on the screen, as they are written in the program.

## A book does not open

| What you see | What to do |
|---|---|
| "Kashkol cannot open this kind of book yet. Open it in KOReader." | Open the book in KOReader. Kashkol cannot open its file type yet. See [page 11](11-models-formats-limits.md). |
| "This book is copy-protected and cannot be opened here." | Kashkol cannot open this book. |
| "This book cannot be opened. It may be damaged." | Copy the book again from where you got it, and try again. |
| "Kashkol's fonts cannot be read." | Install Kashkol again, as [docs/install.md](../install.md) says. |
| "Kashkol could not show this book." | Try the book again. If it still fails, open it in KOReader. |
| "Opening the book was stopped." | Tap the book again. |
| "The book is still being prepared." | Wait a moment, then tap the book again. |
| "This book is no longer there." | The file was moved or deleted. Update the library (see [page 2](02-library.md)). |

## The library and the books

| What you see | What to do |
|---|---|
| "No books yet", with **Get books** and **Connect to computer** | There are no books in your books folder yet. Add books to it, or use **Get books** to bring them from calibre. See [page 9](09-koreader-and-calibre.md). |
| "No books found." in search | Check the spelling, or search inside the book with the search icon. |
| "No dictionaries found on this Kindle." | Put a dictionary in KOReader's folder `data/dict`. See [page 6](06-dictionaries.md). |
| "The battery is at 15% or less. Charge the Kindle soon." | Charge the Kindle. This note is shown once when you turn a page. |

## Untested Kindle

| What you see | What to do |
|---|---|
| "Kashkol has not been tested on this Kindle. Tap Continue to try it, or Exit to go back." | Tap **Continue** to try Kashkol, or **Exit** to leave. See [page 11](11-models-formats-limits.md). |

## Wi-Fi, calibre and the Mac

| What you see | What to do |
|---|---|
| "Wi-Fi is off. Turn it on first." (SSH page) | Turn on **Wi-Fi** in the settings. SSH needs it. |
| "Turned off: no known network nearby" (Wi-Fi page) | Kashkol turned Wi-Fi off because no known network was near. Turn Wi-Fi on again and join a network. |
| "Wi-Fi is off" and "Turn Wi-Fi on in the quick panel, then come back here." (calibre page) | Swipe down from the top of a page, turn on Wi-Fi, and go back to the calibre page. |
| "Not connected", with the steps for calibre | Follow the steps on [page 9](09-koreader-and-calibre.md) in calibre, then tap **Connect**. |
| "The Kindle’s storage is full." (calibre page) | Free some space on the Kindle, then connect again. |
| "Another program, probably calibre, is answering KOReader. Quit it, then switch Wireless off and on." (Mac) | Quit calibre on the Mac, then switch **Wireless** off and on. |

## SSH

These messages are shown on the SSH page when the server does not start.

| What you see | What to do |
|---|---|
| "KOReader is not on this Kindle. SSH needs its server program." | Kashkol uses the SSH server of KOReader. Install KOReader, and turn on its SSH server. |
| "This KOReader has no SSH server program (dropbear)." | Your KOReader has no SSH server. Install a KOReader that has one. |
| "Port {number} is taken, perhaps by KOReader's own SSH server. Turn that off first." | Turn off the SSH server of KOReader, then try again. |
| "The port in the settings file is not a port number." | Correct the port in the settings file. |
| "Not started: passwords could not be kept out." | SSH was not started. Try again. |
| "The SSH server did not start." | Try again. |
| "The firewall could not be opened, so SSH was not started." | SSH was not started. Try again. |
| "The SSH server would not end. Its port is closed. Restart the Kindle." | Restart the Kindle. |

## The screen does not respond

1. Wait about three minutes. Kashkol then stops itself, and the Kindle's own screens come back. Your place in a book was saved while you were reading.
2. If nothing happens, hold the power button for about 40 seconds. The Kindle restarts.

If the screen still answers, you can leave the normal way: see [page 1](01-install.md).

## Where Kashkol keeps its log

Kashkol writes a log file, `kashkol.log`, in the folder `kashkol` on the Kindle. When the file is larger than its limit, it is renamed to `kashkol.log.old`, and a new log starts.
