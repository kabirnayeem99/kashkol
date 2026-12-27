use crate::error::{invalid, Result};
use crate::href;
use crate::markup::{Edits, TokenKind};
use crate::tree::Tree;

pub(crate) const ENCRYPTION_FILE: &str = "META-INF/encryption.xml";

const FONT_OBFUSCATION: &[&str] = &[
    "http://ns.adobe.com/pdf/enc#RC",
    "http://www.idpf.org/2008/embedding",
];

pub(crate) fn find_drm(encryption: &str) -> Result<Option<String>> {
    let tree = Tree::xml(encryption);
    if tree.named("encryption").next().is_none() {
        return Err(invalid(
            "META-INF/encryption.xml cannot be read, so DRM cannot be ruled out",
        ));
    }
    let methods = tree
        .named("encryptionmethod")
        .map(|node| tree.attribute(node, "Algorithm").unwrap_or_default());
    for algorithm in methods {
        if !FONT_OBFUSCATION.contains(&algorithm.trim()) {
            return Ok(Some(scheme_name(&algorithm)));
        }
    }
    let unexplained = tree
        .named("encrypteddata")
        .any(|node| tree.children(node, "encryptionmethod").next().is_none());
    Ok(unexplained.then(|| "unknown scheme".to_owned()))
}

fn scheme_name(algorithm: &str) -> String {
    match algorithm.trim() {
        "" => "unknown scheme".to_owned(),
        known => known.to_owned(),
    }
}

pub(crate) fn prune(encryption: &str, is_removed: &dyn Fn(&str) -> bool) -> Option<(String, bool)> {
    let tree = Tree::xml(encryption);
    let mut edits = Edits::default();
    let mut total = 0;
    for node in tree.named("encrypteddata") {
        total += 1;
        let uri = tree
            .named("cipherreference")
            .find(|r| tree.range(node).contains(&tree.start(*r).range.start))
            .and_then(|r| tree.attribute(r, "URI"));
        let target = uri.and_then(|uri| href::resolve("", &uri));
        if target.is_some_and(|name| is_removed(&name)) {
            edits.delete_line(encryption, tree.range(node));
        }
    }
    let left = edits.len() < total || tree.named("encryptedkey").next().is_some();
    edits.apply(encryption).map(|text| (text, left))
}

pub(crate) fn drm_metas(tree: &Tree<'_>) -> Vec<usize> {
    tree.named("meta")
        .filter(|node| matches!(tree.start(*node).kind, TokenKind::Start { .. }))
        .filter(|node| {
            let name = tree
                .attribute(*node, "name")
                .unwrap_or_default()
                .to_ascii_lowercase();
            matches!(name.as_str(), "adept.resource" | "adept.expected.resource")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(algorithms: &[&str]) -> String {
        let data: String = algorithms
            .iter()
            .enumerate()
            .map(|(i, a)| {
                format!("<enc:EncryptedData><enc:EncryptionMethod Algorithm=\"{a}\"/><enc:CipherData><enc:CipherReference URI=\"f%20{i}.ttf\"/></enc:CipherData></enc:EncryptedData>\n")
            })
            .collect();
        format!("<encryption xmlns:enc=\"x\">\n{data}</encryption>")
    }

    #[test]
    fn detection() {
        let fonts = file(FONT_OBFUSCATION);
        assert_eq!(find_drm(&fonts), Ok(None));
        let aes = "http://www.w3.org/2001/04/xmlenc#aes128-cbc";
        let mixed = file(&[FONT_OBFUSCATION[0], aes]);
        assert_eq!(find_drm(&mixed), Ok(Some(aes.into())));
        assert!(find_drm("\0garbage").is_err());
    }

    #[test]
    fn pruning() {
        let fonts = file(FONT_OBFUSCATION);
        let (text, left) = prune(&fonts, &|n| n == "f 0.ttf").unwrap();
        assert!(left && !text.contains("f%200") && text.contains("f%201"));
        let (_, left) = prune(&fonts, &|_| true).unwrap();
        assert!(!left);
        assert_eq!(prune(&fonts, &|_| false), None);
    }
}
