# 11. Kindle models, book formats and known limits

[Contents](readme.md) · Previous: [10. Settings](10-settings.md) · Next: [12. When something goes wrong](12-when-something-goes-wrong.md)

## Which Kindles

To find your model, open **Settings**, then **Device Options**, then **Device Info**. Take the file with your model in its name (see [Install](../install.md)).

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

A Paperwhite 4 with firmware other than 5.18.1 is not tested. Kashkol does not run on the Touch, the first Paperwhite, the Kindle 4, the Kindle Keyboard, the DX and older Kindles. On an untested Kindle, Kashkol asks before it starts (see [page 1](01-install.md)).

## Book formats

On the Kindle, Kashkol opens these files:

- **EPUB**, **FB2** (also zipped), **FB3** and **MOBI**
- **PDF**
- **TXT**, **HTML**, **HTM**, **RTF**, **DOCX** and **ODT**

For any other file it says: "Kashkol cannot open this kind of book yet. Open it in another reader."

A PDF opens as its own pages. The **Aa** sheet of a PDF is called **Page view**. It chooses **Whole page** or **Page width**, and has the switch **Cut white margins**.

On the Mac, the reader opens **PDF**, **EPUB**, **FB2** and **MOBI** books.

## Known limits

- The books folder on the Kindle cannot be changed in Kashkol.
- Your own fonts are not supported yet. Kashkol has two fonts: **Mutala** and **Mutala Nastaliq**.
- **Warmth** is only on a Kindle with a warm light.
- Kashkol cannot open copy-protected books.

Next: [12. When something goes wrong](12-when-something-goes-wrong.md)
