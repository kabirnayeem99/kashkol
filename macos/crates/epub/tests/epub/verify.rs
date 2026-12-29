use std::collections::{HashMap, HashSet};
use std::path::Path;

use kashkol_epub::CleanUpReport;

use crate::builder::read_zip;

type Files = HashMap<String, Vec<u8>>;

pub fn assert_valid_output(input: &Path, output: &Path, report: &CleanUpReport) {
    let raw = std::fs::read(output).unwrap();
    assert_eq!(&raw[..4], b"PK\x03\x04");
    assert_eq!(&raw[8..10], [0, 0], "mimetype is compressed");
    assert_eq!(&raw[26..30], [8, 0, 0, 0], "mimetype has extra data");
    assert_eq!(&raw[30..58], b"mimetypeapplication/epub+zip");

    let before: Files = read_zip(input).into_iter().collect();
    let after: Files = read_zip(output).into_iter().collect();
    let reported: HashSet<&str> = report
        .actions
        .iter()
        .flat_map(|action| &action.changes)
        .map(|change| change.file.as_str())
        .collect();
    for (name, content) in &before {
        if !reported.contains(name.as_str()) && name != "mimetype" {
            assert_eq!(after.get(name), Some(content), "{name} changed silently");
        }
    }
    for (name, content) in &after {
        assert!(
            before.contains_key(name) || name == "mimetype",
            "{name} appeared"
        );
        let was_well_formed = before.get(name).is_some_and(|b| is_well_formed(b));
        assert!(
            !was_well_formed || is_well_formed(content),
            "{name} is no longer well-formed"
        );
    }
    let old_problems = reference_problems(&before);
    for problem in reference_problems(&after) {
        assert!(old_problems.contains(&problem), "new problem: {problem}");
    }
}

fn is_well_formed(content: &[u8]) -> bool {
    std::str::from_utf8(content).is_ok_and(|text| parse(text).is_ok())
}

fn parse(text: &str) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(text.trim_start_matches('\u{feff}'), options)
}

fn reference_problems(files: &Files) -> HashSet<String> {
    let mut problems = HashSet::new();
    let text = |name: &str| {
        let content = files.get(name)?;
        std::str::from_utf8(content).ok().map(str::to_owned)
    };
    let Some(opf_name) = files.keys().find(|n| n.ends_with(".opf")) else {
        return problems;
    };
    let opf_text = text(opf_name).unwrap();
    let opf = parse(&opf_text).unwrap();
    let mut names = HashMap::new();
    let mut hrefs = HashSet::new();
    for item in opf.descendants().filter(|n| n.has_tag_name_local("item")) {
        let href = item.attribute("href").unwrap_or_default();
        let id = item.attribute("id").unwrap_or_default();
        if href.contains("://") {
            continue;
        }
        let name = resolve(opf_name, href);
        if !files.contains_key(&name) {
            problems.insert(format!("manifest entry {id} has no file"));
        }
        if !hrefs.insert(name.clone()) {
            problems.insert(format!("{name} is in the manifest twice"));
        }
        if names.insert(id.to_owned(), name).is_some() {
            problems.insert(format!("id {id} is used twice"));
        }
    }
    let mut check_id = |what: &str, id: Option<&str>| {
        if let Some(id) = id.filter(|id| !names.contains_key(*id)) {
            problems.insert(format!("{what} refers to missing id {id}"));
        }
    };
    let mut links = Vec::new();
    for node in opf.descendants() {
        match node.tag_name().name() {
            "itemref" => check_id("itemref", node.attribute("idref")),
            "spine" => check_id("spine toc", node.attribute("toc")),
            "item" => check_id("fallback", node.attribute("fallback")),
            "meta" if node.attribute("name") == Some("cover") => {
                check_id("cover", node.attribute("content"));
            }
            "reference" => links.push((opf_name.clone(), node.attribute("href"))),
            _ => {}
        }
    }
    for (base, link) in links {
        let name = resolve(&base, link.unwrap_or_default());
        if !files.contains_key(&name) {
            problems.insert(format!("guide leads to missing {name}"));
        }
    }
    for ncx_name in files.keys().filter(|n| n.ends_with(".ncx")) {
        let ncx_text = text(ncx_name).unwrap();
        let Ok(ncx) = parse(&ncx_text) else { continue };
        for node in ncx
            .descendants()
            .filter(|n| n.has_tag_name_local("content"))
        {
            let name = resolve(ncx_name, node.attribute("src").unwrap_or_default());
            if !files.contains_key(&name) {
                problems.insert(format!("NCX leads to missing {name}"));
            }
        }
    }
    if let Some(encryption) = text("META-INF/encryption.xml") {
        let encryption = parse(&encryption).unwrap();
        for node in encryption.descendants() {
            if let Some(uri) = node.attribute("URI") {
                if !files.contains_key(&resolve("", uri)) {
                    problems.insert(format!("encryption entry for missing {uri}"));
                }
            }
        }
    }
    problems
}

trait LocalName {
    fn has_tag_name_local(&self, name: &str) -> bool;
}

impl LocalName for roxmltree::Node<'_, '_> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}

fn resolve(base: &str, href: &str) -> String {
    let path = href.split('#').next().unwrap_or_default();
    let path = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .unwrap();
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in path.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            part => parts.push(part),
        }
    }
    parts.join("/")
}
