//! The library in a browser

use crate::{failed, LibraryCore, Result};
use kashkol_web::{Settings, WebServer, DEFAULT_PORT};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::PoisonError;

#[derive(Debug, Clone, uniffi::Record)]
pub struct WebState {
    pub running: bool,
    pub port: u16,
    pub error: Option<String>,
}

#[uniffi::export]
impl LibraryCore {
    /// On all addresses of this Mac, or for tests on this Mac only. A port that
    /// is taken is an error, never swapped for another one.
    pub fn start_web(
        &self,
        port: Option<u16>,
        user: String,
        password: String,
        only_this_mac: bool,
    ) -> Result<()> {
        let mut web = self.web.lock().unwrap_or_else(PoisonError::into_inner);
        *web = None;
        let address = if only_this_mac {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        let settings = Settings {
            address: IpAddr::from(address),
            port: port.unwrap_or(DEFAULT_PORT),
            user,
            password,
        };
        *web = Some(WebServer::start(self.library.clone(), settings).map_err(failed)?);
        Ok(())
    }

    pub fn stop_web(&self) {
        *self.web.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub fn web_state(&self) -> WebState {
        let web = self.web.lock().unwrap_or_else(PoisonError::into_inner);
        match web.as_ref() {
            Some(server) => {
                let error = server.error();
                WebState {
                    running: error.is_none(),
                    port: server.port(),
                    error,
                }
            }
            None => WebState {
                running: false,
                port: 0,
                error: None,
            },
        }
    }
}
