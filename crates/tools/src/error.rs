pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("the cover image cannot be read: {0}")]
    Image(#[from] image::ImageError),
    #[error("the PDF cannot be read: {0}")]
    Pdf(#[from] lopdf::Error),
    #[error("the PDF is damaged: {0}")]
    DamagedPdf(String),
    #[error("the PDF is encrypted")]
    EncryptedPdf,
    #[error("invalid setting: {0}")]
    InvalidOption(String),
    #[error("k2pdfopt failed: {0}")]
    K2pdfopt(String),
    #[error("cancelled")]
    Cancelled,
}
