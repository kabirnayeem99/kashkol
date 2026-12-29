// SPDX-License-Identifier: AGPL-3.0-only
//! The names in the code, against the word list.
//!
//! docs/glossary.md has a table of replaced words. None of them may be in the
//! name of a type, function, variable, field, enum case or file of Rust, Swift,
//! TypeScript, JavaScript, Python or shell code. A name is split at underscores,
//! hyphens and capital letters. Comments and strings are not read. Of shell code
//! only the names it declares are read.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::lexer::{Kind, Language as Code, tokens_of};
use crate::names::{Name, script_names, shell_names};
use crate::python::python_names;
use crate::repo::{
    Outcome, Result, here, is_made, lines, read_bytes, read_list, read_text, repo_files, root,
    suffix, unix_lines, write_list,
};

const SECTION: &str = "## Replaced words";
const ENTRY_FIELDS: usize = 4;
const ANY_NAME: &str = "*";
/// Other projects' code, and what describes their libraries.
const LEFT_OUT: [&str; 2] = ["vendor/", "typings/"];

static CODE_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("`([^`]+)`").expect("the pattern is fixed"));

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Language {
    Rust,
    Swift,
    Script,
    Python,
    Shell,
}

/// The language of a file's ending.
fn by_ending(ending: &str) -> Option<Language> {
    match ending {
        ".rs" => Some(Language::Rust),
        ".swift" => Some(Language::Swift),
        ".ts" | ".js" => Some(Language::Script),
        ".py" => Some(Language::Python),
        ".sh" => Some(Language::Shell),
        _ => None,
    }
}

/// A replaced word, or words that follow each other, and what to write.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    /// As words.txt names it.
    pub key: String,
    pub words: Vec<String>,
    pub instead: String,
}

/// A replaced word in a name.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Hit<'a> {
    pub file: String,
    pub line: usize,
    pub name: String,
    pub rule: &'a Rule,
}

/// A line of words.txt: where a word is still right, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    /// A file, or a folder ending in "/".
    pub place: String,
    pub name: String,
    pub reason: String,
}

impl Entry {
    /// Whether this line covers the hit.
    fn allows(&self, hit: &Hit) -> bool {
        let inside = self.place.ends_with('/') && hit.file.starts_with(&self.place);
        self.key == hit.rule.key
            && (inside || hit.file == self.place)
            && (self.name == ANY_NAME || self.name == hit.name)
    }
}

/// The cells of a row of a table.
fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

/// The rows of the table of replaced words.
pub fn read_rules(glossary: &str) -> Result<Vec<Rule>> {
    let file = "glossary.md";
    let Some((_, rest)) = glossary.split_once(&format!("\n{SECTION}\n")) else {
        return Err(format!("{file} has no \"{SECTION}\""));
    };
    let mut rules = Vec::new();
    for line in lines(rest.split("\n## ").next().unwrap_or_default()) {
        let cells = cells(line);
        let spans: Vec<&str> = CODE_SPAN
            .captures_iter(cells[0])
            .filter_map(|c| c.get(1))
            .map(|found| found.as_str())
            .collect();
        // The head of the table and the text around it have no word as code
        let (true, Some(first)) = (line.starts_with('|'), spans.first()) else {
            continue;
        };
        let Some(instead) = cells.get(1).filter(|cell| !cell.is_empty()) else {
            return Err(format!("{file}: nothing to write instead of {first}"));
        };
        let key = first.replace(' ', "_");
        for span in &spans {
            let words: Vec<String> = span.split_whitespace().map(str::to_string).collect();
            if words.is_empty() {
                return Err(format!("{file}: an empty word beside {first}"));
            }
            rules.push(Rule {
                key: key.clone(),
                words,
                instead: (*instead).to_string(),
            });
        }
    }
    if rules.is_empty() {
        return Err(format!("{file}: the table of replaced words is empty"));
    }
    Ok(rules)
}

