//! Numbers in a search and how they are compared.

/// More decimals than any stored number has
const MAX_DECIMALS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Number {
    Rating,
    Progress,
    Pages,
    Words,
    SeriesIndex,
    Highlights,
}

pub(super) fn comparison(value: &str) -> (Op, &str) {
    for (sign, op) in [
        (">=", Op::Ge),
        ("<=", Op::Le),
        ("!=", Op::Ne),
        (">", Op::Gt),
        ("<", Op::Lt),
        ("=", Op::Eq),
        ("!", Op::Ne),
    ] {
        if let Some(rest) = value.strip_prefix(sign) {
            return (op, rest.trim());
        }
    }
    (Op::Eq, value.trim())
}

/// The number and how many decimals were typed
pub(super) fn number(text: &str) -> Option<(f64, usize)> {
    let n: f64 = text.parse().ok().filter(|n: &f64| n.is_finite())?;
    let decimals = text
        .split_once('.')
        .map_or(0, |(_, d)| d.len().min(MAX_DECIMALS));
    Some((n, decimals))
}
