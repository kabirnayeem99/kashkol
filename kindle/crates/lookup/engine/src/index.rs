//! `.idx` and `.syn`: sorted entries of a zero-terminated word and a fixed
//! trailer. A table of entry offsets makes them searchable: the original's
//! `.oft` cache when it is valid (read in place), otherwise one built by
//! scanning, which keeps only every 32nd offset.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::ffi::{CStr, OsString};
use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::Host;
use crate::source::{Damage, Source, damage, open_file};
use crate::unicode::stardict_cmp;

/// Entries per table offset, as in the original's `.idx.oft`.
pub(crate) const PAGE: u32 = 32;
/// Headwords are meant to be under 256 bytes; this is only a safety limit.
const MAX_KEY: usize = 4096;
/// Matches taken from one file for one word.
const MAX_MATCHES: usize = 4096;
const BLOCK: usize = 64 * 1024;
const OFT_MAGIC: &[u8; 30] = b"StarDict's Cache, Version: 0.2";
const OFT_MARK: u32 = 0x51a4_d1c1;
const OFT_HEADER: u64 = 34;
/// One offset of a table.
const OFFSET_BYTES: usize = size_of::<u32>();

/// What all files of a library share.
pub struct Shared {
    /// Memory still available for tables and unpacked indexes.
    memory: AtomicUsize,
    pub host: Arc<dyn Host>,
}

pub type Budget = Arc<Shared>;

impl Shared {
    pub fn new(memory: usize, host: Arc<dyn Host>) -> Budget {
        Arc::new(Self {
            memory: AtomicUsize::new(memory),
            host,
        })
    }
}

pub fn claim(budget: &Budget, bytes: usize) -> Result<(), Damage> {
    // Only the library holding the budget claims from it, one file at a time.
    let Some(left) = budget.memory.load(Relaxed).checked_sub(bytes) else {
        return damage("needs more memory than allowed");
    };
    budget.memory.store(left, Relaxed);
    Ok(())
}

enum Table {
    /// A `.oft` file, holding an offset every `stride` entries.
    Cache {
        file: File,
        stride: u32,
    },
    Built(Vec<u32>),
}

/// The entries read last: their bytes, and where each word starts and ends.
#[derive(Default)]
struct Page {
    number: Option<u32>,
    bytes: Vec<u8>,
    words: Vec<(u32, u32)>,
}

pub struct Index {
    source: Source,
    count: u32,
    /// Bytes after each word: offset and size in `.idx`, a number in `.syn`.
    trailer: usize,
    table: Table,
    page: Page,
    budget: Budget,
}

/// Splits the first entry off `bytes`: its word length and total length.
fn entry_lengths(bytes: &[u8], trailer: usize) -> Option<(usize, usize)> {
    // `CStr` searches a word at a time, which a fuzzy search feels.
    let head = &bytes[..bytes.len().min(MAX_KEY + 1)];
    let word = CStr::from_bytes_until_nul(head).ok()?.to_bytes().len();
    let total = word + 1 + trailer;
    (word > 0 && total <= bytes.len()).then_some((word, total))
}

/// Reads the entries one after another, in a fixed amount of memory.
pub struct Cursor {
    bytes: Vec<u8>,
    /// The unread part of `bytes`.
    start: usize,
    end: usize,
    /// File offset of `bytes[end]`.
    read: u64,
    number: u32,
}

pub struct Entry<'a> {
    pub offset: u64,
    pub word: &'a [u8],
    pub trailer: &'a [u8],
}

impl Cursor {
    pub fn new() -> Self {
        Self {
            bytes: vec![0; BLOCK],
            start: 0,
            end: 0,
            read: 0,
            number: 0,
        }
    }

    pub fn next<'a>(&'a mut self, index: &Index) -> Result<Option<Entry<'a>>, Damage> {
        let length = index.source.length();
        if self.number == index.count {
            if self.start != self.end || self.read != length {
                return damage("more data than the word count allows");
            }
            return Ok(None);
        }
        // Keep at least one longest possible entry in the buffer.
        if self.end - self.start <= MAX_KEY + index.trailer && self.read < length {
            if index.budget.host.stop() {
                return damage("stopped");
            }
            self.bytes.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
            let count = (length - self.read).min((BLOCK - self.end) as u64) as usize;
            let space = &mut self.bytes[self.end..self.end + count];
            index.source.read_at(space, self.read)?;
            self.end += count;
            self.read += count as u64;
        }
        let rest = &self.bytes[self.start..self.end];
        let Some((word, total)) = entry_lengths(rest, index.trailer) else {
            return damage(format!("entry {} is damaged or missing", self.number));
        };
        let offset = self.read - rest.len() as u64;
        let from = self.start;
        self.start += total;
        self.number += 1;
        let entry = &self.bytes[from..from + total];
        Ok(Some(Entry {
            offset,
            word: &entry[..word],
            trailer: &entry[word + 1..],
        }))
    }
}

