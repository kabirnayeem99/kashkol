use languages::search::{fold, fold_letter, is_ignored, Letter};
use languages::{author_key, title_key};
use unicode_normalization::UnicodeNormalization;

/// What searches compare: without case, accents and the variants of a letter
pub fn for_search(text: &str) -> String {
    let apart: String = text.nfkd().collect();
    fold(&apart).nfc().collect()
}

/// What [`fold_with_places`] does with what parts words
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldGaps {
    /// For searching: one space between words, as [`for_search`]
    Spaces,
    /// For finding marked words again, whose line breaks are not the same:
    /// spaces are left out, punctuation stays
    Exact,
}

/// Folded text that can be traced back
pub struct PlacedFold {
    pub text: String,
    /// For each UTF-16 unit of `text`, the UTF-16 place in the original of the
    /// character it came from
    pub places: Vec<u32>,
}

/// As [`for_search`], but character by character, so that what is found can be
/// marked in the original. Both sides of a comparison must be folded by it.
pub fn fold_with_places(original: &str, gaps: FoldGaps) -> PlacedFold {
    let mut placed = PlacedFold {
        text: String::with_capacity(original.len()),
        places: Vec::with_capacity(original.len()),
    };
    let mut place = 0;
    // Where the gap began that is written before the next letter
    let mut gap = None;
    for c in original.chars() {
        for part in std::iter::once(c).nfkd().flat_map(char::to_lowercase) {
            let before = placed.text.len();
            match fold_letter(part, &mut placed.text) {
                Letter::Kept => {
                    let units = placed.text[before..].encode_utf16().count();
                    if let Some(at) = gap.take() {
                        placed.text.insert(before, ' ');
                        placed.places.push(at);
                    }
                    placed.places.extend(std::iter::repeat_n(place, units));
                }
                Letter::Ignored => {}
                Letter::Gap if gaps == FoldGaps::Exact => {
                    if !part.is_whitespace() {
                        placed.text.push(part);
                        let units = part.len_utf16();
                        placed.places.extend(std::iter::repeat_n(place, units));
                    }
                }
                Letter::Gap => {
                    if !placed.places.is_empty() {
                        gap.get_or_insert(place);
                    }
                }
            }
        }
        place += c.len_utf16() as u32;
    }
    placed
}

/// Whether a word ends at this character for the search inside books: at what
/// `fold` turns into a space, and at + # & @
pub(crate) fn splits_words(c: char) -> bool {
    let mut parts = std::iter::once(c).nfkd().flat_map(char::to_lowercase);
    !is_ignored(c)
        && parts.all(|part| match fold_letter(part, &mut String::new()) {
            Letter::Kept => matches!(part, '+' | '#' | '&' | '@'),
            Letter::Ignored | Letter::Gap => true,
        })
}

pub(crate) fn title_sort(title: &str) -> String {
    title_key(&for_search(title))
}

pub(crate) fn author_sort(authors: &[String]) -> String {
    let Some(name) = authors.first() else {
        return String::new();
    };
    author_key(name, &for_search(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin() {
        assert_eq!(
            for_search("  Éluard’s ŒUVRES: Straße "),
            "eluards oeuvres strasse"
        );
        assert_eq!(for_search("Łódź İstanbul"), "lodz istanbul");
    }

    #[test]
    fn urdu_variants_meet() {
        for (a, b) in [
            ("كتاب", "کتاب"),
            ("علي", "علی"),
            ("على", "علی"),
            ("مدرسة", "مدرسہ"),
            ("هم", "ہم"),
            ("اُردُو", "اردو"),
            ("آگ", "اگ"),
            ("ا\u{653}گ", "آگ"),
            ("مُحَمَّد", "محمد"),
            ("می\u{200C}خواہم", "میخواہم"),
            ("۱۹۴۷", "1947"),
            ("ﻛﺘﺎﺏ", "کتاب"),
            ("کتـــاب", "کتاب"),
        ] {
            assert_eq!(for_search(a), for_search(b), "{a} {b}");
        }
        assert_ne!(for_search("بھی"), for_search("بہی"));
        assert_eq!(for_search("کیا؟ ہاں۔"), "کیا ہاں");
    }

    #[test]
    fn bangla_spellings_meet() {
        for (a, b) in [
            ("হুমা\u{9df}ূন", "হুমা\u{9af}\u{9bc}ূন"),
            ("বড়", "বড"),
            ("১৯৭১", "1971"),
        ] {
            assert_eq!(for_search(a), for_search(b), "{a} {b}");
        }
    }

    #[test]
    fn indic_vowels_are_kept() {
        assert_ne!(for_search("কি"), for_search("কা"));
    }

    #[test]
    fn folded_text_leads_back_to_its_places() {
        let found = fold_with_places("Don’t  stop, 😀 مدرسة", FoldGaps::Spaces);
        assert_eq!(found.text, "dont stop مدرسہ");
        assert_eq!(found.places.len(), found.text.encode_utf16().count());
        assert_eq!(found.places[..6], [0, 1, 2, 4, 5, 7]);
        let exact = fold_with_places("a, b.\nc", FoldGaps::Exact);
        assert_eq!((exact.text.as_str(), exact.places.len()), ("a,b.c", 5));
    }

    #[test]
    fn sorting() {
        assert_eq!(title_sort("The Dune"), "dune");
        assert!(title_sort("پانی") < title_sort("تارا"));
        assert!(title_sort("چاند") < title_sort("حیات"));
        assert_eq!(
            author_sort(&["Ursula K. Le Guin".into()]),
            "guin ursula k le"
        );
    }
}
