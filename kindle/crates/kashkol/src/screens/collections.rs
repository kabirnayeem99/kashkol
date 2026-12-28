//! "Sort and filter": the subjects, how far a book is, its language and the
//! order of the grid. Each choice takes effect at once.

use ui::icons::{self, Icon};
use ui::widgets::{Kind, Node};

use crate::canvas::{Canvas, Rect};
use crate::screens::{
    Context, Refresh, STATUS, Screen, ScreenName, ScreenRequest, components, draw_status_bar,
};
use crate::view::{Language, SORTS, Show, Sort, SubjectFilter};

/// Rows of subject chips on one page: more would push the rest off.
const CHIP_ROWS: i32 = 5;
/// From the foot of a group to the next heading's box, which is 40 px of air to
/// the eye; and from a heading's box to its choices. The subject chips are
/// drawn a little lower in their places than the other choices.
const AIR: i32 = 27;
const HEAD: i32 = 58;
const CHIP_DROP: i32 = 8;

#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Subject(SubjectFilter),
    /// The subjects that did not fit.
    Further(usize),
    Show(Show),
    Language(Language),
    Sort(Sort),
}

#[derive(Default)]
struct SortFilter {
    /// The first subject on this page.
    first: usize,
    taps: Vec<(Rect, Choice)>,
}

pub fn open(_context: &mut Context) -> Option<Box<dyn Screen>> {
    Some(Box::new(SortFilter::default()))
}

fn theirs(a: Rect) -> ui::canvas::Rect {
    ui::canvas::Rect::new(a.x, a.y, a.w, a.h)
}

fn close_area(context: &Context) -> Rect {
    let s = |v| context.metrics.scale(v);
    let width = context.metrics.screen.width;
    Rect::new(width - s(18 + 106), s(STATUS + 3), s(106), s(106))
}

fn words(text: &str, px: i32, bold: bool) -> Kind {
    Kind::Text {
        text: text.into(),
        px,
        bold,
        centred: false,
        lines: 1,
    }
}

impl SortFilter {
    /// The chips from `y` on; returns where they end.
    fn subjects(&mut self, context: &mut Context, y: i32, nodes: &mut Vec<Node>) -> i32 {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let library = &context.covers.library;
        let now = library.filter.subject.clone();
        let mut list = vec![("All".to_owned(), SubjectFilter::All)];
        for c in library.subjects.subjects() {
            let label = format!("{} · {}", c.name, c.books.len());
            list.push((label, SubjectFilter::Named(c.name)));
        }
        let without = library.subjects.without_subject().len();
        if without > 0 {
            list.push((format!("No subject · {without}"), SubjectFilter::Without));
        }
        let (left, right) = (metrics.margin(), metrics.screen.width - metrics.margin());
        let (pitch, between) = (s(93), s(16));
        let more = "More ›";
        let mut wide = |text: &str| {
            let style = context.style(34).bold();
            let width = context.fonts.single(text, style).width.ceil() as i32;
            (width + s(34)).clamp(s(92), right - left)
        };
        let more_wide = wide(more);
        let first = if self.first < list.len() {
            self.first
        } else {
            0
        };
        let (mut x, mut row) = (left, 0);
        for (at, (label, subject)) in list.iter().enumerate().skip(first) {
            let w = wide(label);
            // The last row keeps room for the way to the rest.
            let last = row == CHIP_ROWS - 1 && at + 1 < list.len();
            let kept = if last { more_wide + between } else { 0 };
            if x > left && x + w + kept > right {
                if row == CHIP_ROWS - 1 {
                    break;
                }
                (x, row) = (left, row + 1);
            }
            let area = Rect::new(x, y + row * pitch - s(5), w, s(104));
            let kind = if *subject == now {
                Kind::Chosen(label.clone())
            } else {
                Kind::Chip(label.clone())
            };
            nodes.push(Node::new(theirs(area), kind));
            self.taps.push((area, Choice::Subject(subject.clone())));
            x += w + between;
        }
        let shown = self.taps.len();
        if first > 0 || first + shown < list.len() {
            let next = if first + shown < list.len() {
                first + shown
            } else {
                0
            };
            let area = Rect::new(x, y + row * pitch - s(5), more_wide, s(104));
            nodes.push(Node::new(theirs(area), Kind::Chip(more.into())));
            self.taps.push((area, Choice::Further(next)));
        }
        y + row * pitch + s(80)
    }