/// The original's cache, if it can belong to the file as it is now.
fn open_cache(path: &Path, source_length: u64, offsets: u64) -> Option<File> {
    let mut name = OsString::from(path);
    name.push(".oft");
    let cache = Path::new(&name);
    // The original's freshness test; FAT times are too coarse to trust alone,
    // so the size, the ends of the table and each page read are checked too.
    if std::fs::metadata(cache).ok()?.mtime() < std::fs::metadata(path).ok()?.mtime() {
        return None;
    }
    let (file, length) = open_file(cache).ok()?;
    if length != OFT_HEADER + OFFSET_BYTES as u64 * offsets {
        return None;
    }
    // The header is the magic and the mark; the first offset, which follows,
    // is always zero.
    const MARK_AT: usize = OFT_MAGIC.len();
    const FIRST_AT: usize = OFT_HEADER as usize;
    let mut header = [0; FIRST_AT + OFFSET_BYTES];
    file.read_exact_at(&mut header, 0).ok()?;
    let mut last = [0; OFFSET_BYTES];
    file.read_exact_at(&mut last, length - OFFSET_BYTES as u64)
        .ok()?;
    let valid = header[..MARK_AT] == OFT_MAGIC[..]
        && header[MARK_AT..FIRST_AT] == OFT_MARK.to_le_bytes()
        && header[FIRST_AT..] == [0; OFFSET_BYTES]
        && u64::from(u32::from_le_bytes(last)) == source_length;
    valid.then_some(file)
}

