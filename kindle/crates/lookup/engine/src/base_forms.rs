//! Likely dictionary forms of an Urdu word that has no entry, tried when
//! `SDCV_URDU_BASE_FORMS=1`. The rules, their order and the limit are those of
//! KOReader's `2-lookup-fallback.lua` patch, which this replaces.

use std::ops::RangeInclusive;

use crate::unicode;

const MAX_GUESSES: usize = 14;
/// Two Arabic-script letters; anything shorter is not worth looking up.
const SHORTEST: usize = 4;

// Code points, by their Unicode names.
const TEH_MARBUTA: u32 = 0x629;
const TATWEEL: u32 = 0x640;
const ARABIC_KAF: u32 = 0x643;
const ARABIC_HEH: u32 = 0x647;
const ALEF_MAKSURA: u32 = 0x649;
const ARABIC_YEH: u32 = 0x64a;
/// The vowel marks run from fathatan to the wavy hamza below.
const FATHATAN: u32 = 0x64b;
const WAVY_HAMZA_BELOW: u32 = 0x65f;
const SUPERSCRIPT_ALEF: u32 = 0x670;
const HEH_WITH_YEH_ABOVE: u32 = 0x6c0;
const TEH_MARBUTA_GOAL: u32 = 0x6c3;
const ZERO_WIDTH_NON_JOINER: u32 = 0x200c;
const ZERO_WIDTH_JOINER: u32 = 0x200d;

pub fn has_arabic(word: &[u8]) -> bool {
    const ARABIC_BLOCK: RangeInclusive<u32> = 0x600..=0x6ff;
    unicode::chars(word).any(|c| ARABIC_BLOCK.contains(&c))
}

/// Drops vowel marks, tatweel and zero-width joiners, and replaces letters
/// written the Arabic way by the Urdu ones the dictionary uses. Bytes that
/// cannot start a character are dropped, as the Lua pattern does.
fn clean_spelling(word: &[u8]) -> Vec<u8> {
    const CONTINUATION: RangeInclusive<u8> = 0x80..=0xbf;
    /// The bytes that can start a character of more than one byte.
    const LONG_LEADS: RangeInclusive<u8> = 0xc2..=0xf4;
    let continuation = |byte: &u8| CONTINUATION.contains(byte);
    let mut out = Vec::with_capacity(word.len());
    let mut rest = word;
    while let Some((&lead, tail)) = rest.split_first() {
        if !(lead.is_ascii() || LONG_LEADS.contains(&lead)) {
            rest = tail;
            continue;
        }
        let length = 1 + tail.iter().take_while(|byte| continuation(byte)).count();
        let (character, after) = rest.split_at(length);
        rest = after;
        match unicode::decode(character).0 {
            FATHATAN..=WAVY_HAMZA_BELOW
            | SUPERSCRIPT_ALEF
            | TATWEEL
            | ZERO_WIDTH_NON_JOINER
            | ZERO_WIDTH_JOINER => {}
            ARABIC_YEH | ALEF_MAKSURA => out.extend_from_slice("ی".as_bytes()),
            ARABIC_KAF => out.extend_from_slice("ک".as_bytes()),
            ARABIC_HEH | HEH_WITH_YEH_ABOVE | TEH_MARBUTA | TEH_MARBUTA_GOAL => {
                out.extend_from_slice("ہ".as_bytes())
            }
            _ => out.extend_from_slice(character),
        }
    }
    out
}

struct Guesses<'a> {
    word: &'a [u8],
    found: Vec<Vec<u8>>,
}

impl Guesses<'_> {
    fn add(&mut self, stem: &[u8], ending: &str) {
        if self.found.len() == MAX_GUESSES || stem.len() + ending.len() < SHORTEST {
            return;
        }
        let guess = [stem, ending.as_bytes()].concat();
        if guess != self.word && !self.found.contains(&guess) {
            self.found.push(guess);
        }
    }
}

/// What is left of `word` without `ending`, if something is.
fn stem<'a>(word: &'a [u8], ending: &str) -> Option<&'a [u8]> {
    word.strip_suffix(ending.as_bytes())
        .filter(|stem| !stem.is_empty())
}

pub fn guesses(word: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Guesses {
        word,
        found: Vec::new(),
    };
    let clean = clean_spelling(word);
    out.add(&clean, "");

    // The prefix "without", also as written with a plain ye.
    let mut bases = vec![clean.as_slice()];
    for prefix in ["بے", "بی"] {
        if let Some(rest) = clean.strip_prefix(prefix.as_bytes())
            && rest.len() > SHORTEST
        {
            out.add(rest, "");
            bases.push(rest);
        }
    }

    for base in bases {
        // Verb endings give the infinitive.
        for ending in [
            "تے", "تی", "تا", "تیں", "نے", "نی", "نا", "یں", "ئیں", "ئے", "ئی", "یا", "ایا", "یے",
        ] {
            if let Some(stem) = stem(base, ending) {
                out.add(stem, "نا");
                if matches!(ending, "یا" | "ایا" | "ئے" | "ئی" | "ئیں") {
                    out.add(stem, "انا");
                }
            }
        }
        // Plural and oblique endings of nouns.
        for ending in ["وں", "ؤں", "یاں", "یوں", "یں"] {
            if let Some(stem) = stem(base, ending) {
                out.add(stem, "");
                if matches!(ending, "یاں" | "یوں" | "یں") {
                    out.add(stem, "ی");
                }
                for replacement in ["ا", "ہ", "ی"] {
                    out.add(stem, replacement);
                }
            }
        }
        if let Some(stem) = stem(base, "ے") {
            for replacement in ["ا", "ہ", ""] {
                out.add(stem, replacement);
            }
        }
        if let Some(stem) = stem(base, "ی") {
            out.add(stem, "ا");
            out.add(stem, "");
        }
        for ending in ["ا", "ں"] {
            if let Some(stem) = stem(base, ending) {
                out.add(stem, "");
            }
        }
    }
    out.found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(word: &str) -> Vec<String> {
        guesses(word.as_bytes())
            .into_iter()
            .map(|guess| String::from_utf8(guess).unwrap())
            .collect()
    }

    #[test]
    fn inflections_lead_to_base_forms() {
        assert_eq!(of("تکتے")[0], "تکنا");
        assert!(of("مرحلے").contains(&"مرحلہ".to_owned()));
        assert!(of("بےجواب").contains(&"جواب".to_owned()));
        assert!(of("لڑکیوں").contains(&"لڑکی".to_owned()));
    }

    #[test]
    fn spelling_is_cleaned_first() {
        // Vowel marks, a zero-width joiner, Arabic kaf and yeh.
        assert_eq!(of("كِتَاب\u{200d}")[0], "کتاب");
        assert_eq!(of("علي")[0], "علی");
    }

    #[test]
    fn never_the_word_itself_short_ones_or_too_many() {
        for word in ["تکنا", "بےنیازیاں", "ا", "کی", "", "بے"] {
            let found = of(word);
            assert!(found.len() <= MAX_GUESSES, "{word}");
            assert!(!found.contains(&word.to_owned()), "{word}");
            assert!(found.iter().all(|guess| guess.len() >= SHORTEST), "{word}");
        }
        // This one has more than the limit allows.
        assert_eq!(of("بِیوِیوں").len(), MAX_GUESSES);
    }

    #[test]
    fn script_detection() {
        assert!(has_arabic("کتاب".as_bytes()));
        for other in ["café", "বই", "word", "\u{200d}"] {
            assert!(!has_arabic(other.as_bytes()), "{other}");
        }
    }
}
