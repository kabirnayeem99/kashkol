//! The card with a word's meaning, as a screen over the page.

use std::any::Any;
use std::cell::Cell;
use std::sync::Arc;

use cards::{Card, Meanings, Pending, Source};
use kashkol_services::Services;
use kashkol_services::lookup::Language;
use kashkol_services::wiki::{Article, Error, Search, Summary};
use ui::canvas::Rect as Area;
use ui::widgets::{Kind, Node};

use super::overlay::{self, look, ours, render};
use crate::canvas::{Canvas, Rect};
use crate::layout::Layout;
use crate::screens::inbook::status_bar;
use crate::screens::{Context, Outcome, Place, Refresh, Screen, ServicesChanged};

/// The services, which reach the network only while Wi-Fi is on.
struct Gated<'a> {
    services: &'a Services,
    wifi: bool,
}

struct Ready<T>(Cell<Option<T>>);

impl<T> Pending<T> for Ready<T> {
    fn try_take(&self) -> Option<T> {
        self.0.take()
    }

    fn stop(self: Box<Self>) {}
}

type Answer<T> = Box<dyn Pending<Result<T, Error>>>;

fn offline<T: 'static>() -> Answer<T> {
    Box::new(Ready(Cell::new(Some(Err(Error::NoInternet)))))
}

impl Source for Gated<'_> {
    fn lookup(&self, word: String, language: Language) -> Box<dyn Pending<Meanings>> {
        Source::lookup(self.services, word, language)
    }

    fn search(&self, word: String, book_language: String) -> Answer<Search> {
        if !self.wifi {
            return offline();
        }
        Source::search(self.services, word, book_language)
    }

    fn summary(&self, language: String, title: String) -> Answer<Summary> {
        if !self.wifi {
            return offline();
        }
        Source::summary(self.services, language, title)
    }

    fn article(&self, language: String, title: String) -> Answer<Arc<Article>> {
        if !self.wifi {
            return offline();
        }
        Source::article(self.services, language, title)
    }
}

/// The word without the punctuation around it. Letters are not looked at, so
/// that no sign of a Bangla or Urdu word is taken off.
fn word(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace() || c.is_ascii_punctuation() || "“”‘’«»—–…।॥۔،؛؟".contains(c)
    })
}

struct WordCard {
    card: Card,
    /// The bar of words still to be seen over the page, and whether it is a
    /// highlight's.
    bar: (Rect, bool),
}

/// Opens the card over the page. Nothing, where there are no services.
pub fn open(text: &str, language: &str, bar: (Rect, bool), context: &mut Context) -> Outcome {
    context.shared.network_in_use();
    let shared = &*context.shared;
    let (Some(services), word) = (&shared.services, word(text)) else {
        return Outcome::Nothing;
    };
    if word.is_empty() {
        return Outcome::Nothing;
    }
    let source = Gated {
        services,
        wifi: shared.wifi,
    };
    let asked = cards::Context {
        word: word.to_owned(),
        language: language.to_owned(),
    };
    let card = Card::open(&source, look(&context.layout), asked);
    Outcome::Push(Box::new(WordCard { card, bar }))
}

impl WordCard {
    fn outcome(&mut self, outcome: cards::Outcome, before: Rect) -> Outcome {
        match outcome {
            cards::Outcome::Close => Outcome::Back,
            // A card that shrinks uncovers the page, which has to be drawn.
            cards::Outcome::Redraw if ours(self.card.area()) != before => {
                Outcome::Redraw(Refresh::Partial)
            }
            cards::Outcome::Redraw => Outcome::Update(Refresh::Partial),
            // The quick panel has the switch.
            cards::Outcome::TurnOnWifi => Outcome::Open(Place::QuickPanel),
            cards::Outcome::Nothing => Outcome::Nothing,
        }
    }

    /// Lets the card act, and takes what is already there to take.
    fn with_source(
        &mut self,
        context: &mut Context,
        act: impl FnOnce(&mut Card, &dyn Source) -> cards::Outcome,
    ) -> Outcome {
        context.shared.network_in_use();
        let shared = &*context.shared;
        let Some(services) = &shared.services else {
            return Outcome::Back;
        };
        let source = Gated {
            services,
            wifi: shared.wifi,
        };
        if shared.wifi {
            self.card.wifi_on();
        }
        let before = ours(self.card.area());
        let mut outcome = act(&mut self.card, &source);
        if self.card.poll(&source) && outcome == cards::Outcome::Nothing {
            outcome = cards::Outcome::Redraw;
        }
        self.outcome(outcome, before)
    }
}

impl Screen for WordCard {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // Turned on in the panel over the card.
        if context.shared.wifi {
            self.card.wifi_on();
        }
        // An article covers the screen, with the status line over it.
        let status = self.card.reading().then(|| {
            let key = context.layout.key;
            let line = Area::new(0, 0, key.width, look(&context.layout).s(80));
            Node::new(line, Kind::Status(status_bar(context)))
        });
        let card = &mut self.card;
        render(canvas, context, |fonts| {
            let mut nodes = card.nodes(fonts);
            nodes.extend(status);
            nodes
        });
    }

    fn area(&self, _: &Layout) -> Option<Rect> {
        Some(ours(self.card.area()))
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let (bar, highlighted) = self.bar;
        // A word of the bar over the page does what it says, at once.
        if !ours(self.card.area()).contains(x, y)
            && overlay::touch(&context.layout, bar).contains(x, y)
        {
            if overlay::choice(bar, highlighted, x, y) != overlay::Choice::Dictionary {
                return Outcome::Under(x, y);
            }
            // The card is the dictionary: only its other tab may be open.
            return match self.with_source(context, |card, source| card.dictionary(source)) {
                Outcome::Nothing => Outcome::Update(Refresh::Partial),
                outcome => outcome,
            };
        }
        self.with_source(context, |card, source| card.tap(source, x, y))
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        self.with_source(context, |card, _| card.swipe(dy < 0))
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> Outcome {
        if !event.is::<ServicesChanged>() {
            return Outcome::Nothing;
        }
        self.with_source(context, |_, _| cards::Outcome::Nothing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_punctuation_is_taken_off_a_word() {
        assert_eq!(word("“universally,”"), "universally");
        assert_eq!(word("জানালার্।"), "জানালার্");
        assert_eq!(word("چڑیاں۔"), "چڑیاں");
        assert_eq!(word("—"), "");
    }
}
