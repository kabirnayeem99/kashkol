//! Language codes, of two and of three letters (ISO 639)

/// Each two-letter code before its three-letter ones
const CODES: &str = "ar ara az aze be bel bg bul bn ben bs bos ca cat cs ces cy cym da dan \
    de deu el ell en eng eo epo es spa et est eu eus fa fas fi fin fr fra ga gle gl glg \
    gu guj he heb hi hin hr hrv hu hun hy hye id ind is isl it ita ja jpn ka kat kk kaz \
    kn kan ko kor ks kas ku kur la lat lt lit lv lav mk mkd ml mal mn mon mr mar ms msa \
    ne nep nl nld no nor or ori pa pan pl pol ps pus pt por ro ron ru rus sa san sd snd \
    si sin sk slk sl slv sq sqi sr srp sv swe sw swa ta tam te tel tg tgk th tha tr tur \
    tt tat ug uig uk ukr ur urd uz uzb vi vie yi yid zh zho";

/// The part before the region or script, in lower case
fn primary(code: &str) -> String {
    let words: Vec<&str> = code.split_whitespace().collect();
    let code = words.join(" ").to_lowercase();
    let primary = code.split(['-', '_']).next().unwrap_or_default();
    primary.to_owned()
}

fn pairs() -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut codes = CODES.split_whitespace();
    std::iter::from_fn(move || Some((codes.next()?, codes.next()?)))
}

/// As the library keeps a language: three letters where known, else as given
pub fn three_letter_code(code: &str) -> String {
    let primary = primary(code);
    let known = pairs().find(|(two, _)| *two == primary);
    known.map_or(primary, |(_, three)| three.to_owned())
}

/// As an EPUB's details are compared and written: two letters where known
pub(crate) fn two_letter_code(code: &str) -> String {
    let primary = primary(code);
    let known = pairs().find(|(two, three)| primary == *two || primary == *three);
    known.map_or(primary, |(two, _)| two.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_there_and_back() {
        for (two, three) in pairs() {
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
}
