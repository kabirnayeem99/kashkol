//! KOReader's sort orders: `booklist.lua`, `sort.lua` and Lua's `table.sort`.

/// `table.sort` as LuaJIT implements it, so that ties and inconsistent
/// comparisons end up in the same places. Returns `false` where Lua would raise
/// "invalid order function".
pub(crate) fn lua_sort<T>(items: &mut [T], less: &impl Fn(&T, &T) -> bool) -> bool {
    if items.len() < 2 {
        return true;
    }
    sort_range(items, 0, items.len() - 1, less)
}

fn sort_range<T>(v: &mut [T], mut l: usize, mut u: usize, less: &impl Fn(&T, &T) -> bool) -> bool {
    while l < u {
        if less(&v[u], &v[l]) {
            v.swap(l, u);
        }
        if u - l == 1 {
            break;
        }
        let mut i = usize::midpoint(l, u);
        if less(&v[i], &v[l]) {
            v.swap(i, l);
        } else if less(&v[u], &v[i]) {
            v.swap(i, u);
        }
        if u - l == 2 {
            break;
        }
        // The pivot waits at `u - 1` and the partitioning below never moves it.
        let pivot = u - 1;
        v.swap(i, pivot);
        i = l;
        let mut j = pivot;
        loop {
            loop {
                i += 1;
                if !less(&v[i], &v[pivot]) {
                    break;
                }
                if i >= u {
                    return false;
                }
            }
            loop {
                j -= 1;
                if !less(&v[pivot], &v[j]) {
                    break;
                }
                if j <= l {
                    return false;
                }
            }
            if j < i {
                break;
            }
            v.swap(i, j);
        }
        v.swap(pivot, i);
        // Recurse into the smaller part, so the stack stays logarithmic.
        let (from, to);
        if i - l < u - i {
            (from, to) = (l, i.saturating_sub(1));
            l = i + 1;
        } else {
            (from, to) = (i + 1, u);
            u = i.saturating_sub(1);
        }
        if from < to && !sort_range(v, from, to, less) {
            return false;
        }
    }
    true
}

/// `natsort_conv` from `sort.lua`: a byte string whose plain order is the natural order.
pub(crate) fn natural_key(text: &[u8]) -> Box<[u8]> {
    /// The bytes that the marks and padding of a key are likely to add.
    const EXTRA_KEY_BYTES: usize = 8;
    let mut key = Vec::with_capacity(text.len() + EXTRA_KEY_BYTES);
    let mut dot = false;
    let mut at = 0;
    while at < text.len() {
        let start = at;
        while text.get(at) == Some(&b'0') {
            at += 1;
        }
        let significant = at;
        while text.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        let number = &text[start..at];
        let next = text.get(at).copied();
        at += usize::from(next.is_some());
        let mut rest = next;
        if number.is_empty() {
            if std::mem::take(&mut dot) {
                push_marked(&mut key, b'.');
            }
        } else {
            if dot {
                key.push(b'.');
                key.extend_from_slice(number);
            } else {
                let digits = &text[significant..start + number.len()];
                key.extend_from_slice(format!("{:03}", digits.len()).as_bytes());
                key.extend_from_slice(digits);
            }
            dot = rest == Some(b'.');
            if dot {
                rest = None;
            }
        }
        if let Some(byte) = rest {
            push_marked(&mut key, byte);
        }
    }
    if dot {
        push_marked(&mut key, b'.');
    }
    key.into_boxed_slice()
}

/// A NUL goes before ASCII and UTF-8 lead bytes, but not continuation bytes.
fn push_marked(key: &mut Vec<u8>, byte: u8) {
    const UTF8_CONTINUATION: std::ops::Range<u8> = 0x80..0xC0;
    if !UTF8_CONTINUATION.contains(&byte) {
        key.push(0);
    }
    key.push(byte);
}

/// What one entry is compared by, built once before sorting.
pub(crate) enum Key {
    /// Name order.
    Text(Box<[u8]>),
    Natural {
        key: Box<[u8]>,
        text: Box<[u8]>,
    },
    /// Newest first.
    Time(i64),
    /// Smallest first.
    Size(u64),
    Type {
        suffix: Box<[u8]>,
        folded_suffix: Box<[u8]>,
        text: Box<[u8]>,
    },
    Percent {
        opened: bool,
        percent: f64,
        text: Box<[u8]>,
        unopened_first: bool,
    },
    FinishedLast {
        percent: f64,
        key: Box<[u8]>,
        text: Box<[u8]>,
    },
    /// Authors, series or keywords, then title.
    Group {
        group: Box<[u8]>,
        folded_group: Box<[u8]>,
        index: Option<f64>,
        title: Box<[u8]>,
    },
    Title(Box<[u8]>),
    Rating {
        rating: f64,
        title: Box<[u8]>,
    },
}

pub(crate) fn less(a: &Key, b: &Key) -> bool {
    use Key::*;
    match (a, b) {
        (Text(a), Text(b)) | (Title(a), Title(b)) => a < b,
        (Natural { key: ka, text: a }, Natural { key: kb, text: b }) => (ka, a) < (kb, b),
        (Time(a), Time(b)) => a > b,
        (Size(a), Size(b)) => a < b,
        (
            Type {
                suffix: sa,
                folded_suffix: fa,
                text: a,
            },
            Type {
                suffix: sb,
                folded_suffix: fb,
                text: b,
            },
        ) => {
            if sa != sb {
                fa < fb
            } else {
                a < b
            }
        }
        (
            Percent {
                opened: oa,
                percent: pa,
                text: a,
                unopened_first,
            },
            Percent {
                opened: ob,
                percent: pb,
                text: b,
                ..
            },
        ) => match (oa == ob, oa) {
            (true, true) => pa < pb,
            (true, false) => a < b,
            _ => {
                if *unopened_first {
                    *ob
                } else {
                    *oa
                }
            }
        },
        (
            FinishedLast {
                percent: pa,
                key: ka,
                text: a,
            },
            FinishedLast {
                percent: pb,
                key: kb,
                text: b,
            },
        ) => {
            if pa == pb {
                (ka, a) < (kb, b)
            } else if *pa == 1.0 {
                false
            } else if *pb == 1.0 {
                true
            } else {
                pa > pb
            }
        }
        (
            Group {
                group: ga,
                folded_group: fa,
                index: ia,
                title: a,
            },
            Group {
                group: gb,
                folded_group: fb,
                index: ib,
                title: b,
            },
        ) => {
            if ga != gb {
                fa < fb
            } else if let (Some(ia), Some(ib)) = (ia, ib) {
                ia < ib
            } else {
                a < b
            }
        }
        (
            Rating {
                rating: ra,
                title: a,
            },
            Rating {
                rating: rb,
                title: b,
            },
        ) => {
            if ra != rb {
                ra > rb
            } else {
                a < b
            }
        }
        // One sort builds one kind of key.
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_keys_pad_numbers() {
        assert_eq!(&*natural_key(b"a007"), b"\0a0017");
        assert_eq!(&*natural_key(b"1.5."), b"0011.5\0.");
        assert!(natural_key(b"book 2") < natural_key(b"book 10"));
    }

    #[test]
    fn sorts_every_length_and_survives_bad_comparisons() {
        for len in 0..200_u32 {
            let mut items: Vec<u32> = (0..len).map(|i| (i * 7919) % 101).collect();
            let mut expected = items.clone();
            expected.sort_unstable();
            assert!(lua_sort(&mut items, &|a, b| a < b));
            assert_eq!(items, expected);
            // Always true is as inconsistent as a comparison can be.
            lua_sort(&mut items, &|_, _| true);
        }
    }
}
