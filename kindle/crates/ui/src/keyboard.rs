//! The on-screen keyboard: English, Bangla and Urdu layouts, the one form text
//! is given out in, and deleting.

use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyboardLanguage {
    #[default]
    English,
    Bangla,
    Urdu,
}

impl KeyboardLanguage {
    pub const ALL: [KeyboardLanguage; 3] = [
        KeyboardLanguage::English,
        KeyboardLanguage::Bangla,
        KeyboardLanguage::Urdu,
    ];

    /// Its number in [`Key::KeyboardLanguage`](crate::data::Key).
    pub fn number(self) -> usize {
        self as usize
    }

    /// The language's own name, as the list of languages shows it.
    pub fn name(self) -> &'static str {
        ["English", "বাংলা", "اردو"][self.number()]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shift {
    #[default]
    Off,
    /// For one letter.
    Once,
    Locked,
}

impl Shift {
    /// After a tap on the shift key: a second tap keeps it on.
    pub fn tapped(self) -> Self {
        match self {
            Shift::Off => Shift::Once,
            Shift::Once => Shift::Locked,
            Shift::Locked => Shift::Off,
        }
    }
}

/// Which keys the board shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Board {
    pub language: KeyboardLanguage,
    pub shift: Shift,
    pub symbols: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Char(char),
    Backspace,
    Shift,
    Symbols,
    Language,
    Enter,
    /// Empties the field.
    Clear,
    /// Puts the keyboard away; a tap on the field brings it back.
    Hide,
    /// Shows or masks a password.
    Reveal,
}

/// Rows of letters; `⇧` and `⌫` stand for those two keys.
pub fn rows(board: Board) -> &'static [&'static str] {
    if board.symbols {
        return &["1234567890", "-/:;()&@\"'", "#%*+=_.,⌫", "?!<>[]{}$"];
    }
    match (board.language, board.shift != Shift::Off) {
        (KeyboardLanguage::English, false) => &["qwertyuiop", "asdfghjkl", "⇧zxcvbnm⌫"],
        (KeyboardLanguage::English, true) => &["QWERTYUIOP", "ASDFGHJKL", "⇧ZXCVBNM⌫"],
        (KeyboardLanguage::Bangla, false) => &["কখগঘঙচছজঝঞ", "টঠডঢণতথদধন", "পফবভমযরলশষ", "⇧সহািীুে্⌫"],
        (KeyboardLanguage::Bangla, true) => &["অআইঈউঊঋএঐও", "ঔূৃৈোৌংঃঁৎ", "ড়ঢ়য়০১২৩৪৫৬", "⇧৭৮৯।,.?⌫"],
        (KeyboardLanguage::Urdu, false) => &["قوعرتےءیہپ", "اسدفگھجکل", "⇧زشچطبنم⌫"],
        (KeyboardLanguage::Urdu, true) => &["آؤئڈٹڑںحثة", "ظغذضصخژۃ۔،", "⇧ؐأَِّ؟ۂ⌫"],
    }
}

/// The letters of one row. `ড়`, `ঢ়` and `য়` are one key each although they may
/// be written as two characters.
pub fn keys(row: &str) -> impl Iterator<Item = char> {
    // The source text may hold them decomposed, so compose them here.
    let mut letters = row.chars().peekable();
    std::iter::from_fn(move || {
        let c = letters.next()?;
        if letters.peek() == Some(&'\u{09bc}') {
            let composed = match c {
                'ড' => Some('\u{09dc}'),
                'ঢ' => Some('\u{09dd}'),
                'য' => Some('\u{09df}'),
                _ => None,
            };
            if composed.is_some() {
                letters.next();
                return composed;
            }
        }
        Some(c)
    })
}

/// The letter a tap on the key showing `c` types now. The picture may be a tap
/// behind: after one shifted letter the key types its unshifted one.
pub fn resolve(board: Board, c: char) -> char {
    let shown = rows(board);
    if shown.iter().any(|row| keys(row).any(|k| k == c)) {
        return c;
    }
    let other = Board {
        shift: if board.shift == Shift::Off {
            Shift::Once
        } else {
            Shift::Off
        },
        ..board
    };
    for (row, was) in rows(other).iter().enumerate() {
        if let Some(at) = keys(was).position(|k| k == c) {
            return keys(shown[row]).nth(at).unwrap_or(c);
        }
    }
    c
}

/// Text in the one form that searches and stored names should use: Unicode's
/// composed form for the letters that have one, ড় ঢ় য় as letter and nukta
/// (their composed form), and Urdu's ye and kaf for the Arabic ones.
pub fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let c = match c {
            '\u{064a}' | '\u{0649}' => '\u{06cc}',
            '\u{0643}' => '\u{06a9}',
            c => c,
        };
        let parts = match c {
            '\u{09dc}' => Some('\u{09a1}'),
            '\u{09dd}' => Some('\u{09a2}'),
            '\u{09df}' => Some('\u{09af}'),
            _ => None,
        };
        if let Some(base) = parts {
            out.push(base);
            out.push('\u{09bc}');
            continue;
        }
        let joined = out.chars().next_back().and_then(|last| {
            Some(match (last, c) {
                ('\u{09c7}', '\u{09be}') => '\u{09cb}',
                ('\u{09c7}', '\u{09d7}') => '\u{09cc}',
                ('\u{0627}', '\u{0653}') => '\u{0622}',
                ('\u{0627}', '\u{0654}') => '\u{0623}',
                ('\u{0648}', '\u{0654}') => '\u{0624}',
                ('\u{06cc}', '\u{0654}') => '\u{0626}',
                ('\u{06c1}', '\u{0654}') => '\u{06c2}',
                ('\u{06d2}', '\u{0654}') => '\u{06d3}',
                _ => return None,
            })
        });
        match joined {
            Some(one) => {
                out.pop();
                out.push(one);
            }
            None => out.push(c),
        }
    }
    out
}

