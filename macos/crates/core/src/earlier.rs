//! Sending a book again must replace the copy sent before, also after its file
//! was renamed here, as KOReader finds progress and highlights by the path

use crate::Result;
use kashkol_koreader::{BookToSend, EReaderBook, EReaderConnection};
use kashkol_library::{Library, SentCopy};

fn extension(path: &str) -> Option<String> {
    path.rsplit_once('.').map(|(_, ext)| ext.to_lowercase())
}

/// The copies of the book in this format that were sent and have a file of
/// that name on the e-reader still. None are needed if the e-reader itself knows
/// which file is this book.
pub(crate) fn copies_sent(
    library: &Library,
    book_id: i64,
    on_ereader: &[EReaderBook],
    to_send: &BookToSend,
) -> Result<Vec<SentCopy>> {
    let format = extension(&to_send.path_on_ereader);
    let same_book =
        |b: &EReaderBook| b.uuid.as_deref() == Some(&to_send.uuid) && extension(&b.path) == format;
    if on_ereader.iter().any(same_book) {
        return Ok(Vec::new());
    }
    let mut sent = library.sent_copies()?;
    sent.retain(|copy| {
        copy.book_id == book_id
            && extension(&copy.path) == format
            && on_ereader.iter().any(|b| b.path == copy.path)
    });
    // The one of the name it would have now comes first
    sent.sort_by_key(|copy| copy.path != to_send.path_on_ereader);
    Ok(sent)
}

/// Points `to_send` at one of the `sent` copies, if the file there is still the
/// one that was sent. Any other file stays as it is.
pub(crate) fn replace_earlier(
    ereader: &mut dyn EReaderConnection,
    sent: &[SentCopy],
    to_send: &mut BookToSend,
) -> kashkol_koreader::Result<()> {
    if sent.is_empty() {
        return Ok(());
    }
    let paths: Vec<&str> = sent.iter().map(|copy| copy.path.as_str()).collect();
    let now = ereader.file_md5s(&paths)?;
    let still_there = sent
        .iter()
        .zip(now)
        .find(|(copy, md5)| md5.as_deref() == Some(&copy.md5));
    if let Some((copy, _)) = still_there {
        to_send.path_on_ereader.clone_from(&copy.path);
    }
    Ok(())
}
