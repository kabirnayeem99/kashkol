//! The languages a search can name, and the codes they are stored as.

use crate::fold::for_search;
use languages::three_letter_code;
use std::ops::RangeInclusive;

/// Letters of a language code
const CODE_LETTERS: RangeInclusive<usize> = 2..=3;

const LANGUAGES: &str = "arabic ar azerbaijani az belarusian be bulgarian bg bengali bn bangla bn \
    বাংলা bn bosnian bs catalan ca czech cs welsh cy danish da german de greek el english en \
    esperanto eo spanish es estonian et basque eu persian fa farsi fa فارسی fa finnish fi french fr \
    irish ga galician gl gujarati gu hebrew he hindi hi croatian hr hungarian hu armenian hy \
    indonesian id icelandic is italian it japanese ja georgian ka kazakh kk kannada kn korean ko \
    kashmiri ks kurdish ku latin la lithuanian lt latvian lv macedonian mk malayalam ml \
    mongolian mn marathi mr malay ms nepali ne dutch nl norwegian no odia or oriya or punjabi pa \
    panjabi pa polish pl pashto ps pushto ps portuguese pt romanian ro russian ru sanskrit sa \
    sindhi sd sinhala si slovak sk slovenian sl albanian sq serbian sr swedish sv swahili sw \
    tamil ta telugu te tajik tg thai th turkish tr tatar tt uighur ug uyghur ug ukrainian uk \
    urdu ur اردو ur uzbek uz vietnamese vi yiddish yi chinese zh عربی ar";

/// The codes a language may be stored as, from its code or name
pub(super) fn language_codes(typed: &str) -> Option<Vec<String>> {
    let mut names = LANGUAGES.split_whitespace();
    while let (Some(name), Some(two)) = (names.next(), names.next()) {
        let three = three_letter_code(two);
        if typed == for_search(name) || typed == two || typed == three {
            return Some(vec![three, two.to_owned()]);
        }
    }
    let code = CODE_LETTERS.contains(&typed.len()) && typed.bytes().all(|b| b.is_ascii_lowercase());
    code.then(|| vec![typed.to_owned()])
}
