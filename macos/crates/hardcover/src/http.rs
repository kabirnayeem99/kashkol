//! Requests through the system's curl, as SSH goes through the system's ssh:
//! no TLS of our own. What is secret goes in on standard input, never as an
//! argument that other programs could see.

use std::io::Write;
use std::process::{Command, Stdio};

/// No answer of Hardcover that is asked for here is nearly as long
const MAX_ANSWER: usize = 4 * 1024 * 1024;

pub(crate) struct Response {
    pub status: u16,
    /// Names in lower case
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }
}

fn quoted(value: &str) -> String {
    let value = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", value.replace(['\r', '\n'], " "))
}

/// Sends `body` to `url`. None if there was no whole answer.
pub(crate) fn post(url: &str, headers: &[(&str, &str)], body: &str) -> Option<Response> {
    let mut config = format!(
        "url = {}\ndata-binary = {}\nuser-agent = \"Kashkol\"\nheader = \"Expect:\"\n",
        quoted(url),
        quoted(body)
    );
    for (name, value) in headers {
        config.push_str(&format!(
            "header = {}\n",
            quoted(&format!("{name}: {value}"))
        ));
    }
    // Without the user's own curl settings, and never to another place
    let mut curl = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--silent",
            "--include",
            "--max-time",
            "30",
            "--max-filesize",
            "4194304",
        ])
        .args([
            "--proto",
            "=https,http",
            "--max-redirs",
            "0",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    curl.stdin.take()?.write_all(config.as_bytes()).ok()?;
    let output = curl.wait_with_output().ok()?;
    if !output.status.success() || output.stdout.len() > MAX_ANSWER {
        return None;
    }
    parse(&output.stdout)
}

fn parse(answer: &[u8]) -> Option<Response> {
    let end = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&answer[..end]);
    let mut lines = head.lines();
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_lowercase(), value.trim().to_owned()))
        .collect();
    let body = answer[end + 4..].to_vec();
    // A proxy says first that it has a connection
    if body.starts_with(b"HTTP/") {
        return parse(&body);
    }
    Some(Response {
        status,
        headers,
        body,
    })
}
