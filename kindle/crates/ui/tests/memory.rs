//! Every screen is built, drawn and dropped a hundred times; the process must
//! not keep growing.

mod common;

use common::{PAGES, Sample, fonts, show};
use ui::widgets::Look;

/// The resident size in kB, as `ps` tells it.
fn resident() -> u64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .expect("a size")
}

#[test]
fn memory_stays_level() {
    let mut fonts = fonts();
    let data = Sample::long();
    let look = Look::new(600, 800, 167);
    let mut early = 0;
    for round in 0..100 {
        for (_, page) in PAGES {
            drop(show(look, page, &data, &mut fonts));
        }
        // The allocator has its working set by now.
        if round == 19 {
            early = resident();
        }
    }
    let late = resident();
    println!("{early} kB after 20 rounds, {late} kB after 100");
    assert!(late < early + 4096, "grew from {early} to {late} kB");
}
