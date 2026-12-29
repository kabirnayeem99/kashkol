use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// What searches compare: without case, accents and the variants of a letter
pub fn for_search(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.nfkd().flat_map(char::to_lowercase) {
        match c {
            c if is_ignored(c) => {}
            'ي' | 'ى' | 'ې' => out.push('ی'),
            'ك' | 'ڪ' => out.push('ک'),
            'ه' | 'ة' | 'ۃ' | 'ە' => out.push('ہ'),
            'ٱ' => out.push('ا'),
            '٠'..='٩' => push_digit(&mut out, c, '٠'),
            '۰'..='۹' => push_digit(&mut out, c, '۰'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ø' => out.push('o'),
            'ł' => out.push('l'),
            'đ' => out.push('d'),
            'ı' => out.push('i'),
            'ς' => out.push('σ'),
            '+' | '#' | '&' | '@' => out.push(c),
            c if c.is_alphanumeric() || is_combining_mark(c) => out.push(c),
            _ => out.push(' '),
        }
    }
    crate::model::one_line(&out.nfc().collect::<String>())
}

/// Whether a word ends at this character for the search inside books: at what
/// `fold` turns into a space, and at + # & @
pub(crate) fn splits_words(c: char) -> bool {
    !is_ignored(c)
        && std::iter::once(c)
            .nfkd()
            .flat_map(char::to_lowercase)
            .all(|d| is_ignored(d) || !(d.is_alphanumeric() || is_combining_mark(d)))
}

fn push_digit(out: &mut String, digit: char, zero: char) {
    out.extend(char::from_digit(digit as u32 - zero as u32, 10));
}

fn is_ignored(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}'
        | '\u{0591}'..='\u{05BD}' | '\u{05BF}' | '\u{05C1}'..='\u{05C7}'
        | '\u{0610}'..='\u{061A}' | '\u{064B}'..='\u{065F}' | '\u{0670}'
        | '\u{06D6}'..='\u{06DC}' | '\u{06DF}'..='\u{06E4}' | '\u{06E7}' | '\u{06E8}'
        | '\u{06EA}'..='\u{06ED}' | '\u{08D3}'..='\u{08FF}' | '\u{0640}'
        | '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{00AD}'
        | '\'' | '’' | '‘' | '`' | 'ʼ' | 'ʻ' | 'ʿ' | 'ʾ')
}

/// The order of the Urdu alphabet. Code points put پ, ٹ, چ and others after ی.
const URDU_ORDER: &str = "ابپتٹثجچحخدڈذرڑزژسشصضطظعغفقکگلمنںوہھءیے";

fn sort_key(folded: &str) -> String {
    folded
        .chars()
        .map(|c| {
            URDU_ORDER
                .chars()
                .position(|u| u == c)
                .and_then(|i| char::from_u32(0xE000 + i as u32))
                .unwrap_or(c)
        })
        .collect()
}

pub(crate) fn title_sort(title: &str) -> String {
    let folded = for_search(title);
    let bare = ["the ", "an ", "a "]
        .iter()
        .find_map(|article| folded.strip_prefix(article))
        .unwrap_or(&folded);
    sort_key(bare)
}

pub(crate) fn author_sort(authors: &[String]) -> String {
    let Some(name) = authors.first() else {
        return String::new();
    };
    let folded = for_search(name);
    match folded.rsplit_once(' ') {
        Some((first, last)) if !name.contains(',') && last.is_ascii() => format!("{last} {first}"),
        _ => sort_key(&folded),
    }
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
    fn indic_vowels_are_kept() {
        assert_ne!(for_search("কি"), for_search("কা"));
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
