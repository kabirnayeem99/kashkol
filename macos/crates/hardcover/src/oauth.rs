//! Signing in: the authorization code flow with PKCE for a native app, caught
//! on the loopback address. Hardcover's documentation, `api/OAuth.mdx`.

use crate::{http, Config, Error, Result, SCOPES};
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the browser is waited for
const PATIENCE: Duration = Duration::from_secs(300);

/// What is kept in the keychain, and nowhere else
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    /// Unix seconds
    pub expires_at: i64,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tokens")
    }
}

/// Where the tokens are kept: the keychain in the app
pub trait TokenStore: Send + Sync {
    fn load(&self) -> Option<Tokens>;
    fn save(&self, tokens: &Tokens);
    fn delete(&self);
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Base64 for addresses, without padding
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::SignIn("no random numbers".into()))?;
    Ok(base64(&bytes))
}

pub(crate) fn form(fields: &[(&str, &str)]) -> String {
    let encode = |v| utf8_percent_encode(v, NON_ALPHANUMERIC);
    let fields: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect();
    fields.join("&")
}

/// The answer to a request for tokens
fn tokens(url: &str, fields: &[(&str, &str)]) -> Result<Tokens> {
    let headers = [("Content-Type", "application/x-www-form-urlencoded")];
    let response = http::post(url, &headers, &form(fields)).ok_or(Error::Later)?;
    let answer: serde_json::Value = serde_json::from_slice(&response.body).unwrap_or_default();
    // The grant is over; anything else may work another time
    if answer["error"] == "invalid_grant" {
        return Err(Error::SignInAgain);
    }
    let text = |key: &str| Some(answer[key].as_str()?.to_owned()).filter(|t| !t.is_empty());
    match (response.status, text("access_token"), text("refresh_token")) {
        (200, Some(access), Some(refresh)) => Ok(Tokens {
            access,
            refresh,
            expires_at: now() + answer["expires_in"].as_i64().unwrap_or(3600),
        }),
        _ => Err(Error::Later),
    }
}

/// The new pair; the old refresh token is spent by asking
pub(crate) fn refresh(config: &Config, old: &Tokens) -> Result<Tokens> {
    tokens(
        &config.token,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &old.refresh),
            ("client_id", &config.client_id),
        ],
    )
}

pub(crate) fn revoke(config: &Config, tokens: &Tokens) {
    let headers = [("Content-Type", "application/x-www-form-urlencoded")];
    let fields = [
        ("token", tokens.refresh.as_str()),
        ("token_type_hint", "refresh_token"),
        ("client_id", &config.client_id),
    ];
    // Signed out here whether or not this arrives
    let _ = http::post(&config.revoke, &headers, &form(&fields));
}

/// The query of a callback's first line, `GET /callback?… HTTP/1.1`
fn query(line: &str) -> Option<Vec<(String, String)>> {
    let target = line.strip_prefix("GET ")?.split(' ').next()?;
    let query = target.strip_prefix("/callback?")?;
    let decode = |v: &str| {
        percent_decode_str(&v.replace('+', " "))
            .decode_utf8_lossy()
            .into_owned()
    };
    Some(
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (decode(name), decode(value)))
            .collect(),
    )
}

fn answer(mut stream: &TcpStream, status: &str, text: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

/// What a callback with the right state brought: the code, or why there is none
fn callback(stream: &TcpStream, state: &str, issuer: &str) -> Option<Result<String>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(8192))
        .read_line(&mut line)
        .ok()?;
    let Some(query) = query(&line) else {
        answer(stream, "404 Not Found", "");
        return None;
    };
    let value = |name: &str| query.iter().find(|p| p.0 == name).map(|p| p.1.clone());
    // Not the sign-in under way: something else on this Mac, or an old tab
    if value("state").as_deref() != Some(state) {
        answer(
            stream,
            "400 Bad Request",
            "This is not the sign-in Kashkol waits for.",
        );
        return None;
    }
    let ans = if value("iss").as_deref() != Some(issuer) {
        Err(Error::SignIn("the answer came from somewhere else".into()))
    } else if let Some(code) = value("code") {
        Ok(code)
    } else {
        Err(Error::SignIn("it was not allowed".into()))
    };
    let text = if ans.is_ok() {
        "Signed in. You can close this tab and return to Kashkol."
    } else {
        "Signing in did not work. You can close this tab."
    };
    answer(stream, "200 OK", text);
    Some(ans)
}

/// Sends the user to Hardcover through `open` and waits for them to come back
pub(crate) fn sign_in(config: &Config, open: &dyn Fn(&str), stop: &AtomicBool) -> Result<Tokens> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.set_nonblocking(true).map(|()| l))
        .map_err(|e| Error::SignIn(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| Error::SignIn(e.to_string()))?
        .port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let (state, verifier) = (random()?, random()?);
    let challenge = base64(&Sha256::digest(verifier.as_bytes()));
    open(&format!(
        "{}?{}",
        config.authorize,
        form(&[
            ("response_type", "code"),
            ("client_id", &config.client_id),
            ("redirect_uri", &redirect),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("scope", SCOPES),
        ])
    ));
    let since = Instant::now();
    let code = loop {
        if stop.load(Ordering::SeqCst) {
            return Err(Error::SignIn("it was cancelled".into()));
        }
        if since.elapsed() > PATIENCE {
            return Err(Error::SignIn("the browser did not come back".into()));
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(code) = callback(&stream, &state, &config.issuer) {
                    break code?;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    tokens(
        &config.token,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
            ("client_id", &config.client_id),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_of_addresses() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg");
        assert_eq!(base64(b"fo"), "Zm8");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xfb, 0xff]), "-_8");
        // RFC 7636, appendix B
        let challenge = base64(&Sha256::digest(
            b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
        ));
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
