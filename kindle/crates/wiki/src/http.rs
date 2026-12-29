//! One HTTPS GET, and nothing else: no cookies, no redirects, no reuse.

use crate::error::{Error, Result};
use flate2::read::GzDecoder;
use rustls::pki_types::ServerName;
use rustls::{CertificateError, ClientConfig, ClientConnection, StreamOwned};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const MAX_HEADER_BYTES: u64 = 32 << 10;
// Status codes of HTTP.
pub(crate) const STATUS_OK: u16 = 200;
const STATUS_NOT_FOUND: u16 = 404;

/// Lets the waiting side close the connection of a request it gives up on
#[derive(Default)]
pub(crate) struct Abort {
    stopped: AtomicBool,
    socket: Mutex<Option<TcpStream>>,
}

impl Abort {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let socket = self.socket.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(socket) = socket.as_ref() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    fn watch(&self, stream: &TcpStream) -> Result<()> {
        let mut socket = self.socket.lock().unwrap_or_else(PoisonError::into_inner);
        *socket = stream.try_clone().ok();
        if self.stopped.load(Ordering::SeqCst) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

pub(crate) struct Request {
    pub host: String,
    /// Where to connect, `host:443` except in tests
    pub address: (String, u16),
    pub path: String,
    pub user_agent: String,
    pub tls: Arc<ClientConfig>,
    pub timeout: Duration,
    pub max_bytes: usize,
}

fn network(e: io::Error) -> Error {
    if let Some(tls) = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()) {
        return match tls {
            rustls::Error::InvalidCertificate(
                CertificateError::Expired
                | CertificateError::ExpiredContext { .. }
                | CertificateError::NotValidYet
                | CertificateError::NotValidYetContext { .. },
            ) => Error::WrongClock,
            rustls::Error::InvalidCertificate(_) => Error::Insecure,
            _ => Error::Unreachable,
        };
    }
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Unreachable,
    }
}

pub(crate) fn get(request: &Request, abort: &Abort) -> Result<Vec<u8>> {
    let (host, port) = (&request.address.0, request.address.1);
    let mut stream = None;
    for address in (host.as_str(), port).to_socket_addrs().map_err(network)? {
        match TcpStream::connect_timeout(&address, request.timeout) {
            Ok(connected) => {
                stream = Some(connected);
                break;
            }
            Err(_) => continue,
        }
    }
    let stream = stream.ok_or(Error::Unreachable)?;
    abort.watch(&stream)?;
    stream
        .set_read_timeout(Some(request.timeout))
        .and_then(|()| stream.set_write_timeout(Some(request.timeout)))
        .map_err(network)?;

    let name = ServerName::try_from(request.host.clone()).map_err(|_| Error::Unreachable)?;
    let session =
        ClientConnection::new(request.tls.clone(), name).map_err(|_| Error::Unreachable)?;
    let mut tls = StreamOwned::new(session, stream);
    let head = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        request.path, request.host, request.user_agent
    );
    tls.write_all(head.as_bytes())
        .and_then(|()| tls.flush())
        .map_err(network)?;
    response(&mut BufReader::new(tls), request.max_bytes)
}

fn line(from: &mut impl BufRead, budget: &mut u64) -> Result<String> {
    let mut line = Vec::new();
    from.take(*budget)
        .read_until(b'\n', &mut line)
        .map_err(network)?;
    *budget -= line.len() as u64;
    if line.pop() != Some(b'\n') {
        return Err(Error::BadAnswer);
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| Error::BadAnswer)
}

/// Appends exactly `length` bytes
fn exactly(from: &mut impl Read, length: usize, to: &mut Vec<u8>) -> Result<()> {
    let got = from.take(length as u64).read_to_end(to).map_err(network)?;
    if got != length {
        return Err(Error::BadAnswer);
    }
    Ok(())
}

fn response(from: &mut impl BufRead, max: usize) -> Result<Vec<u8>> {
    let mut budget = MAX_HEADER_BYTES;
    let status: u16 = line(from, &mut budget)?
        .strip_prefix("HTTP/1.")
        .and_then(|rest| rest.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or(Error::BadAnswer)?;
    let (mut length, mut chunked, mut gzip) = (None, false, false);
    loop {
        let header = line(from, &mut budget)?;
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            return Err(Error::BadAnswer);
        };
        let value = value.trim().to_ascii_lowercase();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = Some(value.parse().map_err(|_| Error::BadAnswer)?),
            "transfer-encoding" => chunked = value.ends_with("chunked"),
            "content-encoding" => gzip = value == "gzip",
            _ => {}
        }
    }
    match status {
        STATUS_OK => {}
        STATUS_NOT_FOUND => return Err(Error::NotFound),
        other => return Err(Error::Server(other)),
    }

    let mut body = Vec::new();
    if chunked {
        /// The least that a chunk's size line or end may take.
        const MIN_LINE_BUDGET: u64 = 1024;
        const HEX: u32 = 16;
        let mut budget = MAX_HEADER_BYTES;
        loop {
            // Each size line gets a fresh budget
            budget = budget.max(MIN_LINE_BUDGET);
            let size = line(from, &mut budget)?;
            let size = size.split(';').next().unwrap_or_default().trim();
            let size = usize::from_str_radix(size, HEX).map_err(|_| Error::BadAnswer)?;
            if size == 0 {
                break;
            }
            if size > max - body.len() {
                return Err(Error::TooLarge);
            }
            exactly(from, size, &mut body)?;
            if !line(from, &mut budget)?.is_empty() {
                return Err(Error::BadAnswer);
            }
        }
    } else if let Some(length) = length {
        if length > max {
            return Err(Error::TooLarge);
        }
        exactly(from, length, &mut body)?;
    } else {
        from.take(max as u64 + 1)
            .read_to_end(&mut body)
            .map_err(network)?;
    }
    if gzip {
        let mut plain = Vec::new();
        GzDecoder::new(body.as_slice())
            .take(max as u64 + 1)
            .read_to_end(&mut plain)
            .map_err(|_| Error::BadAnswer)?;
        body = plain;
    }
    if body.len() > max {
        return Err(Error::TooLarge);
    }
    Ok(body)
}
