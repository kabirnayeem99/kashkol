# 10. Settings, page by page, and the sleep screen

[Contents](readme.md) · Previous: [9. KOReader and Calibre](09-koreader-and-calibre.md) · Next: [11. Kindle models, book formats and known limits](11-models-formats-limits.md)

Open the settings from the quick panel: swipe down from the top of a page, then tap **Settings**. The first page is also called **Settings**. Each page below lists its rows in the order they appear. A switch that is **On** or **Off** is shown with its name.

The first page has a row for each part: **Wi-Fi**, **SSH**, **Library**, **Display**, **Reading defaults**, **Dictionaries**, **Gestures**, **Keyboard**, **Sleep and battery** and **About**. Each row shows its current value on the right, for example **On** or **Off** for Wi-Fi and SSH.

<p>
<a href="../../kindle/crates/ui/tests/golden/settings.png"><img src="../../kindle/crates/ui/tests/golden/settings.png" width="230" alt="The first page of the settings"></a>
</p>

## Wi-Fi

- **Wi-Fi**: turns Wi-Fi on or off.
- **Search again**: looks for networks again.
- **Stop searching after 2 minutes**: stops searching when no known network is near. On at first.
- **Turn Wi-Fi off after use**: turns Wi-Fi off after it has been used, which saves battery. On at first.

More on [page 8](08-wifi-ssh-usb-and-mac.md).

## SSH

- **SSH server**: turns the SSH server of KOReader on or off. Off at first.
- **Login**: shows that only keys are accepted.
- **Port**: shows the port of the SSH server, 2222 at first. This page does not change it.
- **Allowed keys**: shows how many keys there are.
- **Turn off when the app closes**: stops the SSH server when you leave Kashkol. On at first.

More on [page 8](08-wifi-ssh-usb-and-mac.md).

## Library

- **Books folder**: shows the folder of your books. You cannot choose another folder yet.
- **Update library**: looks for new and changed books.
- **Rebuild library**: starts again from the books folder. It asks first.
- **Series number**: shows the series number on covers and in the list. On at first.
- **Shadow**: draws a shadow behind the covers of the grid. On at first.
- **Description in list**: shows the description of a book in the list. On at first.
- **View**: **Grid** or **List**.

More on [page 2](02-library.md).

## Display

- **Screen refresh**: **Clean** or **Faster**. Faster may leave faint marks.
- **Full page refresh**: **Every page**, **Every 12** or **Chapter only**. This sets how often the screen is fully cleared. The page says it clears faint marks.
- **Also refresh at a new chapter**: turns the refresh at a new chapter on or off. On at first.
- **Swipe on left edge changes light**: a swipe along the left edge changes the light. On at first.
- **24-hour clock**: shows the time as 14:05 instead of 2:05 PM. Off at first.

<p>
<a href="../../kindle/crates/ui/tests/golden/display.png"><img src="../../kindle/crates/ui/tests/golden/display.png" width="230" alt="The Display page"></a>
</p>

More on [page 4](04-fonts-and-page.md).

## Reading defaults

- **English books**, **বাংলা books**, **اردو books**: each row shows the font, size and scale of that language.
- **Use fonts from books**: uses the fonts that a book brings. On at first. See [page 4](04-fonts-and-page.md).
- **English font**, **Bangla font**, **Urdu font**: the font of each language, **Mutala** or **Mutala Nastaliq**.
- **Show close button**: shows the cross in the top-left corner of a page. On at first.
- **Status line**: opens the page of the status line, below.
- **Daily goal**: opens the daily goal. See [page 7](07-statistics-and-goal.md).
- **Highlight style**: changes the style of highlights. See [page 5](05-highlights-notes-bookmarks.md).
- **Highlight menu**: shows the bar of choices after you mark text. When it is off, the text is highlighted at once, and a tap on the highlight opens the bar. Holding one word opens the dictionary either way. On at first.
- **Hyphenation**: breaks long words at the end of a line in English books. On at first.
- **Bold**: 1 to 5. The thickness of the letters. 1 at first.
- **Alignment**: **Justified** or **Left**. Justified at first.

### Status line

The status line is the line under the page. Each row is one part of it. All are on at first.

