use kashkol_epub::count_pages_and_words;

use crate::builder::{page, Epub};

#[test]
fn counts_the_spine_only() {
    let directory = tempfile::tempdir().unwrap();
    let mut book = Epub::new();
    book.file(
        "OEBPS/one.xhtml",
        page("", "<p><b>O</b>ne &amp; two</p><p>یہ اردو ہے۔</p>"),
    )
    .item(
        "x",
        "x.xhtml",
        "application/xhtml+xml",
        page("", "<p>not in the spine</p>"),
    );
    let path = book.write_to(directory.path());
    let statistics = count_pages_and_words(path).unwrap();
    assert_eq!((statistics.pages, statistics.words), (1, 7));
}
