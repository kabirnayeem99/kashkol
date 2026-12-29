//! How the words of a search combine: and, or, not and brackets.

use super::field::{field, Columns};
use super::meaning::{test, Test};
use super::words::{tokens, Token};

/// Deeper brackets are ignored, as SQLite limits how deep a condition may be
const MAX_DEPTH: usize = 32;

#[derive(Debug, PartialEq)]
pub(super) enum Node {
    Test(Test),
    Not(Box<Node>),
    And(Vec<Node>),
    Or(Vec<Node>),
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    /// Whether lower-case and, or and not are operators
    has_field: bool,
    custom: &'a Columns,
}

#[derive(PartialEq)]
enum Operator {
    And,
    Or,
    Not,
}

impl Parser<'_> {
    fn operator(&self, word: &str) -> Option<Operator> {
        let operator = match word.to_ascii_lowercase().as_str() {
            "and" => Operator::And,
            "or" => Operator::Or,
            "not" => Operator::Not,
            _ => return None,
        };
        (self.has_field || word.bytes().all(|b| b.is_ascii_uppercase())).then_some(operator)
    }

    fn any(&mut self, depth: usize) -> Option<Node> {
        let mut parts = Vec::new();
        loop {
            parts.extend(self.all(depth));
            match self.tokens.get(self.at) {
                Some(Token::Word(w)) if self.operator(w) == Some(Operator::Or) => self.at += 1,
                _ => break,
            }
        }
        join(parts, Node::Or)
    }

    /// Up to the next `or`, or the bracket that ends this group
    fn all(&mut self, depth: usize) -> Option<Node> {
        let mut parts = Vec::new();
        let mut negate = false;
        while let Some(token) = self.tokens.get(self.at) {
            let node = match token {
                Token::Close if depth > 0 => break,
                Token::Close => None,
                Token::Open => {
                    self.at += 1;
                    if depth >= MAX_DEPTH {
                        continue;
                    }
                    let node = self.any(depth + 1);
                    if matches!(self.tokens.get(self.at), Some(Token::Close)) {
                        self.at += 1;
                    }
                    parts.extend(negated(node, std::mem::take(&mut negate)));
                    continue;
                }
                Token::Word(w) => match self.operator(w) {
                    Some(Operator::Or) => break,
                    Some(operator) => {
                        negate ^= operator == Operator::Not;
                        self.at += 1;
                        continue;
                    }
                    None => test(w, self.custom).map(Node::Test),
                },
            };
            self.at += 1;
            if matches!(self.tokens.get(self.at - 1), Some(Token::Word(_))) {
                parts.extend(negated(node, std::mem::take(&mut negate)));
            }
        }
        join(parts, Node::And)
    }
}

fn negated(node: Option<Node>, negate: bool) -> Option<Node> {
    node.map(|n| if negate { Node::Not(Box::new(n)) } else { n })
}

fn join(mut parts: Vec<Node>, of: fn(Vec<Node>) -> Node) -> Option<Node> {
    match parts.len() {
        0 | 1 => parts.pop(),
        _ => Some(of(parts)),
    }
}

pub(super) fn parse(query: &str, custom: &Columns) -> Option<Node> {
    let tokens = tokens(query);
    let has_field = tokens.iter().any(|t| match t {
        Token::Word(w) => w
            .split_once(':')
            .is_some_and(|(prefix, _)| field(prefix, custom).is_some()),
        _ => false,
    });
    Parser {
        tokens,
        at: 0,
        has_field,
        custom,
    }
    .any(0)
}

#[cfg(test)]
mod tests {
    use super::super::meaning::{Term, Test};
    use super::*;

    fn t(column: Option<&'static str>, text: &str) -> Term {
        Term {
            column,
            text: text.to_owned(),
        }
    }

    /// The words of a search that only has words
    fn terms(query: &str) -> Vec<Term> {
        fn add(node: Node, to: &mut Vec<Term>) {
            match node {
                Node::Test(Test::Word(term)) => to.push(term),
                Node::And(nodes) => nodes.into_iter().for_each(|n| add(n, to)),
                other => panic!("not only words: {other:?}"),
            }
        }
        let mut all = Vec::new();
        if let Some(node) = parse(query, &[]) {
            add(node, &mut all);
        }
        all
    }

    #[test]
    fn queries() {
        assert_eq!(
            terms(r#"dune author:"Frank Herbert" tag:Sci-Fi"#),
            [
                t(None, "dune"),
                t(Some("find_authors"), "frank herbert"),
                t(Some("find_tags"), "sci fi")
            ]
        );
        assert_eq!(terms(r#"tag:"=Art""#), [t(Some("find_tags"), "\nart\n")]);
        assert_eq!(
            terms(r#"“two words” title:"open end"#),
            [t(None, "two words"), t(Some("find_title"), "open end")]
        );
        assert_eq!(terms("foo:bar ?? author:"), [t(None, "foo bar")]);
        assert_eq!(terms("author:كتاب"), [t(Some("find_authors"), "کتاب")]);
    }

    #[test]
    fn operators_only_where_meant() {
        let all = |words: &[&str]| words.iter().map(|w| t(None, w)).collect::<Vec<_>>();
        assert_eq!(terms("war and peace"), all(&["war", "and", "peace"]));
        assert_eq!(terms("why not me"), all(&["why", "not", "me"]));
        assert_eq!(terms("Dead Or Alive"), all(&["dead", "or", "alive"]));
        assert_eq!(
            terms(r#"tag:x "and" y"#),
            [t(Some("find_tags"), "x"), t(None, "and"), t(None, "y")]
        );
        assert_eq!(terms("war AND peace"), all(&["war", "peace"]));
        assert_eq!(terms("dune (1965)"), all(&["dune", "1965"]));
        assert_eq!(terms("f(x) (a)"), all(&["f x", "a"]));
    }

    #[test]
    fn not_before_and_before_or() {
        let w = |s: &str| Node::Test(Test::Word(t(None, s)));
        assert_eq!(
            parse("a OR b NOT c", &[]),
            Some(Node::Or(vec![
                w("a"),
                Node::And(vec![w("b"), Node::Not(Box::new(w("c")))])
            ]))
        );
        assert_eq!(
            parse("(a OR b) NOT NOT c", &[]),
            Some(Node::And(vec![Node::Or(vec![w("a"), w("b")]), w("c")]))
        );
    }
}
