//! Runs the k2pdfopt program, which has to be installed separately. The options
//! are those of the K2pdfopt calibre plugin (GPLv3, Ahmed Zaki).

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflowMode {
    Reflow,
    FitPage,
    FitWidth,
    TwoColumns,
    TrimMargins,
    Copy,
}

impl ReflowMode {
    fn argument(self) -> &'static str {
        match self {
            ReflowMode::Reflow => "def",
            ReflowMode::FitPage => "fp",
            ReflowMode::FitWidth => "fw",
            ReflowMode::TwoColumns => "2col",
            ReflowMode::TrimMargins => "tm",
            ReflowMode::Copy => "copy",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReflowOptions {
    pub mode: ReflowMode,
    pub device: String,
    pub right_to_left: bool,
    pub max_columns: u8,
    pub landscape: bool,
    pub color: bool,
    pub straighten: bool,
    pub pages: String,
}

impl Default for ReflowOptions {
    fn default() -> Self {
        Self {
            mode: ReflowMode::Reflow,
            device: "kv".into(),
            right_to_left: false,
            max_columns: 2,
            landscape: false,
            color: false,
            straighten: false,
            pages: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub fn find_k2pdfopt() -> Option<PathBuf> {
    // An app started from Finder does not have the PATH of a terminal
    let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(usual)
        .map(|dir| dir.join("k2pdfopt"))
        .find(|p| p.is_file())
}

fn arguments(options: &ReflowOptions) -> Result<Vec<String>> {
    let invalid = |what: &str| Err(Error::InvalidOption(what.into()));
    if options.device.is_empty() || !options.device.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return invalid("device");
    }
    let page_chars = |c: u8| c.is_ascii_digit() || matches!(c, b'-' | b',' | b'e' | b'o');
    if !options.pages.bytes().all(page_chars) || options.pages.starts_with('-') {
        return invalid("pages");
    }
    if !(1..=4).contains(&options.max_columns) {
        return invalid("number of columns");
    }
    let switch = |name: &str, on: bool| format!("-{name}{}", if on { "" } else { "-" });
    // Never ask questions or open a window, and exit when done
    let mut ans: Vec<String> = ["-y", "-a-", "-ui-", "-gui-", "-x"]
        .map(String::from)
        .into();
    ans.extend(["-mode".into(), options.mode.argument().into()]);
    if !matches!(options.mode, ReflowMode::Copy | ReflowMode::TrimMargins) {
        ans.extend(["-dev".into(), options.device.clone()]);
    }
    if options.mode == ReflowMode::Reflow {
        ans.extend(["-col".into(), options.max_columns.to_string()]);
    }
    if options.mode != ReflowMode::FitWidth {
        ans.push(switch("ls", options.landscape));
    }
    ans.push(switch("c", options.color));
    ans.push(switch("as", options.straighten));
    ans.push(switch("r", options.right_to_left));
    if !options.pages.is_empty() {
        ans.extend(["-p".into(), options.pages.clone()]);
    }
    Ok(ans)
}

pub fn run_k2pdfopt(
    program: &Path,
    options: &ReflowOptions,
    input: &Path,
    output: &Path,
    cancel: &Cancel,
) -> Result<()> {
    let arguments = arguments(options)?;
    let input = input.canonicalize()?;
    let folder = output.parent().unwrap_or(Path::new("."));
    let part = folder
        .canonicalize()?
        .join(format!(".k2pdfopt-{}.pdf", std::process::id()));
    let ans = run(program, &arguments, &input, &part, cancel)
        .and_then(|()| fs::rename(&part, output).map_err(Error::from));
    if ans.is_err() {
        let _ = fs::remove_file(&part);
    }
    ans
}

fn run(program: &Path, args: &[String], input: &Path, part: &Path, cancel: &Cancel) -> Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .arg("-o")
        .arg(part)
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    // Read while it runs, as it would stop when the pipe is full
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_end(&mut text);
        }
        text
    });
    let status = loop {
        if cancel.0.load(Ordering::SeqCst) {
            let _ = child.kill();
            child.wait()?;
            return Err(Error::Cancelled);
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let text = reader.join().unwrap_or_default();
    if status.success() && fs::metadata(part).is_ok_and(|m| m.len() > 0) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&text);
    let last = text.lines().rev().find(|l| !l.trim().is_empty());
    Err(Error::K2pdfopt(last.map_or_else(
        || format!("no PDF was made ({status})"),
        |l| l.trim().into(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn argument_order_and_checks() {
        let args = arguments(&ReflowOptions {
            right_to_left: true,
            pages: "1-20".into(),
            ..ReflowOptions::default()
        })
        .unwrap();
        assert_eq!(
            args.join(" "),
            "-y -a- -ui- -gui- -x -mode def -dev kv -col 2 -ls- -c- -as- -r -p 1-20"
        );
        for bad in [
            ReflowOptions {
                pages: "1 -o /x".into(),
                ..ReflowOptions::default()
            },
            ReflowOptions {
                pages: "-1".into(),
                ..ReflowOptions::default()
            },
            ReflowOptions {
                device: "-o".into(),
                ..ReflowOptions::default()
            },
            ReflowOptions {
                max_columns: 0,
                ..ReflowOptions::default()
            },
        ] {
            assert!(
                matches!(arguments(&bad), Err(Error::InvalidOption(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn running() {
        let dir = std::env::temp_dir().join(format!("kashkol-k2-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            fs::write(&path, format!("#!/bin/bash\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let (input, output) = (dir.join("کتاب.pdf"), dir.join("out.pdf"));
        fs::write(&input, b"pdf").unwrap();
        let go = |program: &Path, cancel: &Cancel| {
            run_k2pdfopt(program, &ReflowOptions::default(), &input, &output, cancel)
        };
        let good = script("good", r#"cp "${@: -1}" "${@: -2:1}""#);
        go(&good, &Cancel::default()).unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"pdf");

        let bad = script("bad", "echo 'no such font' >&2; exit 1");
        assert!(
            matches!(go(&bad, &Cancel::default()), Err(Error::K2pdfopt(m)) if m == "no such font")
        );
        let quiet = script("quiet", "exit 0");
        assert!(matches!(
            go(&quiet, &Cancel::default()),
            Err(Error::K2pdfopt(_))
        ));
        assert_eq!(fs::read(&output).unwrap(), b"pdf");

        let slow = script("slow", "exec sleep 30");
        let cancel = Cancel::default();
        cancel.cancel();
        assert!(matches!(go(&slow, &cancel), Err(Error::Cancelled)));
        fs::remove_dir_all(dir).unwrap();
    }
}
