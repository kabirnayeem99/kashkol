//! What a search compares: letters without case, accents and marks, and with one
//! spelling for those that have several.

/// Small Latin letters with an accent, by code point from [`LATIN`] and from
/// [`MORE_LATIN`]: the letter without it, or a dot for none.
const LATIN: u32 = 0xE0;
#[rustfmt::skip]
const LATIN_BARE: &str = concat!(
    "aaaaaa.ceeeeiiii.nooooo..uuuuy.y.a.a.a.c.c.c.c.d...e.e.e.e.e.g.g",
    ".g.g.h...i.i.i.i.....j.k..l.l.l.....n.n.n....o.o.o...r.r.r.s.s.s",
    ".s.t.t...u.u.u.u.u.u.w.y..z.z.zs................................",
    ".o..............u.............................a.i.o.u.u.u.u.u..a",
    ".a.....g.k.o.o..j....g...n.a.....a.a.e.e.i.i.o.o.r.r.u.u.s.t...h",
    ".......a.e.o.o.o.o.y............................",
);
const MORE_LATIN: u32 = 0x1E00;
#[rustfmt::skip]
const MORE_LATIN_BARE: &str = concat!(
    ".a.b.b.b.c.d.d.d.d.d.e.e.e.e.e.f.g.h.h.h.h.h.i.i.k.k.k.l.l.l.l.m",
    ".m.m.n.n.n.n.o.o.o.o.p.p.r.r.r.r.s.s.s.s.s.t.t.t.t.u.u.u.u.u.v.v",
    ".w.w.w.w.w.x.x.y.z.z.zhtwy.s.....a.a.a.a.a.a.a.a.a.a.a.a.e.e.e.e",
    ".e.e.e.e.i.i.o.o.o.o.o.o.o.o.o.o.o.o.u.u.u.u.u.u.u.y.y.y.y......",
);
const NONE: u8 = b'.';

/// What became of a letter
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Letter {
    Kept,
    /// Marks readers leave out
    Ignored,
    /// Punctuation and space, which part words
    Gap,
}

/// The words of `text` as a search compares them, with one space between.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars().flat_map(char::to_lowercase) {
        let before = out.len();
        match fold_letter(c, &mut out) {
            Letter::Ignored => {}
            Letter::Gap => gap = before > 0,
            // A vowel sign may have joined the letter before it.
            Letter::Kept if gap && out.len() > before => {
                out.insert(before, ' ');
                gap = false;
            }
            Letter::Kept => gap = false,
        }
    }
    out
}

/// Puts what `c`, in lower case, is compared as at the end of `out`. A letter
/// and its mark may come whole or apart.
pub fn fold_letter(c: char, out: &mut String) -> Letter {
    if c.is_ascii_alphanumeric() {
        out.push(c);
        return Letter::Kept;
    }
    if is_ignored(c) {
        return Letter::Ignored;
    }
    match c {
        'ي' | 'ى' | 'ئ' | 'ې' => out.push('ی'),
        'ك' | 'ڪ' => out.push('ک'),
        'ه' | 'ة' | 'ۃ' | 'ۂ' | 'ۀ' | 'ە' => out.push('ہ'),
        'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
        'ؤ' => out.push('و'),
        'ۓ' => out.push('ے'),
        '٠'..='٩' => push_digit(out, c, '٠'),
        '۰'..='۹' => push_digit(out, c, '۰'),
        '০'..='৯' => push_digit(out, c, '০'),
        // Bangla vowels written in two parts, and letters with a dot.
        '\u{9be}' if out.ends_with('\u{9c7}') => join(out, '\u{9cb}'),
        '\u{9d7}' if out.ends_with('\u{9c7}') => join(out, '\u{9cc}'),
        '\u{9dc}' => out.push('\u{9a1}'),
        '\u{9dd}' => out.push('\u{9a2}'),
        '\u{9df}' => out.push('\u{9af}'),
        'ß' => out.push_str("ss"),
        'æ' => out.push_str("ae"),
        'œ' => out.push_str("oe"),
        'ø' => out.push('o'),
        'ł' => out.push('l'),
        'đ' => out.push('d'),
        'ı' => out.push('i'),
        'ς' => out.push('σ'),
        '+' | '#' | '&' | '@' => out.push(c),
        c if c.is_alphanumeric() || is_indic_sign(c) => out.push(bare_latin(c).unwrap_or(c)),
        _ => return Letter::Gap,
    }
    Letter::Kept
}