/// The words of a name, in small letters: snake_case, kebab-case, CamelCase
/// and ACRONYMWord.
pub fn split(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let run =
        |from: usize, of: fn(&char) -> bool| chars[from..].iter().take_while(|c| of(c)).count();
    let mut parts = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let capitals = run(at, char::is_ascii_uppercase);
        let small = run(at + capitals, char::is_ascii_lowercase);
        let length = match (capitals, small) {
            (0, 0) => {
                at += 1;
                continue;
            }
            (0, small) => small,
            (_, 0) => capitals,
            // The last capital of several starts the next word
            (1, small) => 1 + small,
            (capitals, _) => capitals - 1,
        };
        let part: String = chars[at..at + length].iter().collect();
        parts.push(part.to_ascii_lowercase());
        at += length;
    }
    parts
}

/// Whether the words follow each other in `parts`; the last may be a plural.
fn has(parts: &[String], words: &[String]) -> bool {
    let Some((word, first)) = words.split_last() else {
        return false;
    };
    parts.windows(words.len()).any(|window| {
        window.split_last().is_some_and(|(last, before)| {
            before == first && (last == word || last.strip_suffix('s') == Some(word))
        })
    })
}

/// The rules that a name breaks.
fn rules_in<'a>(name: &str, rules: &'a [Rule]) -> Vec<&'a Rule> {
    let parts = split(name);
    rules
        .iter()
        .filter(|rule| has(&parts, &rule.words))
        .collect()
}

/// The names of Rust or Swift code.
fn code_names(source: &str, language: Code) -> Result<Vec<Name>> {
    Ok(tokens_of(source, language)?
        .into_iter()
        .filter(|token| token.kind == Kind::Word)
        .map(|token| Name {
            line: token.line,
            text: token.text.replace("r#", "").trim_matches('`').to_string(),
        })
        .collect())
}

/// The names of code in one of the languages.
fn names_of(language: Language, source: &str) -> Result<Vec<Name>> {
    match language {
        Language::Rust => code_names(source, Code::Rust),
        Language::Swift => code_names(source, Code::Swift),
        Language::Script => Ok(script_names(source)),
        Language::Python => python_names(source),
        Language::Shell => Ok(shell_names(source)),
    }
}

/// The language, by the file's ending or its first line; none for no code.
fn language_of(file: &str, source: &str) -> Option<Language> {
    let ending = suffix(file);
    if !ending.is_empty() {
        return by_ending(ending);
    }
    let first = source.split('\n').next().unwrap_or_default();
    if !first.starts_with("#!") {
        None
    } else if first.contains("python") {
        Some(Language::Python)
    } else {
        first.ends_with("sh").then_some(Language::Shell)
    }
}

/// Finds each place where a name could hold one of the words.
pub fn found_somewhere(rules: &[Rule]) -> Result<Regex> {
    let any: Vec<String> = rules.iter().map(|r| r.words.join("[_-]?")).collect();
    Regex::new(&format!("(?i){}", any.join("|"))).map_err(|error| error.to_string())
}

/// The replaced words in the names of one file, its own and its folders' too.
pub fn check_file<'a>(
    file: &str,
    source: &str,
    rules: &'a [Rule],
    anywhere: &Regex,
) -> Result<Vec<Hit<'a>>> {
    let Some(language) = language_of(file, source) else {
        return Ok(Vec::new());
    };
    if is_made(source) {
        return Ok(Vec::new());
    }
    let mut hits = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |line: usize, name: &str, rule: &'a Rule| {
        if seen.insert((line, name.to_string(), rule)) {
            hits.push(Hit {
                file: file.to_string(),
                line,
                name: name.to_string(),
                rule,
            });
        }
    };
    let (folders, last) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = &last[..last.len() - suffix(last).len()];
    for part in folders.split('/').filter(|p| !p.is_empty()).chain([stem]) {
        for rule in rules_in(part, rules) {
            add(1, last, rule);
        }
    }
    // Reading names takes longer than looking for the words anywhere
    if anywhere.is_match(source) {
        let names = names_of(language, source).map_err(|error| format!("{file}: {error}"))?;
        // Most names come again and again
        let mut broken: HashMap<&str, Vec<&Rule>> = HashMap::new();
        for name in &names {
            let found = broken
                .entry(&name.text)
                .or_insert_with(|| rules_in(&name.text, rules));
            for &rule in found.iter() {
                add(name.line, &name.text, rule);
            }
        }
    }
    Ok(hits)
}

