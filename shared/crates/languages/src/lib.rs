//! Language codes, of two and of three letters (ISO 639), and the order of
//! titles. Nothing here reads files or keeps anything in memory.

mod names;
pub mod search;
mod titles;

pub use names::{english_name, own_name};
pub use titles::{alphabetical, author_key, title_key};

/// Each two-letter code before its three-letter one
const CODES: [(&str, &str); 78] = [
    ("ar", "ara"),
    ("az", "aze"),
    ("be", "bel"),
    ("bg", "bul"),
    ("bn", "ben"),
    ("bs", "bos"),
    ("ca", "cat"),
    ("cs", "ces"),
    ("cy", "cym"),
    ("da", "dan"),
    ("de", "deu"),
    ("el", "ell"),
    ("en", "eng"),
    ("eo", "epo"),
    ("es", "spa"),
    ("et", "est"),
    ("eu", "eus"),
    ("fa", "fas"),
    ("fi", "fin"),
    ("fr", "fra"),
    ("ga", "gle"),
    ("gl", "glg"),
    ("gu", "guj"),
    ("he", "heb"),
    ("hi", "hin"),
    ("hr", "hrv"),
    ("hu", "hun"),
    ("hy", "hye"),
    ("id", "ind"),
    ("is", "isl"),
    ("it", "ita"),
    ("ja", "jpn"),
    ("ka", "kat"),
    ("kk", "kaz"),
    ("kn", "kan"),
    ("ko", "kor"),
    ("ks", "kas"),
    ("ku", "kur"),
    ("la", "lat"),
    ("lt", "lit"),
    ("lv", "lav"),
    ("mk", "mkd"),
    ("ml", "mal"),
    ("mn", "mon"),
    ("mr", "mar"),
    ("ms", "msa"),
    ("ne", "nep"),
    ("nl", "nld"),
    ("no", "nor"),
    ("or", "ori"),
    ("pa", "pan"),
    ("pl", "pol"),
    ("ps", "pus"),
    ("pt", "por"),
    ("ro", "ron"),
    ("ru", "rus"),
    ("sa", "san"),
    ("sd", "snd"),
    ("si", "sin"),
    ("sk", "slk"),
    ("sl", "slv"),
    ("sq", "sqi"),
    ("sr", "srp"),
    ("sv", "swe"),
    ("sw", "swa"),
    ("ta", "tam"),
    ("te", "tel"),
    ("tg", "tgk"),
    ("th", "tha"),
    ("tr", "tur"),
    ("tt", "tat"),
    ("ug", "uig"),
    ("uk", "ukr"),
    ("ur", "urd"),
    ("uz", "uzb"),
    ("vi", "vie"),
    ("yi", "yid"),
    ("zh", "zho"),
];

/// Written from right to left, as two-letter codes
const RIGHT_TO_LEFT: [&str; 9] = ["ar", "fa", "he", "ks", "ps", "sd", "ug", "ur", "yi"];

/// The part before the region or script, in lower case
fn primary(code: &str) -> String {
    let primary = code.trim().split(['-', '_']).next().unwrap_or_default();
    primary.trim_end().to_lowercase()
}

/// As the Mac's library keeps a language: three letters where known, else as
/// given
pub fn three_letter_code(code: &str) -> String {
    let primary = primary(code);
    let known = CODES.iter().find(|(two, _)| *two == primary);
    known.map_or(primary, |(_, three)| (*three).to_owned())
}

/// As an EPUB gives a language, and as it is best compared: two letters where
/// known, else as given
pub fn two_letter_code(code: &str) -> String {
    let primary = primary(code);
    let known = CODES.iter().find(|(_, three)| *three == primary);
    known.map_or(primary, |(two, _)| (*two).to_owned())
}

pub fn is_right_to_left(code: &str) -> bool {
    RIGHT_TO_LEFT.contains(&two_letter_code(code).as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_there_and_back() {
        for (two, three) in CODES {
            assert_eq!(two.len(), 2, "{two}");
            assert_eq!(three.len(), 3, "{three}");
            assert_eq!(three_letter_code(two), three);
            assert_eq!(two_letter_code(three), two);
        }
    }

    #[test]
    fn region_case_and_unknown() {
        assert_eq!(three_letter_code(" UR-PK "), "urd");
        assert_eq!(two_letter_code("urd_PK"), "ur");
        assert_eq!(three_letter_code("urd"), "urd");
        assert_eq!(two_letter_code("ur"), "ur");
        for unknown in ["", "und", "xx", "klingon"] {
            assert_eq!(three_letter_code(unknown), unknown);
            assert_eq!(two_letter_code(unknown), unknown);
        }
    }

    #[test]
    fn direction() {
        for code in ["ur", "urd", "UR-PK", "snd", "ps", "kas", "ara", "fa_IR"] {
            assert!(is_right_to_left(code), "{code}");
        }
        for code in ["", "en", "ben", "hi", "tr"] {
            assert!(!is_right_to_left(code), "{code}");
        }
        for two in RIGHT_TO_LEFT {
            assert!(CODES.iter().any(|(known, _)| *known == two), "{two}");
        }
    }
}
