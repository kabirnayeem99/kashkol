# 9. KOReader and Calibre: what is shared and what is not

[Contents](readme.md) · Previous: [8. Wi-Fi, SSH, USB and the Mac app](08-wifi-ssh-usb-and-mac.md) · Next: [10. Settings](10-settings.md)

Kashkol is a separate app. It works with two other programs: **KOReader**, a reader for the Kindle, and **calibre**, which manages a library of books on a computer. This page says what each one shares with Kashkol, and in which direction.

## KOReader

Kashkol never writes to KOReader's files. It reads them once, and keeps its own copy.

**What Kashkol takes from KOReader, once:**

- The reading data of each book: its place, its highlights, its notes, its bookmarks and its appearance. Kashkol takes it over the first time it starts, before the books are listed. After that, the copy in Kashkol's own folder is used.
- Two refresh settings, if Kashkol has no settings yet.

**What Kashkol reads from KOReader, every time:**

- **Dictionaries** from KOReader's folder `data/dict`. See [page 6](06-dictionaries.md).
- **Sleep pictures**: the screensaver folder of KOReader, and the folders that its settings name. In the list of folders, they are shown as **KOReader: name**. See [page 10](10-settings.md).
- **SSH**: Kashkol starts the SSH server that KOReader has. See [page 8](08-wifi-ssh-usb-and-mac.md).

**The Mac app and KOReader:**

- **Send to KOReader** copies the selected books to the e-reader. The copy on the e-reader stays there when you delete the book in the Mac library.
- **Get Reading Progress** reads the places, the reading statuses and the highlights from the e-reader into the library.
- **Back Up Now** makes a copy of the e-reader's KOReader data. A backup is not an original.

## calibre

calibre is a program on a computer. It can send books to a Kindle over Wi-Fi.

**Books from calibre to the Kindle:**

1. Turn on **Wi-Fi** (see [page 8](08-wifi-ssh-usb-and-mac.md)).
2. Open the page **Get books from calibre**. With no books in the library, the button **Get books** opens it.
3. On the computer, open calibre, choose **Connect/share** and then **Start wireless device connection**. The page's text says so.
4. Tap **Connect** on the Kindle.

The page shows **Looking for calibre…** while it looks, then **Connected** and "Send books from calibre." While books come in, it shows **Receiving**. The page counts the books it received and the ones it removed.

If calibre asks to delete books on the Kindle, the page shows the question "calibre asks to delete 1 book" (or the number of books), with **Keep** and **Delete**.

If Wi-Fi is off, the page says "Turn Wi-Fi on in the quick panel, then come back here." Tap **Disconnect** to end the connection.

**A calibre library on the Mac:**

- **Import from calibre…** on the Mac copies a whole calibre library into the Mac library. The calibre library is copied and never changed.

**The Mac app and the Kindle over Wi-Fi:**

- **Wireless** on the Mac starts a connection. With it on, KOReader connects to Kashkol from its calibre menu. Quit calibre first, because KOReader would find it instead.
- The port is 9090 unless you change it. The password is optional. It has to be the same as in KOReader's calibre settings, and it is stored as plain text, as it is in KOReader.

## Next

[10. Settings](10-settings.md)