/// The bytes that one press of delete takes away before `at`: one character as
/// typed, so a vowel sign alone, but never a letter without its nukta.
pub fn before(text: &str, at: usize) -> usize {
    let mut back = text[..at].chars().rev();
    match back.next() {
        Some('\u{09bc}') => {
            let base = back.next().filter(|c| matches!(c, 'ড' | 'ঢ' | 'য'));
            '\u{09bc}'.len_utf8() + base.map_or(0, char::len_utf8)
        }
        Some(c) => c.len_utf8(),
        None => 0,
    }
}

/// The same for a held delete: the word before `at` and the spaces after it.
pub fn word_before(text: &str, at: usize) -> usize {
    let head = text[..at].trim_end();
    at - head.rfind(char::is_whitespace).map_or(0, |space| {
        space + head[space..].chars().next().map_or(1, char::len_utf8)
    })
}

/// Marks that join a letter: Bangla's signs above it and its vowel signs with
/// the hasant, the Arabic script's vowel marks and its sign of peace.
const BANGLA_SIGNS: RangeInclusive<char> = '\u{0981}'..='\u{0983}';
const BANGLA_VOWELS: RangeInclusive<char> = '\u{09be}'..='\u{09cd}';
const ARABIC_VOWELS: RangeInclusive<char> = '\u{064b}'..='\u{0655}';
const SIGN_OF_PEACE: char = '\u{0610}';

/// What a key shows: marks that join a letter sit on a dotted circle.
pub fn label(c: char) -> String {
    let joining = [BANGLA_SIGNS, BANGLA_VOWELS, ARABIC_VOWELS];
    if c == SIGN_OF_PEACE || joining.iter().any(|marks| marks.contains(&c)) {
        format!("\u{25cc}{c}")
    } else {
        c.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_form_for_every_way_of_writing() {
        for (given, wanted) in [
            ("\u{09dc}", "\u{09a1}\u{09bc}"),
            ("\u{09a1}\u{09bc}", "\u{09a1}\u{09bc}"),
            ("\u{09c7}\u{09be}", "\u{09cb}"),
            ("\u{064a}\u{0643}\u{0649}", "\u{06cc}\u{06a9}\u{06cc}"),
            ("\u{0627}\u{0653}", "\u{0622}"),
        ] {
            assert_eq!(normalise(given), wanted);
        }
    }

    #[test]
    fn delete_takes_what_was_typed_and_no_half_letter() {
        let cut = |t: &str| t[..t.len() - before(t, t.len())].to_owned();
        assert_eq!(cut("কি"), "ক");
        assert_eq!(cut(&normalise("বা\u{09dc}")), "বা");
        assert_eq!(cut("ab"), "a");
        assert_eq!(cut(""), "");
        let word = |t: &str| t[..t.len() - word_before(t, t.len())].to_owned();
        assert_eq!(word("one two "), "one ");
        assert_eq!(word("নদী"), "");
        assert_eq!(word("  "), "");
    }

    #[test]
    fn a_key_seen_shifted_types_unshifted_once_shift_is_used() {
        let board = Board::default();
        assert_eq!(resolve(board, 'Q'), 'q');
        let bangla = Board {
            language: KeyboardLanguage::Bangla,
            ..board
        };
        assert_eq!(resolve(bangla, 'অ'), 'ক');
    }

    #[test]
    fn no_row_is_longer_than_ten_keys() {
        for language in [
            KeyboardLanguage::English,
            KeyboardLanguage::Bangla,
            KeyboardLanguage::Urdu,
        ] {
            for shift in [Shift::Off, Shift::Once] {
                for symbols in [false, true] {
                    let board = Board {
                        language,
                        shift,
                        symbols,
                    };
                    for row in rows(board) {
                        assert!(keys(row).count() <= 10, "{row}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_bangla_and_urdu_letter_can_be_typed() {
        let all = |language| {
            [Shift::Off, Shift::Once]
                .iter()
                .flat_map(|&shift| {
                    rows(Board {
                        language,
                        shift,
                        symbols: false,
                    })
                })
                .flat_map(|r| keys(r))
                .collect::<String>()
        };
        let bangla = all(KeyboardLanguage::Bangla);
        for c in "অআইঈউঊঋএঐওঔকখগঘঙচছজঝঞটঠডঢণতথদধনপফবভমযরলশষসহৎংঃঁািীুূৃেৈোৌ্".chars()
        {
            assert!(bangla.contains(c), "{c}");
        }
        for c in ['\u{09dc}', '\u{09dd}', '\u{09df}'] {
            assert!(bangla.contains(c), "{c}");
        }
        let urdu = all(KeyboardLanguage::Urdu);
        for c in "ابپتٹثجچحخدڈذرڑزژسشصضطظعغفقکگلمنںوہھءیےآؤئ".chars()
        {
            assert!(urdu.contains(c), "{c}");
        }
    }
}
