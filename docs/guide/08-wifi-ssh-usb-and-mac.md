# 8. Wi-Fi, SSH, USB and the Mac app

[Contents](readme.md) · Previous: [7. Statistics and the daily goal](07-statistics-and-goal.md) · Next: [9. KOReader and Calibre](09-koreader-and-calibre.md)

This page is about Wi-Fi, SSH, USB and the Mac app.

## Wi-Fi

Open **Settings**, then **Wi-Fi**. The row shows **On** or **Off**.

- **Wi-Fi** is the switch for the whole connection.
- **Search again** looks for networks. While it looks, the row says "Searching…".
- **Stop searching after 2 minutes**, with the note "When no known network is near". It is on at first.
- **Turn Wi-Fi off after use**, with the note **Saves battery**. It is on at first.

The networks are listed with **Connected**, **Saved** or **Out of range**. To join a network that is not listed, choose **Other network**. Enter its name and tap **OK**, then enter its password and tap **Join**. The page says that hidden networks are joined in the Kindle's own settings.

To forget a network that you added in Kashkol, hold it. The page says: "Tap the connected network, or hold another, to forget one added here."

If Kashkol turns Wi-Fi off because no known network is near, the page says "Turned off: no known network nearby."

<p>
<a href="../../kindle/crates/ui/tests/golden/wifi.png"><img src="../../kindle/crates/ui/tests/golden/wifi.png" width="230" alt="The Wi-Fi page"></a>
</p>

## SSH

SSH lets a computer on the same Wi-Fi log in to the Kindle with a key. It is off until you turn it on. Passwords are never accepted.

Kashkol does not have an SSH server of its own. It starts the SSH server that KOReader has. If KOReader is not on the Kindle, or has no SSH server, the page says so.

Open **Settings**, then **SSH**.

1. Turn on **SSH server**. Its note says "Off until you turn it on".
2. **Login** says **Key only**. The note says "Keys only. Passwords are always refused."
3. **Port** is 2222 at first.
4. **Allowed keys** shows how many keys there are. Put each public key in the file `kashkol/ssh/authorized_keys`. The page says where the keys are read from.
5. **Turn off when the app closes** is on at first. When it is on, the server stops when you leave Kashkol. The server also stops while the Kindle sleeps.
6. When the server is on, the page shows **Connect to** and the command to type on the computer, for example `ssh -p 2222 root@` and the Kindle's address. The Wi-Fi must be on for the address to show.

The command logs in as `root`. Keep your keys to yourself.

<p>
<a href="../../kindle/crates/ui/tests/golden/ssh.png"><img src="../../kindle/crates/ui/tests/golden/ssh.png" width="230" alt="The SSH page"></a>
</p>

## USB

The USB drive does not work while Kashkol is open. Close Kashkol first.

1. Open **Connect to computer**. Its text says: "Kashkol will first close your book and save your place. Then you can use the USB cable."
2. Tap **Close book and allow USB**.

Kashkol closes the book, saves your place and exits. Then the Kindle's own interface comes back and USB works. The quick panel can also show a **USB** button.

<p>
<a href="../../kindle/crates/ui/tests/golden/usb.png"><img src="../../kindle/crates/ui/tests/golden/usb.png" width="230" alt="The page Connect to computer"></a>
</p>

## The Mac app

The Mac app keeps your books as plain files in one folder that you choose. With it you organise and search your library, send books to an e-reader and read on the Mac.

### Start the library

- **Add Books** adds files. You can also drop them on the window. Shortcut: Command-O.
- **Import from calibre…** copies a calibre library in. It does not change the calibre library.
- **Update Library** looks for new and changed books. Shortcut: Command-R.
- The sidebar lists **All Books**, **Reading**, **Unread**, **Finished**, **On Hold** and **Duplicates**. It also lists **Authors**, **Series** and **Tags**, and an **AI Suggestions** item for changes that an AI agent proposes. You decide about each one.

### Find and sort

- Type in the search field. The search is **Library** or **Inside Books**, which searches the words inside your books.
- **Sort** has **Title**, **Author**, **Series**, **Date Added**, **Published**, **Rating**, **Last Read**, **Read so far** and **Pages**. **Descending** reverses the order.
- **As Covers** and **As List** change the view. Shortcuts: Command-1 and Command-2.
- **Show Details** hides or shows the details. Shortcut: Option-Command-I.

### Change a book

- **Edit Details…** changes the details of the selected books: title, authors, tags, series, rating, publisher, languages and the date. Only what you fill in changes. Shortcut: Command-E. With **Write details into EPUB files** on in the settings, the EPUB file is changed too. The first original is kept, and **Restore Original File…** brings it back.
- **Delete…** asks first. The files move to the hidden folder `.library/trash` inside your library. Copies on an e-reader stay there.

### Read on the Mac

The reader opens PDF, EPUB, FB2 and MOBI books. It has an **Appearance** button for the look of the page.

### Settings

- **Books folder**: **Choose…** picks the folder of your books.
- **Read your library from a browser or phone** turns on a web library. It asks for a **Port**, a **User name** and a **Password**. The port and the user name are suggested as 8080 and kashkol. The web library is for your home network only. The connection is not encrypted. Use a password you do not use anywhere else.

Next: [9. KOReader and Calibre](09-koreader-and-calibre.md)
