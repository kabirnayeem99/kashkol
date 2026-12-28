//! The card for a selected word, with a Dictionary and a Wikipedia tab.
//!
//! The app drives it from its event loop:
//!
//! - [`Card::open`] starts the dictionary lookup. Nothing goes on the network.
//! - [`Card::nodes`] is what to draw; the first node fills [`Card::area`] in
//!   white.
//! - [`Card::tap`] and [`Card::swipe`] say what the app has to do.
//! - [`Card::poll`], after a wake or in idle time, says whether to draw again.
//! - Dropping the card stops what is running and returns once it has ended.
//!
//! Wikipedia is asked only after a tap.

mod source;
mod text;

pub use source::{Meanings, Pending, Source};

use kashkol_services::lookup::Language;
use kashkol_services::wiki::{Article, Error, Match, Search, Summary};
use source::Job;
use std::sync::Arc;
use ui::canvas::{BLACK, PALE, Rect, WHITE};
use ui::data::Action;
use ui::icons::{self, Icon};
use ui::rich::{self, Paragraph};
use ui::text::Fonts;
use ui::widgets::{Act, Kind, Look, Node, Row};

/// The height of the card in the design's measure, and of its parts.
pub const HEIGHT: i32 = 751;
const BORDER: i32 = 4;
const TABS: i32 = 112;
const FOOT: i32 = 120;
/// Where an article's text begins under its title.
const ARTICLE_TOP: i32 = 292;
/// The height left for the status bar above an article.
const STATUS: i32 = 80;

/// What was selected.
pub struct Context {
    pub word: String,
    /// The book's language tag, such as `en-GB`; may be empty.
    pub language: String,
}

/// What a tap or swipe led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// Draw [`Card::nodes`] again. [`Card::area`] may have changed.
    Redraw,
    Close,
    /// Turn Wi-Fi on, then call [`Card::wifi_on`].
    TurnOnWifi,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dictionary,
    Wikipedia,
}

enum Dictionary {
    Looking(Job<Meanings>),
    Found { meanings: Meanings, at: usize },
    Nothing,
}

/// What was last asked of Wikipedia, to ask again.
#[derive(Clone)]
enum Request {
    Search,
    Summary {
        language: String,
        title: String,
    },
    /// Of the page summarised, which is returned to
    Article(Summary),
}

enum Wikipedia {
    NotAsked,
    WifiOn,
    Offline,
    Searching(Job<Result<Search, Error>>),
    Matches(Search),
    Fetching(Job<Result<Summary, Error>>),
    Summary(Summary),
    /// The summary is kept, to come back to.
    Loading(Job<Result<Arc<Article>, Error>>, Summary),
    Article(Arc<Article>, Summary),
    Nothing,
    Failed(Error, Request),
}

/// Which node was tapped; carried as the number of an [`Action::OpenFound`].
mod tapped {
    pub const DICTIONARY: usize = 0;
    pub const WIKIPEDIA: usize = 1;
    pub const PREVIOUS: usize = 2;
    pub const NEXT: usize = 3;
    pub const SEARCH: usize = 4;
    pub const WIFI: usize = 5;
    pub const READ_MORE: usize = 6;
    pub const AGAIN: usize = 7;
    /// The cross: the card and all under it are done with.
    pub const CLOSE: usize = 8;
    /// The first of the matches.
    pub const MATCH: usize = 10;
}

fn does(tapped: usize) -> Act {
    Act::Do(Action::OpenFound(tapped))
}

/// The long text on the card and how far it is scrolled.
#[derive(Default)]
struct Scrolled {
    paragraphs: Vec<Paragraph>,
    counts: Vec<u16>,
    top: usize,
}

pub struct Card {
    word: String,
    language: String,
    tab: Tab,
    dictionary: Dictionary,
    wikipedia: Wikipedia,
    text: Scrolled,
    /// As last returned by `nodes`, for taps.
    nodes: Vec<Node>,
    look: Look,
}

/// A centred line of words.
fn words(area: Rect, text: &str, px: i32, bold: bool) -> Node {
    let kind = Kind::Text {
        text: text.to_owned(),
        px,
        bold,
        centred: true,
        lines: 2,
    };
    Node::new(area, kind)
}