- **Clock**: the time.
- **Read so far**: the percentage of the book you have read.
- **Left in chapter**: the time or pages left in the chapter.
- **Left in book**: the time or pages left in the book.
- **Progress bar**: a bar for the book.
- **Battery when 40% or less**: the battery, when it is low. The label says 40%. The limit is the one set in **Show battery when at or below**, on the **Sleep and battery** page.
- **Leave out notes at the end**: the statistics do not count the notes at the end of a chapter or a book. On at first.

## Dictionaries

- One switch for each dictionary that Kashkol finds. The first line of the page says how they are ordered. See [page 6](06-dictionaries.md).
- **Try the base form of a word**: looks for the base form of a word that is not found. On at first.
- **Wikipedia**: shows a Wikipedia tab in the word card. On at first.

## Gestures

Each row is a gesture and its switch. The first row is always on, and the other nine have a switch. The gestures are described on [page 3](03-reading.md).

- **Tap left / right side**: previous and next page. Always on.
- **Swipe to turn pages**: sideways swipes turn pages. Off at first.
- **Swipe down from the top**: opens the quick panel. On at first.
- **Tap the middle or near the top**: opens the reading toolbar. On at first.
- **Tap bottom-left corner**: opens the quick panel, for the light. On at first.
- **Tap bottom-right corner**: opens the contents. On at first.
- **Swipe up or down, left edge**: brighter or dimmer. On at first.
- **Two fingers swipe down**: hides the status line. On at first.
- **Short slanted swipe**: a full refresh. On at first.

<p>
<a href="../../kindle/crates/kashkol/tests/golden/gestures.png"><img src="../../kindle/crates/kashkol/tests/golden/gestures.png" width="230" alt="The Gestures page"></a>
</p>

## Keyboard

The keyboard's language key goes through the languages that are on.

- **English**, **বাংলা** and **اردو**: each one on or off. On at first. At least one must stay on.

## Sleep and battery

- **Sleep screen**: opens the choice of the picture that shows while the Kindle sleeps. See below.
- **Sleep after**: **5 min**, **10 min**, **15 min** or **30 min**. This is the time without a touch before Kashkol sleeps. 5 min at first.
- **Show battery when at or below**: **20%**, **30%**, **40%** or **Always**. It sets when the battery shows on the status line. 40% at first.
- **Warn me at 15%**: when the battery is at 15% or less while you read, a note appears once when you turn a page. The note is not shown while the Kindle charges. On at first.

## Sleep screen

The sleep screen is the picture that stays on the Kindle when it sleeps. Choose one of these:

- **Reading statistics**, the first one at first.
- **Book cover**
- **My pictures**
- **Current page**
- **Kashkol drawing**
- **Drawing over the page**
- **Patterns**
- **Blank**

Under the list:

- **Choose a picture**: opens the folders of pictures. **Kashkol's pictures**, the folders of KOReader (shown as **KOReader: name**) and **Whole storage** are offered. Hold a picture to use it as the sleep screen.
- **A different picture each time**: uses a different picture or pattern at each sleep. Off at first.
- **Show statistics on the picture**: shows the reading statistics on a picture. Off at first.
- **Show whole picture**: shows the whole picture on the screen. Off at first.

<p>
<a href="../../kindle/crates/ui/tests/golden/sleep-picture.png"><img src="../../kindle/crates/ui/tests/golden/sleep-picture.png" width="230" alt="The page Sleep screen"></a>
</p>

## About

- **Kashkol**: the version.
- **Developer**: who makes Kashkol, and their website.
- **Started with**: how Kashkol was started. Its note says "Chosen in KUAL".
- **Firmware**, **Serial number** and **Wi-Fi address**: read from the Kindle itself and only shown here. Kashkol never logs or sends them. A row is left out if the Kindle does not tell.
- **Device**, **Screen**, **Storage free**, **Books** and **Battery**: what Kashkol knows about the Kindle and your library.
- **Test page**: opens a page to test the screen.
- **Credits and licences**: the people and the licences of the parts Kashkol uses.

Next: [11. Kindle models, book formats and known limits](11-models-formats-limits.md)
