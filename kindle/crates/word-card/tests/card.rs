//! The card with made-up words and answers, drawn with the real fonts.

use kashkol_services::lookup::{Article as DictionaryArticle, Block, How, Kind, Language};
use kashkol_services::wiki::{self, Article, Error, Match, Search, Summary};
use kashkol_services::{Config, Workers, stats};
use kashkol_word_card::{CardRequest, Context, Meanings, Pending, Source, WordCard};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui::canvas::Canvas;
use ui::data::{Data, Key, Value};
use ui::text::Fonts;
use ui::ui::{Refresh, Retained};
use ui::widgets::{self, Node, ScreenSize};

struct NoData;

impl Data for NoData {
    fn get(&self, _: Key) -> Value<'_> {
        Value::None
    }

    fn set(&mut self, _: Key, _: Value<'_>) {}
}

fn fonts() -> Fonts {
    Fonts::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts")).expect("the fonts")
}

/// An answer given at once, or never; counts what was stopped.
struct Ready<T> {
    answer: RefCell<Option<T>>,
    stopped: Rc<Cell<u32>>,
}

impl<T> Pending<T> for Ready<T> {
    fn try_take(&self) -> Option<T> {
        self.answer.borrow_mut().take()
    }

    fn stop(self: Box<Self>) {
        self.stopped.set(self.stopped.get() + 1);
    }
}

/// Answers as told; `None` never comes.
#[derive(Default)]
struct Made {
    entries: usize,
    all_off: bool,
    search: RefCell<Vec<Option<Result<Search, Error>>>>,
    article_fails: Cell<bool>,
    asked: RefCell<Vec<String>>,
    stopped: Rc<Cell<u32>>,
}

impl Made {
    fn ready<T: 'static>(&self, answer: Option<T>) -> Box<dyn Pending<T>> {
        Box::new(Ready {
            answer: RefCell::new(answer),
            stopped: Rc::clone(&self.stopped),
        })
    }
}

fn entry(n: usize) -> DictionaryArticle {
    let block = Block {
        kind: Kind::Paragraph,
        depth: 0,
        rtl: false,
        spans: Vec::new(),
    };
    DictionaryArticle {
        headword: format!("word {n}"),
        dictionary: format!("Made Up {n}"),
        blocks: vec![block],
    }
}

fn found(titles: &[&str]) -> Result<Search, Error> {
    Ok(Search {
        language: "en".to_owned(),
        matches: titles
            .iter()
            .map(|title| Match {
                title: (*title).to_owned(),
                description: "made up".to_owned(),
            })
            .collect(),
    })
}

impl Source for Made {
    fn lookup(&self, word: String, language: Language) -> Box<dyn Pending<Meanings>> {
        self.asked
            .borrow_mut()
            .push(format!("lookup {word} {language:?}"));
        let entries = (1..=self.entries).map(entry).collect();
        let how = if self.all_off {
            How::AllOff
        } else {
            How::Direct
        };
        self.ready(Some(Meanings { entries, how }))
    }

    fn search(&self, word: String, _: String) -> Box<dyn Pending<Result<Search, Error>>> {
        self.asked.borrow_mut().push(format!("search {word}"));
        let answer = self.search.borrow_mut().remove(0);
        self.ready(answer)
    }

    fn summary(&self, _: String, title: String) -> Box<dyn Pending<Result<Summary, Error>>> {
        self.asked.borrow_mut().push(format!("summary {title}"));
        self.ready(Some(Ok(Summary {
            language: "en".to_owned(),
            title,
            text: "A made-up summary. ".repeat(60),
        })))
    }

    fn article(&self, _: String, title: String) -> Box<dyn Pending<Result<Arc<Article>, Error>>> {
        self.asked.borrow_mut().push(format!("article {title}"));
        if self.article_fails.replace(false) {
            return self.ready(Some(Err(Error::Timeout)));
        }
        let paragraph = wiki::Block::Paragraph("A made-up paragraph of words. ".repeat(20));
        self.ready(Some(Ok(Arc::new(Article {
            language: "en".to_owned(),
            title,
            blocks: vec![paragraph; 200],
        }))))
    }
}

fn open(source: &dyn Source) -> WordCard {
    let context = Context {
        word: "Word".to_owned(),
        language: "en-GB".to_owned(),
    };
    WordCard::open(source, ScreenSize::PW4, context)
}