fn button(area: Rect, label: &str, filled: bool, tapped: usize) -> Node {
    let kind = Kind::Button {
        label: label.to_owned(),
        filled,
        icon: None,
    };
    Node::new(area, kind).act(does(tapped))
}

fn icon(area: Rect, icon: &'static icons::Shape, side: i32) -> Node {
    Node::new(area, Kind::Icon(Icon(icon), side))
}

/// The cross at the top right, with `side` pixels to touch.
fn cross(look: Look, right: i32, y: i32, side: i32) -> Node {
    let area = Rect::new(right - side, y, side, side);
    icon(area, &icons::CLOSE, look.s(56)).act(does(tapped::CLOSE))
}

fn language_name(code: &str) -> &str {
    match code {
        "en" => "English",
        "bn" => "বাংলা",
        "ur" => "اردو",
        other => other,
    }
}

impl Card {
    /// Opens on the Dictionary tab and starts the lookup.
    pub fn open(source: &dyn Source, look: Look, context: Context) -> Self {
        let language = Language::from_tag(&context.language);
        let job = Job::new(source.lookup(context.word.clone(), language));
        Self {
            word: context.word,
            language: context.language,
            tab: Tab::Dictionary,
            dictionary: Dictionary::Looking(job),
            wikipedia: Wikipedia::NotAsked,
            text: Scrolled::default(),
            nodes: Vec::new(),
            look,
        }
    }

    /// What the card covers: the bottom of the screen, or all of it while an
    /// article is read.
    pub fn area(&self) -> Rect {
        let look = self.look;
        if self.reading() {
            return Rect::new(0, 0, look.width, look.height);
        }
        let high = look.s(HEIGHT).min(look.height);
        Rect::new(0, look.height - high, look.width, high)
    }

    /// Back to the dictionary, as its tab does.
    pub fn dictionary(&mut self, source: &dyn Source) -> Outcome {
        self.act(source, tapped::DICTIONARY)
    }

    /// Whether an article covers the screen.
    pub fn reading(&self) -> bool {
        self.tab == Tab::Wikipedia && matches!(self.wikipedia, Wikipedia::Article(..))
    }

    /// Takes what has arrived; `true` if the card looks different now.
    pub fn poll(&mut self, source: &dyn Source) -> bool {
        let mut changed = false;
        if let Dictionary::Looking(job) = &mut self.dictionary
            && let Some(meanings) = job.try_take()
        {
            self.dictionary = if meanings.entries.is_empty() {
                Dictionary::Nothing
            } else {
                Dictionary::Found { meanings, at: 0 }
            };
            if self.tab == Tab::Dictionary {
                self.show();
                changed = true;
            }
        }
        if let Some(next) = self.answered(source) {
            self.wikipedia = next;
            self.show();
            changed = true;
        }
        changed
    }

    /// The next state of the Wikipedia tab, if an answer has come.
    fn answered(&mut self, source: &dyn Source) -> Option<Wikipedia> {
        let failed = |error, request| match error {
            Error::NoInternet => Wikipedia::Offline,
            Error::NotFound => Wikipedia::Nothing,
            error => Wikipedia::Failed(error, request),
        };
        Some(match &mut self.wikipedia {
            Wikipedia::Searching(job) => match job.try_take()? {
                Ok(search) => {
                    let exact = |m: &Match| m.title.to_lowercase() == self.word.to_lowercase();
                    match search.matches.first() {
                        Some(first) if search.matches.len() == 1 || exact(first) => {
                            let request = Request::Summary {
                                language: search.language.clone(),
                                title: first.title.clone(),
                            };
                            self.ask(source, request)
                        }
                        Some(_) => Wikipedia::Matches(search),
                        None => Wikipedia::Nothing,
                    }
                }
                Err(error) => failed(error, Request::Search),
            },
            Wikipedia::Fetching(job) => match job.try_take()? {
                Ok(summary) => Wikipedia::Summary(summary),
                // The search again, as its matches are gone
                Err(error) => failed(error, Request::Search),
            },
            Wikipedia::Loading(job, summary) => match job.try_take()? {
                Ok(article) => Wikipedia::Article(article, summary.clone()),
                Err(error) => failed(error, Request::Article(summary.clone())),
            },
            _ => return None,
        })
    }

