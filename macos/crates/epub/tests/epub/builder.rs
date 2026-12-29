use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use kashkol_epub::{clean_up_book, CleanUpOptions, CleanUpReport};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;

pub struct Epub {
    pub files: Vec<(String, Vec<u8>)>,
    pub mimetype_first: bool,
    version: &'static str,
    manifest: Vec<(String, String, String)>,
    spine: Vec<String>,
    metadata: String,
    guide: String,
    spine_attributes: String,
}

impl Epub {
    pub fn new() -> Self {
        let mut book = Self {
            files: Vec::new(),
            mimetype_first: true,
            version: "2.0",
            manifest: Vec::new(),
            spine: Vec::new(),
            metadata: "    <meta name=\"cover\" content=\"img\"/>\n".into(),
            guide: String::new(),
            spine_attributes: String::new(),
        };
        book.page("one", "one.xhtml", page("", "<p>First chapter.</p>"));
        book.page("two", "two.xhtml", page("", "<p>Second chapter.</p>"));
        book.item("css", "style.css", "text/css", "p { margin: 0 }\n");
        book.item("img", "cover.jpg", "image/jpeg", "not really a jpeg");
        let toc = ncx(&["one.xhtml", "two.xhtml#x"]);
        book.item("ncx", "toc.ncx", "application/x-dtbncx+xml", &toc);
        book
    }

    pub fn version3(&mut self) -> &mut Self {
        self.version = "3.0";
        self
    }

    pub fn file(&mut self, name: &str, content: impl AsRef<[u8]>) -> &mut Self {
        self.files.retain(|(n, _)| n != name);
        self.files
            .push((name.to_owned(), content.as_ref().to_owned()));
        self
    }

    pub fn remove_item(&mut self, id: &str) -> &mut Self {
        if let Some(at) = self.manifest.iter().position(|(i, ..)| i == id) {
            let (_, href, _) = self.manifest.remove(at);
            self.files.retain(|(n, _)| *n != format!("OEBPS/{href}"));
        }
        self
    }

    pub fn entry(&mut self, id: &str, href: &str, attributes: &str) -> &mut Self {
        self.manifest
            .push((id.into(), href.into(), attributes.into()));
        self
    }

    pub fn item(
        &mut self,
        id: &str,
        href: &str,
        media_type: &str,
        content: impl AsRef<[u8]>,
    ) -> &mut Self {
        self.entry(id, href, &format!("media-type=\"{media_type}\""));
        self.file(&format!("OEBPS/{href}"), content)
    }

    pub fn page(&mut self, id: &str, href: &str, content: impl AsRef<[u8]>) -> &mut Self {
        self.spine.push(id.into());
        self.item(id, href, "application/xhtml+xml", content)
    }

    pub fn spine(&mut self, id: &str) -> &mut Self {
        self.spine.push(id.into());
        self
    }

    pub fn spine_attributes(&mut self, attributes: &str) -> &mut Self {
        self.spine_attributes = format!(" {attributes}");
        self
    }

    pub fn metadata(&mut self, xml: &str) -> &mut Self {
        self.metadata.push_str(&format!("    {xml}\n"));
        self
    }

    pub fn no_cover_meta(&mut self) -> &mut Self {
        self.metadata.clear();
        self
    }

    pub fn guide(&mut self, kind: &str, href: &str) -> &mut Self {
        self.guide.push_str(&format!(
            "    <reference type=\"{kind}\" href=\"{href}\"/>\n"
        ));
        self
    }

    fn opf(&self) -> String {
        let items: String = self
            .manifest
            .iter()
            .map(|(id, href, attributes)| {
                format!("    <item id=\"{id}\" href=\"{href}\" {attributes}/>\n")
            })
            .collect();
        let spine: String = self
            .spine
            .iter()
            .map(|id| format!("    <itemref idref=\"{id}\"/>\n"))
            .collect();
        let guide = match self.guide.as_str() {
            "" => String::new(),
            references => format!("  <guide>\n{references}  </guide>\n"),
        };
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"{}\" unique-identifier=\"uid\">\n  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n    <dc:title>T</dc:title>\n    <dc:language>en</dc:language>\n    <dc:identifier id=\"uid\">x</dc:identifier>\n{}  </metadata>\n  <manifest>\n{items}  </manifest>\n  <spine toc=\"ncx\"{}>\n{spine}  </spine>\n{guide}</package>\n",
            self.version, self.metadata, self.spine_attributes
        )
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut files = self.files.clone();
        let has = |name: &str| self.files.iter().any(|(n, _)| n == name);
        if !has("META-INF/container.xml") {
            files.insert(0, ("META-INF/container.xml".into(), CONTAINER.into()));
        }
        if !has("OEBPS/content.opf") {
            files.push(("OEBPS/content.opf".into(), self.opf().into()));
        }
        let mimetype = ("mimetype".to_owned(), b"application/epub+zip".to_vec());
        if self.mimetype_first {
            files.insert(0, mimetype);
        } else {
            files.push(mimetype);
        }
        zip_files(&files)
    }

    pub fn write_to(&self, directory: &Path) -> PathBuf {
        let path = directory.join("in.epub");
        std::fs::write(&path, self.bytes()).unwrap();
        path
    }
}

pub fn zip_files(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        let method = if name == "mimetype" {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        writer.start_file(name.as_str(), options).unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

pub fn page(head: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\">\n<head>\n<title>T</title>\n{head}</head>\n<body>{body}</body>\n</html>"
    )
}

pub fn ncx(targets: &[&str]) -> String {
    let points: String = targets
        .iter()
        .enumerate()
        .map(|(i, target)| {
            format!(
                "    <navPoint id=\"n{0}\" playOrder=\"{0}\">\n      <navLabel><text>{target}</text></navLabel>\n      <content src=\"{target}\"/>\n    </navPoint>\n",
                i + 1
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\">\n  <head/>\n  <docTitle><text>T</text></docTitle>\n  <navMap>\n{points}  </navMap>\n</ncx>"
    )
}

pub fn read_zip(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .filter_map(|index| {
            let mut file = zip.by_index(index).unwrap();
            if file.is_dir() {
                return None;
            }
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            Some((
                String::from_utf8(file.name_raw().to_owned()).unwrap(),
                content,
            ))
        })
        .collect()
}

pub struct Cleaned {
    pub report: CleanUpReport,
    pub files: Vec<(String, Vec<u8>)>,
}

impl Cleaned {
    pub fn text(&self, name: &str) -> &str {
        let file = self.files.iter().find(|(n, _)| n == name);
        let (_, content) = file.unwrap_or_else(|| panic!("{name} is gone"));
        std::str::from_utf8(content).unwrap()
    }

    pub fn has(&self, name: &str) -> bool {
        self.files.iter().any(|(n, _)| n == name)
    }

    pub fn opf(&self) -> &str {
        self.text("OEBPS/content.opf")
    }
}

pub fn clean(book: &Epub, options: CleanUpOptions) -> Cleaned {
    let directory = tempfile::tempdir().unwrap();
    let input = book.write_to(directory.path());
    let output = directory.path().join("out.epub");
    let before = std::fs::read(&input).unwrap();
    let report = clean_up_book(input.clone(), output.clone(), options).unwrap();
    assert_eq!(std::fs::read(&input).unwrap(), before, "input was changed");
    let left: Vec<_> = std::fs::read_dir(directory.path()).unwrap().collect();
    assert_eq!(left.len(), 2, "temporary file left behind");
    crate::verify::assert_valid_output(&input, &output, &report);
    Cleaned {
        report,
        files: read_zip(&output),
    }
}
