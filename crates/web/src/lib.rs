//! Lets browsers and e-reader apps on the home network read the library. It
//! can only read: nothing that comes over the network changes anything.

mod auth;
mod covers;
mod epub;
mod http;
mod opds;
mod pages;
mod routes;
mod text;

use kashkol_library::Library;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

/// As calibre has it
pub const DEFAULT_PORT: u16 = 8080;
pub const DEFAULT_USER: &str = "kashkol";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Port {0} is in use, perhaps by calibre. Choose another one.")]
    PortInUse(u16),
    #[error("Choose a password first.")]
    NoPassword,
    #[error("The user name cannot be empty or contain a colon or a quotation mark.")]
    BadUser,
    #[error("The server could not be started: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Library(#[from] kashkol_library::Error),
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub address: IpAddr,
    /// 0 for any free one
    pub port: u16,
    pub user: String,
    pub password: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            address: Ipv4Addr::UNSPECIFIED.into(),
            port: DEFAULT_PORT,
            user: DEFAULT_USER.into(),
            password: String::new(),
        }
    }
}

/// Stops when dropped
pub struct WebServer(http::Running);

impl WebServer {
    pub fn start(library: Library, settings: Settings) -> Result<Self, Error> {
        if settings.password.is_empty() {
            return Err(Error::NoPassword);
        }
        let user = &settings.user;
        if user.is_empty() || user.contains([':', '"', '\\']) || user.contains(char::is_control) {
            return Err(Error::BadUser);
        }
        let port = settings.port;
        let listener = listen(SocketAddr::new(settings.address, port))?;
        let auth = auth::Auth::new(settings.user, settings.password)?;
        let site = routes::Site::new(library, auth)?;
        Ok(Self(http::Running::start(listener, move |request| {
            site.answer(request)
        })?))
    }

    pub fn port(&self) -> u16 {
        self.0.address().port()
    }

    /// Why it no longer answers, if it stopped by itself
    pub fn error(&self) -> Option<String> {
        self.0.error()
    }
}

fn listen(address: SocketAddr) -> Result<TcpListener, Error> {
    let port = address.port();
    // macOS lets a server listen on all addresses while another one has the same
    // port on this Mac only, which would then answer in our place
    let local = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
    if port != 0 && TcpStream::connect_timeout(&local, Duration::from_millis(300)).is_ok() {
        return Err(Error::PortInUse(port));
    }
    TcpListener::bind(address).map_err(|e| match e.kind() {
        ErrorKind::AddrInUse => Error::PortInUse(port),
        _ => e.into(),
    })
}
