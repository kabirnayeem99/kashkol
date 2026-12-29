//! Just enough ZIP reading for an EPUB: the central directory, then single entries.

use std::io::{self, Read, Seek, SeekFrom};

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};

use crate::NotSure;

pub(crate) const MAX_ENTRIES: usize = 20_000;
pub(crate) const MAX_DIRECTORY_BYTES: u64 = 4 << 20;

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_OF_DIRECTORY: u32 = 0x0605_4b50;
const END_OF_DIRECTORY_64: u32 = 0x0606_4b50;
const LOCATOR_64: u32 = 0x0706_4b50;
const END_LENGTH: usize = 22;
const LOCATOR_LENGTH: usize = 20;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;

// Record lengths and where their fields are, named as in PKWARE's APPNOTE.
const END_DIRECTORY_SIZE_AT: usize = 12;
const END_DIRECTORY_OFFSET_AT: usize = 16;
const LOCATOR_64_END_OFFSET_AT: usize = 8;
const END_64_LENGTH: usize = 56;
const END_64_DIRECTORY_SIZE_AT: usize = 40;
const END_64_DIRECTORY_OFFSET_AT: usize = 48;
const LOCAL_LENGTH: usize = 30;
const LOCAL_METHOD_AT: usize = 8;
const LOCAL_NAME_LENGTH_AT: usize = 26;
const LOCAL_EXTRA_LENGTH_AT: usize = 28;
const CENTRAL_FLAGS_AT: usize = 8;
const CENTRAL_CRC_AT: usize = 16;
const CENTRAL_PACKED_SIZE_AT: usize = 20;
const CENTRAL_SIZE_AT: usize = 24;
const CENTRAL_NAME_LENGTH_AT: usize = 28;
const CENTRAL_EXTRA_LENGTH_AT: usize = 30;
const CENTRAL_COMMENT_LENGTH_AT: usize = 32;
const CENTRAL_LOCAL_OFFSET_AT: usize = 42;
const CENTRAL_LENGTH: usize = 46;
/// The tag and length before the data of an extra field.
const EXTRA_HEADER_BYTES: usize = 4;
/// Bytes taken in at once by the CRC-32.
const CRC_SLICES: usize = 8;

pub(crate) struct ZipFile {
    /// Raw bytes: crengine matches names exactly, without case folding or Unicode normalisation.
    pub name: Vec<u8>,
    flags: u16,
    crc: u32,
    packed: u64,
    pub size: u64,
    offset: u64,
}

pub(crate) struct Archive<R> {
    source: R,
    length: u64,
    entries: Vec<ZipFile>,
}

impl<R: Read + Seek> Archive<R> {
    pub fn open(mut source: R) -> Result<Self, NotSure> {
        let length = source.seek(SeekFrom::End(0))?;
        if length < END_LENGTH as u64 {
            return Err(NotSure::NotEpub);
        }
        // crengine only treats a file as a ZIP when it starts with a local header.
        if read_at(&mut source, 0, size_of_val(&LOCAL_HEADER))? != LOCAL_HEADER.to_le_bytes() {
            return Err(NotSure::NotEpub);
        }

        let tail_length = length.min((END_LENGTH + LOCATOR_LENGTH + usize::from(u16::MAX)) as u64);
        let tail_start = length - tail_length;
        let tail = read_at(&mut source, tail_start, tail_length as usize)?;
        let end = (0..=tail.len() - END_LENGTH)
            .rev()
            .find(|&at| le32(&tail, at) == Some(END_OF_DIRECTORY))
            .ok_or(NotSure::Damaged("no end of ZIP directory"))?;

        let mut end_position = tail_start + end as u64;
        let mut size = u64::from(field32(&tail, end + END_DIRECTORY_SIZE_AT)?);
        let mut offset = u64::from(field32(&tail, end + END_DIRECTORY_OFFSET_AT)?);
        let locator = end
            .checked_sub(LOCATOR_LENGTH)
            .filter(|&at| le32(&tail, at) == Some(LOCATOR_64));
        if let Some(locator) = locator {
            end_position = field64(&tail, locator + LOCATOR_64_END_OFFSET_AT)?;
            if end_position > length.saturating_sub(END_64_LENGTH as u64) {
                return Err(NotSure::Damaged("bad ZIP64 locator"));
            }
            let record = read_at(&mut source, end_position, END_64_LENGTH)?;
            if le32(&record, 0) != Some(END_OF_DIRECTORY_64) {
                return Err(NotSure::Damaged("bad ZIP64 end record"));
            }
            size = field64(&record, END_64_DIRECTORY_SIZE_AT)?;
            offset = field64(&record, END_64_DIRECTORY_OFFSET_AT)?;
        }

        if size > MAX_DIRECTORY_BYTES {
            return Err(NotSure::TooLarge("ZIP directory"));
        }
        if offset
            .checked_add(size)
            .is_none_or(|stop| stop > end_position)
        {
            return Err(NotSure::Damaged("ZIP directory is out of place"));
        }
        let directory = read_at(&mut source, offset, size as usize)?;
        Ok(Self {
            source,
            length,
            entries: parse_directory(&directory)?,
        })
    }

