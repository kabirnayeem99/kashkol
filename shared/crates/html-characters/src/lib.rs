//! The characters HTML writes as names and numbers, such as `&eacute;` and
//! `&#233;`.

mod names;

use std::borrow::Cow;

use names::NAMES;

const DECIMAL: u32 = 10;
const HEX: u32 = 16;
/// No reference is longer, from its `&` to its `;`
const MOST_BYTES: usize = 34;

/// What a name such as `eacute` stands for: one character, for some names two.
pub fn named(name: &str) -> Option<(char, Option<char>)> {
    let index = NAMES.binary_search_by_key(&name, |&(name, ..)| name).ok()?;
    let (_, first, second) = NAMES[index];
    let second = char::from_u32(second).filter(|&c| c != '\0');
    Some((char::from_u32(first)?, second))
}

/// The character with this number. As in HTML, 128 to 159 mean those of
/// Windows-1252.
pub fn numbered(number: u32) -> Option<char> {
    const WINDOWS_1252: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    /// The number of the first character above.
    const FIRST: u32 = 128;
    number
        .checked_sub(FIRST)
        .and_then(|at| WINDOWS_1252.chars().nth(at as usize))
        .or_else(|| char::from_u32(number))
        .filter(|&c| c != '\0')
}

/// What the reference at the start of `text`, its `&`, stands for, and how many
/// bytes it takes. None if there is no whole one.
pub fn reference(text: &str) -> Option<((char, Option<char>), usize)> {
    let end = text.bytes().take(MOST_BYTES).position(|b| b == b';')?;
    let name = text.get(1..end)?;
    let characters = match name.strip_prefix('#') {
        Some(number) => {
            let number = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, HEX),
                None => number.parse(),
            };
            (numbered(number.ok()?)?, None)
        }
        None => named(name)?,
    };
    Some((characters, end + 1))
}

/// `text` with the characters its references stand for. What is no reference
/// stays as it is.
pub fn decode(text: &str) -> Cow<'_, str> {
    let Some(first) = text.find('&') else {
        return Cow::Borrowed(text);
    };
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..first]);
    let mut rest = &text[first..];
    while !rest.is_empty() {
        let length = match reference(rest) {
            Some(((first, second), length)) => {
                out.push(first);
                out.extend(second);
                length
            }
            None => {
                out.push('&');
                1
            }
        };
        rest = &rest[length..];
        let next = rest.find('&').unwrap_or(rest.len());
        out.push_str(&rest[..next]);
        rest = &rest[next..];
    }
    Cow::Owned(out)
}

/// A digit more at the end of `value`, for readers that go letter by letter.
pub fn decimal(value: u32, digit: char) -> u32 {
    with_digit(value, DECIMAL, digit)
}

/// As [`decimal`], for the numbers written with an `x`.
pub fn hexadecimal(value: u32, digit: char) -> u32 {
    with_digit(value, HEX, digit)
}

fn with_digit(value: u32, base: u32, digit: char) -> u32 {
    value
        .wrapping_mul(base)
        .wrapping_add(digit.to_digit(base).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_numbers_become_their_characters() {
        assert_eq!(decode("caf&eacute; &amp; t&#233;"), "café & té");
        assert_eq!(decode("&#x9A8;&#2470;&#xEA;"), "নদê");
        assert_eq!(decode("&#146;tis &ndash; &hellip;"), "’tis – …");
        assert_eq!(decode("می&zwnj;رود"), "می\u{200c}رود");
    }

    #[test]
    fn what_is_no_reference_stays() {
        for text in [
            "", "no", "a & b", "&", "&bogus;", "&#;", "&#0;", "&;", "এ&ক;", "&amp",
        ] {
            assert_eq!(decode(text), text);
        }
    }

    #[test]
    fn the_names_are_in_the_order_they_are_searched_in() {
        assert!(NAMES.is_sorted_by(|a, b| a.0 < b.0));
        assert!(NAMES.iter().all(|n| n.0.len() + 2 <= MOST_BYTES));
    }
}
