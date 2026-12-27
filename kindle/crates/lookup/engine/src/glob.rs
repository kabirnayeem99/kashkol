//! `g_pattern_spec`: `*` is any run of characters, `?` any one character.

pub fn matches(pattern: &[u32], text: &[u32]) -> bool {
    let (mut p, mut t) = (0, 0);
    // Where to resume after a mismatch: the last `*` and what it has eaten.
    let mut star = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(&c) if c == u32::from('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&c) if c == u32::from('?') || c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => {
                let Some((star_p, star_t)) = star else {
                    return false;
                };
                (p, t) = (star_p + 1, star_t + 1);
                star = Some((star_p, star_t + 1));
            }
        }
    }
    pattern[p..].iter().all(|&c| c == u32::from('*'))
}

#[cfg(test)]
mod tests {
    fn matches(pattern: &str, text: &str) -> bool {
        let chars = |s: &str| s.chars().map(u32::from).collect::<Vec<_>>();
        super::matches(&chars(pattern), &chars(text))
    }

    #[test]
    fn wildcards() {
        assert!(matches("a*c", "abbbc"));
        assert!(matches("کت?ب", "کتاب"));
        assert!(matches("*", ""));
        assert!(!matches("a?", "a"));
        assert!(!matches("*b", "abc"));
    }
}
