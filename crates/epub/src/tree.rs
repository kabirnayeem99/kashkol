use std::ops::Range;

use crate::markup::{attributes, local_name, tokenize, Attribute, Token, TokenKind};

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

#[derive(Debug)]
pub(crate) struct Node {
    pub token: usize,
    pub end: Option<usize>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub name: String,
}

pub(crate) struct Tree<'a> {
    pub source: &'a str,
    pub tokens: Vec<Token>,
    pub nodes: Vec<Node>,
}

impl<'a> Tree<'a> {
    pub fn xml(source: &'a str) -> Self {
        Self::build(source, false)
    }

    pub fn html(source: &'a str) -> Self {
        Self::build(source, true)
    }

    fn build(source: &'a str, html: bool) -> Self {
        let tokens = tokenize(source);
        let mut nodes: Vec<Node> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            match token.kind {
                TokenKind::Start { self_closing } => {
                    let name = token.local_name(source);
                    let empty = self_closing
                        || (html
                            && VOID.contains(&name.as_str())
                            && !closes_next(source, &tokens, index, &name));
                    let id = add(&mut nodes, open.last().copied(), index, name);
                    if !empty {
                        open.push(id);
                    }
                }
                TokenKind::Comment | TokenKind::Instruction => {
                    add(&mut nodes, open.last().copied(), index, String::new());
                }
                TokenKind::End => {
                    let name = token.local_name(source);
                    if let Some(depth) = open.iter().rposition(|id| nodes[*id].name == name) {
                        nodes[open[depth]].end = Some(index);
                        open.truncate(depth);
                    }
                }
                _ => {}
            }
        }
        Self {
            source,
            tokens,
            nodes,
        }
    }

    pub fn start(&self, id: usize) -> &Token {
        &self.tokens[self.nodes[id].token]
    }

    pub fn range(&self, id: usize) -> Range<usize> {
        let node = &self.nodes[id];
        let last = node.end.unwrap_or(node.token);
        self.tokens[node.token].range.start..self.tokens[last].range.end
    }

    pub fn attributes(&self, id: usize) -> Vec<Attribute> {
        if self.nodes[id].name.is_empty() {
            return Vec::new();
        }
        attributes(self.source, self.start(id))
    }

    pub fn attribute(&self, id: usize, name: &str) -> Option<String> {
        self.attributes(id)
            .into_iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .map(|a| a.value)
    }

    pub fn named<'t>(&'t self, name: &'t str) -> impl Iterator<Item = usize> + 't {
        (0..self.nodes.len()).filter(move |id| self.nodes[*id].name == name)
    }

    pub fn children<'t>(&'t self, id: usize, name: &'t str) -> impl Iterator<Item = usize> + 't {
        self.nodes[id]
            .children
            .iter()
            .copied()
            .filter(move |child| self.nodes[*child].name == name)
    }

    pub fn has_ancestor(&self, id: usize, name: &str) -> bool {
        let mut parent = self.nodes[id].parent;
        while let Some(current) = parent {
            if self.nodes[current].name == name {
                return true;
            }
            parent = self.nodes[current].parent;
        }
        false
    }

    pub fn namespace(&self, id: usize) -> Option<String> {
        let name = &self.source[self.start(id).name.clone()];
        let prefix = name.len() - local_name(name).len();
        let declaration = match prefix.checked_sub(1) {
            Some(end) => format!("xmlns:{}", &name[..end]),
            None => "xmlns".to_owned(),
        };
        let mut current = Some(id);
        while let Some(node) = current {
            if let Some(found) = self.attribute(node, &declaration) {
                return Some(found);
            }
            current = self.nodes[node].parent;
        }
        None
    }

    pub fn inner(&self, id: usize) -> &[Token] {
        let node = &self.nodes[id];
        node.end
            .map_or(&[], |end| &self.tokens[node.token + 1..end])
    }
}

fn add(nodes: &mut Vec<Node>, parent: Option<usize>, token: usize, name: String) -> usize {
    let id = nodes.len();
    nodes.push(Node {
        token,
        end: None,
        parent,
        children: Vec::new(),
        name,
    });
    if let Some(parent) = parent {
        nodes[parent].children.push(id);
    }
    id
}

fn closes_next(source: &str, tokens: &[Token], index: usize, name: &str) -> bool {
    tokens[index + 1..]
        .iter()
        .find(|t| t.kind != TokenKind::Text || !t.text(source).trim().is_empty())
        .is_some_and(|t| t.kind == TokenKind::End && t.local_name(source) == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nesting_and_ranges() {
        let source = "<div><br><p>a<b>c</p><link></link></div>";
        let tree = Tree::html(source);
        let p = tree.named("p").next().unwrap();
        assert_eq!(&source[tree.range(p)], "<p>a<b>c</p>");
        let link = tree.named("link").next().unwrap();
        assert_eq!(&source[tree.range(link)], "<link></link>");
        let b = tree.named("b").next().unwrap();
        assert_eq!(tree.nodes[b].end, None);
        assert!(tree.has_ancestor(b, "div"));
    }

    #[test]
    fn namespaces() {
        let tree = Tree::xml("<m xmlns='d' xmlns:x='e'><x:a/><b/></m>");
        let find = |n| tree.namespace(tree.named(n).next().unwrap());
        assert_eq!(find("a").as_deref(), Some("e"));
        assert_eq!(find("b").as_deref(), Some("d"));
    }
}
