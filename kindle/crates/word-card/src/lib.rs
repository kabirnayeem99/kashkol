//! The card for a selected word, with a Dictionary and a Wikipedia tab.
//!
//! The app drives it from its event loop:
//!
//! - [`WordCard::open`] starts the dictionary lookup. Nothing goes on the network.
//! - [`WordCard::nodes`] is what to draw; the first node fills [`WordCard::area`] in
//!   white.
//! - [`WordCard::tap`] and [`WordCard::swipe`] say what the app has to do.
//! - [`WordCard::poll`], after a wake or in idle time, says whether to draw again.
//! - Dropping the card stops what is running and returns once it has ended.
//!
//! Wikipedia is asked only after a tap.

mod measures;
mod source;
mod text;

pub use source::{Meanings, Pending, Source};

use measures::*;

use kashkol_services::lookup::{How, Language};
use kashkol_services::wiki::{Article, Error, Match, Search, Summary};
use source::Job;
use std::sync::Arc;
use ui::canvas::{BLACK, PALE, Rect, WHITE};
use ui::data::Action;
use ui::icons::{self, Icon};
use ui::rich::{self, Paragraph};
use ui::text::Fonts;
use ui::widgets::{Act, Kind, Node, Row, ScreenSize};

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
pub enum CardRequest {
    Nothing,
    /// Draw [`WordCard::nodes`] again. [`WordCard::area`] may have changed.
    Redraw,
    Close,
    /// Turn Wi-Fi on, then call [`WordCard::wifi_on`].
    TurnOnWifi,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dictionary,
    Wikipedia,
}

enum Dictionary {
    Looking(Job<Meanings>),
    Found {
        meanings: Meanings,
        at: usize,
    },
    Nothing,
    /// Every dictionary is switched off.
    AllOff,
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

pub struct WordCard {
    word: String,
    language: String,
    tab: Tab,
    dictionary: Dictionary,
    wikipedia: Wikipedia,
    /// Whether there is a Wikipedia tab.
    offers_wikipedia: bool,
    text: Scrolled,
    /// As last returned by `nodes`, for taps.
    nodes: Vec<Node>,
    screen_size: ScreenSize,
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
fn cross(screen_size: ScreenSize, right: i32, y: i32, side: i32) -> Node {
    let area = Rect::new(right - side, y, side, side);
    icon(area, &icons::CLOSE, screen_size.s(CROSS_ICON)).act(does(tapped::CLOSE))
}

fn language_name(code: &str) -> &str {
    match code {
        "en" => "English",
        "bn" => "বাংলা",
        "ur" => "اردو",
        other => other,
    }
}

impl WordCard {
    /// Opens on the Dictionary tab and starts the lookup.
    pub fn open(source: &dyn Source, screen_size: ScreenSize, context: Context) -> Self {
        let language = Language::from_tag(&context.language);
        let job = Job::new(source.lookup(context.word.clone(), language));
        Self {
            word: context.word,
            language: context.language,
            tab: Tab::Dictionary,
            dictionary: Dictionary::Looking(job),
            wikipedia: Wikipedia::NotAsked,
            offers_wikipedia: true,
            text: Scrolled::default(),
            nodes: Vec::new(),
            screen_size,
        }
    }

    /// Leaves the Wikipedia tab and every way to it away.
    pub fn without_wikipedia(&mut self) {
        self.offers_wikipedia = false;
    }

    /// What the card covers: the bottom of the screen, or all of it while an
    /// article is read.
    pub fn area(&self) -> Rect {
        let screen_size = self.screen_size;
        if self.reading() {
            return Rect::new(0, 0, screen_size.width, screen_size.height);
        }
        let high = screen_size.s(HEIGHT).min(screen_size.height);
        Rect::new(0, screen_size.height - high, screen_size.width, high)
    }

