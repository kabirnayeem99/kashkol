//! The credits' list of Rust libraries and their licence texts are written from
//! what Cargo says the program links, and this fails when they are out of date.
//! `KASHKOL_BLESS=1` writes them again, and the groups of docs/acknowledgements.md
//! from the credits page's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_owned()
}

/// Name and version to licence, of every library from outside in the program.
fn linked() -> BTreeMap<(String, String), String> {
    let out = Command::new(env!("CARGO"))
        .current_dir(here())
        .args(["tree", "--offline", "--locked", "-p", "kashkol"])
        .args([
            "--target",
            "armv7-unknown-linux-musleabihf",
            "-e",
            "normal,no-proc-macro",
        ])
        .args(["--prefix", "none", "-f", "{p}|{l}"])
        .output()
        .expect("cargo tree");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .filter_map(|line| {
            let (package, licence) = line.split_once('|')?;
            // Ours have their folder after the version.
            if package.contains(std::path::MAIN_SEPARATOR) {
                return None;
            }
            let mut words = package.split(' ');
            let name = words.next()?.to_owned();
            let version = words.next()?.trim_start_matches('v').to_owned();
            let licence = licence.trim_end_matches(" (*)").to_owned();
            Some(((name, version), licence))
        })
        .collect()
}

/// Where Cargo keeps the sources of that library.
fn source(name: &str, version: &str) -> PathBuf {
    let home = std::env::var_os("CARGO_HOME").map_or_else(
        || PathBuf::from(std::env::var_os("HOME").expect("a home")).join(".cargo"),
        PathBuf::from,
    );
    let folder = format!("{name}-{version}");
    std::fs::read_dir(home.join("registry/src"))
        .expect("Cargo's sources")
        .flatten()
        .map(|registry| registry.path().join(&folder))
        .find(|path| path.is_dir())
        .unwrap_or_else(|| panic!("no sources of {folder}"))
}

/// The first sentence of the library's own description.
fn description(folder: &Path) -> String {
    let manifest = std::fs::read_to_string(folder.join("Cargo.toml")).expect("a manifest");
    let Some(at) = manifest.find("\ndescription = ") else {
        return String::new();
    };
    let rest = &manifest[at + "\ndescription = ".len()..];
    let text = match rest.strip_prefix("\"\"\"") {
        Some(long) => long.split("\"\"\"").next().unwrap_or_default(),
        None => rest.lines().next().unwrap_or_default().trim_matches('"'),
    };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = text.split(". ").next().unwrap_or_default();
    first.trim_end_matches('.').replace('\\', "")
}

/// Every licence file the library ships, one after the other.
fn licence_text(folder: &Path) -> String {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .expect("sources")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let name = name.to_ascii_uppercase();
            p.is_file()
                && ["LICENSE", "LICENCE", "COPYING", "UNLICENSE", "COPYRIGHT"]
                    .iter()
                    .any(|w| name.starts_with(w))
        })
        .collect();
    files.sort();
    let texts = files.iter().map(|f| {
        std::fs::read_to_string(f)
            .expect("a licence")
            .replace("\r\n", "\n")
    });
    texts.collect::<Vec<_>>().join("\n\n")
}

#[test]
fn the_rust_libraries_are_those_linked() {
    let mut list = String::from(
        "// Written by tests/credits.rs from Cargo's record; do not edit.\n\
         pub const RUST: &[Entry] = &[\n",
    );
    let mut texts = BTreeMap::new();
    for ((name, version), licence) in linked() {
        let folder = source(&name, &version);
        let text = licence_text(&folder);
        let file = if text.is_empty() {
            String::new()
        } else {
            format!("rust-{name}-{version}.txt")
        };
        if !text.is_empty() {
            texts.insert(file.clone(), text);
        }
        list += &format!(
            "    entry(\n        {name:?},\n        {:?},\n        {licence:?},\n        {file:?},\n    ),\n",
            description(&folder)
        );
    }
    list += "];\n";
    let rust = here().join("src/credits_rust.rs");
    let folder = here().join("licences/rust");
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        std::fs::write(&rust, &list).expect("the list");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        for (file, text) in &texts {
            std::fs::write(folder.join(file), text).expect("a text");
        }
        return;
    }
    let kept = std::fs::read_to_string(&rust).expect("the list");
    assert!(
        kept == list,
        "the program's libraries changed: run with KASHKOL_BLESS=1"
    );
    let there: BTreeSet<String> = std::fs::read_dir(&folder)
        .expect("the texts")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(there, texts.keys().cloned().collect());
}

#[test]
fn every_text_the_page_opens_is_in_the_package() {
    let kindle = here().join("../..");
    let list = std::fs::read_to_string(here().join("licences/package.txt")).expect("the list");
    let mut packed = BTreeSet::new();
    for line in list.lines().filter(|l| !l.starts_with('#')) {
        let (name, from) = line.split_once(' ').expect("two words");
        packed.insert(name.to_owned());
        // MuPDF's sources are fetched, not kept.
        if !from.starts_with("crates/mupdf/source/") {
            assert!(kindle.join(from).is_file(), "{from}");
        }
    }
    let mut i = 0;
    while let Some(entry) = ui::credits::get(i) {
        i += 1;
        let file = entry.file;
        assert!(
            file.is_empty()
                || packed.contains(file)
                || here().join("licences/rust").join(file).is_file(),
            "{}: {file}",
            entry.name
        );
    }
    // What vendor/readme.md says about crengine, word for word.
    let read = |p: &str| std::fs::read_to_string(kindle.join(p)).expect(p);
    let said = read("crates/ui/licences/crengine.txt");
    assert!(read("../vendor/readme.md").contains(said.trim()));
}

/// The file's lines are the credits page's, as links.
#[test]
fn the_acknowledgements_are_the_credits() {
    let named = |e: &ui::credits::Entry| {
        if e.url.is_empty() {
            e.name.to_owned()
        } else {
            // The list of libraries is a file of the repository itself, seen from `docs`.
            let url = e
                .url
                .replace("https://github.com/kabirnayeem99/kashkol/blob/main/", "../");
            format!("[{}]({url})", e.name)
        }
    };
    let first = &ui::credits::KOREADER;
    let mut wanted = format!(
        "# Acknowledgements\n\n**{}**: {}\n",
        named(first),
        first.line
    );
    for (heading, entries) in ui::credits::GROUPS {
        wanted += &format!("\n## {heading}\n\n");
        for entry in entries {
            wanted += &format!("- {}: {}\n", named(entry), entry.line);
        }
    }
    let path = here().join("../../../docs/acknowledgements.md");
    let kept = std::fs::read_to_string(&path).expect("the file");
    let at = kept
        .find("\n## Code from other projects")
        .expect("the code");
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        std::fs::write(&path, wanted + &kept[at..]).expect("written");
        return;
    }
    assert!(kept[..at] == wanted, "run with KASHKOL_BLESS=1");
    // A licence asks for this sentence.
    assert!(kept.contains("based in part on the work of the Independent JPEG Group"));
}