impl Index {
    /// `cache` names the file whose `.oft` may be used, and the number of
    /// entries each of its offsets stands for.
    pub fn open(
        source: Source,
        count: u32,
        trailer: usize,
        cache: Option<(&Path, u32)>,
        budget: &Budget,
    ) -> Result<Self, Damage> {
        let length = source.length();
        if length > u64::from(u32::MAX) {
            return damage("index is larger than 4 GiB");
        }
        // Every entry takes a letter, a zero and the trailer at least.
        if count == 0 || u64::from(count) > length / (trailer as u64 + 2) {
            return damage("word count does not fit the file size");
        }
        let cache = cache.and_then(|(path, stride)| {
            let offsets = u64::from(count.div_ceil(stride)) + 1;
            let file = open_cache(path, length, offsets)?;
            Some(Table::Cache { file, stride })
        });
        let mut index = Self {
            source,
            count,
            trailer,
            table: Table::Built(Vec::new()),
            page: Page::default(),
            budget: Arc::clone(budget),
        };
        match cache {
            Some(cache) => index.table = cache,
            None => index.build_table()?,
        }
        Ok(index)
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    fn build_table(&mut self) -> Result<(), Damage> {
        let size = self.count.div_ceil(PAGE) as usize + 1;
        claim(&self.budget, OFFSET_BYTES * size)?;
        let mut offsets = Vec::with_capacity(size);
        let mut cursor = Cursor::new();
        let mut number = 0;
        while let Some(entry) = cursor.next(self)? {
            if number % PAGE == 0 {
                offsets.push(entry.offset as u32);
            }
            number += 1;
        }
        offsets.push(self.source.length() as u32);
        self.table = Table::Built(offsets);
        self.page.number = None;
        Ok(())
    }

    fn stride(&self) -> u32 {
        match &self.table {
            Table::Cache { stride, .. } => *stride,
            Table::Built(_) => PAGE,
        }
    }

    /// Where a page starts and ends.
    fn bounds(&self, number: u32) -> Result<(u64, u64), Damage> {
        let (start, end) = match &self.table {
            Table::Cache { file, .. } => {
                let mut pair = [0; 2 * OFFSET_BYTES];
                let at = OFT_HEADER + OFFSET_BYTES as u64 * u64::from(number);
                file.read_exact_at(&mut pair, at)?;
                let [a, b, c, d, e, f, g, h] = pair;
                (
                    u32::from_le_bytes([a, b, c, d]),
                    u32::from_le_bytes([e, f, g, h]),
                )
            }
            Table::Built(offsets) => (offsets[number as usize], offsets[number as usize + 1]),
        };
        Ok((u64::from(start), u64::from(end)))
    }

    fn read_page(&mut self, number: u32) -> Result<(), Damage> {
        let stride = self.stride();
        let entries = stride.min(self.count - number * stride);
        let (start, end) = self.bounds(number)?;
        let limit = u64::from(entries) * (MAX_KEY + 1 + self.trailer) as u64;
        if end <= start || end > self.source.length() || end - start > limit {
            return damage("bad offset table");
        }
        let page = &mut self.page;
        page.number = None;
        page.words.clear();
        page.bytes.resize((end - start) as usize, 0);
        self.source.read_at(&mut page.bytes, start)?;
        let mut at = 0;
        for _ in 0..entries {
            let Some((word, total)) = entry_lengths(&page.bytes[at..], self.trailer) else {
                return damage("damaged entry");
            };
            page.words.push((at as u32, (at + word) as u32));
            at += total;
        }
        if at != page.bytes.len() {
            return damage("offset table does not match the entries");
        }
        page.number = Some(number);
        Ok(())
    }

    /// The word and trailer of entry `number`.
    pub fn entry(&mut self, number: u32) -> Result<(&[u8], &[u8]), Damage> {
        if number >= self.count {
            return damage("entry number out of range");
        }
        let page = number / self.stride();
        if self.page.number != Some(page)
            && let Err(error) = self.read_page(page)
        {
            // A stale or damaged cache: scan the file itself instead.
            if matches!(self.table, Table::Built(_)) {
                return Err(error);
            }
            self.build_table()?;
            self.read_page(number / PAGE)?;
        }
        let (start, end) = self.page.words[(number % self.stride()) as usize];
        let (start, end) = (start as usize, end as usize);
        Ok((
            &self.page.bytes[start..end],
            &self.page.bytes[end + 1..end + 1 + self.trailer],
        ))
    }

    fn compare(&mut self, word: &[u8], number: u32) -> Result<Ordering, Damage> {
        Ok(stardict_cmp(word, self.entry(number)?.0))
    }

    /// Binary search over the entries `from..to`.
    fn search(&mut self, word: &[u8], mut from: u32, mut to: u32) -> Result<Option<u32>, Damage> {
        while from < to {
            // The probe order of the original, which matters if unsorted.
            let middle = from + (to - 1 - from) / 2;
            match self.compare(word, middle)? {
                Ordering::Greater => from = middle + 1,
                Ordering::Less => to = middle,
                Ordering::Equal => return Ok(Some(middle)),
            }
        }
        Ok(None)
    }

    /// The original's two searches: an `.idx` is searched by the first word of
    /// each page and then inside one page, anything else entry by entry.
    fn find(&mut self, word: &[u8], paged: bool) -> Result<Option<u32>, Damage> {
        if self.compare(word, 0)? == Ordering::Less
            || self.compare(word, self.count - 1)? == Ordering::Greater
        {
            return Ok(None);
        }
        if !paged {
            return self.search(word, 0, self.count);
        }
        let (mut from, mut to) = (0, self.count.div_ceil(PAGE));
        while from < to {
            let middle = from + (to - 1 - from) / 2;
            match self.compare(word, middle * PAGE)? {
                Ordering::Greater => from = middle + 1,
                Ordering::Less => to = middle,
                Ordering::Equal => return Ok(Some(middle * PAGE)),
            }
        }
        // Only an unsorted file can leave no page before the word.
        let Some(page) = to.checked_sub(1) else {
            return Ok(None);
        };
        let start = page * PAGE;
        self.search(word, start, self.count.min(start + PAGE))
    }

    /// Adds the numbers of all entries equal to `word`, mapped by `value`.
    pub fn matches(
        &mut self,
        word: &[u8],
        paged: bool,
        value: impl Fn(u32, &[u8]) -> u32,
        found: &mut BTreeSet<u32>,
    ) -> Result<bool, Damage> {
        let Some(hit) = self.find(word, paged)? else {
            return Ok(false);
        };
        let mut first = hit;
        while first > 0
            && hit - first < MAX_MATCHES as u32
            && self.compare(word, first - 1)? == Ordering::Equal
        {
            first -= 1;
        }
        let mut number = first;
        let mut taken = 0;
        while number < self.count && taken < MAX_MATCHES {
            let (key, trailer) = self.entry(number)?;
            // `hit` is known to match; the original does not look again.
            if number > hit && stardict_cmp(word, key) != Ordering::Equal {
                break;
            }
            found.insert(value(number, trailer));
            number += 1;
            taken += 1;
        }
        Ok(true)
    }
}