/// The words the card shows
fn shown(nodes: &[Node]) -> String {
    nodes
        .iter()
        .filter_map(|node| match &node.kind {
            widgets::Kind::Text { text, .. } => Some(text.clone()),
            widgets::Kind::Button { label, .. } => Some(label.clone()),
            widgets::Kind::Strong { label, .. } => Some(label.clone()),
            widgets::Kind::Rich { flat, range, .. } => Some(flat.text[range.clone()].to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Taps the middle of the node that shows `label`
fn tap(card: &mut WordCard, source: &dyn Source, fonts: &mut Fonts, label: &str) -> CardRequest {
    let nodes = card.nodes(fonts);
    let area = nodes
        .iter()
        .find(|node| shown(std::slice::from_ref(node)) == label)
        .unwrap_or_else(|| panic!("no {label} in {}", shown(&nodes)))
        .area;
    card.tap(source, area.x + area.w / 2, area.y + area.h / 2)
}

/// The cross at the top right closes the card, whatever it shows.
fn crossed(card: &mut WordCard, source: &dyn Source, fonts: &mut Fonts) {
    let nodes = card.nodes(fonts);
    let cross = nodes
        .iter()
        .find(|n| {
            matches!(&n.kind, widgets::Kind::Icon(..))
                && n.act.is_some()
                && n.area.y < card.area().y + 200
                && n.area.right() > ScreenSize::PW4.width - 40
        })
        .expect("a cross")
        .area;
    assert!(cross.w >= 100 && cross.h >= 100, "{cross:?}");
    let request = card.tap(source, cross.x + cross.w / 2, cross.y + cross.h / 2);
    assert_eq!(request, CardRequest::Close);
}

#[test]
fn without_wikipedia_there_is_no_tab_and_all_off_is_said() {
    let mut fonts = fonts();
    for (all_off, line) in [
        (false, "No meaning found"),
        (true, "All dictionaries are off"),
    ] {
        let source = Made {
            all_off,
            ..Made::default()
        };
        let mut card = open(&source);
        assert!(card.poll(&source));
        let with = shown(&card.nodes(&mut fonts));
        assert!(
            with.contains(line) && with.contains("Search Wikipedia"),
            "{with}"
        );
        card.without_wikipedia();
        let without = shown(&card.nodes(&mut fonts));
        assert!(without.contains(line), "{without}");
        assert!(!without.contains("Wikipedia"), "{without}");
    }
}

#[test]
fn dictionaries_are_paged_and_nothing_is_asked_of_wikipedia() {
    let source = Made {
        entries: 2,
        ..Made::default()
    };
    let mut fonts = fonts();
    let mut card = open(&source);
    assert!(shown(&card.nodes(&mut fonts)).contains("Looking up Word…"));
    crossed(&mut card, &source, &mut fonts);
    assert!(card.poll(&source));
    assert!(!card.poll(&source));
    let first = shown(&card.nodes(&mut fonts));
    for wanted in ["word 1", "Made Up 1", "1/2"] {
        assert!(first.contains(wanted), "{first}");
    }
    // The right arrow is the last thing to tap
    let next = card.nodes(&mut fonts).last().unwrap().area;
    assert_eq!(
        card.tap(&source, next.x + 5, next.y + 5),
        CardRequest::Redraw
    );
    assert!(shown(&card.nodes(&mut fonts)).contains("Made Up 2"));
    assert_eq!(card.tap(&source, 500, 100), CardRequest::Close);
    assert_eq!(*source.asked.borrow(), ["lookup Word English"]);
}

#[test]
fn wikipedia_offline_then_matches_summary_and_article() {
    let source = Made::default();
    let mut fonts = fonts();
    source.search.borrow_mut().extend([
        Some(Err(Error::NoInternet)),
        Some(found(&["Wording", "Wordsmith"])),
    ]);
    let mut card = open(&source);
    card.poll(&source);
    assert!(shown(&card.nodes(&mut fonts)).contains("No meaning found"));
    crossed(&mut card, &source, &mut fonts);
    assert_eq!(source.asked.borrow().len(), 1);

    tap(&mut card, &source, &mut fonts, "Search Wikipedia");
    card.poll(&source);
    let request = tap(&mut card, &source, &mut fonts, "Turn on Wi-Fi");
    assert_eq!(request, CardRequest::TurnOnWifi);
    card.wifi_on();
    assert_eq!(
        source.asked.borrow().len(),
        2,
        "Wi-Fi alone searches nothing"
    );
    tap(&mut card, &source, &mut fonts, "Search Wikipedia");
    card.poll(&source);
    tap(&mut card, &source, &mut fonts, "Wordsmith");
    card.poll(&source);
    assert!(shown(&card.nodes(&mut fonts)).contains("A made-up summary."));
    let small = card.area();
    // The summary is longer than the card
    assert_eq!(card.swipe(true), CardRequest::Redraw);
    card.nodes(&mut fonts);
    assert_eq!(card.swipe(false), CardRequest::Redraw);

    source.article_fails.set(true);
    tap(&mut card, &source, &mut fonts, "Read more");
    card.poll(&source);
    tap(&mut card, &source, &mut fonts, "Try again");
    card.poll(&source);
    assert_eq!(card.area().h, ScreenSize::PW4.height);
    assert!(shown(&card.nodes(&mut fonts)).contains("CC BY-SA"));
    crossed(&mut card, &source, &mut fonts);
    assert_eq!(card.swipe(true), CardRequest::Redraw);
    assert!(shown(&card.nodes(&mut fonts)).contains("made-up paragraph"));
    assert_eq!(card.back(), CardRequest::Redraw);
    assert_eq!(card.area(), small);
    assert!(shown(&card.nodes(&mut fonts)).contains("A made-up summary."));
}

#[test]
fn an_exact_match_goes_straight_to_its_summary() {
    let source = Made::default();
    source
        .search
        .borrow_mut()
        .push(Some(found(&["word", "Wording"])));
    let mut fonts = fonts();
    let mut card = open(&source);
    tap(&mut card, &source, &mut fonts, "Wikipedia");
    card.poll(&source);
    card.poll(&source);
    assert_eq!(source.asked.borrow().last().unwrap(), "summary word");
}

#[test]
fn what_is_on_its_way_is_stopped_on_another_tab_and_on_drop() {
    let source = Made::default();
    source.search.borrow_mut().extend([None, None]);
    let mut fonts = fonts();
    let mut card = open(&source);
    card.poll(&source);
    tap(&mut card, &source, &mut fonts, "Wikipedia");
    tap(&mut card, &source, &mut fonts, "Dictionary");
    assert_eq!(source.stopped.get(), 1);
    tap(&mut card, &source, &mut fonts, "Wikipedia");
    drop(card);
    assert_eq!(source.stopped.get(), 2);
}

/// A dictionary of one word, in StarDict's files
fn made_up_dictionary(folder: &Path) {
    let folder = folder.join("made-up");
    fs::create_dir_all(&folder).unwrap();
    let meaning = "a word that was <b>made up</b>";
    let mut index = b"glimmet\0".to_vec();
    index.extend(0u32.to_be_bytes());
    index.extend(u32::try_from(meaning.len()).unwrap().to_be_bytes());
    let about = format!(
        "StarDict's dict ifo file\nversion=2.4.2\nwordcount=1\nidxfilesize={}\n\
         bookname=Made Up English\nsametypesequence=h\n",
        index.len()
    );
    fs::write(folder.join("made-up.ifo"), about).unwrap();
    fs::write(folder.join("made-up.idx"), index).unwrap();
    fs::write(folder.join("made-up.dict"), meaning).unwrap();
}

#[test]
fn a_real_lookup_is_drawn_inside_the_card() {
    let dir = tempfile::tempdir().unwrap();
    made_up_dictionary(&dir.path().join("dict"));
    let workers = Workers::new(Config {
        dictionaries: dir.path().join("dict"),
        statistics: dir.path().join("statistics.sqlite3"),
        statistics_settings: stats::Settings::default(),
        data: dir.path().join("data"),
        app_version: "1".to_owned(),
        subject_overrides: Vec::new(),
        covers: Arc::new(|_, _, _, _| {}),
        wake: Arc::new(|| {}),
    });
    let mut fonts = fonts();
    let context = Context {
        word: "glimmet,".to_owned(),
        language: "en".to_owned(),
    };
    let mut card = WordCard::open(&workers, ScreenSize::PW4, context);
    let start = Instant::now();
    while !card.poll(&workers) {
        assert!(start.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(5));
    }
    let nodes = card.nodes(&mut fonts);
    let text = shown(&nodes);
    for wanted in ["glimmet", "made up", "Made Up English"] {
        assert!(text.contains(wanted), "{text}");
    }

    let screen_size = ScreenSize::PW4;
    let mut canvas = Canvas::new(screen_size.width as u32, screen_size.height as u32);
    let damage = Retained::default().render(
        screen_size,
        &mut canvas,
        &mut fonts,
        &NoData,
        nodes,
        Refresh::Normal,
    );
    let area = card.area();
    assert_eq!((area.y, area.h), (697, 751));
    assert!(!damage.is_empty());
    for part in damage {
        assert_eq!(part.area.intersect(area), part.area);
    }
}