    fn ask(&self, source: &dyn Source, request: Request) -> Wikipedia {
        match request {
            Request::Search => Wikipedia::Searching(Job::new(
                source.search(self.word.clone(), self.language.clone()),
            )),
            Request::Summary { language, title } => {
                Wikipedia::Fetching(Job::new(source.summary(language, title)))
            }
            Request::Article(summary) => {
                let job = source.article(summary.language.clone(), summary.title.clone());
                Wikipedia::Loading(Job::new(job), summary)
            }
        }
    }

    /// The text to scroll for what is shown now, from its start.
    fn show(&mut self) {
        let paragraphs = match (self.tab, &self.dictionary, &self.wikipedia) {
            (Tab::Dictionary, Dictionary::Found { meanings, at }, _) => meanings
                .entries
                .get(*at)
                .map_or_else(Vec::new, |e| text::entry(e, meanings, &self.word)),
            (Tab::Wikipedia, _, Wikipedia::Summary(summary)) => {
                let mut all = vec![text::line(rich::Sort::Heading, &summary.title, 0)];
                all.extend(rich::plain(&summary.text));
                all
            }
            (Tab::Wikipedia, _, Wikipedia::Article(article, _)) => text::article(article),
            _ => Vec::new(),
        };
        self.text = Scrolled {
            paragraphs,
            ..Scrolled::default()
        };
        // Taps must not reach what is no longer there
        self.nodes.clear();
    }

    /// Wi-Fi was turned on for the card. Nothing is searched until a tap.
    pub fn wifi_on(&mut self) {
        if matches!(self.wikipedia, Wikipedia::Offline) {
            self.wikipedia = Wikipedia::WifiOn;
            self.show();
        }
    }

    /// The system's "back": out of an article, else close.
    pub fn back(&mut self) -> Outcome {
        if !self.reading() {
            return Outcome::Close;
        }
        if let Wikipedia::Article(_, summary) =
            std::mem::replace(&mut self.wikipedia, Wikipedia::NotAsked)
        {
            self.wikipedia = Wikipedia::Summary(summary);
        }
        self.show();
        Outcome::Redraw
    }

    /// A swipe up (`forward`) or down over the card moves its text.
    pub fn swipe(&mut self, forward: bool) -> Outcome {
        let top = self.text.top;
        let to = self.nodes.iter().find_map(|node| match node.act {
            Some(Act::Scroll { to, .. }) if to != top && (to > top) == forward => Some(to),
            _ => None,
        });
        match to {
            Some(to) => {
                self.text.top = to;
                Outcome::Redraw
            }
            None => Outcome::Nothing,
        }
    }

    pub fn tap(&mut self, source: &dyn Source, x: i32, y: i32) -> Outcome {
        if !self.area().contains(x, y) {
            return Outcome::Close;
        }
        let act = self
            .nodes
            .iter()
            .rev()
            .filter(|node| node.area.contains(x, y))
            .find_map(|node| node.act);
        match act {
            Some(Act::Back) => self.back(),
            Some(Act::Do(Action::OpenFound(tapped::CLOSE))) => Outcome::Close,
            Some(Act::Scroll { to, .. }) => {
                self.text.top = to;
                Outcome::Redraw
            }
            Some(Act::Do(Action::OpenFound(what))) => self.act(source, what),
            _ => Outcome::Nothing,
        }
    }

