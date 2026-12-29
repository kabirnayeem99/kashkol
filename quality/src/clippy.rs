// SPDX-License-Identifier: AGPL-3.0-only
//! The sizes of functions, from cargo's messages.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::limits::{Sizes, compare, finish};
use crate::repo::{Outcome, Result, here, lines, read_list, read_text, root, whole, write_list};

const LINTS: [&str; 4] = [
    "too_many_lines",
    "excessive_nesting",
    "too_many_arguments",
    "cognitive_complexity",
];
/// The fields of a line of long-functions.txt.
const FIELDS: usize = 4;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is fixed")
}

// rustfmt is checked too, so indentation shows which block holds what
static FN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern(?:\s+"[^"]*")?)\s+)*fn\s+([\p{L}\p{N}_]+)"#,
    )
});
static OWNER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(impl\b.*|trait\s+[\p{L}\p{N}_]+.*)")
});
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(impl|trait)(<.*?>)?\s+"));
static SIZE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\((\d+)/\d+\)"));

/// A function that one lint of Clippy's finds too large, in this order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Function {
    pub krate: String,
    pub lint: String,
    pub name: String,
}

/// A size lint of Clippy's, at one place in the source.
#[derive(Debug)]
pub struct Finding {
    pub lint: &'static str,
    pub krate: String,
    pub file: String,
    pub line: usize,
    pub message: String,
}

/// What cargo's messages say.
#[derive(Default, Debug)]
pub struct Clippy {
    pub findings: Vec<Finding>,
    pub errors: Vec<String>,
    pub built: bool,
}

fn unexpected(what: &str) -> String {
    format!("a message of cargo's is not as expected: no {what}")
}

fn object(value: Option<&Value>) -> Result<&Map<String, Value>> {
    value
        .and_then(Value::as_object)
        .ok_or_else(|| unexpected("object"))
}

fn string(value: Option<&Value>) -> Result<&str> {
    value
        .and_then(Value::as_str)
        .ok_or_else(|| unexpected("string"))
}

fn number(value: Option<&Value>) -> Result<usize> {
    value
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| unexpected("number"))
}

