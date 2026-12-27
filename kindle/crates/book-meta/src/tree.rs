//! The small document tree built for `container.xml` and the OPF.

use crate::NotSure;
use crate::xml::{self, Handler};

const MAX_NODES: usize = 65_536;
const MAX_ATTRIBUTES: usize = 131_072;

enum Child {
    Element(usize),
    Text(String),
}

#[derive(Default)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Child>,
}

pub(crate) struct Tree {
    /// The first element is the document itself.
    elements: Vec<Element>,
    open: Vec<usize>,
    /// The element that the attributes being read belong to.
    last: usize,
    nodes: usize,
    attributes: usize,
}

/// One element of a [`Tree`].
#[derive(Clone, Copy)]
pub(crate) struct Node<'a> {
    tree: &'a Tree,
    index: usize,
}

impl Tree {
    /// Parses a whole document, refusing one that crengine would not take for XML.
    pub fn parse(data: &[u8]) -> Result<Self, NotSure> {
        let text = xml::decode(data)?;
        if !xml::looks_like_xml(&text) {
            return Err(NotSure::Damaged("not an XML document"));
        }
        let mut tree = Tree {
            elements: vec![Element::default()],
            open: vec![0],
            last: 0,
            nodes: 0,
            attributes: 0,
        };
        xml::parse(&text, false, &mut tree)?;
        Ok(tree)
    }

    /// Follows the first child of each name, like crengine's simple XPaths.
    pub fn find(&self, path: &[&str]) -> Option<Node<'_>> {
        let root = Node {
            tree: self,
            index: 0,
        };
        path.iter().try_fold(root, |node, &name| {
            node.elements().find(|child| child.name() == name)
        })
    }

    fn add(&mut self, child: Child) -> Result<(), NotSure> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(NotSure::TooLarge("XML node count"));
        }
        let parent = self.open.last().copied().unwrap_or(0);
        self.elements[parent].children.push(child);
        Ok(())
    }
}

impl Handler for Tree {
    fn open(&mut self, name: &str) -> Result<(), NotSure> {
        if self.open.len() > xml::MAX_DEPTH {
            return Err(NotSure::TooLarge("XML depth"));
        }
        let index = self.elements.len();
        self.add(Child::Element(index))?;
        self.elements.push(Element {
            name: name.to_owned(),
            ..Element::default()
        });
        self.open.push(index);
        self.last = index;
        Ok(())
    }

    fn attribute(&mut self, name: &str, value: String) -> Result<(), NotSure> {
        self.attributes += 1;
        if self.attributes > MAX_ATTRIBUTES {
            return Err(NotSure::TooLarge("XML attribute count"));
        }
        self.elements[self.last]
            .attributes
            .push((name.to_owned(), value));
        Ok(())
    }

    /// Closes the nearest open element of that name, and everything inside it.
    fn close(&mut self, name: &str) -> Result<(), NotSure> {
        if let Some(depth) = self
            .open
            .iter()
            .rposition(|&index| index != 0 && self.elements[index].name == name)
        {
            self.open.truncate(depth);
        }
        Ok(())
    }

    fn text(&mut self, text: String) -> Result<(), NotSure> {
        let parent = self.open.last().copied().unwrap_or(0);
        // crengine keeps no text outside the root, nor blank text before a first child.
        let blank = text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
        if parent == 0 || blank && self.elements[parent].children.is_empty() {
            return Ok(());
        }
        self.add(Child::Text(text))
    }
}

impl<'a> Node<'a> {
    fn element(self) -> &'a Element {
        &self.tree.elements[self.index]
    }

    pub fn name(self) -> &'a str {
        &self.element().name
    }

    /// The attribute's value, or an empty string.
    pub fn attribute(self, name: &str) -> &'a str {
        self.element()
            .attributes
            .iter()
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value)
    }

    pub fn elements(self) -> impl Iterator<Item = Node<'a>> {
        self.element()
            .children
            .iter()
            .filter_map(move |child| match *child {
                Child::Element(index) => Some(Node {
                    tree: self.tree,
                    index,
                }),
                Child::Text(_) => None,
            })
    }

    /// Elements and text pieces alike.
    pub fn child_count(self) -> usize {
        self.element().children.len()
    }

    /// All the text inside, however deeply.
    pub fn text(self) -> String {
        let mut text = String::new();
        self.append_text(&mut text);
        text
    }

    fn append_text(self, out: &mut String) {
        for child in &self.element().children {
            match child {
                Child::Element(index) => Node {
                    tree: self.tree,
                    index: *index,
                }
                .append_text(out),
                Child::Text(text) => out.push_str(text),
            }
        }
    }
}
