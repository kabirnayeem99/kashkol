//! Small PDFs made for the tests, with made-up text.

use std::fmt::Write as _;

/// The standard fonts the pages may name, none of them held in the file.
pub const FONTS: [&str; 5] = [
    "Helvetica",
    "Times-Roman",
    "Courier-Bold",
    "Symbol",
    "ZapfDingbats",
];

pub struct Page {
    pub size: (u32, u32),
    /// Drawing operators; the fonts are /F0 to /F4, as in [`FONTS`].
    pub content: String,
}

/// A line of text with its left end at `(x, y)` from the bottom left.
pub fn line(font: usize, size: u32, x: u32, y: u32, text: &str) -> String {
    format!("BT /F{font} {size} Tf {x} {y} Td ({text}) Tj ET\n")
}

/// A document of these pages; `contents` names pages (from 0) with a depth.
pub fn pdf(pages: &[Page], contents: &[(u32, usize, &str)]) -> Vec<u8> {
    let mut objects: Vec<String> = vec![String::new(), String::new()];
    let fonts = FONTS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            objects.push(format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{name} >>"
            ));
            format!("/F{i} {} 0 R ", objects.len())
        })
        .collect::<String>();
    let mut kids = Vec::new();
    for page in pages {
        let length = page.content.len();
        objects.push(format!(
            "<< /Length {length} >>\nstream\n{}\nendstream",
            page.content
        ));
        let stream = objects.len();
        let (w, h) = page.size;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {stream} 0 R \
             /Resources << /Font << {fonts}>> >> >>"
        ));
        kids.push(objects.len());
    }
    // One level under each of the first depth.
    let mut outline = String::new();
    if !contents.is_empty() {
        let root = objects.len() + 1;
        objects.push(String::new());
        let numbers: Vec<usize> = (0..contents.len()).map(|i| root + 1 + i).collect();
        let parent = |i: usize| {
            (0..i)
                .rev()
                .find(|&j| contents[j].1 < contents[i].1)
                .map_or(root, |j| numbers[j])
        };
        let beside = |i: usize, after: bool| {
            let others: Vec<usize> = if after {
                (i + 1..contents.len()).collect()
            } else {
                (0..i).rev().collect()
            };
            others
                .into_iter()
                .find(|&j| parent(j) == parent(i))
                .map(|j| numbers[j])
        };
        for (i, &(page, _, title)) in contents.iter().enumerate() {
            let mut entry = format!(
                "<< /Title ({title}) /Parent {} 0 R /Dest [{} 0 R /Fit]",
                parent(i),
                kids[page as usize]
            );
            if let Some(n) = beside(i, false) {
                write!(entry, " /Prev {n} 0 R").unwrap();
            }
            if let Some(n) = beside(i, true) {
                write!(entry, " /Next {n} 0 R").unwrap();
            }
            let children: Vec<usize> = (0..contents.len())
                .filter(|&j| parent(j) == numbers[i])
                .collect();
            if let (Some(&first), Some(&last)) = (children.first(), children.last()) {
                write!(
                    entry,
                    " /First {} 0 R /Last {} 0 R",
                    numbers[first], numbers[last]
                )
                .unwrap();
            }
            entry.push_str(" >>");
            objects.push(entry);
        }
        let top: Vec<usize> = (0..contents.len()).filter(|&j| parent(j) == root).collect();
        objects[root - 1] = format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R >>",
            numbers[top[0]],
            numbers[top[top.len() - 1]]
        );
        outline = format!(" /Outlines {root} 0 R");
    }
    objects[0] = format!("<< /Type /Catalog /Pages 2 0 R{outline} >>");
    let list: String = kids.iter().map(|k| format!("{k} 0 R ")).collect();
    objects[1] = format!("<< /Type /Pages /Kids [{list}] /Count {} >>", kids.len());
    write_file(&objects, "")
}

pub fn write_file(objects: &[String], trailer: &str) -> Vec<u8> {
    let mut file = String::from("%PDF-1.6\n");
    let mut places = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        places.push(file.len());
        write!(file, "{} 0 obj\n{object}\nendobj\n", i + 1).unwrap();
    }
    let table = file.len();
    write!(file, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).unwrap();
    for place in places {
        writeln!(file, "{place:010} 00000 n ").unwrap();
    }
    write!(
        file,
        "trailer\n<< /Size {} /Root 1 0 R {trailer}>>\nstartxref\n{table}\n%%EOF\n",
        objects.len() + 1
    )
    .unwrap();
    file.into_bytes()
}
