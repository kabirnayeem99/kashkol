//! All categories, to pick one from, and what else can be picked: how far a
//! book is and its language.

use crate::canvas::{BLACK, Canvas, DARK, LIGHT, Rect, WHITE};
use crate::layout::Layout;
use crate::screens::{Context, Outcome, Refresh, Screen, back_area, back_arrow, exit_area, header};
use crate::view::{Category, Filter, Language, Show, books_count};

/// What a row picks.
#[derive(Clone, Debug)]
struct Row {
    label: String,
    detail: String,
    chosen: bool,
    filter: Filter,
}

pub fn open(context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(Box::new(Collections {
        rows: rows(context),
        top: 0,
    }))
}

fn rows(context: &Context) -> Vec<Row> {
    let shelf = &context.library.shelf;
    let now = &shelf.filter;
    let row = |label: &str, detail: String, filter: Filter| Row {
        label: label.to_owned(),
        detail,
        chosen: *now == filter,
        filter,
    };
    let category = |category| Filter {
        category,
        ..Filter::default()
    };
    let mut rows = vec![row(
        "All books",
        books_count(shelf.catalog.books.len()),
        Filter::default(),
    )];
    for (label, show) in [
        ("Unread", Show::Unread),
        ("Reading", Show::Reading),
        ("Read", Show::Read),
    ] {
        let filter = Filter {
            show,
            ..Filter::default()
        };
        rows.push(row(label, String::new(), filter));
    }
    for (label, language) in [
        ("English", Language::English),
        ("বাংলা", Language::Bangla),
        ("اردو", Language::Urdu),
    ] {
        let filter = Filter {
            language,
            ..Filter::default()
        };
        rows.push(row(label, String::new(), filter));
    }
    for c in shelf.categories.categories() {
        let filter = category(Category::Named(c.name.clone()));
        rows.push(row(&c.name, books_count(c.books.len()), filter));
    }
    let without = shelf.categories.without_category().len();
    if without > 0 {
        rows.push(row(
            "No category",
            books_count(without),
            category(Category::Without),
        ));
    }
    rows
}

struct Collections {
    rows: Vec<Row>,
    top: usize,
}

fn row_height(layout: &Layout) -> i32 {
    layout.scale(110)
}

/// Rows that fit under the header.
fn fitting(layout: &Layout) -> usize {
    ((layout.key.height - layout.header()) / row_height(layout)).max(1) as usize
}

impl Screen for Collections {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let layout = context.layout;
        header(canvas, context, "Show", layout.scale(180));
        back_arrow(canvas, context);
        let (left, right) = (layout.margin(), layout.key.width - layout.margin());
        let shown = self.rows.iter().skip(self.top).take(fitting(&layout));
        for (at, row) in shown.enumerate() {
            let y = layout.header() + at as i32 * row_height(&layout);
            let ink = if row.chosen { WHITE } else { BLACK };
            if row.chosen {
                canvas.fill(
                    Rect::new(0, y, layout.key.width, row_height(&layout)),
                    BLACK,
                );
            }
            let style = context.style(36).ink(ink);
            context
                .fonts
                .label(canvas, &row.label, style, left, y + layout.scale(68));
            let style = context.style(30).ink(if row.chosen { WHITE } else { DARK });
            let detail = context.fonts.single(&row.detail, style);
            let x = right - detail.width as i32;
            context.fonts.draw(
                canvas,
                &detail,
                x as f32,
                (y + layout.scale(68)) as f32,
                style,
            );
            canvas.fill(Rect::new(left, y, right - left, 2), LIGHT);
        }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> Outcome {
        let layout = context.layout;
        if exit_area(&layout).contains(x, y) {
            return Outcome::Exit;
        }
        if back_area(&layout).contains(x, y) {
            return Outcome::Back;
        }
        if y < layout.header() {
            return Outcome::Nothing;
        }
        let at = ((y - layout.header()) / row_height(&layout)) as usize;
        if at >= fitting(&layout) {
            return Outcome::Nothing;
        }
        let Some(row) = self.rows.get(self.top + at) else {
            return Outcome::Nothing;
        };
        context.library.shelf.filter = row.filter.clone();
        context.library.shelf.arrange();
        Outcome::Back
    }

    fn swipe(&mut self, dy: i32, context: &mut Context) -> Outcome {
        let step = (fitting(&context.layout) - 1).max(1);
        let last = self.rows.len().saturating_sub(fitting(&context.layout));
        let top = if dy < 0 {
            (self.top + step).min(last)
        } else {
            self.top.saturating_sub(step)
        };
        if top == self.top {
            return Outcome::Nothing;
        }
        self.top = top;
        Outcome::Redraw(Refresh::Partial)
    }
}
