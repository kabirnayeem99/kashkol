//! What belongs to an open book: its pages, places, marks, search and reading
//! time. It may know the hardware through `device`, and nothing of screens.

pub mod appearance;
pub(crate) mod bookmarks;
pub(crate) mod contents_list;
pub mod counted;
pub mod drawn_highlights;
pub(crate) mod highlighting;
pub mod layout_job;
pub mod link_following;
pub mod notes;
pub mod page_text;
pub(crate) mod reading_page;
pub mod reading_time;
pub(crate) mod search_parts;
pub mod section_log;
pub mod toolbar_state;
pub(crate) mod word_lookup;
