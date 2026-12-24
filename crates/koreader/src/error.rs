pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the device disconnected")]
    Disconnected,
    #[error("the device did not answer in time")]
    Timeout,
    #[error("the device sent something unexpected: {0}")]
    Protocol(String),
    #[error("the password set in KOReader is not correct")]
    WrongPassword,
    #[error("the device refused {path}: {message}")]
    Refused { path: String, message: String },
    #[error("not enough free space on the device: {needed} bytes needed, {free} free")]
    NoSpace { needed: u64, free: u64 },
    #[error("cannot send {path}: {reason}")]
    InvalidBook { path: String, reason: String },
    #[error("could not read the KOReader progress file: {0}")]
    Sidecar(String),
    #[error("waiting for a device was cancelled")]
    Stopped,
}
