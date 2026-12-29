//! Licence: AGPL-3.0-only.
//!
//! Looks a word up on Wikipedia, only when asked: every [`Wikipedia`] call is
//! one tap of the reader. Nothing about a lookup is written to disk or logged,
//! and only the word, the language and what the API needs are sent. Answers
//! are remembered in memory for as long as the [`Wikipedia`] lives.

mod error;
mod html;
mod http;

pub use error::{Error, Result};
pub use html::Block;

use rustls::{ClientConfig, RootCertStore};
use serde_json::Value;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The licence of the text, to show with it
pub const TEXT_LICENCE: &str = "CC BY-SA";

const MAX_SEARCH_BYTES: usize = 256 << 10;
const MAX_ARTICLE_BYTES: usize = 6 << 20;
const MAX_RESULTS: usize = 5;
const MAX_WORD_BYTES: usize = 200;
const CACHE_ENTRIES: usize = 16;
const MAX_TITLE_BYTES: usize = 1024;
const HTTPS_PORT: u16 = 443;
const WORKER_STACK_BYTES: usize = 256 << 10;
/// How often a request in progress is looked at for cancelling.
const CANCEL_POLL: Duration = Duration::from_millis(50);
/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(20);
/// 2026-01-01: an earlier clock is certainly wrong
const EARLIEST_TIME: u64 = 1_767_225_600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub title: String,
    /// A few words saying which one it is, may be empty
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// The language the matches were found in
    pub language: String,
    /// Best first, never empty
    pub matches: Vec<Match>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub language: String,
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub language: String,
    pub title: String,
    pub blocks: Vec<Block>,
}

/// Give a copy to whoever may stop the lookup; each lookup takes a new one
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Whether there is a route to the internet. Nothing is sent: connecting a
/// UDP socket only asks the system for the way there.
pub fn is_online() -> bool {
    let reaches = |local: &str, remote: &str| {
        UdpSocket::bind(local).is_ok_and(|socket| socket.connect(remote).is_ok())
    };
    // Addresses reserved for documentation, outside any local network
    reaches("0.0.0.0:0", "198.51.100.1:443") || reaches("[::]:0", "[2001:db8::1]:443")
}

/// `en-GB` and `en_US` are `en`. `None` for what cannot be a Wikipedia.
fn language_code(language: &str) -> Option<String> {
    let code = language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    /// The letters of an ISO 639 code.
    const CODE_LETTERS: std::ops::RangeInclusive<usize> = 2..=3;
    (CODE_LETTERS.contains(&code.len()) && code.bytes().all(|c| c.is_ascii_lowercase()))
        .then_some(code)
}

