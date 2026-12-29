//! Which picture of a book is its cover. In this order: the picture the package
//! declares, the picture of the first page ([`crate::cover_page`]), then one
//! with "cover" in its id or file name. An app tries them in turn and takes the
//! first that is there and can be read.

/// An item of the package's manifest
#[derive(Debug, Clone, Copy)]
pub struct ManifestItem<'a> {
    pub id: &'a str,
    /// Its link as written, or its name in the archive; empty if it has none
    pub href: &'a str,
    pub media_type: &'a str,
    pub properties: &'a str,
}

/// The items that may be the cover, as places in the manifest
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CoverItems {
    /// To try before the first page's picture
    pub declared: Vec<usize>,
    /// To try after it
    pub named: Vec<usize>,
}

const COVER: &[u8] = b"cover";
const COVER_PROPERTY: &str = "cover-image";
const PICTURE_TYPE: &str = "image/";
const DRAWING_TYPE: &str = "image/svg+xml";
/// `%` and two digits
const ESCAPE_BYTES: usize = 3;
const HEX: u32 = 16;
/// The ways a package declares a cover
const WAYS: usize = 3;

/// `meta_id` is the content of the `cover` meta, empty without one, and
/// `meta_href` the same as a link, written the way the items' `href` are. The
/// `cover-image` property is EPUB 3's: an older package that has it is believed
/// only after its `cover` meta.
pub fn cover_items(
    items: &[ManifestItem],
    meta_id: &str,
    meta_href: &str,
    epub3: bool,
) -> CoverItems {
    let mut found = CoverItems::default();
    let property = |item: &ManifestItem| {
        item.properties
            .split_whitespace()
            .any(|p| p == COVER_PROPERTY)
    };
    let id = |item: &ManifestItem| !meta_id.is_empty() && item.id == meta_id;
    let link = |item: &ManifestItem| !meta_href.is_empty() && same_href(item.href, meta_href);
    let tests: [&dyn Fn(&ManifestItem) -> bool; WAYS] = if epub3 {
        [&property, &id, &link]
    } else {
        [&id, &link, &property]
    };
    for test in tests {
        for (at, item) in items.iter().enumerate() {
            if may_be_picture(item) && test(item) && !found.declared.contains(&at) {
                found.declared.push(at);
            }
        }
    }
    found.named = (0..items.len())
        .filter(|&at| is_picture(&items[at]) && looks_like_cover(&items[at]))
        .filter(|at| !found.declared.contains(at))
        .collect();
    found
}

/// A declared cover is taken at its word, unless it says it is a page or a
/// drawing
fn may_be_picture(item: &ManifestItem) -> bool {
    let kind = item.media_type;
    !item.href.is_empty()
        && !(kind.ends_with("xml") || kind.ends_with("html") || kind.starts_with("text/"))
}

fn is_picture(item: &ManifestItem) -> bool {
    let kind = item.media_type;
    !item.href.is_empty()
        && kind
            .get(..PICTURE_TYPE.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(PICTURE_TYPE))
        && !kind.eq_ignore_ascii_case(DRAWING_TYPE)
}

/// Only the file's own name counts, not its folders
fn looks_like_cover(item: &ManifestItem) -> bool {
    let file = item.href.rsplit(['/', '\\']).next().unwrap_or_default();
    [item.id, file].iter().any(|text| {
        text.as_bytes()
            .windows(COVER.len())
            .any(|part| part.eq_ignore_ascii_case(COVER))
    })
}

/// Whether two links name one file, however each is escaped
fn same_href(one: &str, other: &str) -> bool {
    unescaped(one).eq(unescaped(other))
}

fn unescaped(href: &str) -> impl Iterator<Item = u8> + '_ {
    let mut rest = href.strip_prefix("./").unwrap_or(href).as_bytes();
    std::iter::from_fn(move || {
        let (&first, after) = rest.split_first()?;
        let digit = |at: usize| -> Option<u32> { char::from(*rest.get(at)?).to_digit(HEX) };
        let escaped = (first == b'%')
            .then(|| Some(digit(1)? * HEX + digit(2)?))
            .flatten()
            .and_then(|value| u8::try_from(value).ok());
        Some(match escaped {
            Some(byte) => {
                rest = &rest[ESCAPE_BYTES..];
                byte
            }
            None => {
                rest = after;
                first
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item<'a>(id: &'a str, href: &'a str) -> ManifestItem<'a> {
        ManifestItem {
            id,
            href,
            media_type: "image/jpeg",
            properties: "",
        }
    }

    #[test]
    fn the_property_leads_in_epub3_and_follows_the_meta_before() {
        let mut new = item("new", "new.jpg");
        new.properties = "x cover-image";
        let items = [item("old", "old.jpg"), new];
        assert_eq!(cover_items(&items, "old", "old", true).declared, [1, 0]);
        assert_eq!(cover_items(&items, "old", "old", false).declared, [0, 1]);
    }

    #[test]
    fn the_meta_names_an_id_or_a_link() {
        let items = [item("a", "img/My%20Art.jpg"), item("b", "b.jpg")];
        let link = "./img/My Art.jpg";
        assert_eq!(cover_items(&items, link, link, false).declared, [0]);
        assert_eq!(cover_items(&items, "b", "b", false).declared, [1]);
        assert!(cover_items(&items, "", "", true).declared.is_empty());
    }

    #[test]
    fn a_name_counts_but_a_folder_or_a_page_does_not() {
        let mut page = item("cover", "cover.xhtml");
        page.media_type = "application/xhtml+xml";
        let items = [
            item("a", "Cover_images/map.jpg"),
            page,
            item("b", "x/Cover.jpg"),
        ];
        let found = cover_items(&items, "cover", "cover", true);
        assert!(found.declared.is_empty());
        assert_eq!(found.named, [2]);
    }
}
