//! The per-book look, under the names KOReader uses. Only what is set is
//! written, so the rest of KOReader's choices for the book stay.

use crate::lua::{Table, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    Justified,
    Left,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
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
    /// Kashkol's own, which KOReader keeps but does not use
    pub alignment: Option<Alignment>,
}

impl Look {
    pub(crate) fn read(t: &Table) -> Self {
        let flag = |name| t.number(name).map(|n| n != 0.0);
        Self {
            font_face: t.str("font_face").map(Into::into),
            font_size: t.number("copt_font_size"),
            font_weight: t.number("copt_font_base_weight"),
            line_spacing: t.number("copt_line_spacing"),
            side_margins: t.table("copt_h_page_margins").and_then(|m| {
                match *m.list().collect::<Vec<_>>().as_slice() {
                    [Value::Number(l), Value::Number(r)] => Some((*l, *r)),
                    _ => None,
                }
            }),
            top_margin: t.number("copt_t_page_margin"),
            bottom_margin: t.number("copt_b_page_margin"),
            publisher_styles: flag("copt_embedded_css"),
            publisher_fonts: flag("copt_embedded_fonts"),
            hyphenation: t.bool("hyphenation"),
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
