//! Parts follow calibre's "Modify ePub" plugin by Grant Drake, GPL v3.

use std::collections::{BTreeMap, HashMap};

use crate::href;
use crate::markup::Edits;
use crate::tree::Tree;

pub(crate) enum Pruned {
    Unchanged,
    Changed(String, usize),
    AllBroken,
}

/// Removes NCX entries whose target matches. Children of a removed entry move up,
/// as in Modify ePub by Grant Drake (`delete_broken_toc_links`).
pub(crate) fn prune_ncx(path: &str, source: &str, broken: &dyn Fn(&str) -> bool) -> Pruned {
    let tree = Tree::xml(source);
    let is_broken = |node: usize| ncx_target(&tree, path, node).is_some_and(|name| broken(&name));
    let mut edits = Edits::default();
    let mut removed = 0;

    let points: Vec<usize> = tree.named("navpoint").collect();
    if !points.is_empty() && points.iter().all(|p| is_broken(*p)) {
        return Pruned::AllBroken;
    }
    for point in points.into_iter().filter(|p| is_broken(*p)) {
        removed += 1;
        let range = tree.range(point);
        let mut children = tree.children(point, "navpoint").map(|c| tree.range(c));
        match children.next() {
            None => edits.delete_line(source, range),
            Some(first) => {
                let last = children.last().unwrap_or_else(|| first.clone());
                edits.delete(range.start..first.start);
                edits.delete(last.end..range.end);
            }
        }
    }
    for (list, entry) in [("pagelist", "pagetarget"), ("navlist", "navtarget")] {
        for node in tree.named(list) {
            let entries: Vec<usize> = tree.children(node, entry).collect();
            let broken: Vec<usize> = entries.iter().copied().filter(|e| is_broken(*e)).collect();
            removed += broken.len();
            if !broken.is_empty() && broken.len() == entries.len() {
                edits.delete_line(source, tree.range(node));
            } else {
                for entry in broken {
                    edits.delete_line(source, tree.range(entry));
                }
            }
        }
    }
    match edits.apply(source) {
        Some(text) => Pruned::Changed(renumber(&text).unwrap_or(text), removed),
        None => Pruned::Unchanged,
    }
}

pub(crate) fn ncx_targets(path: &str, source: &str) -> Vec<(String, String)> {
    let tree = Tree::xml(source);
    tree.named("content")
        .filter_map(|node| tree.attribute(node, "src"))
        .filter_map(|src| Some((src.clone(), href::resolve(path, &src)?)))
        .collect()
}

fn ncx_target(tree: &Tree<'_>, path: &str, node: usize) -> Option<String> {
    let content = tree.children(node, "content").next()?;
    href::resolve(path, &tree.attribute(content, "src")?)
}

pub(crate) fn renumber(source: &str) -> Option<String> {
    let tree = Tree::xml(source);
    let mut orders = Vec::new();
    let mut only_points = true;
    for node in 0..tree.nodes.len() {
        let name = tree.nodes[node].name.as_str();
        if !matches!(name, "navpoint" | "pagetarget" | "navtarget") {
            continue;
        }
        only_points &= name == "navpoint";
        let target = tree
            .children(node, "content")
            .next()
            .and_then(|c| tree.attribute(c, "src"))
            .unwrap_or_default();
        orders.extend(
            tree.attributes(node)
                .into_iter()
                .filter(|a| a.name.eq_ignore_ascii_case("playOrder"))
                .map(|a| (a, target.clone())),
        );
    }
    let in_sequence = orders
        .iter()
        .enumerate()
        .all(|(i, (a, _))| a.value == (i + 1).to_string());
    if in_sequence {
        return None;
    }

    let mut edits = Edits::default();
    let mut replace = |range: std::ops::Range<usize>, old: &str, new: usize| {
        if old != new.to_string() {
            edits.replace(range, new.to_string());
        }
    };
    if only_points {
        let mut numbers: HashMap<String, usize> = HashMap::new();
        for (attribute, target) in orders {
            let next = numbers.len() + 1;
            let number = *numbers.entry(target).or_insert(next);
            replace(attribute.value_range, &attribute.value, number);
        }
    } else {
        let values: Option<Vec<u64>> = orders.iter().map(|(a, _)| a.value.parse().ok()).collect();
        let values = values?;
        let mut numbers: BTreeMap<u64, usize> = values.iter().map(|v| (*v, 0)).collect();
        for (index, number) in numbers.values_mut().enumerate() {
            *number = index + 1;
        }
        for ((attribute, _), value) in orders.into_iter().zip(values) {
            replace(attribute.value_range, &attribute.value, numbers[&value]);
        }
    }
    edits.apply(source)
}

pub(crate) fn prune_nav(path: &str, source: &str, broken: &dyn Fn(&str) -> bool) -> Pruned {
    let tree = Tree::html(source);
    let mut nav = Nav {
        tree: &tree,
        path,
        broken,
        edits: Edits::default(),
        removed: 0,
    };
    for node in tree.named("nav") {
        let lists: Vec<usize> = tree.children(node, "ol").collect();
        if lists.is_empty() {
            continue;
        }
        let mut kept = false;
        for list in lists {
            kept |= nav.keep_list(list);
        }
        if !kept {
            let kind = tree.attribute(node, "epub:type").unwrap_or_default();
            if kind.split_whitespace().any(|k| k == "toc") {
                return Pruned::AllBroken;
            }
            nav.edits.delete_line(source, tree.range(node));
        }
    }
    let removed = nav.removed;
    match nav.edits.apply(source) {
        Some(text) => Pruned::Changed(text, removed),
        None => Pruned::Unchanged,
    }
}

