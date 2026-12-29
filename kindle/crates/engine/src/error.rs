//! Why the engine could not do what was asked.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the reader was not set up")]
    NotSetUp,
    #[error("none of the fonts can be used")]
    NoFonts,
    #[error("the font cannot be read")]
    BadFont,
    #[error("the book cannot be read, it may be damaged")]
    CannotOpen,
    #[error("the book is protected by DRM")]
    Protected,
    #[error("the engine failed on this book")]
    Engine,
    #[error("the opening was cancelled")]
    Cancelled,
    #[error("the buffer is smaller than the page")]
    Buffer,
    #[error("this needs the whole book, which is not laid out yet")]
    NotWhole,
}

pub type Result<T> = std::result::Result<T, Error>;
