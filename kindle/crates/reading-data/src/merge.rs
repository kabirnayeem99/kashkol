//! Putting together what Kashkol and KOReader did to the same metadata since
//! Kashkol read it: a three-way merge, with the version read as the base.

use crate::annotation::{self, Annotation, AnnotationId};
use crate::lua::{Table, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The keys that together are the reading position
const POSITION: [&str; 4] = [
    "last_xpointer",
    "last_page",
    "percent_finished",
    "page_positions",
];

pub(crate) struct Newer {
    /// Ours is the later position, if both moved
    pub position: bool,
    /// Ours is the later change, if both changed the same value
    pub rest: bool,
}

pub(crate) fn merge(base: &Table, ours: &Table, theirs: &Table, newer: &Newer) -> Table {
    let mut out = tables(base, ours, theirs, newer.rest);

    let moved = |side: &Table| POSITION.iter().any(|k| side.get(k) != base.get(k));
    let from = if moved(ours) && (!moved(theirs) || newer.position) {
        ours
    } else {
        theirs
    };
    for key in POSITION {
        out.set(key, from.get(key).cloned());
    }

    if ours.get("annotations").is_some() || theirs.get("annotations").is_some() {
        let (list, resort) = annotations(base, ours, theirs);
        out.set(
            "annotations",
            Some(Table::from_list(list.into_iter().map(|a| a.0.into())).into()),
        );
        if resort {
            out.set("annotations_externally_modified", Some(true.into()));
        }
    }
    out
}

/// Each key from the side that changed it. Tables of named values, such as
/// `summary`, are merged key by key.
fn tables(base: &Table, ours: &Table, theirs: &Table, ours_newer: bool) -> Table {
    let mut out = theirs.clone();
    let keys: BTreeSet<_> = base.0.keys().chain(ours.0.keys()).collect();
    for key in keys {
        let (b, o, t) = (base.0.get(key), ours.0.get(key), theirs.0.get(key));
        if o == b || o == t {
            continue;
        }
        let value = match (o, t) {
            (Some(Value::Table(o)), Some(Value::Table(t))) if t != o => {
                let empty = Table::default();
                let b = match b {
                    Some(Value::Table(b)) => b,
                    _ => &empty,
                };
                Some(Value::Table(tables(b, o, t, ours_newer)))
            }
            _ if t == b || ours_newer => o.cloned(),
            _ => t.cloned(),
        };
        match value {
            Some(value) => out.0.insert(key.clone(), value),
            None => out.0.remove(key),
        };
    }
    out
}

/// United: everything either side has, less what one side removed and the
/// other left alone. Also whether the order needs checking.
fn annotations(base: &Table, ours: &Table, theirs: &Table) -> (Vec<Annotation>, bool) {
    let by_id = |t: &Table| -> BTreeMap<AnnotationId, Annotation> {
        annotation::of(t).into_iter().map(|a| (a.id(), a)).collect()
    };
    let base = by_id(base);
    let mut ours = by_id(ours);
    let mut out = Vec::new();
    for t in annotation::of(theirs) {
        let id = t.id();
        match (base.get(&id), ours.remove(&id)) {
            (b, Some(o)) => {
                let take_ours = Some(&t) == b || (Some(&o) != b && o.changed() > t.changed());
                out.push(if take_ours { o } else { t });
            }
            // Ours removed it, unless they changed it since
            (Some(b), None) if *b == t => {}
            _ => out.push(t),
        }
    }
    let mut added = false;
    for (id, o) in ours {
        if base.get(&id) != Some(&o) {
            let at = out.partition_point(|a| a.order() <= o.order());
            out.insert(at, o);
            added = true;
        }
    }
    (out, added)
}
