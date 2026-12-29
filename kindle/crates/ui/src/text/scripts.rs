//! Which script each piece of a text is in, and where a word may be cut.

use std::ops::{Range, RangeInclusive};

use super::Dots;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Script {
    Latin,
    Bengali,
    Arabic,
    /// Words with a letter only Noto Nastaliq Urdu has.
    Rare,
}

/// The blocks of Unicode the scripts are written in.
const BENGALI: RangeInclusive<u32> = 0x0980..=0x09ff;
const ARABIC: [RangeInclusive<u32>; 5] = [
    0x0600..=0x06ff,
    0x0750..=0x077f,
    0x08a0..=0x08ff,
    0xfb50..=0xfdff,
    0xfe70..=0xfeff,
];
/// Marks and joiners, before which a word is not cut: of Latin and Arabic,
/// then of Bengali, then the two joiners.
const JOINED: [RangeInclusive<u32>; 9] = [
    0x0300..=0x036f,
    0x064b..=0x065f,
    0x0670..=0x0670,
    0x06d6..=0x06ed,
    0x0981..=0x0983,
    0x09bc..=0x09bc,
    0x09be..=0x09cd,
    0x09d7..=0x09d7,
    0x200c..=0x200d,
];

pub(super) fn script_of(c: char) -> Option<Script> {
    let code = u32::from(c);
    match c {
        _ if BENGALI.contains(&code) => Some(Script::Bengali),
        _ if ARABIC.iter().any(|block| block.contains(&code)) => Some(Script::Arabic),
        _ if c.is_alphabetic() => Some(Script::Latin),
        // Spaces, digits, punctuation and joiners follow their neighbours.
        _ => None,
    }
}

/// Whether a character the Urdu font lacks may stay with Urdu letters: it has
/// the spaces and the joiners, and no digits, punctuation or Latin signs.
fn stays_in_urdu(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200f}')
}

/// Splits a run of one direction into pieces of one script, in reading order.
pub(super) fn script_runs(text: &str, dots: Dots) -> Vec<(Script, Range<usize>)> {
    let script_of = |c| match (c, dots) {
        ('…', Dots::Main) => Some(Script::Latin),
        _ => script_of(c),
    };
    let first = text.chars().find_map(script_of).unwrap_or(Script::Latin);
    let mut runs: Vec<(Script, Range<usize>)> = Vec::new();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let mut kind = script_of(c);
        let neighbour = runs.last().map_or(first, |run| run.0);
        if kind.is_none() && neighbour == Script::Arabic && !stays_in_urdu(c) {
            kind = Some(Script::Latin);
        }
        match runs.last_mut() {
            Some((current, range)) if kind.is_none_or(|k| k == *current) => range.end = end,
            _ => runs.push((kind.unwrap_or(first), at..end)),
        }
    }
    runs
}

/// Whether an Arabic-script letter never joins the one after it.
fn ends_a_joined_part(c: char) -> bool {
    matches!(
        c,
        'ء' | 'آ'
            | 'أ'
            | 'ؤ'
            | 'إ'
            | 'ا'
            | 'د'
            | 'ذ'
            | 'ر'
            | 'ز'
            | 'و'
            | 'ڈ'
            | 'ڑ'
            | 'ژ'
            | 'ۃ'
            | 'ے'
            | 'ۓ'
    )
}

/// Byte offsets where a word may be cut: not before a combining mark or a joiner,
/// nor after a Bengali hasanta, nor between two joined Urdu letters.
pub(super) fn break_points(word: &str) -> Vec<usize> {
    let mut points = Vec::new();
    let mut previous = None;
    // The last letter, past any marks.
    let mut letter = None;
    for (at, c) in word.char_indices() {
        let joined = JOINED.iter().any(|block| block.contains(&u32::from(c)));
        let arabic = |c: char| script_of(c) == Some(Script::Arabic) && c.is_alphabetic();
        let inside_part = arabic(c) && letter.is_some_and(|p| arabic(p) && !ends_a_joined_part(p));
        if at > 0 && !joined && !inside_part && !matches!(previous, Some('\u{09cd}' | '\u{200d}')) {
            points.push(at);
        }
        previous = Some(c);
        if !joined {
            letter = Some(c);
        }
    }
    points.push(word.len());
    points
}
