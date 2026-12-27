mod cover;
mod error;
mod k2pdfopt;
mod pdf;

pub use cover::{book_cover, convert_cover, kept_cover, resize_cover, ResizeOptions};
pub use error::{Error, Result};
pub use k2pdfopt::{find_k2pdfopt, run_k2pdfopt, Cancel, K2Mode, K2Options};
pub use pdf::{insert_pdf_cover, pdf_page_count};
