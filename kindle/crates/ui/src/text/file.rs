//! A font file and the face prepared from it, kept together: preparing a face
//! takes much of the time of shaping a short line of Urdu.

use std::io;
use std::path::Path;

use rustybuzz::Face;
use self_cell::self_cell;

self_cell!(
    pub(super) struct FontFile {
        owner: Vec<u8>,
        #[covariant]
        dependent: Face,
    }
);

impl FontFile {
    pub(super) fn load(path: &Path) -> io::Result<Self> {
        let data = std::fs::read(path)?;
        FontFile::try_new(data, |data| Face::from_slice(data, 0).ok_or(()))
            .map_err(|()| io::Error::new(io::ErrorKind::InvalidData, "not a font"))
    }

    pub(super) fn face(&self) -> &Face<'_> {
        self.borrow_dependent()
    }
}
