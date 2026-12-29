//! Follows calibre's `devices/smart_device_app/driver.py` by Kovid Goyal, GPL v3.

use crate::device::WirelessDevice;
use crate::{Error, Result};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

const DEFAULT_PORT: u16 = 9090;
const BROADCAST_PORTS: [u16; 5] = [54982, 48123, 39001, 44044, 59678];
const POLL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub port: Option<u16>,
    pub password: String,
    pub library_name: String,
    pub library_uuid: String,
    pub discoverable: bool,
}

#[derive(Debug, Clone)]
pub struct WirelessStopper(Arc<AtomicBool>);

impl WirelessStopper {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub struct WirelessServer {
    listener: TcpListener,
    port: u16,
    config: ServerConfig,
    stopped: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    discovery: Option<(u16, JoinHandle<()>)>,
}

impl WirelessServer {
    pub fn start(config: ServerConfig) -> Result<Self> {
        let any = Ipv4Addr::UNSPECIFIED;
        let listener = match config.port {
            Some(port) => TcpListener::bind((any, port))?,
            None => {
                TcpListener::bind((any, DEFAULT_PORT)).or_else(|_| TcpListener::bind((any, 0)))?
            }
        };
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let closing = Arc::new(AtomicBool::new(false));
        let discovery = if config.discoverable {
            Some(answer_broadcasts(
                port,
                &config.library_name,
                closing.clone(),
            )?)
        } else {
            None
        };
        Ok(Self {
            listener,
            port,
            config,
            stopped: Arc::new(AtomicBool::new(false)),
            closing,
            discovery,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn discovery_port(&self) -> Option<u16> {
        self.discovery.as_ref().map(|(port, _)| *port)
    }

    pub fn is_first_to_be_found(&self) -> bool {
        self.discovery_port() == Some(BROADCAST_PORTS[0])
    }

    pub fn stopper(&self) -> WirelessStopper {
        WirelessStopper(self.stopped.clone())
    }

    pub fn accept(&self) -> Result<WirelessDevice> {
        loop {
            if self.stopped.load(Ordering::SeqCst) {
                return Err(Error::Stopped);
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false)?;
                    match WirelessDevice::open(stream, &self.config) {
                        // KOReader opens and closes a connection to check the address
                        Err(Error::Disconnected) => {}
                        ans => return ans,
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    std::thread::sleep(POLL);
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

impl Drop for WirelessServer {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        if let Some((_, thread)) = self.discovery.take() {
            let _ = thread.join();
        }
    }
}

fn answer_broadcasts(
    tcp_port: u16,
    name: &str,
    closing: Arc<AtomicBool>,
) -> Result<(u16, JoinHandle<()>)> {
    let socket = BROADCAST_PORTS
        .iter()
        .find_map(|port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, *port)).ok())
        .ok_or_else(|| {
            std::io::Error::new(ErrorKind::AddrInUse, "all discovery ports are in use")
        })?;
    let port = socket.local_addr()?.port();
    socket.set_read_timeout(Some(POLL))?;
    // KOReader looks for exactly this text. The first number is the port of
    // calibre's web server, which we do not have.
    let name: String = name
        .chars()
        .filter(|c| !matches!(c, '(' | ')' | ';' | ','))
        .collect();
    let reply = format!("calibre wireless device client (on {name});0,{tcp_port}");
    let thread = std::thread::spawn(move || {
        let mut buf = [0u8; 100];
        while !closing.load(Ordering::SeqCst) {
            if let Ok((_, from)) = socket.recv_from(&mut buf) {
                let _ = socket.send_to(reply.as_bytes(), from);
            }
        }
    });
    Ok((port, thread))
}