    /// A heading and its choices side by side; returns where they end.
    fn segments(
        &mut self,
        context: &mut Context,
        y: i32,
        nodes: &mut Vec<Node>,
        title: Option<&str>,
        choices: &[(&str, Choice, bool)],
    ) -> i32 {
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        let mut x = metrics.margin();
        let mut y = y;
        if let Some(title) = title {
            let head = Rect::new(x, y, metrics.screen.width - 2 * x, s(56));
            nodes.push(Node::new(theirs(head), words(title, 36, false)));
            y += s(HEAD);
        }
        for (at, (label, choice, chosen)) in choices.iter().enumerate() {
            let style = context.style(40);
            let w = context.fonts.single(label, style).width.ceil() as i32 + s(48);
            let area = Rect::new(x, y, w.max(s(106)), s(106));
            let kind = Kind::Segment {
                label: (*label).into(),
                selected: *chosen,
                first: at == 0,
                last: at + 1 == choices.len(),
            };
            nodes.push(Node::new(theirs(area), kind));
            self.taps.push((area, choice.clone()));
            x += area.w;
        }
        y + s(106)
    }
}

impl Screen for SortFilter {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        draw_status_bar(canvas, context);
        let metrics = context.metrics;
        let s = |v| metrics.scale(v);
        self.taps.clear();
        let title = Rect::new(s(60), s(STATUS), s(800), s(112));
        let close = Kind::Icon(Icon(&icons::CLOSE), s(56));
        let mut nodes = vec![
            Node::new(theirs(title), words("Sort and filter", 48, true)),
            Node::new(theirs(close_area(context)), close),
        ];
        let y = s(STATUS + 105);
        let head = Rect::new(s(60), y, s(400), s(56));
        nodes.push(Node::new(theirs(head), words("Subject", 36, false)));
        let y = self.subjects(context, y + s(HEAD - CHIP_DROP), &mut nodes);
        let y = y + s(AIR + CHIP_DROP);

        let library = &context.covers.library;
        let (show, language, sort) = (library.filter.show, library.filter.language, library.sort);
        let choices = [
            ("All", Show::All),
            ("Unread", Show::Unread),
            ("Reading", Show::Reading),
            ("Finished", Show::Finished),
        ]
        .map(|(label, v)| (label, Choice::Show(v), v == show));
        let y = self.segments(context, y, &mut nodes, Some("Show"), &choices) + s(AIR);
        let choices = [
            ("All", Language::All),
            ("English", Language::English),
            ("বাংলা", Language::Bangla),
            ("اردو", Language::Urdu),
        ]
        .map(|(label, v)| (label, Choice::Language(v), v == language));
        let y = self.segments(context, y, &mut nodes, Some("Language"), &choices) + s(AIR);
        // Four side by side, the others under them.
        let choices = SORTS.map(|(v, _, label)| (label, Choice::Sort(v), v == sort));
        let mut y = y;
        for (at, row) in choices.chunks(4).enumerate() {
            let title = (at == 0).then_some("Sort by");
            y = self.segments(context, y, &mut nodes, title, row) + s(18);
        }
        components(canvas, context, nodes);
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        if close_area(context).contains(x, y) {
            return ScreenRequest::Back;
        }
        if y < context.metrics.scale(STATUS) {
            return ScreenRequest::Open(ScreenName::QuickPanel);
        }
        let choice = self.taps.iter().find(|t| t.0.contains(x, y));
        let Some((_, choice)) = choice else {
            return ScreenRequest::Nothing;
        };
        let library = &mut context.covers.library;
        match choice.clone() {
            Choice::Subject(subject) => {
                // An author or series picked elsewhere gives way.
                (library.filter.author, library.filter.series) = (None, None);
                library.filter.subject = subject;
            }
            Choice::Further(first) => {
                self.first = first;
                return ScreenRequest::Redraw(Refresh::Partial);
            }
            Choice::Show(show) => library.filter.show = show,
            Choice::Language(language) => library.filter.language = language,
            Choice::Sort(sort) => library.set_sort(sort),
        }
        library.arrange();
        ScreenRequest::Redraw(Refresh::Partial)
    }
}
