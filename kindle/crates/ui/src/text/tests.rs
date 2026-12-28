use ab_glyph_rasterizer::Rasterizer;
use rustybuzz::Face;
use rustybuzz::ttf_parser::GlyphId;

use super::outline::rasterize;
use super::*;

#[test]
fn scripts_are_split_and_neutrals_stay_with_their_neighbour() {
    let runs = script_runs("প্রজেক্ট Hail, اردو", Dots::Neighbour);
    let kinds: Vec<Script> = runs.iter().map(|r| r.0).collect();
    assert_eq!(kinds, [Script::Bengali, Script::Latin, Script::Arabic]);
}

#[test]
fn no_glyph_floods_its_rectangle() {
    let fonts = std::env::var_os("KASHKOL_FONTS").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
        std::path::PathBuf::from,
    );
    let data = std::fs::read(fonts.join("Mutala-Regular.ttf")).unwrap();
    let face = Face::from_slice(&data, 0).unwrap();
    let mut rasterizer = Rasterizer::new(1, 1);
    let mut flooded = Vec::new();
    for glyph in 0..face.number_of_glyphs() {
        let Some(bounds) = face.glyph_bounding_box(GlyphId(glyph)) else {
            continue;
        };
        // Caption sizes, with the left edge on a whole pixel and a hair
        // to either side, where rounding goes wrong.
        for px in [26.0, 30.0, 34.0] {
            let scale = px / face.units_per_em() as f32;
            let edge = 800.0 - f32::from(bounds.x_min) * scale;
            for gx in [edge.next_down().next_down(), edge.next_down(), edge] {
                if rasterize(&mut rasterizer, &face, glyph, scale, (gx, 200.0)).is_none() {
                    continue;
                }
                let mut corner = 0.0;
                rasterizer.for_each_pixel(|_, coverage| corner = coverage);
                if corner > 0.01 {
                    flooded.push((glyph, px, gx));
                }
            }
        }
    }
    assert!(
        flooded.is_empty(),
        "{}, such as {:?}",
        flooded.len(),
        flooded.first()
    );
}

#[test]
fn a_wide_word_shrinks_before_it_is_cut() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
    let mut fonts = Fonts::open(&folder).expect("the fonts");
    let style = Style::new(30.0);
    let wide = fonts.single("Extraordinarily", style).width;
    let lines = fonts.wrap("Extraordinarily", style, wide * 0.9, 2);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].px < 30.0 && lines[0].px >= 30.0 * SMALLEST);
    let lines = fonts.wrap("Extraordinarily", style, wide * 0.4, 2);
    assert_eq!((lines.len(), lines[0].px), (2, 30.0 * SMALLEST));
}

#[test]
fn words_are_not_cut_inside_a_syllable() {
    // ক্ষি is one syllable.
    assert_eq!(break_points("ক্ষিক"), [12, 15]);
}

#[test]
fn urdu_is_cut_only_between_joined_parts() {
    // کتاب: ک ت ا are joined; only after the alef may it be cut.
    assert_eq!(break_points("کتاب"), [6, 8]);
}

fn fonts() -> Fonts {
    let folder = std::env::var_os("KASHKOL_FONTS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
        PathBuf::from,
    );
    Fonts::open(&folder).expect("set KASHKOL_FONTS to the font folder")
}

const LONG: [&str; 5] = [
    "An Extraordinarily Long Title About Nothing In Particular That Goes On",
    "চাঁদের পাহাড়ে ক্ষুদ্র কর্ণফুলী শ্রাবণের বৃষ্টিতে ভেজা এক দীর্ঘ গল্প",
    "پرانے شہر کی ایک بہت لمبی کہانی جو کبھی ختم نہیں ہوتی اور چلتی رہتی ہے",
    "Mixed بچوں کی کتاب and বাংলা title with words in three scripts",
    "Supercalifragilisticexpialidociousnessandmorewithoutanyspacesatall",
];

#[test]
fn titles_take_two_lines_and_authors_one() {
    let mut fonts = fonts();
    let style = Style::own(25.0);
    for text in LONG {
        for limit in [1, 2] {
            let lines = fonts.wrap(text, style, 230.0, limit);
            assert_eq!(lines.len(), limit, "{text}");
            for line in &lines {
                assert!(line.width <= 231.0, "{text}: {}", line.width);
            }
            // The ellipsis: at the right end, or the left for right-to-left.
            let last = lines.last().unwrap();
            let dots = fonts
                .single("…", Style::own(last.px))
                .glyphs
                .first()
                .map(|g| g.id);
            let end = if last.rtl {
                last.glyphs.first()
            } else {
                last.glyphs.last()
            };
            assert_eq!(end.map(|g| g.id), dots, "{text}");
        }
    }
}

#[test]
fn lining_figures_are_all_of_one_width() {
    let mut fonts = fonts();
    let style = Style::new(40.0);
    let ones = fonts.single("1111", style).width;
    assert_eq!(ones, fonts.single("8888", style).width);
    assert_ne!(ones, fonts.single("1111", Style::own(40.0)).width);
}

#[test]
fn the_ellipsis_follows_its_neighbour_or_stays_in_the_main_font() {
    let mut fonts = fonts();
    let dots = fonts.single("…", Style::new(40.0)).glyphs[0].id;
    // Right to left, so the ellipsis is drawn first.
    let neighbour = fonts.single("دریا…", Style::new(40.0)).glyphs[0].id;
    let main = fonts.single("دریا…", Style::own(40.0)).glyphs[0].id;
    assert_eq!(main, dots);
    assert_ne!(neighbour, dots);
}

#[test]
fn urdu_stays_through_a_screen_drawn_inside_another() {
    let mut fonts = fonts();
    fonts.start_screen();
    fonts.single("دریا", Style::new(40.0));
    fonts.start_screen();
    fonts.end_screen();
    fonts.end_screen();
    assert!(fonts.urdu_loaded());
    fonts.start_screen();
    fonts.end_screen();
    assert!(!fonts.urdu_loaded());
}

#[test]
fn italics_are_read_when_first_set_and_given_back() {
    let mut fonts = fonts();
    let style = Style::new(40.0);
    fonts.single("Plain", style);
    assert!(fonts.italic.is_none() && fonts.bold_italic.is_none());
    fonts.wrap_flat("Leaning", &[(7, ITALIC)], style, 600.0);
    assert!(fonts.italic.is_some() && fonts.bold_italic.is_some());
    fonts.release();
    assert!(fonts.italic.is_none() && fonts.bold_italic.is_none());
}