    fn act(&mut self, source: &dyn Source, what: usize) -> Outcome {
        match what {
            tapped::DICTIONARY => {
                if self.tab == Tab::Dictionary {
                    return Outcome::Nothing;
                }
                // What is on its way is not waited for behind another tab
                if matches!(
                    self.wikipedia,
                    Wikipedia::Searching(_) | Wikipedia::Fetching(_)
                ) {
                    self.wikipedia = Wikipedia::NotAsked;
                } else if let Wikipedia::Loading(_, summary) = &self.wikipedia {
                    self.wikipedia = Wikipedia::Summary(summary.clone());
                }
                self.tab = Tab::Dictionary;
            }
            tapped::WIKIPEDIA | tapped::SEARCH => {
                if self.tab == Tab::Wikipedia && what == tapped::WIKIPEDIA {
                    return Outcome::Nothing;
                }
                self.tab = Tab::Wikipedia;
                let ask = matches!(self.wikipedia, Wikipedia::NotAsked)
                    || what == tapped::SEARCH && matches!(self.wikipedia, Wikipedia::WifiOn);
                if ask {
                    self.wikipedia = self.ask(source, Request::Search);
                }
            }
            tapped::PREVIOUS | tapped::NEXT => {
                let Dictionary::Found { meanings, at } = &mut self.dictionary else {
                    return Outcome::Nothing;
                };
                let last = meanings.entries.len().saturating_sub(1);
                *at = if what == tapped::NEXT {
                    (*at + 1).min(last)
                } else {
                    at.saturating_sub(1)
                };
            }
            tapped::WIFI => return Outcome::TurnOnWifi,
            tapped::READ_MORE => {
                let Wikipedia::Summary(summary) = &self.wikipedia else {
                    return Outcome::Nothing;
                };
                let request = Request::Article(summary.clone());
                self.wikipedia = self.ask(source, request);
            }
            tapped::AGAIN => {
                let Wikipedia::Failed(_, request) = &self.wikipedia else {
                    return Outcome::Nothing;
                };
                self.wikipedia = self.ask(source, request.clone());
            }
            _ => {
                let Wikipedia::Matches(search) = &self.wikipedia else {
                    return Outcome::Nothing;
                };
                let Some(chosen) = search.matches.get(what.saturating_sub(tapped::MATCH)) else {
                    return Outcome::Nothing;
                };
                let request = Request::Summary {
                    language: search.language.clone(),
                    title: chosen.title.clone(),
                };
                self.wikipedia = self.ask(source, request);
            }
        }
        self.show();
        Outcome::Redraw
    }

    /// What the card looks like now. Draw these, and only these, in
    /// [`Card::area`].
    pub fn nodes(&mut self, fonts: &mut Fonts) -> Vec<Node> {
        let mut nodes = vec![Node::new(self.area(), Kind::Fill(WHITE))];
        if self.reading() {
            self.article_nodes(fonts, &mut nodes);
        } else {
            self.card_nodes(fonts, &mut nodes);
        }
        self.nodes.clone_from(&nodes);
        nodes
    }

    fn scrolled(&mut self, fonts: &mut Fonts, body: Rect, nodes: &mut Vec<Node>) {
        // An article is a page of text; the rest is read at a glance.
        let window = if self.reading() {
            rich::window
        } else {
            rich::window_large
        };
        let look = self.look;
        let text = &mut self.text;
        // Room at the right for the scroll bar
        let (x, width) = (look.s(60), look.width - look.s(160));
        let (blocks, _) = window(
            look,
            fonts,
            &text.paragraphs,
            x,
            width,
            &mut text.counts,
            text.top,
            body.h,
        );
        ui::scroll::lay(look, body, blocks, &mut text.top, nodes);
    }

    fn article_nodes(&mut self, fonts: &mut Fonts, nodes: &mut Vec<Node>) {
        let look = self.look;
        let Wikipedia::Article(article, _) = &self.wikipedia else {
            return;
        };
        let side = look.s(106);
        // Below the status bar, which the app draws.
        let back = Rect::new(look.s(18), look.s(STATUS + 16), side, side);
        nodes.push(icon(back, &icons::PREVP, look.s(64)).act(Act::Back));
        let x = back.right() + look.s(10);
        let title = Kind::Text {
            text: article.title.clone(),
            px: 48,
            bold: true,
            centred: false,
            lines: 1,
        };
        // The title is cut short before the cross.
        let right = look.width - look.s(18);
        let room = right - side - look.s(10) - x;
        nodes.push(Node::new(Rect::new(x, back.y, room, side), title));
        nodes.push(cross(look, right, back.y, side));
        let source = format!(
            "Wikipedia · {} · CC BY-SA",
            language_name(&article.language)
        );
        let line = Rect::new(
            look.s(60),
            look.s(STATUS + 130),
            look.width - look.s(120),
            look.s(60),
        );
        let kind = Kind::Text {
            text: source,
            px: 32,
            bold: false,
            centred: false,
            lines: 1,
        };
        nodes.push(Node::new(line, kind));
        let top = look.s(ARTICLE_TOP);
        let body = Rect::new(0, top, look.width, look.height - top - look.s(40));
        self.scrolled(fonts, body, nodes);
    }

