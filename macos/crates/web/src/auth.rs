//! HTTP Digest (RFC 7616 with MD5, as calibre does) and Basic (all that
//! KOReader's catalogue browser speaks). The library is on a home network
//! without encryption.

use crate::http::{Request, Response};
use crate::text::{decode_base64, hex};
use md5::{Digest, Md5};
use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REALM: &str = "Kashkol";
const NONCE_LIFE: u64 = 24 * 60 * 60;
const TRIES: u32 = 10;
const LOCKED: Duration = Duration::from_secs(60);
const FORGET: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_millis(500);
const MAX_ADDRESSES: usize = 1000;

struct LoginFailures {
    count: u32,
    last: Instant,
    locked_until: Option<Instant>,
}

pub(crate) struct Auth {
    user: String,
    password: String,
    secret: String,
    failures: Mutex<HashMap<IpAddr, LoginFailures>>,
}

enum LoginCheck {
    Right,
    Stale,
    Wrong,
    Nothing,
}

fn md5(text: &str) -> String {
    hex(&Md5::digest(text.as_bytes()))
}

/// Takes as long for a near miss as for a wild guess
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (Md5::digest(a.as_bytes()), Md5::digest(b.as_bytes()));
    a.iter().zip(&b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Auth {
    pub fn new(user: String, password: String) -> io::Result<Self> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self {
            user,
            password,
            secret: hex(&secret),
            failures: Mutex::default(),
        })
    }

    fn nonce(&self, time: u64) -> String {
        format!("{time:x}.{}", md5(&format!("{time:x}:{}", self.secret)))
    }

    /// `None` if the request may go on, else what to answer
    pub fn refuse(&self, request: &Request) -> Option<Response> {
        let mut failures = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        let at = Instant::now();
        let locked = failures.get(&request.peer).and_then(|f| f.locked_until);
        if let Some(until) = locked.filter(|until| *until > at) {
            let seconds = (until - at).as_secs() + 1;
            return Some(
                Response::text(429, "Too many wrong passwords. Wait a minute.")
                    .with("Retry-After", seconds.to_string()),
            );
        }
        match self.login_check(request) {
            LoginCheck::Right => {
                failures.remove(&request.peer);
                None
            }
            LoginCheck::Nothing => Some(self.challenge(false)),
            LoginCheck::Stale => Some(self.challenge(true)),
            LoginCheck::Wrong => {
                if failures.len() >= MAX_ADDRESSES {
                    failures.retain(|_, f| at.duration_since(f.last) < LOCKED);
                }
                let entry = failures.entry(request.peer).or_insert(LoginFailures {
                    count: 0,
                    last: at,
                    locked_until: None,
                });
                if at.duration_since(entry.last) > FORGET {
                    entry.count = 0;
                }
                entry.count += 1;
                entry.last = at;
                if entry.count >= TRIES {
                    entry.locked_until = Some(at + LOCKED);
                }
                drop(failures);
                std::thread::sleep(PAUSE);
                Some(self.challenge(false))
            }
        }
    }

    fn challenge(&self, stale: bool) -> Response {
        let stale = if stale { ", stale=true" } else { "" };
        let digest = format!(
            "Digest realm=\"{REALM}\", qop=\"auth\", algorithm=MD5, nonce=\"{}\", charset=UTF-8{stale}",
            self.nonce(now())
        );
        Response::text(401, "A user name and password are needed.")
            .with("WWW-Authenticate", digest)
            .with(
                "WWW-Authenticate",
                format!("Basic realm=\"{REALM}\", charset=\"UTF-8\""),
            )
    }

    fn login_check(&self, request: &Request) -> LoginCheck {
        let Some(header) = request.header("Authorization") else {
            return LoginCheck::Nothing;
        };
        let (scheme, rest) = header.split_once(' ').unwrap_or((header, ""));
        if scheme.eq_ignore_ascii_case("Basic") {
            let given = decode_base64(rest.trim()).and_then(|b| String::from_utf8(b).ok());
            let wanted = format!("{}:{}", self.user, self.password);
            match given {
                Some(given) if same(&given, &wanted) => LoginCheck::Right,
                _ => LoginCheck::Wrong,
            }
        } else if scheme.eq_ignore_ascii_case("Digest") {
            self.digest(request, &parameters(rest))
        } else {
            LoginCheck::Nothing
        }
    }

    fn digest(&self, request: &Request, given: &HashMap<String, String>) -> LoginCheck {
        let get = |name: &str| given.get(name).map_or("", String::as_str);
        let (nonce, uri) = (get("nonce"), get("uri"));
        if uri != request.target {
            return LoginCheck::Wrong;
        }
        let ha1 = md5(&format!("{}:{REALM}:{}", self.user, self.password));
        let ha2 = md5(&format!("{}:{uri}", request.method));
        let expected = match get("qop") {
            "" => md5(&format!("{ha1}:{nonce}:{ha2}")),
            qop => md5(&format!(
                "{ha1}:{nonce}:{}:{}:{qop}:{ha2}",
                get("nc"),
                get("cnonce")
            )),
        };
        if !(same(get("username"), &self.user) & same(get("response"), &expected)) {
            return LoginCheck::Wrong;
        }
        let made = nonce
            .split_once('.')
            .and_then(|(time, _)| u64::from_str_radix(time, 16).ok());
        match made {
            // A nonce from before a restart, or an old one: ask again without
            // bothering the user
            Some(time) if same(nonce, &self.nonce(time)) && now() < time + NONCE_LIFE => {
                LoginCheck::Right
            }
            _ => LoginCheck::Stale,
        }
    }
}

/// `name=value, name="quoted value"`
fn parameters(text: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| *c == ',' || c.is_whitespace()) {
            chars.next();
        }
        let name: String =
            std::iter::from_fn(|| chars.next_if(|c| *c != '=' && *c != ',')).collect();
        if chars.next() != Some('=') {
            if chars.peek().is_none() {
                return found;
            }
            continue;
        }
        let mut value = String::new();
        if chars.next_if_eq(&'"').is_some() {
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => value.extend(chars.next()),
                    c => value.push(c),
                }
            }
        } else {
            value.extend(std::iter::from_fn(|| chars.next_if(|c| *c != ',')));
            value.truncate(value.trim_end().len());
        }
        found.insert(name.trim().to_ascii_lowercase(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_parameters() {
        let p = parameters(r#"username="a, \"b\"", nc=00000001 , uri="/?q=x,y""#);
        assert_eq!(p["username"], "a, \"b\"");
        assert_eq!(p["nc"], "00000001");
        assert_eq!(p["uri"], "/?q=x,y");
        assert!(parameters("garbage,,,=\"").len() <= 1);
    }
}