/// The hits no line allows, the lines that are needed, and those that are not.
pub fn check<'h, 'r>(
    hits: &'h [Hit<'r>],
    entries: &[Entry],
) -> (Vec<&'h Hit<'r>>, Vec<Entry>, Vec<Entry>) {
    let mut refused = Vec::new();
    let mut needed: Vec<&Entry> = Vec::new();
    for hit in hits {
        let before = needed.len();
        let mut allowed = false;
        for entry in entries.iter().filter(|entry| entry.allows(hit)) {
            allowed = true;
            if !needed[..before].contains(&entry) {
                needed.push(entry);
            }
        }
        if !allowed {
            refused.push(hit);
        }
    }
    let (used, unused) = entries
        .iter()
        .cloned()
        .partition(|entry| needed.contains(&entry));
    (refused, used, unused)
}

/// The files that may be code, with their text.
fn source_files() -> Result<Vec<(String, String)>> {
    // All of them: one with no ending is code if its first line says so
    let mut names = repo_files(&["."])?;
    names.sort();
    let mut files = Vec::new();
    for name in names {
        let ending = suffix(&name).to_string();
        let other = !ending.is_empty() && by_ending(&ending).is_none();
        if other || LEFT_OUT.iter().any(|folder| name.starts_with(folder)) {
            continue;
        }
        let bytes = read_bytes(&root().join(&name))?;
        let text = unix_lines(String::from_utf8_lossy(&bytes).into_owned());
        files.push((name, text));
    }
    Ok(files)
}

/// The entries of words.txt.
pub fn read_entries() -> Result<Vec<Entry>> {
    let rows = read_list(&here().join("words.txt"), ENTRY_FIELDS)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| <[String; ENTRY_FIELDS]>::try_from(row).ok())
        .map(|[key, place, name, reason]| Entry {
            key,
            place,
            name,
            reason,
        })
        .collect())
}

/// Says which names break a rule.
pub fn check_words(shrink: bool) -> Result<Outcome> {
    let rules = read_rules(&read_text(&root().join("docs").join("glossary.md"))?)?;
    let entries = read_entries()?;
    let anywhere = found_somewhere(&rules)?;
    let mut hits = Vec::new();
    for (file, source) in source_files()? {
        hits.extend(check_file(&file, &source, &rules, &anywhere)?);
    }
    let (mut refused, used, unused) = check(&hits, &entries);
    refused.sort_by_key(|hit| (&hit.file, hit.line, &hit.name));
    let mut out = Outcome::default();
    for hit in &refused {
        let word = hit.rule.words.join(" ");
        out.say(&format!(
            "{}:{}: \"{word}\" in {}: write \"{}\"",
            hit.file, hit.line, hit.name, hit.rule.instead
        ));
    }
    if !refused.is_empty() {
        out.say("See docs/glossary.md. Where the word is right, quality/words.txt says why.");
    }
    if shrink {
        let rows: Vec<String> = used
            .iter()
            .map(|e| format!("{} {} {} {}", e.key, e.place, e.name, e.reason))
            .collect();
        if let Err(error) = write_list(&here().join("words.txt"), &rows) {
            out.fail(&error);
            return Ok(out);
        }
    } else {
        for entry in &unused {
            out.say(&format!(
                "no longer needed: {} {} {}",
                entry.key, entry.place, entry.name
            ));
        }
        if !unused.is_empty() {
            out.say("Smaller is good: run `./check.sh --shrink words` to record it.");
        }
    }
    out.status = u8::from(!refused.is_empty() || (!unused.is_empty() && !shrink));
    Ok(out)
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
