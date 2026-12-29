pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the e-reader disconnected")]
    Disconnected,
    #[error("the e-reader did not answer in time")]
    Timeout,
    #[error("the e-reader sent something unexpected: {0}")]
    Protocol(String),
    #[error("the password set in KOReader is not correct")]
    WrongPassword,
    #[error("the e-reader refused {path}: {message}")]
    Refused { path: String, message: String },
    #[error("not enough free space on the e-reader: {needed} bytes needed, {free} free")]
    NoSpace { needed: u64, free: u64 },
    #[error("cannot send {path}: {reason}")]
    InvalidBook { path: String, reason: String },
    #[error("could not read the KOReader progress file: {0}")]
    Sidecar(String),
    #[error("the e-reader cannot be reached ({0}). It has to be awake and on the same Wi-Fi, with KOReader open and its SSH server on")]
    NotReachable(String),
    #[error("the e-reader does not accept the key. Add the public key to settings/SSH/authorized_keys in its koreader folder")]
    KeyRefused,
    #[error("this is not the e-reader that Kashkol knows, or KOReader was installed afresh on it. If you know why, choose Forget This E-reader in Settings, then connect again")]
    IdentityChanged,
    #[error("{0}")]
    Setup(String),
    #[error("waiting for an e-reader was cancelled")]
    Stopped,
}

impl Error {
    /// Trying again cannot help until something is changed
    pub fn is_lasting(&self) -> bool {
        matches!(
            self,
            Self::KeyRefused | Self::IdentityChanged | Self::Setup(_)
        )
    }
}
