//! Just enough of HTTP/1.1: one request on each connection, only GET and HEAD,
//! with limits on everything a client can send.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
const MAX_LINE: usize = 4 * 1024;
const MAX_HEADERS: usize = 64;
/// A longer Cookie header is not read at all
const MAX_COOKIES: usize = 8 * 1024;
const MAX_CONNECTIONS: usize = 64;
const MAX_PER_ADDRESS: usize = 32;
const HEAD_TIME: Duration = Duration::from_secs(10);
const WRITE_TIME: Duration = Duration::from_secs(30);

pub(crate) struct Request {
    pub method: String,
    /// The path and query as sent
    pub target: String,
    headers: Vec<(String, String)>,
    pub peer: IpAddr,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The values the browser sends back under this name, as they stand
    pub fn cookies<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.header("Cookie")
            .filter(|header| header.len() <= MAX_COOKIES)
            .into_iter()
            .flat_map(|header| header.split(';'))
            .filter_map(|pair| pair.trim_start_matches(' ').split_once('='))
            .filter_map(move |(key, value)| (key == name).then_some(value))
    }

    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }

    /// A value of the query, decoded as a form sends it
    pub fn query(&self, name: &str) -> Option<String> {
        let query = self.target.split_once('?')?.1;
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (key == name).then(|| crate::text::decode(&value.replace('+', " ")))
        })
    }
}

pub(crate) enum Body {
    Bytes(Arc<Vec<u8>>),
    File(File, u64),
}

pub(crate) struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
}

impl Response {
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", content_type.to_owned())],
            body: Body::Bytes(Arc::new(body.into())),
        }
    }

    pub fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Body::Bytes(Arc::default()),
        }
    }

    pub fn text(status: u16, message: &str) -> Self {
        Self::new(status, "text/plain; charset=utf-8", format!("{message}\n"))
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub fn has(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    fn length(&self) -> u64 {
        match &self.body {
            Body::Bytes(bytes) => bytes.len() as u64,
            Body::File(_, len) => *len,
        }
    }

    /// Sends the part of a file that `range` asks for
    pub fn file(mut file: File, size: u64, request: &Request, etag: &str) -> io::Result<Self> {
        let range = request
            .header("Range")
            .filter(|_| request.header("If-Range").is_none_or(|v| v == etag))
            .and_then(|r| byte_range(r, size));
        let mut response = match range {
            None => Self {
                status: 200,
                headers: Vec::new(),
                body: Body::File(file, size),
            },
            Some(Ok((from, to))) => {
                file.seek(SeekFrom::Start(from))?;
                Self {
                    status: 206,
                    headers: Vec::new(),
                    body: Body::File(file, to - from + 1),
                }
                .with("Content-Range", format!("bytes {from}-{to}/{size}"))
            }
            Some(Err(())) => Self::empty(416).with("Content-Range", format!("bytes */{size}")),
        };
        response = response.with("Accept-Ranges", "bytes").with("ETag", etag);
        Ok(response)
    }
}

/// `None` to send everything, `Err` if nothing of the file is asked for
fn byte_range(header: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = header.strip_prefix("bytes=")?;
    // Several ranges at once are not worth the trouble, send everything
    let (from, to) = spec.split_once('-').filter(|_| !spec.contains(','))?;
    let number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<u64>().ok())
            .flatten()
    };
    let last = size.checked_sub(1);
    let range = match (from.trim(), to.trim()) {
        ("", n) => {
            let n = number(n)?;
            last.filter(|_| n > 0)
                .map(|last| (size.saturating_sub(n), last))
        }
        (from, "") => {
            let from = number(from)?;
            last.filter(|last| from <= *last).map(|last| (from, last))
        }
        (from, to) => {
            let (from, to) = (number(from)?, number(to)?);
            if from > to {
                return None;
            }
            last.filter(|last| from <= *last)
                .map(|last| (from, to.min(last)))
        }
    };
    Some(range.ok_or(()))
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        206 => "Partial Content",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        414 => "URI Too Long",
        416 => "Range Not Satisfiable",
        421 => "Misdirected Request",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Internal Server Error",
    }
}

