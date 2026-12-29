//! Article data: a plain `.dict`, or a `.dict.dz`, which is gzip cut into
//! independently compressed chunks listed in its header. Also unpacks the
//! `.idx.gz` variant.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush};

use crate::source::{Damage, Source, damage, open_file};

/// A chunk's unpacked size is a 16-bit field.
const MAX_CHUNK: usize = 0x1_0000;
const FHCRC: u8 = 2;
const FEXTRA: u8 = 4;
const FNAME: u8 = 8;
const FCOMMENT: u8 = 16;
// The start of a gzip file (RFC 1952).
const ID1: u8 = 0x1f;
const ID2: u8 = 0x8b;
const CM_DEFLATE: u8 = 8;
const FIXED_HEADER_BYTES: usize = 10;

pub enum DictData {
    Plain(Source),
    Chunked(Chunked),
}

pub struct Chunked {
    file: File,
    chunk_length: u64,
    /// File offset of each chunk, then the end of the last one.
    offsets: Vec<u64>,
    /// The last chunk unpacked, which neighbouring articles share.
    cached: Option<(usize, Vec<u8>)>,
}

struct Header {
    /// Where the deflate data starts.
    data: u64,
    /// The dictzip table: unpacked chunk length and packed chunk sizes.
    chunks: Option<(u16, Vec<u16>)>,
}

fn read_header(file: &File) -> Result<Header, Damage> {
    const START: [u8; 3] = [ID1, ID2, CM_DEFLATE];
    /// Zero-terminated texts of the header are not longer than this.
    const MAX_TEXT_BYTES: u64 = 4096;
    let mut fixed = [0; FIXED_HEADER_BYTES];
    file.read_exact_at(&mut fixed, 0)?;
    if fixed[..START.len()] != START {
        return damage("not a gzip file");
    }
    let flags = fixed[3];
    let mut at = FIXED_HEADER_BYTES as u64;
    let mut chunks = None;
    if flags & FEXTRA != 0 {
        let mut length = [0; 2];
        file.read_exact_at(&mut length, at)?;
        let mut extra = vec![0; usize::from(u16::from_le_bytes(length))];
        file.read_exact_at(&mut extra, at + 2)?;
        at += 2 + extra.len() as u64;
        chunks = chunk_table(&extra);
    }
    for flag in [FNAME, FCOMMENT] {
        if flags & flag == 0 {
            continue;
        }
        // Zero-terminated text; give up on an absurdly long one.
        let start = at;
        let mut byte = [1];
        while byte[0] != 0 {
            if at - start > MAX_TEXT_BYTES {
                return damage("gzip header too long");
            }
            file.read_exact_at(&mut byte, at)?;
            at += 1;
        }
    }
    if flags & FHCRC != 0 {
        at += 2;
    }
    Ok(Header { data: at, chunks })
}

/// Finds the `RA` subfield among the gzip extra fields.
fn chunk_table(mut extra: &[u8]) -> Option<(u16, Vec<u16>)> {
    let word = |bytes: &[u8]| u16::from_le_bytes([bytes[0], bytes[1]]);
    /// The two letters and the length of a subfield.
    const SUBFIELD_HEADER_BYTES: usize = 4;
    // dictzip's table: VER, CHLEN and CHCNT, then the sizes.
    const CHCNT_AT: usize = 4;
    const RA_HEADER_BYTES: usize = 6;
    while extra.len() >= SUBFIELD_HEADER_BYTES {
        let end = SUBFIELD_HEADER_BYTES + usize::from(word(&extra[2..]));
        let field = extra.get(SUBFIELD_HEADER_BYTES..end)?;
        if &extra[..2] == b"RA" && field.len() >= RA_HEADER_BYTES {
            let count = usize::from(word(&field[CHCNT_AT..]));
            let sizes = field.get(RA_HEADER_BYTES..RA_HEADER_BYTES + 2 * count)?;
            let sizes = sizes.as_chunks::<2>().0.iter();
            let sizes = sizes.map(|size| word(size)).collect();
            return Some((word(&field[2..]), sizes));
        }
        extra = &extra[end..];
    }
    None
}