    /// Back to the dictionary, as its tab does.
    pub fn dictionary(&mut self, source: &dyn Source) -> CardRequest {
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
            self.dictionary = if meanings.how == How::AllOff {
                Dictionary::AllOff
            } else if meanings.entries.is_empty() {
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
    pub fn back(&mut self) -> CardRequest {
        if !self.reading() {
            return CardRequest::Close;
        }
        if let Wikipedia::Article(_, summary) =
            std::mem::replace(&mut self.wikipedia, Wikipedia::NotAsked)
        {
            self.wikipedia = Wikipedia::Summary(summary);
        }
        self.show();
        CardRequest::Redraw
    }

    /// A swipe up (`forward`) or down over the card moves its text.
    pub fn swipe(&mut self, forward: bool) -> CardRequest {
        let top = self.text.top;
        let to = self.nodes.iter().find_map(|node| match node.act {
            Some(Act::Scroll { to, .. }) if to != top && (to > top) == forward => Some(to),
            _ => None,
        });
        match to {
            Some(to) => {
                self.text.top = to;
                CardRequest::Redraw
            }
            None => CardRequest::Nothing,
        }
    }

    pub fn tap(&mut self, source: &dyn Source, x: i32, y: i32) -> CardRequest {
        if !self.area().contains(x, y) {
            return CardRequest::Close;
        }
        let act = self
            .nodes
            .iter()
            .rev()
            .filter(|node| node.area.contains(x, y))
            .find_map(|node| node.act);
        match act {
            Some(Act::Back) => self.back(),
            Some(Act::Do(Action::OpenFound(tapped::CLOSE))) => CardRequest::Close,
            Some(Act::Scroll { to, .. }) => {
                self.text.top = to;
                CardRequest::Redraw
            }
            Some(Act::Do(Action::OpenFound(what))) => self.act(source, what),
            _ => CardRequest::Nothing,
        }
    }

    fn act(&mut self, source: &dyn Source, what: usize) -> CardRequest {
        match what {
            tapped::DICTIONARY => {
                if self.tab == Tab::Dictionary {
                    return CardRequest::Nothing;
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
                    return CardRequest::Nothing;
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
                    return CardRequest::Nothing;
                };
                let last = meanings.entries.len().saturating_sub(1);
                *at = if what == tapped::NEXT {
                    (*at + 1).min(last)
                } else {
                    at.saturating_sub(1)
                };
            }
            tapped::WIFI => return CardRequest::TurnOnWifi,
            tapped::READ_MORE => {
                let Wikipedia::Summary(summary) = &self.wikipedia else {
                    return CardRequest::Nothing;
                };
                let request = Request::Article(summary.clone());
                self.wikipedia = self.ask(source, request);
            }
            tapped::AGAIN => {
                let Wikipedia::Failed(_, request) = &self.wikipedia else {
                    return CardRequest::Nothing;
                };
                self.wikipedia = self.ask(source, request.clone());
            }
            _ => {
                let Wikipedia::Matches(search) = &self.wikipedia else {
                    return CardRequest::Nothing;
                };
                let Some(chosen) = search.matches.get(what.saturating_sub(tapped::MATCH)) else {
                    return CardRequest::Nothing;
                };
                let request = Request::Summary {
                    language: search.language.clone(),
                    title: chosen.title.clone(),
                };
                self.wikipedia = self.ask(source, request);
            }
        }
        self.show();
        CardRequest::Redraw
    }

    /// What the card looks like now. Draw these, and only these, in
    /// [`WordCard::area`].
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
        let screen_size = self.screen_size;
        let text = &mut self.text;
        let x = screen_size.s(MARGIN);
        let width = screen_size.width - screen_size.s(MARGIN + SCROLL_ROOM);
        let (blocks, _) = window(
            screen_size,
            fonts,
            &text.paragraphs,
            x,
            width,
            &mut text.counts,
            text.top,
            body.h,
        );
        ui::scroll::lay(screen_size, body, blocks, &mut text.top, nodes);
    }

    fn article_nodes(&mut self, fonts: &mut Fonts, nodes: &mut Vec<Node>) {
        let screen_size = self.screen_size;
        let Wikipedia::Article(article, _) = &self.wikipedia else {
            return;
        };
        let side = screen_size.s(BACK_SIDE);
        // Below the status bar, which the app draws.
        let top = screen_size.s(STATUS + BELOW_STATUS);
        let back = Rect::new(screen_size.s(EDGE), top, side, side);
        nodes.push(icon(back, &icons::PREVP, screen_size.s(BACK_ICON)).act(Act::Back));
        let x = back.right() + screen_size.s(TITLE_GAP);
        let title = Kind::Text {
            text: article.title.clone(),
            px: TITLE_PX,
            bold: true,
            centred: false,
            lines: 1,
        };
        // The title is cut short before the cross.
        let right = screen_size.width - screen_size.s(EDGE);
        let room = right - side - screen_size.s(TITLE_GAP) - x;
        nodes.push(Node::new(Rect::new(x, back.y, room, side), title));
        nodes.push(cross(screen_size, right, back.y, side));
        let source = format!(
            "Wikipedia · {} · CC BY-SA",
            language_name(&article.language)
        );
        let line = Rect::new(
            screen_size.s(MARGIN),
            screen_size.s(SOURCE_TOP),
            screen_size.width - screen_size.s(2 * MARGIN),
            screen_size.s(SOURCE_HEIGHT),
        );
        let kind = Kind::Text {
            text: source,
            px: SMALL_PX,
            bold: false,
            centred: false,
            lines: 1,
        };
        nodes.push(Node::new(line, kind));
        let top = screen_size.s(ARTICLE_TOP);
        let body = Rect::new(
            0,
            top,
            screen_size.width,
            screen_size.height - top - screen_size.s(BOTTOM_ROOM),
        );
        self.scrolled(fonts, body, nodes);
    }

    fn card_nodes(&mut self, fonts: &mut Fonts, nodes: &mut Vec<Node>) {
        let screen_size = self.screen_size;
        let area = self.area();
        let (border, tabs) = (screen_size.s(BORDER).max(1), screen_size.s(TABS));
        nodes.push(Node::new(
            Rect::new(0, area.y, area.w, border),
            Kind::Fill(BLACK),
        ));
        let head = Rect::new(0, area.y + border, area.w, tabs);
        nodes.push(cross(screen_size, area.w, head.y, tabs));
        let all = [
            ("Dictionary", Tab::Dictionary, tapped::DICTIONARY),
            ("Wikipedia", Tab::Wikipedia, tapped::WIKIPEDIA),
        ];
        let count = if self.offers_wikipedia { all.len() } else { 1 };
        for (i, (label, tab, what)) in all.into_iter().take(count).enumerate() {
            let wide = (area.w - tabs) / count as i32;
            let half = Rect::new(i as i32 * wide, head.y, wide, head.h);
            let chosen = self.tab == tab;
            nodes.push(words(half, label, TAB_PX, chosen));
            if chosen {
                let mark = screen_size.s(TAB_MARK);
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
        let screen_size = self.screen_size;
        let side = screen_size.s(ART_SIDE);
        let middle = Rect::new(
            (rest.w - side) / 2,
            rest.y + screen_size.s(ART_TOP),
            side,
            side,
        );
        nodes.push(icon(middle, art, side));
        let text = Rect::new(
            screen_size.s(MARGIN),
            middle.bottom() + screen_size.s(GAP),
            rest.w - screen_size.s(2 * MARGIN),
            screen_size.s(LINE_HEIGHT),
        );
        nodes.push(words(text, line, STATE_PX, true));
        if let Some((label, what)) = action {
            let width = screen_size.s(BUTTON_WIDTH);
            let place = Rect::new(
                (rest.w - width) / 2,
                text.bottom() + screen_size.s(GAP),
                width,
                screen_size.s(BUTTON_HEIGHT),
            );
            nodes.push(button(place, label, true, what));
        }
    }

    /// The text above a footer, and the footer's rule.
    fn above_foot(&mut self, fonts: &mut Fonts, rest: Rect, nodes: &mut Vec<Node>) -> Rect {
        let screen_size = self.screen_size;
        let foot = screen_size.s(FOOT);
        let body = Rect::new(0, rest.y, rest.w, rest.h - foot);
        let pad = screen_size.s(TEXT_PAD);
        let text = Rect::new(0, body.y + pad, body.w, body.h - pad);
        self.scrolled(fonts, text, nodes);
        let rule = Rect::new(
            screen_size.s(FOOT_INSET),
            body.bottom(),
            rest.w - screen_size.s(2 * FOOT_INSET),
            screen_size.s(BORDER).max(1),
        );
        nodes.push(Node::new(rule, Kind::Fill(PALE)));
        Rect::new(0, rule.bottom(), rest.w, rest.bottom() - rule.bottom())
    }

    fn dictionary_nodes(&mut self, fonts: &mut Fonts, rest: Rect, nodes: &mut Vec<Node>) {
        let screen_size = self.screen_size;
        match &self.dictionary {
            Dictionary::Looking(_) => {
                // The word at once; its meaning takes this place.
                let line = format!("Looking up {}…", self.word);
                self.state(rest, &icons::DLWAIT, &line, None, nodes);
            }
            Dictionary::Nothing | Dictionary::AllOff => {
                let line = if matches!(self.dictionary, Dictionary::Nothing) {
                    "No meaning found"
                } else {
                    "All dictionaries are off"
                };
                let search = ("Search Wikipedia", tapped::SEARCH);
                let search = self.offers_wikipedia.then_some(search);
                self.state(rest, &icons::DICTNO, line, search, nodes);
            }
            Dictionary::Found { meanings, at } => {
                let (at, count) = (*at, meanings.entries.len());
                let name = meanings
                    .entries
                    .get(at)
                    .map_or_else(String::new, |e| e.dictionary.clone());
                let foot = self.above_foot(fonts, rest, nodes);
                let side = screen_size.s(ICON_BOX);
                let book = Rect::new(screen_size.s(FOOT_INSET), foot.y, side, foot.h);
                nodes.push(icon(book, &icons::DICTYES, screen_size.s(BOOK_ICON)));
                let pages = if count > 1 {
                    screen_size.s(PAGER_WIDTH)
                } else {
                    0
                };
                let label = Rect::new(
                    book.right() + screen_size.s(NAME_GAP),
                    foot.y,
                    foot.w - book.right() - pages - screen_size.s(NAME_ROOM),
                    foot.h,
                );
                let kind = Kind::Text {
                    text: name,
                    px: SMALL_PX,
                    bold: false,
                    centred: false,
                    lines: 1,
                };
                nodes.push(Node::new(label, kind));
                if count > 1 {
                    let previous =
                        Rect::new(foot.w - pages - screen_size.s(EDGE), foot.y, side, foot.h);
                    let next = Rect::new(foot.w - side - screen_size.s(EDGE), foot.y, side, foot.h);
                    let number =
                        Rect::new(previous.right(), foot.y, next.x - previous.right(), foot.h);
                    nodes.push(
                        icon(previous, &icons::PREVP, screen_size.s(ARROW_ICON))
                            .act(does(tapped::PREVIOUS)),
                    );
                    let at_of = format!("{}/{count}", at + 1);
                    nodes.push(words(number, &at_of, SMALL_PX, false));
                    nodes.push(
                        icon(next, &icons::NEXTP, screen_size.s(ARROW_ICON))
                            .act(does(tapped::NEXT)),
                    );
                }
            }
        }
    }

    fn wikipedia_nodes(&mut self, fonts: &mut Fonts, rest: Rect, nodes: &mut Vec<Node>) {
        let screen_size = self.screen_size;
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
                let high = screen_size.s(MATCH_HEIGHT);
                let fit = (rest.h / high).max(1) as usize;
                for (i, found) in found.matches.iter().take(fit).enumerate() {
                    let mut row = Row::new(&found.title);
                    row.sub.clone_from(&found.description);
                    row.chevron = true;
                    row.bold = true;
                    row.one_line = true;
                    row.rule = i + 1 < fit;
                    let place = Rect::new(
                        screen_size.s(MARGIN),
                        rest.y + i as i32 * high,
                        rest.w - screen_size.s(2 * MARGIN),
                        high,
                    );
                    nodes.push(Node::new(place, Kind::Row(row)).act(does(tapped::MATCH + i)));
                }
            }
            Wikipedia::Summary(summary) => {
                let language = language_name(&summary.language).to_owned();
                let foot = self.above_foot(fonts, rest, nodes);
                let label = Rect::new(
                    screen_size.s(MARGIN),
                    foot.y,
                    screen_size.s(LANGUAGE_WIDTH),
                    foot.h,
                );
                let kind = Kind::Text {
                    text: language,
                    px: LANGUAGE_PX,
                    bold: false,
                    centred: false,
                    lines: 1,
                };
                nodes.push(Node::new(label, kind));
                let width = screen_size.s(READ_MORE_WIDTH);
                let place = Rect::new(
                    foot.w - width - screen_size.s(FOOT_INSET),
                    foot.y + (foot.h - screen_size.s(READ_MORE_HEIGHT)) / 2,
                    width,
                    screen_size.s(READ_MORE_HEIGHT),
                );
                nodes.push(button(place, "Read more", false, tapped::READ_MORE));
            }
            // Drawn over the whole screen
            Wikipedia::Article(..) => {}
        }
    }
}