/// Whether there is something in a value.
fn is_full(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// The crate of a manifest, as its folder under kindle/crates.
fn crate_of(manifest: &str) -> Result<String> {
    let crates = root().join("kindle").join("crates");
    let folder = Path::new(manifest).parent().unwrap_or(Path::new("."));
    let inside = folder.strip_prefix(&crates).map_err(|_| {
        format!(
            "'{}' is not in the subpath of '{}'",
            folder.display(),
            crates.display()
        )
    })?;
    let name = inside.to_string_lossy().into_owned();
    Ok(if name.is_empty() { ".".into() } else { name })
}

/// Reads one message of the compiler into `result`.
fn read_diagnostic(
    message: &Map<String, Value>,
    seen: &mut HashSet<(&'static str, String, usize, usize)>,
    result: &mut Clippy,
) -> Result<()> {
    let diagnostic = object(message.get("message"))?;
    let code = diagnostic.get("code");
    let lint = if is_full(code) {
        let name = string(object(code)?.get("code"))?;
        let name = name.strip_prefix("clippy::");
        LINTS.into_iter().find(|lint| Some(*lint) == name)
    } else {
        None
    };
    let Some(lint) = lint else {
        let level = diagnostic.get("level").and_then(Value::as_str);
        if level != Some("failure-note") && is_full(diagnostic.get("spans")) {
            let rendered = string(diagnostic.get("rendered"))?;
            result.errors.push(rendered.to_string());
        }
        return Ok(());
    };
    let spans = diagnostic
        .get("spans")
        .and_then(Value::as_array)
        .ok_or_else(|| unexpected("list"))?;
    let mut primary = None;
    for span in spans {
        let span = object(Some(span))?;
        if primary.is_none() && is_full(span.get("is_primary")) {
            primary = Some(span);
        }
    }
    let Some(span) = primary else {
        return Err(format!("a message of cargo's names no place: {lint}"));
    };
    let file = string(span.get("file_name"))?.to_string();
    let line = number(span.get("line_start"))?;
    let column = number(span.get("column_start"))?;
    // The same code is linted once for the library and once for its tests
    if !seen.insert((lint, file.clone(), line, column)) {
        return Ok(());
    }
    result.findings.push(Finding {
        lint,
        krate: crate_of(string(message.get("manifest_path"))?)?,
        file,
        line,
        message: string(diagnostic.get("message"))?.to_string(),
    });
    Ok(())
}

/// Reads cargo's JSON messages, one to a line. Other lines are passed over.
pub fn read_clippy(input: &str) -> Result<Clippy> {
    let mut result = Clippy::default();
    let mut seen = HashSet::new();
    for line in input.split('\n') {
        if !line.starts_with('{') {
            continue;
        }
        let parsed: Value = serde_json::from_str(line).map_err(|error| error.to_string())?;
        let message = object(Some(&parsed))?;
        let reason = message.get("reason").and_then(Value::as_str);
        if reason == Some("build-finished") {
            result.built = message.get("success") == Some(&Value::Bool(true));
        }
        if reason == Some("compiler-message") {
            read_diagnostic(message, &mut seen, &mut result)?;
        }
    }
    Ok(result)
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

/// `Type::function` around the line at index `first`.
pub fn function_name(source: &[&str], first: usize) -> String {
    let indent = indent_of(source[first]);
    let above = (0..=first).rev().find_map(|i| {
        let found = FN.captures(source[i])?;
        let depth = found[1].chars().count();
        (i == first || depth < indent).then(|| (i, depth, found[2].to_string()))
    });
    let Some((at, depth, name)) = above else {
        // too_many_lines may start at the attributes above the function
        return source[first..]
            .iter()
            .find_map(|line| FN.captures(line))
            .map_or_else(|| "(outside functions)".into(), |f| f[2].to_string());
    };
    for line in source[..at].iter().rev() {
        let Some(owner) = OWNER.captures(line) else {
            continue;
        };
        if owner[1].chars().count() < depth {
            let head = owner[2].split('{').next().unwrap_or_default().trim();
            let head = KEYWORD.replace(head, "");
            let head = head.split(" for ").last().unwrap_or_default();
            let head = head.split(" where ").next().unwrap_or_default();
            let kind = head.split(['<', ':', '(', ' ']).next().unwrap_or_default();
            return format!("{kind}::{name}");
        }
    }
    name
}

/// The sizes of each function that the findings name.
pub fn sizes_of(findings: &[Finding]) -> Result<Sizes<Function>> {
    let mut sources: HashMap<&str, String> = HashMap::new();
    let mut counts: BTreeMap<Function, i64> = BTreeMap::new();
    let mut found: Sizes<Function> = BTreeMap::new();
    for finding in findings {
        if !sources.contains_key(finding.file.as_str()) {
            let text = read_text(&root().join("kindle").join(&finding.file))?;
            sources.insert(&finding.file, text);
        }
        let source = lines(&sources[finding.file.as_str()]);
        let first = finding.line.saturating_sub(1);
        if first >= source.len() {
            return Err(format!("{}: has no line {}", finding.file, finding.line));
        }
        let key = Function {
            krate: finding.krate.clone(),
            lint: finding.lint.to_string(),
            name: function_name(&source, first),
        };
        match SIZE.captures(&finding.message) {
            Some(size) => found.entry(key).or_default().push(whole(&size[1])?),
            // Clippy names no depth, so count the blocks that are too deep
            None => *counts.entry(key).or_default() += 1,
        }
    }
    for (key, count) in counts {
        found.entry(key).or_default().push(count);
    }
    Ok(found)
}

fn label(key: &Function, size: i64) -> String {
    format!("{} {} {size} {}", key.krate, key.lint, key.name)
}

/// The functions over Clippy's limits, from cargo's messages.
pub fn check_clippy(input: &str, shrink: bool) -> Result<Outcome> {
    let clippy = read_clippy(input)?;
    let found = sizes_of(&clippy.findings)?;
    let mut out = Outcome::default();
    let mut said = HashSet::new();
    for error in &clippy.errors {
        if said.insert(error) {
            out.out.push_str(error);
        }
    }
    if !clippy.built {
        out.err = "quality: the build failed, so the sizes were not compared.\n".into();
        out.status = 1;
        return Ok(out);
    }
    // What is said already stays, whatever becomes of the list
    if let Err(error) = compare_sizes(&found, shrink, &mut out) {
        out.fail(&error);
    } else if !clippy.errors.is_empty() {
        out.status = 1;
    }
    Ok(out)
}

/// Holds the sizes against the list, and shrinks it if asked to.
fn compare_sizes(found: &Sizes<Function>, shrink: bool, out: &mut Outcome) -> Result<()> {
    let store = here().join("long-functions.txt");
    let mut allowed: Sizes<Function> = BTreeMap::new();
    for row in read_list(&store, FIELDS)? {
        let [krate, lint, size, name] = <[String; FIELDS]>::try_from(row)
            .map_err(|_| "long-functions.txt: a line is too short".to_string())?;
        let key = Function { krate, lint, name };
        allowed.entry(key).or_default().push(whole(&size)?);
    }
    let (problems, kept) = compare(found, &allowed, label);
    if shrink {
        let rows: Vec<String> = kept
            .iter()
            .flat_map(|(key, sizes)| sizes.iter().map(|&size| label(key, size)))
            .collect();
        write_list(&store, &rows)?;
    }
    finish(out, &problems, "clippy", shrink);
    Ok(())
}

#[cfg(test)]
#[path = "clippy_tests.rs"]
mod tests;
