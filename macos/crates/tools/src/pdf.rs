use crate::cover::{decode, to_jpeg};
use crate::{Error, Result};
use image::GenericImageView;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::fs;
use std::path::Path;

const COVER_MARK: &[u8] = b"KashkolCover";
const PLUGIN_MARK: &[u8] = b"HasPDFCustomCover";
const LETTER: [f32; 4] = [0.0, 0.0, 612.0, 792.0];
const MAX_DEPTH: usize = 64;

fn load(path: &Path) -> Result<Document> {
    let doc = Document::load(path)?;
    if doc.is_encrypted() {
        return Err(Error::EncryptedPdf);
    }
    Ok(doc)
}

pub fn pdf_page_count(path: &Path) -> Result<u32> {
    let doc = Document::load(path)?;
    let count = doc.get_pages().len();
    if count == 0 {
        // Nothing of a password-protected file is loaded
        if doc.is_encrypted() {
            return Err(Error::EncryptedPdf);
        }
        return Err(Error::DamagedPdf("it has no pages".into()));
    }
    u32::try_from(count).map_err(|_| Error::DamagedPdf("too many pages".into()))
}

fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut dict = doc.get_dictionary(page).ok()?;
    for _ in 0..MAX_DEPTH {
        if let Ok(value) = dict.get(key) {
            return doc.dereference(value).ok().map(|(_, v)| v.clone());
        }
        dict = doc
            .get_dictionary(dict.get(b"Parent").ok()?.as_reference().ok()?)
            .ok()?;
    }
    None
}

fn page_size(doc: &Document, page: ObjectId) -> (f32, f32) {
    let numbers = inherited(doc, page, b"CropBox")
        .or_else(|| inherited(doc, page, b"MediaBox"))
        .and_then(|b| {
            let items = b.as_array().ok()?;
            let values: Option<Vec<f32>> = items
                .iter()
                .map(|i| doc.dereference(i).ok()?.1.as_float().ok())
                .collect();
            <[f32; 4]>::try_from(values?).ok()
        })
        .unwrap_or(LETTER);
    let (width, height) = (
        (numbers[2] - numbers[0]).abs(),
        (numbers[3] - numbers[1]).abs(),
    );
    if width < 1.0 || height < 1.0 {
        return (LETTER[2], LETTER[3]);
    }
    let rotated = inherited(doc, page, b"Rotate")
        .and_then(|r| r.as_i64().ok())
        .is_some_and(|r| r.rem_euclid(180) == 90);
    if rotated {
        (height, width)
    } else {
        (width, height)
    }
}

fn info_id(doc: &mut Document) -> ObjectId {
    match doc.trailer.get(b"Info").and_then(Object::as_reference) {
        Ok(id) if doc.get_dictionary(id).is_ok() => id,
        _ => {
            let direct = doc.trailer.get(b"Info").and_then(Object::as_dict).cloned();
            let id = doc.add_object(direct.unwrap_or_default());
            doc.trailer.set("Info", id);
            id
        }
    }
}

