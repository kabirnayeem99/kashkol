//! Which names KOReader's file browser shows: `filechooser.lua` and `documentregistry.lua`.

/// Extensions with a built-in document provider.
const EXTENSIONS: &[&str] = &[
    "azw", "cbr", "cbt", "cbz", "cfb", "chm", "djv", "djvu", "doc", "docm", "docx", "epub",
    "epub3", "fb2", "fb3", "gif", "hdp", "htm", "html", "htmlz", "j2k", "jp2", "jpeg", "jpg",
    "jxr", "log", "md", "mobi", "odt", "pam", "pbm", "pdb", "pdf", "pgm", "png", "pnm", "ppm",
    "pptx", "prc", "py", "rtf", "sh", "svg", "tar", "tcr", "tif", "tiff", "txt", "wdp", "webp",
    "xhtml", "xlsx", "xml", "xps", "zip",
];

/// Extension without its dot, empty when there is none.
pub(crate) fn suffix(name: &[u8]) -> &[u8] {
    name.iter()
        .rposition(|&c| c == b'.')
        .map_or(&[], |dot| &name[dot + 1..])
}

pub(crate) fn is_book(name: &[u8], extra: &[String]) -> bool {
    let suffix = suffix(name);
    let is = |known: &str| suffix.eq_ignore_ascii_case(known.as_bytes());
    EXTENSIONS.iter().any(|e| is(e)) || extra.iter().any(|e| is(e))
}

pub(crate) fn is_excluded_folder(name: &[u8]) -> bool {
    const NAMES: &[&[u8]] = &[
        b".adobe-digital-editions",
        b"certificates",
        b"iink",
        b"kepub",
        b"markups",
        b"webstorage",
        b".kobo-images",
        b".fseventsd",
        b".Trashes",
        b".Spotlight-V100",
        b".Trash",
        b"RECYCLED",
        b"RECYCLER",
        b"$Recycle.Bin",
        b"System Volume Information",
        b".thumbnail-previews",
        b".reading-states",
    ];
    let numbered_trash = name
        .strip_prefix(b".Trash-")
        .is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit));
    name.ends_with(b".sdr") || NAMES.contains(&name) || numbered_trash
}

pub(crate) fn is_excluded_file(name: &[u8]) -> bool {
    const NAMES: &[&[u8]] = &[
        b"device.salt.conf",
        b".DS_Store",
        b".directory",
        b"Thumbs.db",
        b"driveinfo.calibre",
        b"metadata.calibre",
        b".fat32-epoch",
        b".metadata.json",
    ];
    NAMES.contains(&name)
        || name.starts_with(b"BookReader.sqlite")
        || name.starts_with(b"KoboReader.sqlite")
        // macOS resource forks.
        || name.starts_with(b"._")
}

/// The title KOReader shows for a book without one: `splitFileNameType`.
pub(crate) fn stem(name: &[u8]) -> &[u8] {
    let split = |name: &[u8]| name.iter().rposition(|&c| c == b'.');
    let Some(dot) = split(name) else { return name };
    let (stem, kind) = (&name[..dot], &name[dot + 1..]);
    if kind.eq_ignore_ascii_case(b"zip")
        && let Some(dot) = split(stem)
    {
        let inner = &stem[dot + 1..];
        let known = ["fb2", "htm", "html", "log", "md", "rtf", "txt"];
        if known
            .iter()
            .any(|k| inner.eq_ignore_ascii_case(k.as_bytes()))
        {
            return &stem[..dot];
        }
    }
    stem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_books_in_any_case() {
        assert!(is_book(b"a.EpUb", &[]));
        assert!(is_book(b"a.fb2.zip", &[]));
        assert!(!is_book(b"epub", &[]));
        assert!(!is_book(b"a.sdr", &[]));
        assert!(is_book(b"a.lua", &["lua".into()]));
        assert_eq!(stem(b"a.fb2.zip"), b"a");
        assert_eq!(stem(b"a.epub"), b"a");
    }

    #[test]
    fn exclusions_are_case_sensitive_patterns() {
        assert!(is_excluded_folder(b"x.sdr"));
        assert!(!is_excluded_folder(b"x.SDR"));
        assert!(is_excluded_folder(b".Trash-1000"));
        assert!(!is_excluded_folder(b".Trash-x"));
        assert!(is_excluded_file(b"._a.epub"));
    }
}
