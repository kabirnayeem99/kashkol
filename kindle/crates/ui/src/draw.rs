//! Drawing only what changed, and saying which parts of the screen that was.
//!
//! [`crate::ui::Ui`] uses this for its own pages. A page the app puts together
//! from [`Node`]s keeps a [`Retained`] of its own.

use crate::canvas::{BLACK, Canvas, Rect, WHITE};
use crate::data::Data;
use crate::icons::Painter;
use crate::text::Fonts;
use crate::widgets::{Kind, Node, Painting, ScreenSize};

/// How the panel should show a change. Ordered from quickest to cleanest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Refresh {
    /// For pressed buttons and typing.
    Fast,
    Normal,
    /// Flashing, clears ghosts.
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damage {
    /// The smallest rectangle holding every pixel that changed here.
    pub area: Rect,
    pub refresh: Refresh,
    /// Every pixel in it was, and now is, either black or white.
    pub black_and_white: bool,
}

/// The nodes now on the canvas.
#[derive(Default)]
pub struct Retained {
    drawn: Vec<Node>,
    /// Areas to draw again although their nodes did not change.
    stale: Vec<Rect>,
}

impl Retained {
    pub fn nodes(&self) -> &[Node] {
        &self.drawn
    }

    /// Frees the nodes; the next picture draws everything.
    pub fn forget(&mut self) {
        *self = Retained::default();
    }

    /// Something else drew here: draw it again next time.
    pub fn spoil(&mut self, area: Rect) {
        self.stale.push(area);
    }

    /// Draws what differs between the last nodes and these. Buffers needed for
    /// drawing are freed again before it returns.
    pub fn render(
        &mut self,
        screen_size: ScreenSize,
        canvas: &mut Canvas,
        fonts: &mut Fonts,
        data: &dyn Data,
        nodes: Vec<Node>,
        refresh: Refresh,
    ) -> Vec<Damage> {
        let mut damage = Vec::new();
        let mut dirty: Vec<Rect> = std::mem::take(&mut self.stale);
        // Where a list moved: from the top of its scroll bar to the bottom.
        let mut moved = Rect::default();
        for i in 0..nodes.len().max(self.drawn.len()) {
            let (new, old) = (nodes.get(i), self.drawn.get(i));
            if new != old {
                let both = [new, old].into_iter().flatten();
                for node in both.filter(|n| n.kind != Kind::Hit) {
                    dirty.push(node.area);
                    if matches!(node.kind, Kind::Arrow { .. } | Kind::ScrollBar { .. }) {
                        moved = moved.union(node.area);
                    }
                }
            }
        }
        // The list, its bar and its triangles go to the panel as one.
        if !moved.is_empty() {
            let mut whole = moved;
            dirty.retain(|area| {
                let beside = area.y < moved.bottom() && area.bottom() > moved.y;
                if beside {
                    whole = whole.union(*area);
                }
                !beside
            });
            dirty.push(whole);
        }
        merge(&mut dirty);
        let before = canvas.clip();
        let mut painter = Painter::default();
        let mut old = Vec::new();
        for &area in &dirty {
            let area = area.intersect(canvas.bounds());
            if area.is_empty() {
                continue;
            }
            copy(canvas, area, &mut old);
            for node in &nodes {
                let part = node.area.intersect(area);
                if part.is_empty() || node.kind == Kind::Hit {
                    continue;
                }
                canvas.set_clip(part);
                let mut painting = Painting {
                    screen_size,
                    fonts,
                    icons: &mut painter,
                };
                painting.node(canvas, node, data);
            }
            if let Some((changed, black_and_white)) = compare(canvas, area, &old) {
                damage.push(Damage {
                    area: changed,
                    refresh,
                    black_and_white,
                });
            }
        }
        canvas.set_clip(before);
        if refresh == Refresh::Full {
            damage.clear();
            damage.push(Damage {
                area: canvas.bounds(),
                refresh,
                black_and_white: false,
            });
        }
        self.drawn = nodes;
        damage
    }

    /// Inverts `area` as the mark of a pressed control, and draws it again the
    /// next time.
    pub fn press(&mut self, canvas: &mut Canvas, area: Rect, inner: Rect) -> Option<Damage> {
        let inner = inner.intersect(canvas.clip());
        let mut old = Vec::new();
        copy(canvas, inner, &mut old);
        canvas.invert(inner);
        self.stale.push(area);
        compare(canvas, inner, &old).map(|(area, black_and_white)| Damage {
            area,
            refresh: Refresh::Fast,
            black_and_white,
        })
    }
}

fn copy(canvas: &Canvas, area: Rect, into: &mut Vec<u8>) {
    into.clear();
    let width = canvas.width() as usize;
    for y in area.y..area.bottom() {
        let start = y as usize * width + area.x as usize;
        into.extend_from_slice(&canvas.pixels[start..start + area.w as usize]);
    }
}

/// The smallest rectangle of `area` that differs from `old`, and whether it was
/// and is pure black and white.
fn compare(canvas: &Canvas, area: Rect, old: &[u8]) -> Option<(Rect, bool)> {
    let width = canvas.width() as usize;
    let row = |y: i32| {
        let start = y as usize * width + area.x as usize;
        &canvas.pixels[start..start + area.w as usize]
    };
    let (mut left, mut right, mut top, mut bottom) = (area.w, 0, area.h, 0);
    for (i, was) in old.chunks_exact(area.w.max(1) as usize).enumerate() {
        let now = row(area.y + i as i32);
        let Some(first) = was.iter().zip(now).position(|(a, b)| a != b) else {
            continue;
        };
        let last = was
            .iter()
            .zip(now)
            .rposition(|(a, b)| a != b)
            .unwrap_or(first);
        left = left.min(first as i32);
        right = right.max(last as i32 + 1);
        top = top.min(i as i32);
        bottom = i as i32 + 1;
    }
    if bottom == 0 {
        return None;
    }
    let changed = Rect::new(area.x + left, area.y + top, right - left, bottom - top);
    let plain = |p: &u8| *p == BLACK || *p == WHITE;
    let black_and_white = (top..bottom).all(|i| {
        let columns = left as usize..right as usize;
        let was = &old[i as usize * area.w as usize..][columns.clone()];
        was.iter().all(plain) && row(area.y + i)[columns].iter().all(plain)
    });
    Some((changed, black_and_white))
}

/// Joins areas that touch, so that the panel gets few refreshes.
fn merge(areas: &mut Vec<Rect>) {
    let mut i = 0;
    while i < areas.len() {
        let mut grown = false;
        let mut j = i + 1;
        while j < areas.len() {
            if areas[i].touches(areas[j]) {
                let other = areas.swap_remove(j);
                areas[i] = areas[i].union(other);
                grown = true;
            } else {
                j += 1;
            }
        }
        if !grown {
            i += 1;
        }
    }
}
