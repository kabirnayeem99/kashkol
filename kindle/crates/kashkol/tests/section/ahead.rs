//! Books laid out before they are opened.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kashkol::ahead;
use kashkol::reader::section_log::SectionLog;
use kashkol::screens::ShownBook;

use super::{Desk, book};

/// Whether that process is still there.
pub fn alive(process: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &process.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

impl Desk {
    /// Lays the books out before they are opened, with `program`.
    fn lay_out_ahead(&mut self, names: &[&str], program: &Path) -> Vec<PathBuf> {
        let books: Vec<PathBuf> = names
            .iter()
            .map(|name| self.root.join(format!("{name}.epub")))
            .collect();
        for path in &books {
            fs::write(path, book(3)).unwrap();
        }
        self.shared.sources.preparer = Some(program.to_owned());
        let round = ahead::Round {
            books: books.clone(),
            sources: self.shared.sources.clone(),
            settings: self.shared.settings.clone(),
            metrics: self.metrics,
        };
        self.shared.ahead.start(round);
        books
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..600 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("never: {what}");
}

/// The first opening of a book laid out ahead needs no second process.
pub fn is_laid_out_ahead(desk: &mut Desk, real: &Path, slow: &Path) {
    desk.lay_out_ahead(&["ahead", "ahead-too"], real);
    wait_until("both laid out", || !desk.shared.ahead.is_working());
    assert_eq!(desk.left(), 0);
    for name in ["ahead", "ahead-too"] {
        let (_, screen) = desk.open(name, slow);
        assert_eq!(screen.preparing(), None, "{name}");
        assert!(screen.document().unwrap().section().is_none());
    }
}

/// A touch halts the work, a book being opened ends it, and a book that fails
/// each time is not tried for ever.
pub fn makes_way_while_laid_out_ahead(desk: &mut Desk, slow: &Path, fails: &Path) {
    desk.lay_out_ahead(&["ahead-slow"], slow);
    wait_until("started", || desk.shared.ahead.process().is_some());
    let process = desk.shared.ahead.process().unwrap();
    let halted = || {
        let state = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &process.to_string()])
            .output()
            .unwrap();
        state.stdout.trim_ascii_start().starts_with(b"T")
    };
    assert!(!halted());
    desk.shared.ahead.touched();
    wait_until("halted", halted);
    wait_until("goes on", || !halted());
    desk.shared.ahead.touched();
    desk.shared.ahead.stop();
    assert!(!alive(process));
    assert_eq!(desk.left(), 0);

    let mut tried = 0;
    loop {
        let path = desk.lay_out_ahead(&["ahead-fails"], fails).remove(0);
        wait_until("over", || !desk.shared.ahead.is_working());
        let log = SectionLog::load(Some(&desk.root.join("data")), &path);
        tried += 1;
        if log.given_up() {
            break;
        }
        assert!(tried < 5);
    }
    assert_eq!(tried, 3);
}
