# 6. Dictionaries

[Contents](readme.md) · Previous: [5. Highlights, notes and bookmarks](05-highlights-notes-bookmarks.md) · Next: [7. Statistics and the daily goal](07-statistics-and-goal.md)

Kashkol can look up a word in the book you are reading. The meaning comes from the dictionaries on your Kindle.

## Look up a word

1. Hold a word in the text. The words are selected.
2. In the bar under the selection, tap **Dictionary**.
3. A card opens with the meaning. It has two tabs: **Dictionary** and **Wikipedia**.

The **Wikipedia** tab is only there when the **Wikipedia** switch is on. The switch's note says "Searched only when you tap".

## Which dictionaries are used

Open **Settings**, then **Dictionaries**. The page shows:

- **Looking for dictionaries…** while Kashkol looks.
- **No dictionaries found on this Kindle.** if it finds none.
- One switch for each dictionary it finds. Each switch has a note: **English words**, **Urdu words**, **Bengali words** or **Other words**. A dictionary that is off is not used.

The text at the top says: "The first one that is on is shown first. A Bengali or Urdu book puts its own dictionary on top."

The dictionaries are in the folder `data/dict` in KOReader's folder. Kashkol does not change them. It looks for them when you first open the **Dictionaries** page after a start.

<p>
<a href="../../kindle/crates/ui/tests/golden/dictionaries.png"><img src="../../kindle/crates/ui/tests/golden/dictionaries.png" width="230" alt="The page Dictionaries"></a>
</p>

## Other switches on this page

- **Try the base form of a word**, with the note "If the tapped word is not found". If Kashkol does not find a word, it looks for the base form, such as "walk" for "walked". It is on at first.
- **Wikipedia**, with the note "Searched only when you tap". It is on at first.

Next: [7. Statistics and the daily goal](07-statistics-and-goal.md)
