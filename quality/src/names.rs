// SPDX-License-Identifier: AGPL-3.0-only
//! The names of TypeScript, JavaScript and shell code.

use std::sync::LazyLock;

use regex::Regex;

/// A name in the code, and its line.
#[derive(Debug, PartialEq)]
pub struct Name {
    pub line: usize,
    pub text: String,
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is fixed")
}

static SCRIPT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?xs) (?: //[^\n]* | /\*.*?\*/
                   | "(?:\\.|[^"\\\n])*" | '(?:\\.|[^'\\\n])*' | `(?:\\.|[^`\\])*` )
          | (?P<name> [A-Za-z_$][\p{L}\p{N}_$]* )"#,
    )
});

/// The names of TypeScript or JavaScript.
pub fn script_names(source: &str) -> Vec<Name> {
    let (mut line, mut seen) = (1, 0);
    let mut names = Vec::new();
    for found in SCRIPT.captures_iter(source).filter_map(|c| c.name("name")) {
        line += source[seen..found.start()].matches('\n').count();
        seen = found.start();
        names.push(Name {
            line,
            text: found.as_str().into(),
        });
    }
    names
}

// What of shell code declares no name, besides here-documents and comments
static SHELL_QUOTED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?s)\A(?:\\.|'[^']*'|"(?:\\.|[^"\\])*")"#));
static HERE_OPEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A<<-?[ \t]*\\?"));
static HERE_WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[\p{L}\p{N}_]+"));

/// Where the first line that is only `end` stops, from the line after `from` on.
fn closing_line(text: &str, from: usize, end: &str) -> Option<usize> {
    let mut start = from + text[from..].find('\n')? + 1;
    loop {
        let stop = text[start..].find('\n').map_or(text.len(), |at| start + at);
        if text[start..stop].trim_start_matches([' ', '\t']) == end {
            return Some(stop);
        }
        if stop == text.len() {
            return None;
        }
        start = stop + 1;
    }
}

/// The length of a here-document at the start of `text`.
fn here_document(text: &str) -> Option<usize> {
    let open = HERE_OPEN.find(text)?.end();
    let rest = &text[open..];
    let quote = rest.chars().next().filter(|&c| c == '\'' || c == '"');
    let begin = open + usize::from(quote.is_some());
    let word = HERE_WORD.find(&text[begin..])?.as_str();
    if let Some(quote) = quote {
        let after = begin + word.len();
        return text[after..]
            .starts_with(quote)
            .then(|| closing_line(text, after + 1, word))
            .flatten();
    }
    // With no quote, the word may also end early and the line go on after it
    let ends = word.char_indices().map(|(at, c)| at + c.len_utf8());
    ends.rev()
        .find_map(|end| closing_line(text, begin + end, &word[..end]))
}

/// The length of the comment, quoted text or here-document at `at`.
fn shell_text(source: &str, at: usize) -> Option<usize> {
    let rest = &source[at..];
    let before = source[..at].chars().next_back();
    if rest.starts_with('<') {
        return (before != Some('<')).then(|| here_document(rest)).flatten();
    }
    if rest.starts_with('#') {
        let inside = |c: char| c == '$' || c == '{' || c == '\\' || c == '_' || c.is_alphanumeric();
        if before.is_some_and(inside) {
            return None;
        }
        return Some(rest.find('\n').unwrap_or(rest.len()));
    }
    SHELL_QUOTED.find(rest).map(|found| found.end())
}

/// Shell code without what declares no name. The line ends stay.
fn bare_shell(source: &str) -> String {
    let mut code = String::with_capacity(source.len());
    let (mut at, mut kept) = (0, 0);
    while let Some(next) = source[at..].find(['<', '#', '\\', '\'', '"']) {
        at += next;
        let Some(length) = shell_text(source, at) else {
            at += 1;
            continue;
        };
        code.push_str(&source[kept..at]);
        let ends = source[at..at + length].matches('\n').count();
        if ends == 0 {
            code.push(' ');
        }
        code.extend(std::iter::repeat_n('\n', ends));
        at += length;
        kept = at;
    }
    code.push_str(&source[kept..]);
    code
}

// Each finds, in its group "names", one name or a row of them
static SHELL_NAMES: LazyLock<[Regex; 5]> = LazyLock::new(|| {
    [
        r"(?:^|[;&|({)]|\b(?:then|do|else)\b)[ \t]*(?P<names>[A-Za-z_][\p{L}\p{N}_]*)\+?=",
        r"\b(?:local|readonly|export|declare|typeset)\b(?P<names>(?:[ \t]+(?:-[\p{L}\p{N}_]+|[A-Za-z_][\p{L}\p{N}_]*(?:=[^\s;]*)?))+)",
        r"\bfor[ \t]+(?P<names>[A-Za-z_][\p{L}\p{N}_]*)[ \t]+in\b",
        r"\bread\b(?P<names>(?:[ \t]+(?:-[\p{L}\p{N}_]+|[A-Za-z_][\p{L}\p{N}_]*))+)",
        r"^[ \t]*(?:function[ \t]+)?(?P<names>[A-Za-z_][\p{L}\p{N}_-]*)[ \t]*\(\)",
    ]
    .map(|text| pattern(&format!("(?m){text}")))
});
static SHELL_NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"[A-Za-z_][\p{L}\p{N}_-]*"));

/// The names in a row of them: not what goes on from a word, "=" or "-".
fn row_names(row: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut at = 0;
    while let Some(found) = SHELL_NAME.find_at(row, at) {
        let before = row[..found.start()].chars().next_back();
        if before.is_some_and(|c| c == '_' || c == '=' || c == '-' || c.is_alphanumeric()) {
            // It may start one character later
            at = found.start() + 1;
            continue;
        }
        names.push(found.as_str());
        at = found.end();
    }
    names
}

/// The names that shell code declares.
pub fn shell_names(source: &str) -> Vec<Name> {
    let code = bare_shell(source);
    let mut names = Vec::new();
    for regex in SHELL_NAMES.iter() {
        for row in regex.captures_iter(&code).filter_map(|c| c.name("names")) {
            let line = code[..row.start()].matches('\n').count() + 1;
            // A value after = is no name
            names.extend(row_names(row.as_str()).into_iter().map(|name| Name {
                line,
                text: name.into(),
            }));
        }
    }
    names
}