    pub fn entries(&self) -> &[ZipFile] {
        &self.entries
    }

    /// Finds an entry the way crengine does: exact bytes, the first of any duplicates.
    pub fn find(&self, path: &str) -> Option<usize> {
        let name = path.strip_prefix('/').unwrap_or(path).as_bytes();
        self.entries.iter().position(|entry| entry.name == name)
    }

    /// Unpacks a whole entry of at most `limit` bytes; `what` names it in errors.
    pub fn read(
        &mut self,
        index: usize,
        limit: u64,
        what: &'static str,
    ) -> Result<Vec<u8>, NotSure> {
        let entry = self
            .entries
            .get(index)
            .ok_or(NotSure::Damaged("missing ZIP entry"))?;
        if entry.flags & 1 != 0 {
            return Err(NotSure::Encrypted);
        }
        if entry.size > limit {
            return Err(NotSure::TooLarge(what));
        }
        let (size, packed, crc, offset) = (entry.size, entry.packed, entry.crc, entry.offset);

        if offset > self.length.saturating_sub(LOCAL_LENGTH as u64) {
            return Err(NotSure::Damaged("entry starts past the end"));
        }
        let header = read_at(&mut self.source, offset, LOCAL_LENGTH)?;
        if le32(&header, 0) != Some(LOCAL_HEADER) {
            return Err(NotSure::Damaged("bad local header"));
        }
        let method = field16(&header, LOCAL_METHOD_AT)?;
        let start = offset
            + LOCAL_LENGTH as u64
            + u64::from(field16(&header, LOCAL_NAME_LENGTH_AT)?)
            + u64::from(field16(&header, LOCAL_EXTRA_LENGTH_AT)?);
        if start
            .checked_add(packed)
            .is_none_or(|stop| stop > self.length)
        {
            return Err(NotSure::Damaged("entry runs past the end"));
        }
        self.source.seek(SeekFrom::Start(start))?;

        // One spare byte shows when the data unpacks to more than the directory says.
        let room = size as usize + 1;
        let mut data = Vec::new();
        data.try_reserve_exact(room)
            .map_err(|_| NotSure::TooLarge(what))?;
        data.resize(room, 0);
        let written = match method {
            STORED if packed == size => {
                self.source.read_exact(&mut data[..size as usize])?;
                size as usize
            }
            STORED => return Err(NotSure::Damaged("stored sizes differ")),
            DEFLATED => unpack(&mut self.source, packed, &mut data)?,
            _ => return Err(NotSure::Unsupported("compression method")),
        };
        if written != size as usize {
            return Err(NotSure::Damaged("entry has the wrong size"));
        }
        data.truncate(written);
        if crc32(&data) != crc {
            return Err(NotSure::Damaged("checksum mismatch"));
        }
        Ok(data)
    }
}

/// Inflates `packed` bytes of `source` into `output` and returns how many bytes came out.
fn unpack(source: &mut impl Read, mut packed: u64, output: &mut [u8]) -> Result<usize, NotSure> {
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    const CHUNK_BYTES: usize = 16 * 1024;
    let mut chunk = [0; CHUNK_BYTES];
    let mut written = 0;
    loop {
        let wanted = packed.min(chunk.len() as u64) as usize;
        source.read_exact(&mut chunk[..wanted])?;
        packed -= wanted as u64;
        let mut input = &chunk[..wanted];
        loop {
            let result = inflate(&mut state, input, &mut output[written..], MZFlush::None);
            written += result.bytes_written;
            input = &input[result.bytes_consumed..];
            match result.status {
                Ok(MZStatus::StreamEnd) => return Ok(written),
                Ok(_) if written == output.len() => {
                    return Err(NotSure::Damaged("entry is larger than declared"));
                }
                Ok(_) if input.is_empty() => break,
                Ok(_) if result.bytes_consumed > 0 || result.bytes_written > 0 => {}
                // More input is needed.
                Err(miniz_oxide::MZError::Buf) if input.is_empty() => break,
                _ => return Err(NotSure::Damaged("bad compressed data")),
            }
        }
        if packed == 0 {
            return Err(NotSure::Damaged("compressed data ends early"));
        }
    }
}

