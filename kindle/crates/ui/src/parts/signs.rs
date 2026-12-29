//! The one sign each meaning has, so that the same word has the same icon on
//! every screen.

use crate::icons::{self, Icon};

/// The icon that goes before these words, if their meaning has one:
/// `node.icon = sign("Delete")`.
pub fn sign(words: &str) -> Option<Icon> {
    let shape = match words {
        "Cancel" | "Close" => &icons::CLOSE,
        "Delete" | "Forget" => &icons::TRASH,
        "Restart" | "Restart now" | "Rebuild" | "Retry" | "Try again" => &icons::RESTART,
        "Exit to Kindle" | "Exit Kashkol" => &icons::EXIT,
        "Save" | "Use this folder" => &icons::CHECK,
        "Download" | "Get books" => &icons::DOWNLOAD,
        "Highlight" | "Highlights" => &icons::MARKER,
        "Note" => &icons::NOTE,
        "Copy" => &icons::COPY,
        "Search" | "Search Wikipedia" => &icons::SEARCH,
        "Statistics" => &icons::CHART,
        "Look up" | "Read more" => &icons::READ,
        _ => return None,
    };
    Some(Icon(shape))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meaning_has_one_icon_and_other_words_none() {
        assert_eq!(sign("Delete"), sign("Forget"));
        assert_eq!(sign("Cancel"), Some(Icon(&icons::CLOSE)));
        assert_eq!(sign("Kashkol"), None);
    }
}
