//! The pieces of a book's details page, put together as the app would.

mod common;

use std::path::Path;

use common::{Sample, fonts, load, save, sixteen};
use ui::book;
use ui::canvas::{Canvas, Rect};
use ui::draw::{Refresh, Retained};
use ui::rich::{BOLD, ITALIC, Paragraph, Run, SUBSCRIPT, SUPERSCRIPT, Sort, UNDERLINE};
use ui::screens::Block;
use ui::scroll;
use ui::text::Fonts;
use ui::widgets::{Act, Node, ScreenSize};

fn p(sort: Sort, runs: &[(&str, u8)]) -> Paragraph {
    let runs = runs.iter().map(|&(text, style)| Run {
        text: text.into(),
        style,
    });
    Paragraph {
        sort,
        runs: runs.collect(),
    }
}

fn english() -> Vec<Paragraph> {
    use Sort::*;
    vec![
        p(Heading, &[("About this book", 0)]),
        p(
            Text,
            &[
                ("A clockmaker leaves a hill town with ", 0),
                ("one trunk and a lantern", BOLD),
                (", and writes home from ", 0),
                ("every port", ITALIC),
                (". The letters grow shorter as the sea grows wider", 0),
                ("2", SUPERSCRIPT),
                (" until only drawings arrive, of H", 0),
                ("2", SUBSCRIPT),
                ("O and ", 0),
                ("tide tables", UNDERLINE),
                (".", 0),
            ],
        ),
        p(
            Bullet { depth: 0 },
            &[
                ("Winner of a ", 0),
                ("made-up", BOLD | ITALIC),
                (" prize", 0),
            ],
        ),
        p(
            Bullet { depth: 1 },
            &[("In the category of long letters home", 0)],
        ),
        p(
            Numbered {
                number: 1,
                depth: 0,
            },
            &[("The town", 0)],
        ),
        p(
            Numbered {
                number: 2,
                depth: 0,
            },
            &[("The sea, and what the sea did not give back", 0)],
        ),
        p(Divider, &[]),
        p(
            Quote,
            &[(
                "A quiet, patient book that keeps its own time and asks the reader to keep it too.",
                ITALIC,
            )],
        ),
    ]
}

fn bangla() -> Vec<Paragraph> {
    use Sort::*;
    vec![
        p(Heading, &[("বইটি নিয়ে", 0)]),
        p(
            Text,
            &[
                ("নদীর ধারের ", 0),
                ("পুরোনো বাড়িতে", BOLD),
                (" তাঁর বোন প্রতিটি চিঠি ", 0),
                ("যত্ন করে", ITALIC),
                (" রাখেন, আর অপেক্ষা করেন ", 0),
                ("বর্ষা শেষ হওয়ার", UNDERLINE),
                ("।", 0),
            ],
        ),
        p(Bullet { depth: 0 }, &[("প্রথম খণ্ড: শহর", 0)]),
        p(
            Numbered {
                number: 2,
                depth: 1,
            },
            &[("দ্বিতীয় খণ্ড: সমুদ্র এবং যা সে ফিরিয়ে দেয়নি", 0)],
        ),
        p(
            Quote,
            &[("একটি শান্ত, ধৈর্যশীল বই, যা নিজের সময় নিজেই রাখে।", 0)],
        ),
    ]
}

fn urdu() -> Vec<Paragraph> {
    use Sort::*;
    vec![
        p(Heading, &[("کتاب کے بارے میں", 0)]),
        p(
            Text,
            &[
                ("دریا کنارے کے اس گھر میں ", 0),
                ("ایک گھڑی", BOLD),
                (" ہمیشہ چلتی رہتی ہے، جسے وہ ", 0),
                ("ہر رات", UNDERLINE),
                (" چابی دیتی ہے۔", 0),
            ],
        ),
        p(Bullet { depth: 0 }, &[("پہلا حصہ: شہر", 0)]),
        p(
            Numbered {
                number: 2,
                depth: 0,
            },
            &[("دوسرا حصہ: سمندر اور جو اس نے واپس نہیں دیا", 0)],
        ),
        p(
            Quote,
            &[("ایک خاموش اور صابر کتاب، جو اپنا وقت خود رکھتی ہے۔", ITALIC)],
        ),
    ]
}

fn mixed() -> Vec<Paragraph> {
    use Sort::*;
    vec![
        p(
            Text,
            &[
                ("The sister's word for it is ", 0),
                ("অপেক্ষা", BOLD),
                (", waiting, and in her letters also ", 0),
                ("انتظار", BOLD),
                (" (intezar), which she underlines.", 0),
            ],
        ),
        p(
            Text,
            &[
                ("ندی کے کنارے ", 0),
                ("The Lantern", ITALIC),
                (" نام کی کشتی رکی رہتی ہے۔", 0),
            ],
        ),
        p(Divider, &[]),
        p(
            Text,
            &[(
                "Years later a child finds the trunk again, and the clocks inside it still keep the time of a town that no longer exists.",
                0,
            )],
        ),
    ]
}

