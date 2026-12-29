//! Which dictionaries the reader has switched on, and the order they are
//! listed and asked in.
//!
//! The settings file has a switch for each of three languages. The first
//! dictionary found of a language uses it; every dictionary switched off is
//! also named, so that a new one does not take over another's switch.

use crate::Language;

/// The reader's choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub english: bool,
    pub urdu: bool,
    pub bangla: bool,
    /// The names of those switched off.
    pub off: Vec<String>,
    /// Whether a word not found is tried in its base form.
    pub base_forms: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            english: true,
            urdu: true,
            bangla: true,
            off: Vec::new(),
            base_forms: true,
        }
    }
}

/// One dictionary as the settings page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub language: Language,
    pub on: bool,
}

/// English, Urdu, Bangla and then the others.
fn rank(language: Language) -> Option<usize> {
    let order = [
        Language::English,
        Language::Urdu,
        Language::Bangla,
        Language::Other,
    ];
    order.iter().position(|&l| l == language)
}

/// Whether `name` is the first of its language, which the language's switch
/// stands for.
fn first(names: &[String], name: &str) -> bool {
    let language = Language::of_dictionary(name);
    names
        .iter()
        .find(|n| Language::of_dictionary(n) == language)
        .is_some_and(|n| n == name)
}

impl Choice {
    fn language_switch(&mut self, language: Language) -> Option<&mut bool> {
        match language {
            Language::English => Some(&mut self.english),
            Language::Urdu => Some(&mut self.urdu),
            Language::Bangla => Some(&mut self.bangla),
            Language::Other => None,
        }
    }

    fn on(&self, names: &[String], name: &str) -> bool {
        let language = match Language::of_dictionary(name) {
            Language::English => self.english,
            Language::Urdu => self.urdu,
            Language::Bangla => self.bangla,
            Language::Other => true,
        };
        !self.off.iter().any(|n| n == name) && (language || !first(names, name))
    }

    /// Switches one of `names`, the dictionaries found.
    pub fn switch(&mut self, names: &[String], name: &str, on: bool) {
        self.off.retain(|n| n != name);
        if !on {
            self.off.push(name.to_owned());
        }
        if first(names, name)
            && let Some(switch) = self.language_switch(Language::of_dictionary(name))
        {
            *switch = on;
        }
    }
}

/// The dictionaries found, as the page lists them.
pub fn listed(names: &[String], choice: &Choice) -> Vec<Listed> {
    let mut all: Vec<Listed> = names
        .iter()
        .map(|name| Listed {
            name: name.clone(),
            language: Language::of_dictionary(name),
            on: choice.on(names, name),
        })
        .collect();
    all.sort_by_key(|l| rank(l.language));
    all
}

/// The places in `names` of those to ask: the book language's first, then as
/// the page lists them.
pub(crate) fn order(names: &[String], choice: &Choice, book: Language) -> Vec<usize> {
    let mut order: Vec<usize> = (0..names.len())
        .filter(|&at| choice.on(names, &names[at]))
        .collect();
    order.sort_by_key(|&at| {
        let language = Language::of_dictionary(&names[at]);
        (language != book, rank(language))
    });
    order
}
