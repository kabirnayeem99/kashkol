//! Lookups in small dictionaries made here.

use std::fs;
use std::path::{Path, PathBuf};

use kashkol_lookup::{Cancel, Cancelled, Dictionaries, Entry, How, Language, Outcome};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("lookup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Writes a dictionary; the words must be in StarDict's order.
    fn add(&self, file: &str, name: &str, words: &[&str]) {
        let (mut idx, mut data) = (Vec::new(), Vec::new());
        for word in words {
            let article = format!("<b>{word}</b><br>in {name}");
            idx.extend_from_slice(word.as_bytes());
            idx.push(0);
            idx.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
            idx.extend_from_slice(&u32::try_from(article.len()).unwrap().to_be_bytes());
            data.extend_from_slice(article.as_bytes());
        }
        let ifo = format!(
            "StarDict's dict ifo file\nversion=2.4.2\nbookname={name}\nwordcount={}\n\
             idxfilesize={}\nsametypesequence=h\n",
            words.len(),
            idx.len()
        );
        let path = |extension: &str| self.0.join(file).with_extension(extension);
        fs::write(path("ifo"), ifo).unwrap();
        fs::write(path("idx"), idx).unwrap();
        fs::write(path("dict"), data).unwrap();
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn look(
    dictionaries: &mut Dictionaries,
    word: &str,
    language: Language,
    close: bool,
) -> (Outcome, Vec<Entry>) {
    let mut entries = Vec::new();
    let outcome = dictionaries
        .lookup(word, language, close, &Cancel::default(), |e| {
            entries.push(e)
        })
        .unwrap();
    (outcome, entries)
}

fn headwords(entries: &[Entry]) -> Vec<(&str, &str)> {
    entries
        .iter()
        .map(|e| (e.dictionary.as_str(), e.headword.as_str()))
        .collect()
}

#[test]
fn order_base_forms_and_close_words() {
    let folder = Folder::new("order");
    folder.add("a", "English", &["run", "zebra", "تکنا"]);
    folder.add("b", "Urdu-English", &["run", "تکنا"]);
    let mut all = Dictionaries::new(folder.path());

    let (outcome, found) = look(&mut all, "“Running,”", Language::Urdu, false);
    assert_eq!(
        (outcome.word.as_str(), outcome.how),
        ("Running", How::Direct)
    );
    assert_eq!(
        headwords(&found),
        [("Urdu-English", "run"), ("English", "run")]
    );
    let (_, found) = look(&mut all, "run", Language::English, false);
    assert_eq!(
        headwords(&found),
        [("English", "run"), ("Urdu-English", "run")]
    );
    assert_eq!(found[0].blocks.len(), 2);

    let (outcome, found) = look(&mut all, "تکتے۔", Language::Urdu, false);
    assert_eq!(outcome.how, How::BaseForm("تکنا".into()));
    assert_eq!(found.len(), 2);

    let (outcome, found) = look(&mut all, "zebar", Language::English, false);
    assert_eq!((outcome.how, found.len()), (How::Nothing, 0));
    let (outcome, found) = look(&mut all, "zebar", Language::English, true);
    assert_eq!(outcome.how, How::Close);
    assert_eq!(headwords(&found), [("English", "zebra")]);
    let (outcome, _) = look(&mut all, "?!", Language::English, true);
    assert_eq!(outcome.how, How::Nothing);
    assert!(all.problems().is_empty());
}

#[test]
fn cancel_close_and_reopen() {
    let folder = Folder::new("cancel");
    folder.add("a", "English", &["run", "zebra"]);
    let mut all = Dictionaries::new(folder.path());
    let cancel = Cancel::default();
    cancel.cancel();
    let refused = all.lookup("run", Language::English, true, &cancel, |_| {
        panic!("cancelled")
    });
    assert_eq!(refused, Err(Cancelled));
    // Cancelling says nothing about the dictionaries.
    assert_eq!(look(&mut all, "run", Language::English, false).1.len(), 1);
    assert!(!all.release_if_idle(std::time::Duration::from_secs(60)));
    assert!(all.release_if_idle(std::time::Duration::ZERO));

    // Nothing is held: a changed dictionary is read anew.
    folder.add("a", "Changed", &["run", "walk", "zebra"]);
    let mut all = std::thread::spawn(move || {
        let (_, found) = look(&mut all, "walk", Language::English, false);
        assert_eq!(found[0].blocks[1].spans[0].text, "in Changed");
        all
    })
    .join()
    .unwrap();
    assert!(all.problems().is_empty());
}

#[test]
fn a_damaged_dictionary_leaves_the_others() {
    let folder = Folder::new("damaged");
    folder.add("a", "English", &["run"]);
    folder.add("b", "Other", &["run"]);
    fs::write(folder.path().join("b.idx"), b"short").unwrap();
    let mut all = Dictionaries::new(folder.path());
    assert_eq!(all.names().len(), 2);
    assert_eq!(look(&mut all, "run", Language::English, false).1.len(), 1);
    assert_eq!(all.problems().len(), 1);
}

#[test]
fn nothing_is_read_before_the_first_lookup() {
    let folder = Folder::new("lazy");
    let mut all = Dictionaries::new(folder.path());
    // Added after the object was made, and after a release.
    folder.add("a", "English", &["run"]);
    assert_eq!(look(&mut all, "run", Language::English, false).1.len(), 1);
    folder.add("b", "Other", &["run"]);
    assert_eq!(look(&mut all, "run", Language::English, false).1.len(), 1);
    all.release();
    assert_eq!(look(&mut all, "run", Language::English, false).1.len(), 2);
}
