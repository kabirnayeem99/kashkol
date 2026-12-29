//! The card with a word's meaning, as a screen over the page.

use std::any::Any;

use ui::canvas::Rect as Area;
use ui::size;
use ui::widgets::{Kind, Node};
use word_card::{Source, WordCard};

use super::overlay::{self, ours, render, screen_size};
use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;
use crate::layout::ScreenMetrics;
use crate::reader::word_lookup::{Gated, choose_dictionaries, word};
use crate::screens::inbook::status_bar;
use crate::screens::settings_data::dictionary_choice;
use crate::screens::{Context, Screen, ScreenName, ScreenRequest, WorkerAnswered};

struct WordCardScreen {
    card: WordCard,
    /// The bar of words still to be seen over the page, and whether it is a
    /// highlight's.
    bar: (Rect, bool),
}

/// Opens the card over the page. Nothing, where there are no workers.
pub fn open(text: &str, language: &str, bar: (Rect, bool), context: &mut Context) -> ScreenRequest {
    context.shared.network_in_use();
    let shared = &*context.shared;
    let (Some(workers), word) = (&shared.workers, word(text)) else {
        return ScreenRequest::Nothing;
    };
    if word.is_empty() {
        return ScreenRequest::Nothing;
    }
    let source = Gated {
        workers,
        wifi: shared.wifi,
    };
    let asked = word_card::Context {
        word: word.to_owned(),
        language: language.to_owned(),
    };
    choose_dictionaries(workers, dictionary_choice(&shared.settings));
    let mut card = WordCard::open(&source, screen_size(&context.metrics), asked);
    if !shared.settings.wikipedia {
        card.without_wikipedia();
    }
    ScreenRequest::Push(Box::new(WordCardScreen { card, bar }))
}

impl WordCardScreen {
    fn act_on(&mut self, request: word_card::CardRequest, before: Rect) -> ScreenRequest {
        match request {
            word_card::CardRequest::Close => ScreenRequest::Back,
            // A card that shrinks uncovers the page, which has to be drawn.
            word_card::CardRequest::Redraw if ours(self.card.area()) != before => {
                ScreenRequest::Redraw(Refresh::Partial)
            }
            word_card::CardRequest::Redraw => ScreenRequest::Update(Refresh::Partial),
            // The quick panel has the switch.
            word_card::CardRequest::TurnOnWifi => ScreenRequest::Open(ScreenName::QuickPanel),
            word_card::CardRequest::Nothing => ScreenRequest::Nothing,
        }
    }

    /// Lets the card act, and takes what is already there to take.
    fn with_source(
        &mut self,
        context: &mut Context,
        act: impl FnOnce(&mut WordCard, &dyn Source) -> word_card::CardRequest,
    ) -> ScreenRequest {
        context.shared.network_in_use();
        let shared = &*context.shared;
        let Some(workers) = &shared.workers else {
            return ScreenRequest::Back;
        };
        let source = Gated {
            workers,
            wifi: shared.wifi,
        };
        if shared.wifi {
            self.card.wifi_on();
        }
        let before = ours(self.card.area());
        let mut request = act(&mut self.card, &source);
        if self.card.poll(&source) && request == word_card::CardRequest::Nothing {
            request = word_card::CardRequest::Redraw;
        }
        self.act_on(request, before)
    }
}

impl Screen for WordCardScreen {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // Turned on in the panel over the card.
        if context.shared.wifi {
            self.card.wifi_on();
        }
        // An article covers the screen, with the status line over it.
        let status = self.card.reading().then(|| {
            let shape = context.metrics.screen;
            let line = Area::new(
                0,
                0,
                shape.width,
                screen_size(&context.metrics).s(size::height::STATUS),
            );
            Node::new(line, Kind::Status(status_bar(context)))
        });
        let card = &mut self.card;
        render(canvas, context, |fonts| {
            let mut nodes = card.nodes(fonts);
            nodes.extend(status);
            nodes
        });
    }

    fn area(&self, _: &ScreenMetrics) -> Option<Rect> {
        Some(ours(self.card.area()))
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        let (bar, highlighted) = self.bar;
        // A word of the bar over the page does what it says, at once.
        if !ours(self.card.area()).contains(x, y)
            && overlay::touch(&context.metrics, bar).contains(x, y)
        {
            if overlay::choice(bar, highlighted, x, y) != overlay::Choice::Dictionary {
                return ScreenRequest::CloseAndTap(x, y);
            }
            // The card is the dictionary: only its other tab may be open.
            return match self.with_source(context, |card, source| card.dictionary(source)) {
                ScreenRequest::Nothing => ScreenRequest::Update(Refresh::Partial),
                request => request,
            };
        }
        self.with_source(context, |card, source| card.tap(source, x, y))
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> ScreenRequest {
        self.with_source(context, |card, _| card.swipe(dy < 0))
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        if !event.is::<WorkerAnswered>() {
            return ScreenRequest::Nothing;
        }
        self.with_source(context, |_, _| word_card::CardRequest::Nothing)
    }
}