struct Nav<'a> {
    tree: &'a Tree<'a>,
    path: &'a str,
    broken: &'a dyn Fn(&str) -> bool,
    edits: Edits,
    removed: usize,
}

impl Nav<'_> {
    fn keep_list(&mut self, list: usize) -> bool {
        let entries: Vec<usize> = self.tree.children(list, "li").collect();
        let mut kept = entries.is_empty();
        for entry in entries {
            if self.keep_entry(entry) {
                kept = true;
            } else {
                let range = self.tree.range(entry);
                self.edits.delete_line(self.tree.source, range);
            }
        }
        kept
    }

    fn keep_entry(&mut self, entry: usize) -> bool {
        let lists: Vec<usize> = self.tree.children(entry, "ol").collect();
        let mut has_children = false;
        for list in &lists {
            if self.keep_list(*list) {
                has_children = true;
            } else {
                let range = self.tree.range(*list);
                self.edits.delete_line(self.tree.source, range);
            }
        }
        let Some(link) = self.tree.children(entry, "a").next() else {
            return lists.is_empty() || has_children;
        };
        let is_broken = self
            .tree
            .attribute(link, "href")
            .and_then(|target| href::resolve(self.path, &target))
            .is_some_and(|name| (self.broken)(&name));
        if !is_broken {
            return true;
        }
        self.removed += 1;
        if has_children {
            if let Some(end) = self.tree.nodes[link].end {
                let start = self.tree.start(link).range.clone();
                self.edits.replace(start, "<span>");
                let end = self.tree.tokens[end].range.clone();
                self.edits.replace(end, "</span>");
            }
        }
        has_children
    }
}

pub(crate) fn nav_targets(path: &str, source: &str) -> Vec<(String, String)> {
    let tree = Tree::html(source);
    tree.named("a")
        .filter(|node| tree.has_ancestor(*node, "nav"))
        .filter_map(|node| tree.attribute(node, "href"))
        .filter_map(|link| Some((link.clone(), href::resolve(path, &link)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(order: usize, src: &str, inner: &str) -> String {
        format!("<navPoint playOrder=\"{order}\"><navLabel><text>{src}</text></navLabel><content src=\"{src}\"/>{inner}</navPoint>")
    }

    fn changed(pruned: Pruned) -> (String, usize) {
        match pruned {
            Pruned::Changed(text, count) => (text, count),
            _ => panic!("expected a change"),
        }
    }

    #[test]
    fn ncx_children_move_up() {
        let inner = point(2, "x.html#a", &point(3, "b.html", "")) + &point(4, "c.html", "");
        let source = format!("<navMap>{}</navMap>", point(1, "a.html", &inner));
        let (text, count) = changed(prune_ncx("toc.ncx", &source, &|n| n == "x.html"));
        let inner = point(2, "b.html", "") + &point(3, "c.html", "");
        assert_eq!(count, 1);
        assert_eq!(
            text,
            format!("<navMap>{}</navMap>", point(1, "a.html", &inner))
        );

        assert!(matches!(
            prune_ncx("toc.ncx", &source, &|_| true),
            Pruned::AllBroken
        ));
        assert!(matches!(
            prune_ncx("toc.ncx", &source, &|_| false),
            Pruned::Unchanged
        ));
    }

    #[test]
    fn numbers_shared_by_pages_stay_shared() {
        let source = "<navPoint playOrder=\"2\"><content src=\"a\"/></navPoint><navPoint playOrder=\"9\"><content src=\"b\"/></navPoint><pageTarget playOrder=\"2\"><content src=\"a\"/></pageTarget><pageTarget playOrder=\"5\"><content src=\"a#2\"/></pageTarget>";
        let numbers: Vec<_> = {
            let text = renumber(source).unwrap();
            let tree = Tree::xml(&text);
            (0..tree.nodes.len())
                .filter_map(|n| tree.attribute(n, "playOrder"))
                .collect()
        };
        assert_eq!(numbers, ["1", "3", "1", "2"]);
    }

    #[test]
    fn nav_entries() {
        let source = "<nav epub:type=\"toc\"><ol><li><a href=\"x.html\">X</a><ol><li><a href=\"b.html\">B</a></li></ol></li><li><a href=\"x.html#2\">Y</a></li></ol></nav><nav epub:type=\"landmarks\"><ol><li><a href=\"x.html\">C</a></li></ol></nav>";
        let (text, count) = changed(prune_nav("nav.xhtml", source, &|n| n == "x.html"));
        assert_eq!(count, 3);
        assert_eq!(text, "<nav epub:type=\"toc\"><ol><li><span>X</span><ol><li><a href=\"b.html\">B</a></li></ol></li></ol></nav>");
        assert!(matches!(
            prune_nav("nav.xhtml", source, &|_| true),
            Pruned::AllBroken
        ));
    }
}
