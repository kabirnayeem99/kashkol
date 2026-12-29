//! Tells the shared cover page rule what crengine's parser finds in a page.

use crate::NotSure;
use crate::xml::{self, Handler};
use epub_rules::cover_page::{CoverPage, is_page};

/// Returns the image reference of a page that is a cover.
pub(crate) fn image_reference(data: &[u8]) -> Option<String> {
    let text = xml::decode(data).unwrap_or_else(|_| String::from_utf8_lossy(data).into_owned());
    if !is_page(&text) {
        return None;
    }
    let mut scan = Scan::default();
    xml::parse(&text, true, &mut scan).ok()?;
    scan.0.picture()
}

#[derive(Default)]
struct Scan(CoverPage);

impl Handler for Scan {
    fn open(&mut self, name: &str) -> Result<(), NotSure> {
        self.0.open(name);
        Ok(())
    }

    fn attribute(&mut self, name: &str, value: String) -> Result<(), NotSure> {
        self.0.attribute(name, value);
        Ok(())
    }

    fn close(&mut self, name: &str) -> Result<(), NotSure> {
        self.0.close(name);
        Ok(())
    }

    fn text(&mut self, text: String) -> Result<(), NotSure> {
        self.0.text(xml::trim(&text).is_empty());
        Ok(())
    }
}
