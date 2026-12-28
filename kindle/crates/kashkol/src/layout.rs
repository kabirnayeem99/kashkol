//! Sizes for the screen in use. Every figure is given for 300 ppi and scaled.
//!
//! The grid is worked out once and kept in a small file in the app's folder.

use std::fs;
use std::path::Path;

/// Raised when the arithmetic below changes, so kept files are worked out again.
const VERSION: u32 = 1;

const MARGIN: i32 = 60;
const GAP: i32 = 32;
const MIN_COVER: i32 = 214;
const MIN_COLUMNS: i32 = 3;
const HEADER: i32 = 110;
/// The least room under a cover for its two title lines.
const CAPTION: i32 = 100;

/// The screen a layout is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
    pub rotation: i32,
}

impl Key {
    /// The Paperwhite 4.
    pub const PW4: Key = Key {
        width: 1072,
        height: 1448,
        dpi: 300,
        rotation: 3,
    };

    /// `v` at 300 ppi, in this screen's pixels.
    pub fn scale(&self, v: i32) -> i32 {
        v * self.dpi / 300
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub key: Key,
    pub columns: i32,
    pub rows: i32,
    pub cover_width: i32,
    pub cover_height: i32,
}

impl Layout {
    pub fn compute(key: Key) -> Layout {
        let (margin, gap) = (key.scale(MARGIN), key.scale(GAP));
        let room = key.width - 2 * margin;
        let columns = ((room + gap) / (key.scale(MIN_COVER) + gap).max(1)).max(MIN_COLUMNS);
        let cover_width = (room - (columns - 1) * gap) / columns;
        let cover_height = cover_width * 3 / 2;
        let below_header = key.height - key.scale(HEADER);
        let rows = (below_header / (cover_height + key.scale(CAPTION))).max(1);
        Layout {
            key,
            columns,
            rows,
            cover_width,
            cover_height,
        }
    }

    pub fn scale(&self, v: i32) -> i32 {
        self.key.scale(v)
    }

    /// The cover of the library's grid: a little smaller than the columns
    /// allow, so that the titles under them have air.
    pub fn grid_cover(&self) -> (i32, i32) {
        let width = self.cover_width - self.scale(10);
        (width, width * 3 / 2)
    }

    pub fn margin(&self) -> i32 {
        self.scale(MARGIN)
    }

    pub fn gap(&self) -> i32 {
        self.scale(GAP)
    }

    pub fn header(&self) -> i32 {
        self.scale(HEADER)
    }

    pub fn row_height(&self) -> i32 {
        (self.key.height - self.header()) / self.rows
    }

    pub fn books_per_screen(&self) -> usize {
        (self.columns * self.rows) as usize
    }

    fn encode(&self) -> String {
        format!(
            "kashkol-layout {VERSION}\nwidth={}\nheight={}\ndpi={}\nrotation={}\n\
             columns={}\nrows={}\ncover_width={}\ncover_height={}\nend\n",
            self.key.width,
            self.key.height,
            self.key.dpi,
            self.key.rotation,
            self.columns,
            self.rows,
            self.cover_width,
            self.cover_height,
        )
    }

    /// The kept layout, if the file is whole, for this screen and sensible.
    fn decode(text: &str, key: Key) -> Option<Layout> {
        let body = text
            .strip_prefix(&format!("kashkol-layout {VERSION}\n"))?
            .strip_suffix("end\n")?;
        let value = |name: &str| -> Option<i32> {
            body.lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))?
                .parse()
                .ok()
        };
        let kept = Key {
            width: value("width")?,
            height: value("height")?,
            dpi: value("dpi")?,
            rotation: value("rotation")?,
        };
        let layout = Layout {
            key: kept,
            columns: value("columns")?,
            rows: value("rows")?,
            cover_width: value("cover_width")?,
            cover_height: value("cover_height")?,
        };
        let sensible = (1..=40).contains(&layout.columns)
            && (1..=40).contains(&layout.rows)
            && (8..=key.width).contains(&layout.cover_width)
            && layout.cover_width * layout.columns <= key.width
            && layout.cover_height == layout.cover_width * 3 / 2
            && layout.cover_height * layout.rows <= key.height;
        (kept == key && sensible).then_some(layout)
    }

    /// Reads the layout kept in `file`, or works it out and keeps it. The second
    /// value is `true` when it was worked out, so kept covers may be the wrong size.
    pub fn load(file: Option<&Path>, key: Key) -> (Layout, bool) {
        let kept = file
            .and_then(|f| fs::read_to_string(f).ok())
            .and_then(|text| Layout::decode(&text, key));
        if let Some(layout) = kept {
            return (layout, false);
        }
        let layout = Layout::compute(key);
        if let Some(file) = file {
            // If it cannot be written the value in memory serves.
            let temporary = file.with_extension("tmp");
            if fs::write(&temporary, layout.encode())
                .and_then(|()| fs::rename(&temporary, file))
                .is_err()
            {
                let _ = fs::remove_file(temporary);
            }
        }
        (layout, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(width: i32, height: i32, dpi: i32) -> Key {
        Key {
            width,
            height,
            dpi,
            rotation: 3,
        }
    }

    #[test]
    fn the_grid_on_each_screen() {
        for (screen, columns, rows, cover) in [
            (key(1072, 1448, 300), 4, 3, (214, 321)),
            (key(1236, 1648, 300), 4, 3, (255, 382)),
            (key(1264, 1680, 300), 4, 3, (262, 393)),
            (key(1860, 2480, 300), 7, 5, (221, 331)),
            (key(600, 800, 167), 4, 3, (120, 180)),
        ] {
            let l = Layout::compute(screen);
            assert_eq!(
                (l.columns, l.rows, (l.cover_width, l.cover_height)),
                (columns, rows, cover),
                "{screen:?}"
            );
            assert!(
                2 * l.margin() + l.columns * l.cover_width + (l.columns - 1) * l.gap()
                    <= screen.width
            );
            assert_eq!(Layout::decode(&l.encode(), screen), Some(l));
        }
    }

    #[test]
    fn a_damaged_or_foreign_file_is_replaced() {
        let folder = std::env::temp_dir().join(format!("kashkol-layout-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("layout");
        let good = Layout::compute(Key::PW4);
        assert_eq!(Layout::load(Some(&file), Key::PW4), (good, true));
        assert_eq!(Layout::load(Some(&file), Key::PW4), (good, false));
        let text = good.encode();
        for bad in [
            "",
            "rubbish",
            &text[..text.len() - 6],
            &text.replace("columns=4", "columns=0"),
            &text.replace("cover_width=214", "cover_width=999999999"),
            &text.replace("kashkol-layout 1", "kashkol-layout 0"),
        ] {
            fs::write(&file, bad).unwrap();
            assert_eq!(Layout::load(Some(&file), Key::PW4), (good, true), "{bad}");
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        // Another screen replaces it.
        let other = key(600, 800, 167);
        assert!(Layout::load(Some(&file), other).1);
        assert_eq!(
            Layout::load(Some(&file), other),
            (Layout::compute(other), false)
        );
        // Nowhere to write.
        let nowhere = folder.join("no/such/layout");
        assert_eq!(Layout::load(Some(&nowhere), Key::PW4), (good, true));
        fs::remove_dir_all(folder).unwrap();
    }
}
