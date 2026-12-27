//! The original's fuzzy search: its edit distance (with transpositions and its
//! shortcuts) and its list of the closest headwords.

use crate::unicode;

/// How many words the list holds.
const LIST_SIZE: usize = 10;
/// Only distances below this are accepted.
const MAX_DISTANCE: usize = 3;
/// Longer headwords are not compared; this bounds the distance matrix.
pub const MAX_CANDIDATE_CHARS: usize = 1024;

#[derive(Clone)]
struct Slot {
    word: Option<Vec<u8>>,
    distance: usize,
}

#[derive(Clone)]
pub struct Candidates {
    slots: [Slot; LIST_SIZE],
    /// The worst distance still worth adding; it falls as the list fills.
    limit: usize,
}

/// Scratch buffers reused for every headword.
#[derive(Default)]
pub struct Matcher {
    query: Vec<u32>,
    word: Vec<u32>,
    matrix: Vec<usize>,
}

impl Matcher {
    pub fn new(query: &[u8]) -> Self {
        Self {
            query: unicode::chars(query).map(unicode::lower_char).collect(),
            ..Self::default()
        }
    }

    /// Whether any headword at all could be close enough to the query.
    pub fn can_match(&self) -> bool {
        !self.query.is_empty() && self.query.len() < MAX_CANDIDATE_CHARS + MAX_DISTANCE
    }

    pub fn offer(&mut self, word: &[u8], list: &mut Candidates) {
        let query_length = self.query.len();
        // Cheap test on bytes before decoding: a character has at least one.
        if query_length.saturating_sub(word.len()) >= list.limit {
            return;
        }
        let length = if word.is_ascii() {
            word.len()
        } else {
            unicode::chars(word).take(MAX_CANDIDATE_CHARS + 1).count()
        };
        if length > MAX_CANDIDATE_CHARS || length.abs_diff(query_length) >= list.limit {
            return;
        }
        self.word.clear();
        // A longer headword is compared only up to the query's length.
        let compared = unicode::chars(word).take(query_length);
        self.word.extend(compared.map(unicode::lower_char));
        let distance = edit_distance(&self.word, &self.query, list.limit, &mut self.matrix);
        // Short queries must match more closely than their own length.
        if distance < list.limit && distance < query_length {
            list.add(word, distance);
        }
    }
}

impl Candidates {
    pub fn new() -> Self {
        let empty = Slot {
            word: None,
            distance: MAX_DISTANCE,
        };
        Self {
            slots: std::array::from_fn(|_| empty.clone()),
            limit: MAX_DISTANCE,
        }
    }

    fn add(&mut self, word: &[u8], distance: usize) {
        let mut replaced = 0;
        for (at, slot) in self.slots.iter().enumerate() {
            if slot.word.as_deref() == Some(word) {
                return;
            }
            if slot.distance == self.limit {
                replaced = at;
            }
        }
        self.slots[replaced] = Slot {
            word: Some(word.to_vec()),
            distance,
        };
        self.limit = self
            .slots
            .iter()
            .map(|s| s.distance)
            .fold(distance, usize::max);
    }

    /// The words, closest first and in dictionary order among equals.
    pub fn into_words(self) -> Vec<Vec<u8>> {
        let mut found: Vec<(usize, Vec<u8>)> = self
            .slots
            .into_iter()
            .filter_map(|slot| slot.word.map(|word| (slot.distance, word)))
            .collect();
        found.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| unicode::stardict_cmp(&a.1, &b.1))
        });
        found.into_iter().map(|(_, word)| word).collect()
    }
}

/// `EditDistance::CalEditDistance`. The result is only exact below `limit`.
fn edit_distance(s: &[u32], t: &[u32], limit: usize, d: &mut Vec<usize>) -> usize {
    let prefix = s.iter().zip(t).take_while(|(a, b)| a == b).count();
    let (mut s, mut t) = (&s[prefix..], &t[prefix..]);
    while let ([head_s @ .., last_s], [head_t @ .., last_t]) = (s, t)
        && last_s == last_t
    {
        (s, t) = (head_s, head_t);
    }
    if s.is_empty() || t.is_empty() {
        return s.len() + t.len();
    }
    if t.len() < s.len() {
        (s, t) = (t, s);
    }
    let difference = t.len() - s.len();
    if difference >= limit {
        return difference;
    }
    // d[j * n + i] is the distance between s[..i] and t[..j].
    let (n, m) = (s.len() + 1, t.len() + 1);
    d.clear();
    d.extend(0..n);
    d.resize(n * m, 0);
    for k in 1..m {
        d[k * n] = k;
    }
    let cell = |d: &mut [usize], i: usize, j: usize| {
        let cost = usize::from(s[i - 1] != t[j - 1]);
        let mut best = (d[(j - 1) * n + i] + 1)
            .min(d[j * n + i - 1] + 1)
            .min(d[(j - 1) * n + i - 1] + cost);
        if i >= 2
            && j >= 2
            && best == d[(j - 2) * n + i - 2] + 2
            && s[i - 2] == t[j - 1]
            && s[i - 1] == t[j - 2]
        {
            best -= 1;
        }
        d[j * n + i] = best;
    };
    for i in 1..n {
        let j = difference + i;
        for row in 1..j {
            cell(d, i, row);
        }
        for column in 1..=i {
            cell(d, column, j);
        }
        if d[j * n + i] >= limit {
            return d[j * n + i];
        }
    }
    d[n * m - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distance(a: &str, b: &str) -> usize {
        let a: Vec<u32> = a.chars().map(u32::from).collect();
        let b: Vec<u32> = b.chars().map(u32::from).collect();
        edit_distance(&a, &b, MAX_DISTANCE, &mut Vec::new())
    }

    #[test]
    fn distance_counts_transposition_once() {
        assert_eq!(distance("test", "tent"), 1);
        assert_eq!(distance("abcd", "acbd"), 1);
        assert_eq!(distance("kitten", "kitten"), 0);
        assert_eq!(distance("a", "abc"), 2);
        assert!(distance("abcdef", "uvwxyz") >= MAX_DISTANCE);
    }

    #[test]
    fn list_keeps_the_closest_ten() {
        let mut matcher = Matcher::new(b"word");
        let mut list = Candidates::new();
        // Cut to the query's length, this one is a perfect match.
        matcher.offer(b"wordx", &mut list);
        // And all of these are one letter off.
        for letter in (b'a'..=b'c').chain(b'e'..=b'z') {
            matcher.offer(&[b'w', b'o', b'r', letter, b'x'], &mut list);
        }
        matcher.offer(b"wordx", &mut list);
        let words = list.into_words();
        assert_eq!(words.len(), LIST_SIZE);
        assert_eq!(words[0], b"wordx");
        assert_eq!(words.iter().filter(|w| *w == b"wordx").count(), 1);
    }
}
