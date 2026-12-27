use crate::markup::{attributes, tokenize, TokenKind};
use crate::tree::Tree;

pub(crate) fn scripts(tree: &Tree<'_>) -> Vec<usize> {
    tree.named("script")
        .filter(|node| {
            let kind = tree.attribute(*node, "type").unwrap_or_default();
            let kind = kind.split(';').next().unwrap_or_default().trim();
            let kind = kind.to_ascii_lowercase();
            kind.is_empty()
                || kind == "module"
                || kind.ends_with("javascript")
                || kind.ends_with("ecmascript")
        })
        .collect()
}

pub(crate) fn is_scripted(source: &str) -> bool {
    tokenize(source).iter().any(|token| {
        matches!(token.kind, TokenKind::Start { .. })
            && (matches!(token.local_name(source).as_str(), "script" | "form")
                || attributes(source, token)
                    .iter()
                    .any(|a| a.name.starts_with("on")))
    })
}
