mod cover;
mod error;
mod k2pdfopt;
mod pdf;

pub use cover::{convert_cover, cover_for_epub, cover_to_keep, resize_cover, CoverSizeOptions};
pub use error::{Error, Result};
pub use k2pdfopt::{find_k2pdfopt, run_k2pdfopt, Cancel, ReflowMode, ReflowOptions};
pub use pdf::{insert_pdf_cover, pdf_page_count};
