//! The other forms of a word that the original tries when it is not found:
//! other letter case, then English endings removed. The order, and even the
//! oddities (a "d" cut from "ed"), follow `Libs::LookupSimilarWord`.

use crate::unicode;

type Form = fn(&[u8]) -> Vec<u8>;
type Lookup<'a, E> = dyn FnMut(&[u8]) -> Result<bool, E> + 'a;

/// Calls `lookup` on each form until one is found. Without `endings` only
/// another letter case is tried.
pub fn search<E>(word: &[u8], endings: bool, lookup: &mut Lookup<'_, E>) -> Result<bool, E> {
    if other_case(word, lookup)? {
        return Ok(true);
    }
    if !endings || !word.is_ascii() {
        return Ok(false);
    }
    english_stem(word, lookup)
}

fn other_case<E>(word: &[u8], lookup: &mut Lookup<'_, E>) -> Result<bool, E> {
    const FORMS: [Form; 3] = [
        unicode::lower,
        |word| unicode::upper(word, usize::MAX),
        capitalized,
    ];
    for form in FORMS {
        let other = form(word);
        if other != word && lookup(&other)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn capitalized(word: &[u8]) -> Vec<u8> {
    if word.is_empty() {
        return Vec::new();
    }
    let first = unicode::decode(word).1;
    let mut out = unicode::upper(word, first);
    out.extend_from_slice(&unicode::lower(&word[first..]));
    out
}

/// One candidate stem: as it is, then in lower case if the word had capitals.
fn try_stem<E>(stem: &[u8], capitals: bool, lookup: &mut Lookup<'_, E>) -> Result<bool, E> {
    if lookup(stem)? {
        return Ok(true);
    }
    if capitals {
        let lower = stem.to_ascii_lowercase();
        if lower != stem {
            return lookup(&lower);
        }
    }
    Ok(false)
}

fn is_vowel(byte: u8) -> bool {
    matches!(byte.to_ascii_uppercase(), b'A' | b'E' | b'I' | b'O' | b'U')
}

/// Whether the stem ends in a doubled consonant after a vowel ("stopp").
fn is_doubled(stem: &[u8]) -> bool {
    match stem {
        [.., vowel, first, second] => first == second && !is_vowel(*first) && is_vowel(*vowel),
        _ => false,
    }
}

fn english_stem<E>(word: &[u8], lookup: &mut Lookup<'_, E>) -> Result<bool, E> {
    /// The vowel and the two consonants at the end of "stopp".
    const DOUBLED_BYTES: usize = 3;
    // A word must be longer than this to lose the ending.
    const ING_ABOVE: usize = 3;
    const ED_ABOVE: usize = 3;
    // How far from the end the two letters before "es" are.
    const BEFORE_ES: usize = 3;
    const TWO_BEFORE_ES: usize = 4;
    /// The comparative endings, and how long a word must be to lose each.
    const COMPARISONS: [(&str, &str, usize); 2] = [("er", "ER", 2), ("est", "EST", 3)];
    let length = word.len();
    let capital = word.first().is_some_and(u8::is_ascii_uppercase);
    // Whether the word ends in the suffix, and if so whether in capitals.
    let ends = |lower: &str, upper: &str| {
        if word.ends_with(upper.as_bytes()) {
            Some(true)
        } else {
            word.ends_with(lower.as_bytes()).then_some(false)
        }
    };
    let cut = |count: usize| &word[..length - count];

    // "s", or the "d" of "ed".
    if length > 1 {
        let upper = word.ends_with(b"S") || word.ends_with(b"ED");
        if (upper || word.ends_with(b"s") || word.ends_with(b"ed"))
            && try_stem(cut(1), upper || capital, lookup)?
        {
            return Ok(true);
        }
    }

    // "ly", "ing" and "ed" also undo a doubled consonant.
    let without = |suffix: (&str, &str), shortest: usize, lookup: &mut Lookup<'_, E>| {
        let (lower, upper) = suffix;
        if length <= shortest {
            return Ok(None);
        }
        let Some(upper) = ends(lower, upper) else {
            return Ok(None);
        };
        let stem = cut(lower.len());
        let capitals = upper || capital;
        if length > lower.len() + DOUBLED_BYTES
            && is_doubled(stem)
            && try_stem(&stem[..stem.len() - 1], capitals, lookup)?
        {
            return Ok(Some((true, upper)));
        }
        Ok::<_, E>(Some((try_stem(stem, capitals, lookup)?, upper)))
    };

    if let Some((true, _)) = without(("ly", "LY"), 2, lookup)? {
        return Ok(true);
    }
    if let Some((found, upper)) = without(("ing", "ING"), ING_ABOVE, lookup)? {
        if found {
            return Ok(true);
        }
        let mut stem = cut("ing".len()).to_vec();
        stem.push(if upper { b'E' } else { b'e' });
        if try_stem(&stem, upper || capital, lookup)? {
            return Ok(true);
        }
    }

    // "es" after s, x, o, ch or sh.
    if length > BEFORE_ES {
        let upper = word.ends_with(b"ES")
            && (matches!(word[length - BEFORE_ES], b'S' | b'X' | b'O')
                || (length > TWO_BEFORE_ES
                    && word[length - BEFORE_ES] == b'H'
                    && matches!(word[length - TWO_BEFORE_ES], b'C' | b'S')));
        let lower = word.ends_with(b"es")
            && (matches!(word[length - BEFORE_ES], b's' | b'x' | b'o')
                || (length > TWO_BEFORE_ES
                    && word[length - BEFORE_ES] == b'h'
                    && matches!(word[length - TWO_BEFORE_ES], b'c' | b's')));
        if (upper || lower) && try_stem(cut(2), upper || capital, lookup)? {
            return Ok(true);
        }
    }

    if let Some((true, _)) = without(("ed", "ED"), ED_ABOVE, lookup)? {
        return Ok(true);
    }

    for (lower, upper) in [("ied", "IED"), ("ies", "IES")] {
        if length > lower.len()
            && let Some(upper) = ends(lower, upper)
        {
            let mut stem = cut(lower.len()).to_vec();
            stem.push(if upper { b'Y' } else { b'y' });
            if try_stem(&stem, upper || capital, lookup)? {
                return Ok(true);
            }
        }
    }

    for (lower, upper, shortest) in COMPARISONS {
        if length > shortest
            && let Some(upper) = ends(lower, upper)
            && try_stem(cut(lower.len()), upper || capital, lookup)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    fn tried(word: &str) -> Vec<String> {
        let mut forms = Vec::new();
        let found = super::search::<Infallible>(word.as_bytes(), true, &mut |form| {
            forms.push(String::from_utf8_lossy(form).into_owned());
            Ok(false)
        });
        assert_eq!(found, Ok(false));
        forms
    }

    #[test]
    fn forms_and_their_order_match_the_original() {
        assert_eq!(
            tried("stopped"),
            ["STOPPED", "Stopped", "stoppe", "stop", "stopp",]
        );
        assert_eq!(tried("Ties"), ["ties", "TIES", "Tie", "tie", "Ty", "ty",]);
        assert_eq!(
            tried("running"),
            ["RUNNING", "Running", "run", "runn", "runne",]
        );
        // The shortest words whose doubled consonant is undone.
        assert!(tried("babbed").contains(&"bab".to_owned()));
        assert!(!tried("abbed").contains(&"ab".to_owned()));
        assert!(tried("babbly").contains(&"bab".to_owned()));
        assert!(tried("babbing").contains(&"bab".to_owned()));
        assert!(!tried("abbing").contains(&"ab".to_owned()));
        assert_eq!(tried("کتاب"), Vec::<String>::new());
    }
}
