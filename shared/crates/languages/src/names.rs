//! What a language is called: in English, and in its own writing.

/// The codes of a language, its English name, and its own name where this is
/// shown
const NAMES: &[(&str, &str, &str)] = &[
    ("ar ara", "Arabic", "العربية"),
    ("bn ben", "Bengali", "বাংলা"),
    ("zh zho chi", "Chinese", ""),
    ("da dan", "Danish", ""),
    ("nl nld dut", "Dutch", ""),
    ("en eng", "English", "English"),
    ("fa fas per", "Persian", ""),
    ("fi fin", "Finnish", ""),
    ("fr fra fre", "French", ""),
    ("de deu ger", "German", ""),
    ("el ell gre", "Greek", ""),
    ("grc", "Ancient Greek", ""),
    ("gu guj", "Gujarati", ""),
    ("he heb", "Hebrew", ""),
    ("hi hin", "Hindi", ""),
    ("id ind", "Indonesian", ""),
    ("it ita", "Italian", ""),
    ("ja jpn", "Japanese", ""),
    ("ks kas", "Kashmiri", ""),
    ("ko kor", "Korean", ""),
    ("la lat", "Latin", ""),
    ("ml mal", "Malayalam", ""),
    ("mr mar", "Marathi", ""),
    ("ms msa may", "Malay", ""),
    ("no nor", "Norwegian", ""),
    ("pa pan", "Punjabi", ""),
    ("pl pol", "Polish", ""),
    ("pt por", "Portuguese", ""),
    ("ps pus", "Pashto", ""),
    ("ru rus", "Russian", ""),
    ("sa san", "Sanskrit", ""),
    ("sd snd", "Sindhi", ""),
    ("es spa", "Spanish", ""),
    ("sw swa", "Swahili", ""),
    ("sv swe", "Swedish", ""),
    ("ta tam", "Tamil", ""),
    ("te tel", "Telugu", ""),
    ("tr tur", "Turkish", ""),
    ("ur urd", "Urdu", "اردو"),
];

fn named(code: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let primary = code.trim().split(['-', '_']).next().unwrap_or_default();
    NAMES.iter().find(|(codes, ..)| {
        codes
            .split(' ')
            .any(|known| known.eq_ignore_ascii_case(primary))
    })
}

/// "Urdu" for `ur`, `urd` or `ur-PK`; an unknown code as it is
pub fn english_name(code: &str) -> &str {
    named(code).map_or(code, |(_, english, _)| english)
}

/// The name in the language's own writing, for the languages read in it; an
/// unknown code as it is
pub fn own_name(code: &str) -> &str {
    named(code)
        .map(|(_, _, own)| *own)
        .filter(|own| !own.is_empty())
        .unwrap_or(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_of_two_and_three_letters_and_regions() {
        for code in ["ur", "urd", "UR-PK"] {
            assert_eq!(english_name(code), "Urdu");
            assert_eq!(own_name(code), "اردو");
        }
        assert_eq!(own_name("ben"), "বাংলা");
        assert_eq!(english_name("fre"), "French");
    }

    #[test]
    fn what_is_not_known_stays() {
        assert_eq!(own_name("fr"), "fr");
        assert_eq!(english_name("klingon"), "klingon");
        assert_eq!(english_name(""), "");
    }
}
