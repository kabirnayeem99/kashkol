//! Lookups in small dictionaries made here.

use std::fs;
use std::path::{Path, PathBuf};

use kashkol_lookup::{
    Article, Cancel, Cancelled, Choice, Dictionaries, How, Language, LookupResult, listed,
};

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
) -> (LookupResult, Vec<Article>) {
    let mut articles = Vec::new();
    let result = dictionaries
        .lookup(word, language, close, &Cancel::default(), |e| {
            articles.push(e)
        })
        .unwrap();
    (result, articles)
}

fn headwords(articles: &[Article]) -> Vec<(&str, &str)> {
    articles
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

    let (result, found) = look(&mut all, "“Running,”", Language::Urdu, false);
    assert_eq!((result.word.as_str(), result.how), ("Running", How::Direct));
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

    let (result, found) = look(&mut all, "تکتے۔", Language::Urdu, false);
    assert_eq!(result.how, How::BaseForm("تکنا".into()));
    assert_eq!(found.len(), 2);

    let (result, found) = look(&mut all, "zebar", Language::English, false);
    assert_eq!((result.how, found.len()), (How::Nothing, 0));
    let (result, found) = look(&mut all, "zebar", Language::English, true);
    assert_eq!(result.how, How::Close);
    assert_eq!(headwords(&found), [("English", "zebra")]);
    let (result, _) = look(&mut all, "?!", Language::English, true);
    assert_eq!(result.how, How::Nothing);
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

fn names_of(dictionaries: &mut Dictionaries, language: Language) -> Vec<String> {
    let (_, found) = look(dictionaries, "run", language, false);
    found.iter().map(|e| e.dictionary.clone()).collect()
}

fn dictionaries(name: &str) -> Folder {
    let folder = Folder::new(name);
    folder.add("a", "Wiktionary Bengali-English", &["run", "تکنا"]);
    folder.add("b", "Urdu-English", &["run", "تکنا"]);
    folder.add("c", "English", &["run", "zebra"]);
    folder.add("d", "Oxford English", &["run"]);
    folder.add("e", "Medical terms", &["run"]);
    folder
}

#[test]
fn the_book_language_comes_first_and_then_the_order_of_the_page() {
    let folder = dictionaries("page-order");
    let mut all = Dictionaries::new(folder.path());
    let page: Vec<String> = listed(&all.names(), &Choice::default())
        .into_iter()
        .map(|l| l.name)
        .collect();
    let bengali = "Wiktionary Bengali-English";
    let wanted = [
        "English",
        "Oxford English",
        "Urdu-English",
        bengali,
        "Medical terms",
    ];
    assert_eq!(page, wanted);
    assert_eq!(
        names_of(&mut all, Language::Other),
        [
            "Medical terms",
            "English",
            "Oxford English",
            "Urdu-English",
            bengali
        ]
    );
    assert_eq!(
        names_of(&mut all, Language::Bangla)[..2],
        [bengali, "English"]
    );
}

#[test]
fn what_is_off_is_not_asked_and_not_opened() {
    let folder = dictionaries("off");
    let mut all = Dictionaries::new(folder.path());
    let names = all.names();
    let mut choice = Choice::default();
    // The first of a language has the settings file's own switch.
    choice.switch(&names, "English", false);
    assert!(!choice.english && choice.urdu && choice.bangla);
    choice.switch(&names, "Medical terms", false);
    assert!(!choice.english && choice.off.contains(&"Medical terms".to_owned()));
    // Damaged: opening it would be noticed.
    fs::write(folder.path().join("c.idx"), b"x").unwrap();
    all.choose(choice.clone());
    let asked = names_of(&mut all, Language::English);
    assert_eq!(
        asked,
        [
            "Oxford English",
            "Urdu-English",
            "Wiktionary Bengali-English"
        ]
    );
    assert!(all.problems().is_empty());
    let on: Vec<bool> = listed(&names, &choice).iter().map(|l| l.on).collect();
    assert_eq!(on, [false, true, true, true, false]);
    choice.switch(&names, "English", true);
    assert!(choice.english && !choice.off.contains(&"English".to_owned()));
}

#[test]
fn a_new_dictionary_before_the_first_takes_nothing_over() {
    let names = |list: &[&str]| -> Vec<String> { list.iter().map(|&n| n.to_owned()).collect() };
    let mut choice = Choice::default();
    choice.switch(&names(&["English"]), "English", false);
    let grown = names(&["A new English", "English"]);
    let old = &listed(&grown, &choice)[1];
    assert_eq!((old.name.as_str(), old.on), ("English", false));
}

#[test]
fn all_off_is_said_and_base_forms_can_be_off() {
    let folder = dictionaries("all-off");
    let mut all = Dictionaries::new(folder.path());
    let names = all.names();
    let mut choice = Choice {
        base_forms: false,
        ..Choice::default()
    };
    all.choose(choice.clone());
    // Another case still finds the word; an ending or an Urdu form does not.
    assert_eq!(
        look(&mut all, "Zebra", Language::English, false).0.how,
        How::Direct
    );
    assert_eq!(
        look(&mut all, "zebras", Language::English, false).0.how,
        How::Nothing
    );
    assert_eq!(
        look(&mut all, "تکتے", Language::Urdu, false).0.how,
        How::Nothing
    );
    all.choose(Choice::default());
    assert_eq!(
        look(&mut all, "zebras", Language::English, false).0.how,
        How::Direct
    );

    for name in &names {
        choice.switch(&names, name, false);
    }
    all.choose(choice);
    let (result, found) = look(&mut all, "run", Language::English, true);
    assert_eq!((result.how, found.len()), (How::AllOff, 0));
}