fn parse_directory(directory: &[u8]) -> Result<Vec<ZipFile>, NotSure> {
    let mut entries = Vec::new();
    let mut at = 0;
    while at < directory.len() {
        if le32(directory, at) != Some(CENTRAL_HEADER) {
            return Err(NotSure::Damaged("bad ZIP directory entry"));
        }
        if entries.len() == MAX_ENTRIES {
            return Err(NotSure::TooLarge("entry count"));
        }
        let name_length = usize::from(field16(directory, at + CENTRAL_NAME_LENGTH_AT)?);
        let extra_length = usize::from(field16(directory, at + CENTRAL_EXTRA_LENGTH_AT)?);
        let comment_length = usize::from(field16(directory, at + CENTRAL_COMMENT_LENGTH_AT)?);
        let name_start = at + CENTRAL_LENGTH;
        let extra_start = name_start + name_length;
        let name = bytes(directory, name_start, name_length)?.to_vec();
        let extra = bytes(directory, extra_start, extra_length)?;
        // A zeroed block would otherwise just make an entry seem to be absent.
        if name.contains(&0) {
            return Err(NotSure::Damaged("zero bytes in an entry name"));
        }

        let mut entry = ZipFile {
            name,
            flags: field16(directory, at + CENTRAL_FLAGS_AT)?,
            crc: field32(directory, at + CENTRAL_CRC_AT)?,
            packed: u64::from(field32(directory, at + CENTRAL_PACKED_SIZE_AT)?),
            size: u64::from(field32(directory, at + CENTRAL_SIZE_AT)?),
            offset: u64::from(field32(directory, at + CENTRAL_LOCAL_OFFSET_AT)?),
        };
        apply_zip64(&mut entry, extra)?;
        entries.push(entry);
        at = extra_start + extra_length + comment_length;
    }
    if at != directory.len() {
        return Err(NotSure::Damaged("ZIP directory is cut short"));
    }
    Ok(entries)
}

/// Replaces the 32-bit fields that are all ones with the values in the ZIP64 extra field.
fn apply_zip64(entry: &mut ZipFile, extra: &[u8]) -> Result<(), NotSure> {
    const OVERFLOWED: u64 = u32::MAX as u64;
    let mut at = 0;
    while let (Some(tag), Some(length)) = (le16(extra, at), le16(extra, at + 2)) {
        if tag == 1 {
            let values = bytes(extra, at + EXTRA_HEADER_BYTES, usize::from(length))?;
            let mut next = 0;
            for field in [&mut entry.size, &mut entry.packed, &mut entry.offset] {
                if *field == OVERFLOWED {
                    *field = field64(values, next)?;
                    next += size_of::<u64>();
                }
            }
            break;
        }
        at += EXTRA_HEADER_BYTES + usize::from(length);
    }
    Ok(())
}

/// Reads exactly `length` bytes at `offset`; callers bound `length`.
fn read_at(source: &mut (impl Read + Seek), offset: u64, length: usize) -> io::Result<Vec<u8>> {
    source.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0; length];
    source.read_exact(&mut buffer)?;
    Ok(buffer)
}

fn bytes(data: &[u8], at: usize, length: usize) -> Result<&[u8], NotSure> {
    at.checked_add(length)
        .and_then(|end| data.get(at..end))
        .ok_or(NotSure::Damaged("ZIP record is cut short"))
}

fn le16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn le32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn field16(data: &[u8], at: usize) -> Result<u16, NotSure> {
    le16(data, at).ok_or(NotSure::Damaged("ZIP record is cut short"))
}

fn field32(data: &[u8], at: usize) -> Result<u32, NotSure> {
    le32(data, at).ok_or(NotSure::Damaged("ZIP record is cut short"))
}

fn field64(data: &[u8], at: usize) -> Result<u64, NotSure> {
    let low = u64::from(field32(data, at)?);
    let high = u64::from(field32(data, at + size_of::<u32>())?);
    Ok(high << u32::BITS | low)
}

/// Tables for CRC-32 taken eight bytes at a time, which matters on a slow ARM core.
const CRC_TABLES: [[u32; 256]; 8] = {
    let mut tables = [[0; 256]; 8];
    let mut byte = 0;
    while byte < 256 {
        let mut value = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                0xedb8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        tables[0][byte] = value;
        byte += 1;
    }
    let mut table = 1;
    while table < 8 {
        let mut byte = 0;
        while byte < 256 {
            let previous = tables[table - 1][byte];
            tables[table][byte] = (previous >> 8) ^ tables[0][(previous & 0xff) as usize];
            byte += 1;
        }
        table += 1;
    }
    tables
};

fn crc32(data: &[u8]) -> u32 {
    let (blocks, rest) = data.as_chunks::<CRC_SLICES>();
    let mut crc = !0u32;
    for block in blocks {
        let joined = u64::from_le_bytes(*block) ^ u64::from(crc);
        crc = joined
            .to_le_bytes()
            .iter()
            .zip(CRC_TABLES.iter().rev())
            .fold(0, |sum, (&byte, table)| sum ^ table[usize::from(byte)]);
    }
    for &byte in rest {
        crc = (crc >> u8::BITS) ^ CRC_TABLES[0][usize::from(crc as u8 ^ byte)];
    }
    !crc
}

#[cfg(test)]
mod tests {
    #[test]
    fn crc32_matches_the_published_check_value() {
        assert_eq!(super::crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(super::crc32(b""), 0);
    }
}