impl DictData {
    pub fn open(path: &Path, compressed: bool) -> Result<Self, Damage> {
        if !compressed {
            return Ok(Self::Plain(Source::open(path)?));
        }
        let (file, length) = open_file(path)?;
        let mut magic = [0; 2];
        // Like the original, take an unpacked file under the `.dz` name as is.
        if file.read_exact_at(&mut magic, 0).is_ok() && magic != [ID1, ID2] {
            return Ok(Self::Plain(Source::File { file, length }));
        }
        let header = read_header(&file)?;
        let Some((chunk_length, sizes)) = header.chunks else {
            return damage(".dict.dz is plain gzip, not dictzip; unpack it or use dictzip");
        };
        if chunk_length == 0 || sizes.is_empty() {
            return damage("empty dictzip chunk table");
        }
        let mut offsets = Vec::with_capacity(sizes.len() + 1);
        let mut at = header.data;
        offsets.push(at);
        for size in sizes {
            at += u64::from(size);
            offsets.push(at);
        }
        if at > length {
            return damage(".dict.dz is truncated");
        }
        Ok(Self::Chunked(Chunked {
            file,
            chunk_length: u64::from(chunk_length),
            offsets,
            cached: None,
        }))
    }

    /// Reads `size` bytes at `offset`, at most `limit`.
    pub fn read(&mut self, offset: u64, size: u32, limit: u32) -> Result<Vec<u8>, Damage> {
        let length = match self {
            Self::Plain(source) => source.length(),
            Self::Chunked(chunked) => chunked.chunk_length * (chunked.offsets.len() as u64 - 1),
        };
        let inside = offset
            .checked_add(u64::from(size))
            .is_some_and(|end| end <= length);
        if !inside || size > limit {
            return damage(format!(
                "article of {size} bytes at {offset} is out of range"
            ));
        }
        let mut out = vec![0; size as usize];
        match self {
            Self::Plain(source) => source.read_at(&mut out, offset)?,
            Self::Chunked(chunked) => chunked.read(&mut out, offset)?,
        }
        Ok(out)
    }
}

impl Chunked {
    fn read(&mut self, out: &mut [u8], mut offset: u64) -> Result<(), Damage> {
        let mut filled = 0;
        while filled < out.len() {
            let number = (offset / self.chunk_length) as usize;
            let skip = (offset % self.chunk_length) as usize;
            let chunk = self.chunk(number)?;
            let Some(part) = chunk.get(skip..).filter(|part| !part.is_empty()) else {
                return damage("dictzip chunk is too short");
            };
            let count = part.len().min(out.len() - filled);
            out[filled..filled + count].copy_from_slice(&part[..count]);
            filled += count;
            offset += count as u64;
        }
        Ok(())
    }

    fn chunk(&mut self, number: usize) -> Result<&[u8], Damage> {
        if self.cached.as_ref().is_none_or(|cached| cached.0 != number) {
            let Some(&[start, end]) = self.offsets.get(number..number + 2) else {
                return damage("no such dictzip chunk");
            };
            let mut packed = vec![0; (end - start) as usize];
            self.file.read_exact_at(&mut packed, start)?;
            let mut out = vec![0; MAX_CHUNK];
            let mut state = InflateState::new_boxed(DataFormat::Raw);
            let result = inflate(&mut state, &packed, &mut out, MZFlush::Sync);
            if result.status.is_err() || result.bytes_consumed != packed.len() {
                return damage("corrupt dictzip chunk");
            }
            out.truncate(result.bytes_written);
            self.cached = Some((number, out));
        }
        Ok(self.cached.as_ref().map_or(&[], |cached| &cached.1))
    }
}

/// Unpacks a whole gzip file that must hold exactly `length` bytes.
pub fn gunzip(path: &Path, length: usize) -> Result<Vec<u8>, Damage> {
    let (file, packed_length) = open_file(path)?;
    let header = read_header(&file)?;
    // Deflate never grows data by more than a fraction of a percent.
    const GROWTH_DIVISOR: usize = 16;
    const SPARE_BYTES: usize = 4096;
    let largest = (length + length / GROWTH_DIVISOR + SPARE_BYTES) as u64;
    if packed_length < header.data || packed_length > largest {
        return damage("compressed index has the wrong size");
    }
    let mut packed = vec![0; (packed_length - header.data) as usize];
    file.read_exact_at(&mut packed, header.data)?;
    match miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, length) {
        Ok(out) if out.len() == length => Ok(out),
        _ => damage("compressed index is corrupt or has the wrong size"),
    }
}