/// The selected word, without the punctuation around it
fn clean_word(word: &str) -> String {
    let mut word = word
        .replace(['\u{AD}', '\u{200B}'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    // Quotes, stops and dashes, also those of Bangla and Urdu
    let punctuation =
        |c: char| c.is_ascii_punctuation() || "“”‘’«»…—–।॥۔،؛؟".contains(c) || c == ' ';
    word = word.trim_matches(punctuation).to_owned();
    let mut end = word.len().min(MAX_WORD_BYTES);
    while !word.is_char_boundary(end) {
        end -= 1;
    }
    word.truncate(end);
    word
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * "%XX".len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[derive(Clone, PartialEq)]
enum Answer {
    Search(Search),
    Summary(Summary),
    Article(Arc<Article>),
}

pub struct Wikipedia {
    user_agent: String,
    tls: Arc<ClientConfig>,
    timeout: Duration,
    /// By language and query, the latest used last
    cache: Mutex<Vec<(String, Answer)>>,
    online: fn() -> bool,
    now: fn() -> SystemTime,
    /// Tests connect here in place of the real servers
    test_server: Option<u16>,
}

/// ring has no post-quantum key exchange. The library that does needs CMake
/// and is much larger, and what is asked here is a public encyclopedia.
#[allow(deprecated)]
fn provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

fn tls(roots: RootCertStore) -> Arc<ClientConfig> {
    let provider = Arc::new(provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map(|builder| builder.with_root_certificates(roots).with_no_client_auth());
    // Only fails if the provider had no protocol versions, which ring has
    Arc::new(config.expect("TLS versions"))
}

impl Wikipedia {
    /// `version` is the app's, sent as `Kashkol-Reader/<version>`
    pub fn new(version: &str) -> Self {
        // The certificates are built in, as the device's may be old
        let roots = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        const MAX_VERSION_CHARS: usize = 20;
        let version: String = version
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
            .take(MAX_VERSION_CHARS)
            .collect();
        Self {
            user_agent: format!("Kashkol-Reader/{version}"),
            tls: tls(roots),
            timeout: TIMEOUT,
            cache: Mutex::default(),
            online: is_online,
            now: SystemTime::now,
            test_server: None,
        }
    }

    pub fn clear_cache(&self) {
        self.cache().clear();
    }

    /// Looks in the book's language, then in English
    pub fn search(&self, word: &str, book_language: &str, cancel: &Cancel) -> Result<Search> {
        let word = clean_word(word);
        if word.is_empty() {
            return Err(Error::NotFound);
        }
        let mut languages: Vec<String> = language_code(book_language).into_iter().collect();
        if languages.first().is_none_or(|l| l != "en") {
            languages.push("en".to_owned());
        }
        const FIRST_REDIRECT: u16 = 300;
        const LAST_REDIRECT: u16 = 399;
        for language in languages {
            match self.search_one(&language, &word, cancel) {
                Err(Error::NotFound) => {}
                // A language without a Wikipedia is redirected elsewhere
                Err(Error::Server(FIRST_REDIRECT..=LAST_REDIRECT)) => {}
                other => return other,
            }
        }
        Err(Error::NotFound)
    }

    fn search_one(&self, language: &str, word: &str, cancel: &Cancel) -> Result<Search> {
        let query = format!(
            "action=query&generator=search&gsrnamespace=0&gsrlimit={MAX_RESULTS}&prop=description&gsrsearch={}",
            encode(word)
        );
        let answer = self.ask(language, &query, MAX_SEARCH_BYTES, cancel, |json| {
            let mut pages: Vec<(u64, Match)> = json["query"]["pages"]
                .as_array()
                .ok_or(Error::NotFound)?
                .iter()
                .filter_map(|page| {
                    let found = Match {
                        title: page["title"].as_str()?.to_owned(),
                        description: page["description"].as_str().unwrap_or_default().to_owned(),
                    };
                    Some((page["index"].as_u64().unwrap_or(u64::MAX), found))
                })
                .collect();
            pages.sort_by_key(|(index, _)| *index);
            if pages.is_empty() {
                return Err(Error::NotFound);
            }
            Ok(Answer::Search(Search {
                language: language.to_owned(),
                matches: pages.into_iter().map(|(_, m)| m).collect(),
            }))
        })?;
        match answer {
            Answer::Search(search) => Ok(search),
            _ => Err(Error::BadAnswer),
        }
    }

    /// The introduction of one article, by a title from [`Wikipedia::search`]
    pub fn summary(&self, language: &str, title: &str, cancel: &Cancel) -> Result<Summary> {
        let language = language_code(language).ok_or(Error::NotFound)?;
        // `|` would ask for several pages
        if title.is_empty() || title.contains('|') || title.len() > MAX_TITLE_BYTES {
            return Err(Error::NotFound);
        }
        let query = format!(
            "action=query&prop=extracts&exintro=1&explaintext=1&redirects=1&titles={}",
            encode(title)
        );
        let answer = self.ask(&language, &query, MAX_SEARCH_BYTES, cancel, |json| {
            let page = &json["query"]["pages"][0];
            let text = page["extract"].as_str().unwrap_or_default().trim();
            if text.is_empty() {
                return Err(Error::NotFound);
            }
            Ok(Answer::Summary(Summary {
                language: language.clone(),
                title: page["title"].as_str().unwrap_or(title).to_owned(),
                text: text.to_owned(),
            }))
        })?;
        match answer {
            Answer::Summary(summary) => Ok(summary),
            _ => Err(Error::BadAnswer),
        }
    }

    /// The whole article as plain blocks
    pub fn article(&self, language: &str, title: &str, cancel: &Cancel) -> Result<Arc<Article>> {
        let language = language_code(language).ok_or(Error::NotFound)?;
        if title.is_empty() || title.len() > MAX_TITLE_BYTES {
            return Err(Error::NotFound);
        }
        let query = format!(
            "action=parse&prop=text&redirects=1&disableeditsection=1&disablelimitreport=1&disabletoc=1&page={}",
            encode(title)
        );
        let answer = self.ask(&language, &query, MAX_ARTICLE_BYTES, cancel, |json| {
            let html = json["parse"]["text"].as_str().ok_or(Error::BadAnswer)?;
            let blocks = html::blocks(html);
            if blocks.is_empty() {
                return Err(Error::NotFound);
            }
            Ok(Answer::Article(Arc::new(Article {
                language: language.clone(),
                title: json["parse"]["title"].as_str().unwrap_or(title).to_owned(),
                blocks,
            })))
        })?;
        match answer {
            Answer::Article(article) => Ok(article),
            _ => Err(Error::BadAnswer),
        }
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Vec<(String, Answer)>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ask(
        &self,
        language: &str,
        query: &str,
        max_bytes: usize,
        cancel: &Cancel,
        read: impl FnOnce(&Value) -> Result<Answer>,
    ) -> Result<Answer> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let key = format!("{language}?{query}");
        {
            let mut cache = self.cache();
            if let Some(at) = cache.iter().position(|(k, _)| *k == key) {
                let entry = cache.remove(at);
                cache.push(entry);
                return Ok(cache[cache.len() - 1].1.clone());
            }
        }
        if !(self.online)() {
            return Err(Error::NoInternet);
        }
        let time = (self.now)().duration_since(UNIX_EPOCH).unwrap_or_default();
        if time.as_secs() < EARLIEST_TIME {
            return Err(Error::WrongClock);
        }
        let body = self.fetch(language, query, max_bytes, cancel)?;
        let json: Value = serde_json::from_slice(&body).map_err(|_| Error::BadAnswer)?;
        if let Some(code) = json["error"]["code"].as_str() {
            return Err(match code {
                "missingtitle" | "invalidtitle" => Error::NotFound,
                _ => Error::Server(http::STATUS_OK),
            });
        }
        let answer = read(&json)?;
        let mut cache = self.cache();
        if cache.len() >= CACHE_ENTRIES {
            cache.remove(0);
        }
        cache.push((key, answer.clone()));
        Ok(answer)
    }

    /// The request runs on its own thread, so that cancelling and the time
    /// limit also work while the name is looked up or the connection made
    fn fetch(
        &self,
        language: &str,
        query: &str,
        max_bytes: usize,
        cancel: &Cancel,
    ) -> Result<Vec<u8>> {
        let host = format!("{language}.wikipedia.org");
        let request = http::Request {
            address: match self.test_server {
                Some(port) => ("127.0.0.1".to_owned(), port),
                None => (host.clone(), HTTPS_PORT),
            },
            host,
            path: format!("/w/api.php?format=json&formatversion=2&{query}"),
            user_agent: self.user_agent.clone(),
            tls: self.tls.clone(),
            timeout: self.timeout,
            max_bytes,
        };
        let abort = Arc::new(http::Abort::default());
        let (send, receive) = mpsc::channel();
        let worker = abort.clone();
        std::thread::Builder::new()
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let _ = send.send(http::get(&request, &worker));
            })
            .map_err(|_| Error::Unreachable)?;
        let deadline = Instant::now() + self.timeout;
        let given_up = loop {
            let answer = receive.recv_timeout(CANCEL_POLL);
            if cancel.is_cancelled() {
                break Error::Cancelled;
            }
            match answer {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Disconnected) => break Error::BadAnswer,
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                    break Error::Timeout
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        abort.stop();
        Err(given_up)
    }
}

#[cfg(test)]
mod tests;