#[derive(Default)]
struct Shared {
    stopping: AtomicBool,
    open: Mutex<HashMap<u64, (IpAddr, TcpStream)>>,
    error: Mutex<Option<String>>,
}

impl Shared {
    fn open(&self) -> MutexGuard<'_, HashMap<u64, (IpAddr, TcpStream)>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

type Handler = dyn Fn(&Request) -> Response + Send + Sync;

pub(crate) struct Running {
    address: SocketAddr,
    shared: Arc<Shared>,
    accepting: Option<JoinHandle<()>>,
}

impl Running {
    pub fn start(
        listener: TcpListener,
        handler: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared::default());
        let handler: Arc<Handler> = Arc::new(handler);
        let theirs = shared.clone();
        let accepting = thread::Builder::new()
            .name("web".into())
            .spawn(move || accept(&listener, &theirs, &handler))?;
        Ok(Self {
            address,
            shared,
            accepting: Some(accepting),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn error(&self) -> Option<String> {
        let error = self.shared.error.lock();
        error.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        for (_, stream) in self.shared.open().values() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        // accept() only returns for a connection
        let mut address = self.address;
        if address.ip().is_unspecified() {
            address.set_ip(Ipv4Addr::LOCALHOST.into());
        }
        let woken = TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_ok();
        if let Some(thread) = self.accepting.take() {
            if woken || thread.is_finished() {
                let _ = thread.join();
            }
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>, handler: &Arc<Handler>) {
    let mut next = 0u64;
    let mut failures = 0;
    loop {
        let connection = listener.accept();
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        let (stream, peer) = match connection {
            Ok(c) => c,
            Err(e) => {
                // Out of file handles, or a client that already left
                failures += 1;
                if failures > 100 {
                    let mut error = shared.error.lock().unwrap_or_else(PoisonError::into_inner);
                    *error = Some(format!("Connections can no longer be accepted: {e}"));
                    return;
                }
                thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        failures = 0;
        let ip = peer.ip();
        next += 1;
        {
            let mut open = shared.open();
            let from_here = open.values().filter(|(a, _)| *a == ip).count();
            if open.len() >= MAX_CONNECTIONS || from_here >= MAX_PER_ADDRESS {
                continue;
            }
            let Ok(copy) = stream.try_clone() else {
                continue;
            };
            open.insert(next, (ip, copy));
        }
        let (id, theirs, handler) = (next, shared.clone(), handler.clone());
        let spawned = thread::Builder::new()
            .name("web-request".into())
            .spawn(move || {
                let _ = serve(stream, ip, &*handler);
                theirs.open().remove(&id);
            });
        if spawned.is_err() {
            shared.open().remove(&id);
        }
    }
}

enum Refused {
    Status(u16),
    Gone,
}

fn serve(mut stream: TcpStream, peer: IpAddr, handler: &Handler) -> io::Result<()> {
    stream.set_write_timeout(Some(WRITE_TIME))?;
    let (response, head_only, unread) = match read_request(&mut stream, peer) {
        Ok((request, unread)) => {
            let response = match request.method.as_str() {
                "GET" | "HEAD" => catch_unwind(AssertUnwindSafe(|| handler(&request)))
                    .unwrap_or_else(|_| Response::text(500, "Something went wrong.")),
                _ => {
                    Response::text(405, "The library can only be read.").with("Allow", "GET, HEAD")
                }
            };
            (response, request.method == "HEAD", unread)
        }
        Err(Refused::Status(status)) => (Response::text(status, reason(status)), false, true),
        Err(Refused::Gone) => return Ok(()),
    };
    write_response(&mut stream, response, head_only)?;
    if unread {
        // Closing with data unread would reset the connection and lose the answer
        stream.shutdown(Shutdown::Write)?;
        stream.set_read_timeout(Some(Duration::from_millis(500)))?;
        let end = Instant::now() + Duration::from_secs(2);
        let mut buffer = [0; 4096];
        let mut left = 256 * 1024usize;
        while left > 0 && Instant::now() < end {
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => left = left.saturating_sub(n),
            }
        }
    }
    Ok(())
}

fn write_response(stream: &mut TcpStream, response: Response, head_only: bool) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nServer: Kashkol\r\nConnection: close\r\n",
        response.status,
        reason(response.status)
    );
    if response.status != 304 {
        head += &format!("Content-Length: {}\r\n", response.length());
    }
    for (name, value) in &response.headers {
        // A line break would start a header of its own
        let value: String = value.chars().filter(|c| !c.is_control()).collect();
        head += &format!("{name}: {value}\r\n");
    }
    head += "\r\n";
    stream.write_all(head.as_bytes())?;
    if !head_only && response.status != 304 {
        match response.body {
            Body::Bytes(bytes) => stream.write_all(&bytes)?,
            Body::File(file, len) => {
                io::copy(&mut file.take(len), stream)?;
            }
        }
    }
    stream.flush()
}

/// The request and whether the client sent more than that
fn read_request(stream: &mut TcpStream, peer: IpAddr) -> Result<(Request, bool), Refused> {
    let end = Instant::now() + HEAD_TIME;
    let mut data = Vec::new();
    let mut buffer = [0; 2048];
    let length = loop {
        if let Some(length) = head_length(&data) {
            break length;
        }
        if data.len() > MAX_HEAD {
            return Err(Refused::Status(431));
        }
        if data.len() > MAX_LINE && !data.contains(&b'\n') {
            return Err(Refused::Status(414));
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            return Err(Refused::Gone);
        }
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return Err(Refused::Gone),
            Ok(n) => data.extend_from_slice(&buffer[..n]),
        }
    };
    if length > MAX_HEAD {
        return Err(Refused::Status(431));
    }
    let request = parse(&data[..length], peer).map_err(Refused::Status)?;
    let has_body = request.header("Content-Length").is_some_and(|v| v != "0")
        || request.header("Transfer-Encoding").is_some();
    Ok((request, has_body || data.len() > length))
}

fn head_length(data: &[u8]) -> Option<usize> {
    let crlf = data
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4);
    let lf = data.windows(2).position(|w| w == b"\n\n").map(|i| i + 2);
    [crlf, lf].into_iter().flatten().min()
}

fn parse(head: &[u8], peer: IpAddr) -> Result<Request, u16> {
    let head = std::str::from_utf8(head).map_err(|_| 400u16)?;
    let mut lines = head.lines();
    let line = lines.next().ok_or(400u16)?;
    if line.len() > MAX_LINE {
        return Err(414);
    }
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(400);
    };
    if !version.starts_with("HTTP/1.") {
        return Err(505);
    }
    if method.is_empty()
        || !method.bytes().all(|b| b.is_ascii_uppercase())
        || !(target.starts_with('/') || target == "*")
        || target.contains(|c: char| c.is_control())
    {
        return Err(400);
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines.take_while(|l| !l.is_empty()) {
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        if name.is_empty() || name.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(400);
        }
        if headers.len() == MAX_HEADERS {
            return Err(431);
        }
        if name.eq_ignore_ascii_case("Host")
            && headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("Host"))
        {
            return Err(400);
        }
        headers.push((name.to_owned(), value.trim().to_owned()));
    }
    Ok(Request {
        method: method.to_owned(),
        target: target.to_owned(),
        headers,
        peer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let r = |h| byte_range(h, 100);
        assert_eq!(r("bytes=0-9"), Some(Ok((0, 9))));
        assert_eq!(r("bytes=90-"), Some(Ok((90, 99))));
        assert_eq!(r("bytes=-5"), Some(Ok((95, 99))));
        assert_eq!(r("bytes=50-500"), Some(Ok((50, 99))));
        assert_eq!(r("bytes=100-"), Some(Err(())));
        assert_eq!(r("bytes=-0"), Some(Err(())));
        assert_eq!(byte_range("bytes=0-", 0), Some(Err(())));
        for ignored in [
            "bytes=9-1",
            "bytes=a-",
            "bytes=0-1,3-4",
            "items=1-2",
            "bytes=+1-2",
        ] {
            assert_eq!(r(ignored), None, "{ignored}");
        }
    }
}
