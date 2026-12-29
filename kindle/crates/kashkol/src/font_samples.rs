//! A line of each reading font in a language, to choose between them.

use std::path::Path;

use ui::data::Language;

/// The regular file of each of [`crate::reader::appearance::FONTS`], in its order.
const FONT_FILES: [&str; 2] = ["Mutala-Regular.ttf", "MutalaNastaliq-Regular.ttf"];

/// The greys of one line per font, `width` by `height`. A font without the
/// sample's letters leaves them to the other one, as the book's pages do.
pub(crate) fn lines(
    fonts: &Path,
    language: Language,
    width: usize,
    height: usize,
) -> Vec<Option<Vec<u8>>> {
    let text = match language {
        Language::English => "A quiet evening by the river",
        Language::Bangla => "নদীর ধারে বিকেল নামে",
        Language::Urdu => "دریا کے کنارے شام ہوئی",
    };
    let line = |file: &str| ui::text::sample(&fonts.join(file), text, width, height);
    let made = FONT_FILES.map(|file| line(file).or_else(|| FONT_FILES.into_iter().find_map(line)));
    made.into()
}
