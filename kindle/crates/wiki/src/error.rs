pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("there is no internet connection")]
    NoInternet,
    /// Connected, but Wikipedia did not answer
    #[error("Wikipedia could not be reached")]
    Unreachable,
    #[error("Wikipedia did not answer in time")]
    Timeout,
    #[error("the lookup was cancelled")]
    Cancelled,
    #[error("nothing was found")]
    NotFound,
    /// The HTTP status, or 200 for an error inside the answer
    #[error("Wikipedia had a problem ({0})")]
    Server(u16),
    #[error("the date and time of this device are wrong")]
    WrongClock,
    /// Something else is answering in Wikipedia's place
    #[error("the connection is not secure")]
    Insecure,
    #[error("the answer is too large")]
    TooLarge,
    #[error("the answer could not be understood")]
    BadAnswer,
}
