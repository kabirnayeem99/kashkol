//! The per-book appearance, under the names KOReader uses. Only what is set is
//! written, so the rest of KOReader's choices for the book stay.

use crate::lua::{Table, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    Justified,
    Left,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Appearance {
    pub font_face: Option<String>,
    pub font_size: Option<f64>,
    /// 0 is normal, more is bolder
    pub font_weight: Option<f64>,
    /// Percent
    pub line_spacing: Option<f64>,
    /// Left and right
    pub side_margins: Option<(f64, f64)>,
    pub top_margin: Option<f64>,
    pub bottom_margin: Option<f64>,
    pub publisher_styles: Option<bool>,
    pub publisher_fonts: Option<bool>,
    pub hyphenation: Option<bool>,
    /// KOReader's 0 (off) to 3 (best)
    pub kerning: Option<f64>,
    /// KOReader's gamma index; 15 is none
    pub gamma: Option<f64>,
    /// 0 off, 1 native, 2 automatic
    pub hinting: Option<f64>,
    /// The width of a space and how far it may be narrowed, both percent
    pub word_spacing: Option<(f64, f64)>,
    /// Percent of letter spacing added to justify a line
    pub word_expansion: Option<f64>,
    /// The bottom margin follows the top one
    pub same_margins: Option<bool>,
    /// Kashkol's own, which KOReader keeps but does not use
    pub alignment: Option<Alignment>,
    /// The names of the values Kashkol set itself. KOReader writes all of its
    /// own into every book, so the rest do not count as they stand
    pub exact: Vec<String>,
}

fn pair(t: &Table, name: &str) -> Option<(f64, f64)> {
    t.table(name)
        .and_then(|m| match *m.list().collect::<Vec<_>>().as_slice() {
            [Value::Number(a), Value::Number(b)] => Some((*a, *b)),
            _ => None,
        })
}

impl Appearance {
    pub(crate) fn read(t: &Table) -> Self {
        let flag = |name| t.number(name).map(|n| n != 0.0);
        Self {
            font_face: t.str("font_face").map(Into::into),
            font_size: t.number("copt_font_size"),
            font_weight: t.number("copt_font_base_weight"),
            line_spacing: t.number("copt_line_spacing"),
            side_margins: pair(t, "copt_h_page_margins"),
            top_margin: t.number("copt_t_page_margin"),
            bottom_margin: t.number("copt_b_page_margin"),
            publisher_styles: flag("copt_embedded_css"),
            publisher_fonts: flag("copt_embedded_fonts"),
            hyphenation: t.bool("hyphenation"),
            kerning: t.number("copt_font_kerning"),
            gamma: t.number("copt_font_gamma"),
            hinting: t.number("copt_font_hinting"),
            word_spacing: pair(t, "copt_word_spacing"),
            word_expansion: t.number("copt_word_expansion"),
            same_margins: flag("copt_sync_t_b_page_margins"),
            exact: t
                .table("kashkol")
                .and_then(|k| k.str("exact"))
                .map(|names| names.split_whitespace().map(Into::into).collect())
                .unwrap_or_default(),
            alignment: t
                .table("kashkol")
                .and_then(|k| match k.str("alignment").as_deref() {
                    Some("justified") => Some(Alignment::Justified),
                    Some("left") => Some(Alignment::Left),
                    _ => None,
                }),
        }
    }

    pub(crate) fn write(&self, t: &mut Table) {
        let mut set = |name: &str, value: Option<Value>| {
            if value.is_some() {
                t.set(name, value);
            }
        };
        let flag = |b: bool| Value::Number(f64::from(u8::from(b)));
        set("font_face", self.font_face.as_deref().map(Value::from));
        set("copt_font_size", self.font_size.map(Value::from));
        set("copt_font_base_weight", self.font_weight.map(Value::from));
        set("copt_line_spacing", self.line_spacing.map(Value::from));
        set(
            "copt_h_page_margins",
            self.side_margins
                .map(|(l, r)| Table::from_list([l.into(), r.into()]).into()),
        );
        set("copt_t_page_margin", self.top_margin.map(Value::from));
        set("copt_b_page_margin", self.bottom_margin.map(Value::from));
        set("copt_embedded_css", self.publisher_styles.map(flag));
        set("copt_embedded_fonts", self.publisher_fonts.map(flag));
        set("hyphenation", self.hyphenation.map(Value::from));
        set("copt_font_kerning", self.kerning.map(Value::from));
        set("copt_font_gamma", self.gamma.map(Value::from));
        set("copt_font_hinting", self.hinting.map(Value::from));
        set(
            "copt_word_spacing",
            self.word_spacing
                .map(|(a, b)| Table::from_list([a.into(), b.into()]).into()),
        );
        set("copt_word_expansion", self.word_expansion.map(Value::from));
        set("copt_sync_t_b_page_margins", self.same_margins.map(flag));
        let exact = self.exact.join(" ");
        let had = matches!(t.table("kashkol"), Some(own) if own.get("exact").is_some());
        if had || !exact.is_empty() {
            let mut own = t.table("kashkol").cloned().unwrap_or_default();
            own.set("exact", (!exact.is_empty()).then(|| exact.as_str().into()));
            t.set("kashkol", Some(own.into()));
        }
        if let Some(alignment) = self.alignment {
            let mut own = t.table("kashkol").cloned().unwrap_or_default();
            let name = match alignment {
                Alignment::Justified => "justified",
                Alignment::Left => "left",
            };
            own.set("alignment", Some(name.into()));
            t.set("kashkol", Some(own.into()));
        }
    }
}
