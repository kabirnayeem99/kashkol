//! Whether a stored value is what a search asks for.

use super::meaning::Text;
use super::number::Op;
use crate::fold::for_search;
use crate::model::CustomValue;

impl Text {
    pub(super) fn matches(&self, value: &str) -> bool {
        if self.exact {
            value == self.text
        } else {
            value.contains(&self.text)
        }
    }
}

/// For the value of an identifier, which is not folded yet
pub(super) fn identifier(wanted: &Text) -> impl Fn(&str) -> bool + '_ {
    let text = squeezed(&wanted.text);
    move |v| {
        let v = squeezed(&for_search(v));
        if wanted.exact {
            v == text
        } else {
            v.contains(&text)
        }
    }
}

/// The folded texts of a custom column's stored value
pub(super) fn custom_texts(json: &str) -> Vec<String> {
    let texts = match serde_json::from_str(json) {
        Ok(CustomValue::Text(t)) => vec![without_markup(&t)],
        Ok(CustomValue::List(list)) => list,
        Ok(CustomValue::Series { name, .. }) => vec![name],
        _ => Vec::new(),
    };
    texts.iter().map(|t| for_search(t)).collect()
}

/// `!=` matches what equals, for the caller to turn round
pub(super) fn custom_number(json: &str, op: Op, n: f64) -> bool {
    let value = match serde_json::from_str(json) {
        Ok(CustomValue::Integer(i)) => i as f64,
        Ok(CustomValue::Float(f)) => f,
        _ => return false,
    };
    match op {
        Op::Eq | Op::Ne => value == n,
        Op::Lt => value < n,
        Op::Le => value <= n,
        Op::Gt => value > n,
        Op::Ge => value >= n,
    }
}

pub(super) fn custom_bool(json: &str, wanted: bool) -> bool {
    matches!(serde_json::from_str(json), Ok(CustomValue::Bool(b)) if b == wanted)
}

/// At the precision typed. `!=` matches what equals, for the caller to turn round.
pub(super) fn custom_date(date: &str, op: Op, day: &str) -> bool {
    let precise = date.get(..day.len());
    if matches!(op, Op::Eq | Op::Ne) {
        return precise == Some(day);
    }
    let length = day.len().min(date.len());
    let (Some(a), Some(b)) = (date.get(..length), day.get(..length)) else {
        return false;
    };
    match op {
        Op::Lt => a < b,
        Op::Le => a <= b,
        Op::Gt => a > b,
        _ => a >= b,
    }
}

/// Whether a custom column's stored value counts as one
pub(super) fn has_custom(json: &str) -> bool {
    !matches!(serde_json::from_str(json), Ok(CustomValue::List(l)) if l.is_empty())
}

pub(super) fn without_markup(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag = &rest[start + 1..];
        let is_tag = tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        match tag.find('>').filter(|_| is_tag) {
            Some(end) => {
                out.push(' ');
                rest = &tag[end + 1..];
            }
            None => {
                out.push('<');
                rest = tag;
            }
        }
    }
    out.push_str(rest);
    out.replace("&nbsp;", " ")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

/// Letters and digits only, so that the hyphens of an ISBN do not matter
fn squeezed(folded: &str) -> String {
    folded.split_whitespace().collect()
}