/// Marks left out: accents, the vowel marks of Arabic and Hebrew, the dot of
/// Bangla, apostrophes, and what only steers how text is shown.
pub fn is_ignored(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}'
        | '\u{0591}'..='\u{05BD}' | '\u{05BF}' | '\u{05C1}'..='\u{05C7}'
        | '\u{0610}'..='\u{061A}' | '\u{064B}'..='\u{065F}' | '\u{0670}'
        | '\u{06D6}'..='\u{06DC}' | '\u{06DF}'..='\u{06E4}' | '\u{06E7}' | '\u{06E8}'
        | '\u{06EA}'..='\u{06ED}' | '\u{08D3}'..='\u{08FF}' | '\u{0640}'
        | '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{00AD}' | '\u{09BC}'
        | '\'' | '’' | '‘' | '`' | 'ʼ' | 'ʻ' | 'ʿ' | 'ʾ')
}

/// The signs of South and Southeast Asian scripts, such as the one that joins
/// two letters, belong to their words; the bars that end a sentence do not.
fn is_indic_sign(c: char) -> bool {
    matches!(c, '\u{900}'..='\u{109f}' | '\u{1780}'..='\u{17ff}') && !matches!(c, '।' | '॥')
}

fn bare_latin(c: char) -> Option<char> {
    let at = |first: u32, letters: &str| {
        let at = usize::try_from(u32::from(c).checked_sub(first)?).ok()?;
        letters.as_bytes().get(at).copied()
    };
    at(MORE_LATIN, MORE_LATIN_BARE)
        .or_else(|| at(LATIN, LATIN_BARE))
        .filter(|&letter| letter != NONE)
        .map(char::from)
}

fn join(out: &mut String, both: char) {
    out.pop();
    out.push(both);
}

fn push_digit(out: &mut String, digit: char, zero: char) {
    /// Digits count to ten in every script.
    const TEN: u32 = 10;
    out.extend(char::from_digit(u32::from(digit) - u32::from(zero), TEN));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(pairs: &[(&str, &str)]) {
        for (a, b) in pairs {
            assert_eq!(fold(a), fold(b), "{a} {b}");
        }
    }

    #[test]
    fn latin_accents_and_punctuation() {
        assert_eq!(
            fold("  Éluard’s ŒUVRES: Straße "),
            "eluards oeuvres strasse"
        );
        assert_eq!(
            fold("Łódź İstanbul, Tiếng Việt"),
            "lodz istanbul tieng viet"
        );
        assert_eq!(fold("C++ & C#"), "c++ & c#");
        same(&[("Ḥadīth", "hadith"), ("Don't", "dont"), ("e\u{301}", "é")]);
    }

    #[test]
    fn urdu_letters_in_their_spellings() {
        same(&[
            ("كتاب", "کتاب"),
            ("علي", "علی"),
            ("على", "علی"),
            ("مدرسة", "مدرسہ"),
            ("هم", "ہم"),
            ("اُردُو", "اردو"),
            ("آگ", "اگ"),
            ("ا\u{653}گ", "آگ"),
            ("ي\u{654}", "ئ"),
            ("می\u{200C}خواہم", "میخواہم"),
            ("۱۹۴۷", "1947"),
            ("کتـــاب", "کتاب"),
        ]);
        assert_ne!(fold("بھی"), fold("بہی"));
        assert_eq!(fold("کیا؟ ہاں۔"), "کیا ہاں");
    }

    #[test]
    fn bangla_letters_in_their_spellings() {
        same(&[
            ("হুমা\u{9df}ূন", "হুমা\u{9af}\u{9bc}ূন"),
            ("ব\u{9dc}", "বড"),
            ("ম\u{9c7}\u{9be}ট", "ম\u{9cb}ট"),
            ("১৯৭১", "1971"),
        ]);
        assert_ne!(fold("কি"), fold("কা"));
        assert_eq!(fold("বিদ্রোহী।"), "বিদ্রোহী");
    }
}