    fn card_nodes(&mut self, fonts: &mut Fonts, nodes: &mut Vec<Node>) {
        let look = self.look;
        let area = self.area();
        let (border, tabs) = (look.s(BORDER).max(1), look.s(TABS));
        nodes.push(Node::new(
            Rect::new(0, area.y, area.w, border),
            Kind::Fill(BLACK),
        ));
        let head = Rect::new(0, area.y + border, area.w, tabs);
        nodes.push(cross(look, area.w, head.y, tabs));
        for (i, (label, tab, what)) in [
            ("Dictionary", Tab::Dictionary, tapped::DICTIONARY),
            ("Wikipedia", Tab::Wikipedia, tapped::WIKIPEDIA),
        ]
        .into_iter()
        .enumerate()
        {
            let wide = (area.w - tabs) / 2;
            let half = Rect::new(i as i32 * wide, head.y, wide, head.h);
            let chosen = self.tab == tab;
            nodes.push(words(half, label, 40, chosen));
            if chosen {
                let mark = look.s(10);
                let under = Rect::new(half.x, half.bottom() - mark, half.w, mark);
                nodes.push(Node::new(under, Kind::Fill(BLACK)));
            }
            nodes.push(Node::new(half, Kind::Hit).act(does(what)));
        }
        nodes.push(Node::new(
            Rect::new(0, head.bottom(), area.w, border),
            Kind::Fill(PALE),
        ));
        let top = head.bottom() + border;
        let rest = Rect::new(0, top, area.w, area.bottom() - top);
        match self.tab {
            Tab::Dictionary => self.dictionary_nodes(fonts, rest, nodes),
            Tab::Wikipedia => self.wikipedia_nodes(fonts, rest, nodes),
        }
    }

    /// An icon, a line, and perhaps a button.
    fn state(
        &self,
        rest: Rect,
        art: &'static icons::Shape,
        line: &str,
        action: Option<(&str, usize)>,
        nodes: &mut Vec<Node>,
    ) {
        let look = self.look;
        let side = look.s(128);
        let middle = Rect::new((rest.w - side) / 2, rest.y + look.s(90), side, side);
        nodes.push(icon(middle, art, side));
        let text = Rect::new(
            look.s(60),
            middle.bottom() + look.s(36),
            rest.w - look.s(120),
            look.s(90),
        );
        nodes.push(words(text, line, 48, true));
        if let Some((label, what)) = action {
            let width = look.s(560);
            let place = Rect::new(
                (rest.w - width) / 2,
                text.bottom() + look.s(36),
                width,
                look.s(106),
            );
            nodes.push(button(place, label, true, what));
        }
    }

    /// The text above a footer, and the footer's rule.
    fn above_foot(&mut self, fonts: &mut Fonts, rest: Rect, nodes: &mut Vec<Node>) -> Rect {
        let look = self.look;
        let foot = look.s(FOOT);
        let body = Rect::new(0, rest.y, rest.w, rest.h - foot);
        let pad = look.s(18);
        let text = Rect::new(0, body.y + pad, body.w, body.h - pad);
        self.scrolled(fonts, text, nodes);
        let rule = Rect::new(
            look.s(36),
            body.bottom(),
            rest.w - look.s(72),
            look.s(BORDER).max(1),
        );
        nodes.push(Node::new(rule, Kind::Fill(PALE)));
        Rect::new(0, rule.bottom(), rest.w, rest.bottom() - rule.bottom())
    }