pub fn insert_pdf_cover(input: &Path, cover: &[u8], output: &Path) -> Result<()> {
    let image = decode(cover)?;
    let mut doc = load(input)?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let last = *pages
        .last()
        .ok_or_else(|| Error::DamagedPdf("it has no pages".into()))?;
    let (width, height) = page_size(&doc, last);

    let info = info_id(&mut doc);
    let has_cover = {
        let info = doc.get_dictionary(info)?;
        pages.len() > 1 && (info.has(COVER_MARK) || info.has(PLUGIN_MARK))
    };
    if has_cover {
        doc.delete_pages(&[1]);
    }

    let (image_width, image_height) = image.dimensions();
    let scale = (width / image_width as f32).min(height / image_height as f32);
    let (w, h) = (image_width as f32 * scale, image_height as f32 * scale);
    let jpeg = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => i64::from(image_width),
            "Height" => i64::from(image_height),
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
            "Filter" => "DCTDecode",
        },
        to_jpeg(&image)?,
    )
    .with_compression(false);
    let image_id = doc.add_object(jpeg);
    let numbers = [w, 0.0, 0.0, h, (width - w) / 2.0, (height - h) / 2.0];
    let content = Content {
        operations: vec![
            Operation::new("q", vec![]),
            Operation::new("cm", numbers.into_iter().map(Object::from).collect()),
            Operation::new("Do", vec!["Cover".into()]),
            Operation::new("Q", vec![]),
        ],
    };
    let content_id = doc.add_object(Stream::new(Dictionary::new(), content.encode()?));

    let catalog = doc.trailer.get(b"Root")?.as_reference()?;
    let old_root = doc.get_dictionary(catalog)?.get(b"Pages")?.as_reference()?;
    let new_root = doc.new_object_id();
    let count = doc.get_pages().len() + 1;
    let cover_page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => new_root,
        "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
        "Rotate" => 0,
        "Resources" => dictionary! { "XObject" => dictionary! { "Cover" => image_id } },
        "Contents" => content_id,
    });
    doc.objects.insert(
        new_root,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![cover_page.into(), old_root.into()],
            "Count" => i64::try_from(count).map_err(|_| Error::DamagedPdf("too many pages".into()))?,
        }),
    );
    doc.get_object_mut(old_root)?
        .as_dict_mut()?
        .set("Parent", new_root);
    doc.get_object_mut(catalog)?
        .as_dict_mut()?
        .set("Pages", new_root);
    doc.get_object_mut(info)?
        .as_dict_mut()?
        .set(COVER_MARK, Object::string_literal("true"));
    if has_cover {
        doc.prune_objects();
    }

    let mut name = output.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let part = output.with_file_name(name);
    let written = doc
        .save(&part)
        .and_then(|file| file.sync_all())
        .and_then(|()| fs::rename(&part, output));
    if let Err(e) = written {
        let _ = fs::remove_file(&part);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cover::tests::png;
    use lopdf::{EncryptionState, EncryptionVersion, Permissions, StringFormat};
    use std::path::PathBuf;

    fn sample(name: &str) -> PathBuf {
        let mut doc = Document::with_version("1.5");
        let root = doc.new_object_id();
        let kids: Vec<Object> = (0..3)
            .map(|i| {
                let text = format!("BT ({i}) Tj ET").into_bytes();
                let content = doc.add_object(Stream::new(Dictionary::new(), text));
                doc.add_object(
                    dictionary! {"Type" => "Page", "Parent" => root, "Contents" => content},
                )
                .into()
            })
            .collect();
        doc.objects.insert(
            root,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => 3, "Rotate" => 90,
                "MediaBox" => vec![0.into(), 0.into(), 400.into(), 600.into()],
            }),
        );
        let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => root});
        doc.trailer.set("Root", catalog);
        let path = std::env::temp_dir().join(format!("kashkol-{}-{name}.pdf", std::process::id()));
        doc.save(&path).unwrap();
        path
    }

    fn texts(path: &Path) -> Vec<String> {
        let doc = Document::load(path).unwrap();
        doc.get_pages()
            .into_values()
            .map(|p| String::from_utf8_lossy(&doc.get_page_content(p)).into_owned())
            .collect()
    }

    #[test]
    fn insert_and_replace() {
        let input = sample("in");
        let output = input.with_extension("out.pdf");
        assert_eq!(pdf_page_count(&input).unwrap(), 3);
        insert_pdf_cover(&input, &png(300, 200), &output).unwrap();
        let first = texts(&output);
        assert_eq!(first.len(), 4);
        assert!(
            first[0].contains("600.0 0.0 0.0 400.0 0.0 0.0 cm"),
            "{}",
            first[0]
        );
        assert_eq!(first[1..], texts(&input)[..]);

        insert_pdf_cover(&output, &png(200, 200), &output).unwrap();
        let second = texts(&output);
        assert_eq!(second.len(), 4);
        assert!(
            second[0].contains("400.0 0.0 0.0 400.0 100.0 0.0 cm"),
            "{}",
            second[0]
        );
        assert_eq!(second[1..], first[1..]);
        for path in [input, output] {
            fs::remove_file(path).unwrap();
        }
    }

    /// A one-page PDF whose catalog holds arrays inside arrays, written by
    /// hand as a writer would recurse on them too
    fn nested(depth: usize) -> Vec<u8> {
        let deep = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let objects = [
            format!("<< /Type /Catalog /Pages 2 0 R /X {deep} >>"),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R >>".to_string(),
        ];
        let mut pdf = "%PDF-1.5\n".to_string();
        let mut table = "xref\n0 4\n0000000000 65535 f \n".to_string();
        for (i, object) in objects.iter().enumerate() {
            table += &format!("{:010} 00000 n \n", pdf.len());
            pdf += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
        }
        let start = pdf.len();
        pdf += &format!("{table}trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
        pdf.into_bytes()
    }

    #[test]
    fn deep_nesting_does_not_abort() {
        let path = std::env::temp_dir().join(format!("kashkol-{}-deep.pdf", std::process::id()));
        fs::write(&path, nested(100_000)).unwrap();
        // An error or a result are both fine: the process must live on
        let _ = pdf_page_count(&path);
        let _ = insert_pdf_cover(&path, &png(9, 9), &path.with_extension("out.pdf"));
        let _ = fs::remove_file(path.with_extension("out.pdf"));
        fs::remove_file(path).unwrap();
    }

    fn encrypted(name: &str, user_password: &str) -> PathBuf {
        let path = sample(name);
        let mut doc = Document::load(&path).unwrap();
        let id = Object::String(vec![7; 16], StringFormat::Literal);
        doc.trailer.set("ID", vec![id.clone(), id]);
        let state = EncryptionState::try_from(EncryptionVersion::V1 {
            document: &doc,
            owner_password: "owner",
            user_password,
            permissions: Permissions::all(),
        })
        .unwrap();
        doc.encrypt(&state).unwrap();
        doc.save(&path).unwrap();
        path
    }

    #[test]
    fn password_protected() {
        let input = encrypted("locked", "secret");
        let output = input.with_extension("out.pdf");
        let counted = pdf_page_count(&input);
        assert!(matches!(counted, Err(Error::EncryptedPdf)), "{counted:?}");
        let refused = insert_pdf_cover(&input, &png(9, 9), &output);
        assert!(matches!(refused, Err(Error::EncryptedPdf)), "{refused:?}");
        assert!(!output.exists());
        fs::remove_file(input).unwrap();
    }

    #[test]
    fn owner_password_only() {
        let input = encrypted("owner", "");
        let output = input.with_extension("out.pdf");
        assert_eq!(pdf_page_count(&input).unwrap(), 3);
        insert_pdf_cover(&input, &png(9, 9), &output).unwrap();
        let written = texts(&output);
        assert_eq!(written.len(), 4);
        assert!(written[1].contains("(0) Tj"), "{}", written[1]);
        for path in [input, output] {
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn not_a_pdf() {
        let path = std::env::temp_dir().join(format!("kashkol-{}-bad.pdf", std::process::id()));
        fs::write(&path, b"nothing").unwrap();
        assert!(pdf_page_count(&path).is_err());
        assert!(insert_pdf_cover(&path, &png(9, 9), &path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"nothing");
        fs::remove_file(path).unwrap();
    }
}
