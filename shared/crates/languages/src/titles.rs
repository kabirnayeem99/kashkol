//! How titles are listed: "The Hobbit" under H, and Urdu by its own alphabet

/// The order of the Urdu alphabet. Code points put پ, ٹ, چ and others after ی.
const URDU_ORDER: &str = "ابپتٹثجچحخدڈذرڑزژسشصضطظعغفقکگلمنںوہھءیے";
/// The first of the characters that Unicode leaves to programs. They stand for
/// the Urdu letters in a key, after those of the other alphabets.
const FIRST_PRIVATE: u32 = 0xE000;

const ARTICLES: [&str; 3] = ["the ", "an ", "a "];

/// What puts text in alphabetical order when compared. `folded` is in lower
/// case, with each letter written in one way.
pub fn alphabetical(folded: &str) -> String {
    let in_order = |letter: char| {
        let rank = URDU_ORDER.chars().position(|u| u == letter)?;
        char::from_u32(FIRST_PRIVATE + u32::try_from(rank).ok()?)
    };
    folded
        .chars()
        .map(|c| {
            if c.is_ascii() {
                c
            } else {
                in_order(c).unwrap_or(c)
            }
        })
        .collect()
}

/// The same for a title, without the English article it begins with
pub fn title_key(folded: &str) -> String {
    let bare = ARTICLES
        .iter()
        .find_map(|article| folded.strip_prefix(article))
        .unwrap_or(folded);
    alphabetical(bare)
}

/// The same for a book by its first author, `name`: by the last name if that is
/// in Latin letters and not put first already. `folded` is the name as in
/// [`alphabetical`].
pub fn author_key(name: &str, folded: &str) -> String {
    match folded.rsplit_once(' ') {
        Some((first, last)) if !name.contains(',') && last.is_ascii() => format!("{last} {first}"),
        _ => alphabetical(folded),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn articles() {
        assert_eq!(title_key("the hobbit"), "hobbit");
        assert_eq!(title_key("an owl"), "owl");
        assert_eq!(title_key("a the b"), "the b");
        for whole in ["theory", "a", "anna", ""] {
            assert_eq!(title_key(whole), whole);
        }
    }

    #[test]
    fn authors_by_their_last_names() {
        assert_eq!(author_key("Jane Austen", "jane austen"), "austen jane");
        assert_eq!(
            author_key("Tolkien, J. R. R.", "tolkien j r r"),
            "tolkien j r r"
        );
        assert_eq!(author_key("Homer", "homer"), "homer");
        let urdu = "قرۃالعین حیدر";
        assert_eq!(author_key(urdu, urdu), alphabetical(urdu));
    }

    #[test]
    fn urdu_letters_in_their_order() {
        let mut words = ["یاد", "چاند", "پانی", "گلاب", "بات", "حیات", "ٹوپی"];
        words.sort_by_key(|word| title_key(word));
        assert_eq!(words, ["بات", "پانی", "ٹوپی", "چاند", "حیات", "گلاب", "یاد"]);
    }

    #[test]
    fn latin_then_bangla_then_urdu() {
        let mut words = ["پانی", "বই", "zebra"];
        words.sort_by_key(|word| title_key(word));
        assert_eq!(words, ["zebra", "বই", "پانی"]);
    }
}