    fn dictionary_nodes(&mut self, fonts: &mut Fonts, rest: Rect, nodes: &mut Vec<Node>) {
        let look = self.look;
        match &self.dictionary {
            Dictionary::Looking(_) => {
                // The word at once; its meaning takes this place.
                let line = format!("Looking up {}…", self.word);
                self.state(rest, &icons::DLWAIT, &line, None, nodes);
            }
            Dictionary::Nothing => self.state(
                rest,
                &icons::DICTNO,
                "No meaning found",
                Some(("Search Wikipedia", tapped::SEARCH)),
                nodes,
            ),
            Dictionary::Found { meanings, at } => {
                let (at, count) = (*at, meanings.entries.len());
                let name = meanings
                    .entries
                    .get(at)
                    .map_or_else(String::new, |e| e.dictionary.clone());
                let foot = self.above_foot(fonts, rest, nodes);
                let side = look.s(100);
                let book = Rect::new(look.s(36), foot.y, side, foot.h);
                nodes.push(icon(book, &icons::DICTYES, look.s(56)));
                let pages = if count > 1 { look.s(340) } else { 0 };
                let label = Rect::new(
                    book.right() + look.s(12),
                    foot.y,
                    foot.w - book.right() - pages - look.s(48),
                    foot.h,
                );
                let kind = Kind::Text {
                    text: name,
                    px: 32,
                    bold: false,
                    centred: false,
                    lines: 1,
                };
                nodes.push(Node::new(label, kind));
                if count > 1 {
                    let previous = Rect::new(foot.w - pages - look.s(18), foot.y, side, foot.h);
                    let next = Rect::new(foot.w - side - look.s(18), foot.y, side, foot.h);
                    let number =
                        Rect::new(previous.right(), foot.y, next.x - previous.right(), foot.h);
                    nodes.push(
                        icon(previous, &icons::PREVP, look.s(48)).act(does(tapped::PREVIOUS)),
                    );
                    nodes.push(words(number, &format!("{}/{count}", at + 1), 32, false));
                    nodes.push(icon(next, &icons::NEXTP, look.s(48)).act(does(tapped::NEXT)));
                }
            }
        }
    }

    fn wikipedia_nodes(&mut self, fonts: &mut Fonts, rest: Rect, nodes: &mut Vec<Node>) {
        let look = self.look;
        let search = Some(("Search Wikipedia", tapped::SEARCH));
        match &self.wikipedia {
            // Not reached: the tab's tap asks
            Wikipedia::NotAsked => {}
            Wikipedia::WifiOn => self.state(rest, &icons::WIFI, "Wi-Fi is on", search, nodes),
            Wikipedia::Offline => self.state(
                rest,
                &icons::WIFIOFF,
                "No internet",
                Some(("Turn on Wi-Fi", tapped::WIFI)),
                nodes,
            ),
            Wikipedia::Searching(_) | Wikipedia::Fetching(_) => {
                self.state(rest, &icons::DLWAIT, "Searching…", None, nodes);
            }
            Wikipedia::Loading(..) => {
                self.state(rest, &icons::DLWAIT, "Loading…", None, nodes);
            }
            Wikipedia::Nothing => {
                self.state(rest, &icons::DICTNO, "Nothing found", None, nodes);
            }
            Wikipedia::Failed(error, _) => {
                let line = match error {
                    Error::Unreachable | Error::Timeout => "No connection".to_owned(),
                    Error::WrongClock => "The date of this device is wrong".to_owned(),
                    Error::Insecure => "The connection is not secure".to_owned(),
                    _ => "Wikipedia had a problem".to_owned(),
                };
                let again = Some(("Try again", tapped::AGAIN));
                self.state(rest, &icons::NONET, &line, again, nodes);
            }
            Wikipedia::Matches(found) => {
                let high = look.s(190);
                let fit = (rest.h / high).max(1) as usize;
                for (i, found) in found.matches.iter().take(fit).enumerate() {
                    let mut row = Row::new(&found.title);
                    row.sub.clone_from(&found.description);
                    row.chevron = true;
                    row.bold = true;
                    row.one_line = true;
                    row.rule = i + 1 < fit;
                    let place = Rect::new(
                        look.s(60),
                        rest.y + i as i32 * high,
                        rest.w - look.s(120),
                        high,
                    );
                    nodes.push(Node::new(place, Kind::Row(row)).act(does(tapped::MATCH + i)));
                }
            }
            Wikipedia::Summary(summary) => {
                let language = language_name(&summary.language).to_owned();
                let foot = self.above_foot(fonts, rest, nodes);
                let label = Rect::new(look.s(60), foot.y, look.s(300), foot.h);
                let kind = Kind::Text {
                    text: language,
                    px: 36,
                    bold: false,
                    centred: false,
                    lines: 1,
                };
                nodes.push(Node::new(label, kind));
                let width = look.s(320);
                let place = Rect::new(
                    foot.w - width - look.s(36),
                    foot.y + (foot.h - look.s(96)) / 2,
                    width,
                    look.s(96),
                );
                nodes.push(button(place, "Read more", false, tapped::READ_MORE));
            }
            // Drawn over the whole screen
            Wikipedia::Article(..) => {}
        }
    }
}
