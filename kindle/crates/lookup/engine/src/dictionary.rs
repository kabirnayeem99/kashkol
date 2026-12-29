//! One dictionary: its index, synonym index and article data.

use std::collections::BTreeSet;
use std::path::Path;

use crate::article;
use crate::dictzip::{DictData, gunzip};
use crate::ifo::Info;
use crate::index::{Budget, Index, PAGE, claim};
use crate::source::{Damage, Source, damage};

/// A compressed index is unpacked into memory, so only a small one is taken.
const MAX_PACKED_INDEX: u64 = 8 << 20;
const MAX_ARTICLE: u32 = 4 << 20;

pub struct Dictionary {
    pub name: Vec<u8>,
    pub idx: Index,
    syn: Option<Index>,
    data: DictData,
    pub sequence: Vec<u8>,
    /// A `.idx.gz` is searched entry by entry, like the original does.
    paged: bool,
}

/// The article's size in an `.idx` entry, after its offset.
const SIZE_BYTES: usize = size_of::<u32>();

/// Where in the article data an `.idx` entry points.
pub fn location(trailer: &[u8]) -> (u64, u32) {
    let (offset, size) = trailer.split_at(trailer.len().saturating_sub(SIZE_BYTES));
    let big_endian = |bytes: &[u8]| {
        bytes
            .iter()
            .fold(0_u64, |value, &byte| (value << u8::BITS) | u64::from(byte))
    };
    (big_endian(offset), big_endian(size) as u32)
}

impl Dictionary {
    pub fn open(ifo_path: &Path, info: Info, budget: &Budget) -> Result<Self, Damage> {
        let sibling = |extension: &str| ifo_path.with_extension(extension);
        let packed_data = sibling("dict.dz");
        let data = if packed_data.exists() {
            DictData::open(&packed_data, true)?
        } else {
            DictData::open(&sibling("dict"), false)?
        };

        let packed_index = sibling("idx.gz");
        let paged = !packed_index.exists();
        let plain_index = sibling("idx");
        let source = if paged {
            Source::open(&plain_index)?
        } else {
            if info.idx_size > MAX_PACKED_INDEX {
                return damage("the .idx.gz is too large to unpack in memory; gunzip it");
            }
            claim(budget, info.idx_size as usize)?;
            Source::Memory(gunzip(&packed_index, info.idx_size as usize)?)
        };
        if source.length() != info.idx_size {
            return damage("the .idx size differs from idxfilesize");
        }
        let cache = paged.then_some((plain_index.as_path(), PAGE));
        let trailer = info.offset_bytes + SIZE_BYTES;
        let idx = Index::open(source, info.words, trailer, cache, budget)?;

        let syn_path = sibling("syn");
        let syn = if info.synonyms > 0 && syn_path.exists() {
            let source = Source::open(&syn_path)?;
            let cache = Some((syn_path.as_path(), 1));
            // A synonym is followed by the number of its entry.
            let trailer = size_of::<u32>();
            Some(Index::open(source, info.synonyms, trailer, cache, budget)?)
        } else {
            None
        };
        Ok(Self {
            name: info.name,
            idx,
            syn,
            data,
            sequence: info.sequence,
            paged,
        })
    }

    /// Adds the entries for `word`, as a headword or a synonym.
    pub fn lookup(&mut self, word: &[u8], found: &mut BTreeSet<u32>) -> Result<bool, Damage> {
        let mut any = false;
        if let Some(syn) = &mut self.syn {
            let target = |_, trailer: &[u8]| location(trailer).1;
            any |= syn.matches(word, false, target, found)?;
        }
        any |= self
            .idx
            .matches(word, self.paged, |number, _| number, found)?;
        Ok(any)
    }

    /// The article an `.idx` trailer points at, as stored.
    pub fn read(&mut self, trailer: &[u8]) -> Result<Vec<u8>, Damage> {
        let (offset, size) = location(trailer);
        let data = self.data.read(offset, size, MAX_ARTICLE)?;
        if article::looks_zeroed(&data, &self.sequence) {
            return damage(format!("the article at {offset} is overwritten with zeros"));
        }
        Ok(data)
    }

    /// Headword and article of entry `number`.
    pub fn article(&mut self, number: u32) -> Result<(Vec<u8>, Vec<u8>), Damage> {
        if number >= self.idx.count() {
            return damage("a synonym points past the last word");
        }
        let (word, trailer) = self.idx.entry(number)?;
        let (word, trailer) = (word.to_vec(), trailer.to_vec());
        let data = self.read(&trailer)?;
        Ok((word, data))
    }

    /// Headword and definition of entry `number`.
    pub fn result(&mut self, number: u32) -> Result<(Vec<u8>, Vec<u8>), Damage> {
        let (word, data) = self.article(number)?;
        match article::render(&data, &self.sequence) {
            Some(definition) => Ok((word, definition)),
            None => damage("an article is cut short"),
        }
    }
}