const CHIPS: [&str; 6] = [
    "Fiction",
    "Sea stories",
    "বাংলা অনুবাদ",
    "خطوط",
    "Family",
    "Nineteenth century",
];

fn page(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    about: &[Paragraph],
    open: bool,
    all: bool,
) -> Vec<Block> {
    let (x, width) = (
        screen_size.s(50),
        screen_size.width - screen_size.s(50 + 110),
    );
    let more = Act::Back;
    let mut blocks = vec![book::rating(screen_size, 7, x)];
    blocks.extend(book::description(
        screen_size,
        fonts,
        about,
        x,
        width,
        open,
        more,
    ));
    blocks.push(book::chips(screen_size, fonts, &CHIPS, x, width, all, more));
    for (label, value) in [
        ("Language", "English"),
        ("Added", "25 June"),
        ("File", "EPUB · 1.2 MB"),
    ] {
        blocks.push(book::fact(screen_size, fonts, label, value, x, width));
    }
    blocks
}

fn draw(
    screen_size: ScreenSize,
    fonts: &mut Fonts,
    about: &[Paragraph],
    open: bool,
    top: &mut usize,
) -> (Canvas, Vec<Node>) {
    let mut canvas = Canvas::new(screen_size.width as u32, screen_size.height as u32);
    let mut nodes = Vec::new();
    let backdrop = ui::widgets::Kind::Fill(ui::canvas::WHITE);
    nodes.push(Node::new(canvas.bounds(), backdrop));
    let body = Rect::new(
        0,
        screen_size.s(40),
        screen_size.width,
        screen_size.height - screen_size.s(40),
    );
    let blocks = page(screen_size, fonts, about, open, open);
    scroll::lay(screen_size, body, blocks, top, &mut nodes);
    let mut screen = Retained::default();
    let data = Sample::new();
    screen.render(
        screen_size,
        &mut canvas,
        fonts,
        &data,
        nodes.clone(),
        Refresh::Normal,
    );
    (canvas, nodes)
}

#[test]
fn a_details_page() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut fonts = fonts();
    for (name, about, open) in [
        ("book", english(), false),
        ("book-english", english(), true),
        ("book-bangla", bangla(), true),
        ("book-urdu", urdu(), true),
        ("book-mixed", mixed(), true),
    ] {
        let (canvas, _) = draw(ScreenSize::PW4, &mut fonts, &about, open, &mut 0);
        let path = folder.join(format!("{name}.png"));
        if std::env::var_os("KASHKOL_BLESS").is_some() {
            save(&path, &canvas);
            continue;
        }
        let now: Vec<u8> = canvas.pixels.iter().map(|&p| sixteen(p)).collect();
        assert!(load(&path) == Some(now), "{name} changed");
    }
}

#[test]
fn everything_stays_on_the_screen_and_can_be_reached() {
    let mut fonts = fonts();
    let all = [english(), bangla(), urdu(), mixed()].concat();
    for screen_size in [
        ScreenSize::PW4,
        ScreenSize::new(600, 800, 167),
        ScreenSize::new(1860, 2480, 300),
    ] {
        let mut top = 0;
        loop {
            let (canvas, nodes) = draw(screen_size, &mut fonts, &all, true, &mut top);
            for node in &nodes {
                assert_eq!(node.area.intersect(canvas.bounds()), node.area, "{node:?}");
            }
            let next = nodes.iter().find_map(|n| match n.act {
                Some(Act::Scroll { to, .. }) if to > top => Some(to),
                _ => None,
            });
            match next {
                Some(to) => top = to,
                None => break,
            }
        }
    }
}

#[test]
fn a_closed_description_cuts_at_a_line_with_the_way_to_the_rest() {
    let mut fonts = fonts();
    let screen_size = ScreenSize::PW4;
    let mut lines = |text: &[Paragraph], open| {
        book::description(screen_size, &mut fonts, text, 0, 900, open, Act::Back).len()
    };
    assert_eq!(lines(&english(), false), 7);
    assert!(lines(&english(), true) > 7);
    assert_eq!(lines(&ui::rich::plain("Short."), false), 1);
    // Empty paragraphs and doubled dividers take no room.
    let empty = ui::rich::plain("One.\n\n\n  \nTwo.");
    assert_eq!(lines(&empty, false), 2);
}
