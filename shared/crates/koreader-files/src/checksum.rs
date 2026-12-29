//! KOReader's `util.partialMD5`, which names a book by samples of its file.

use md5::{Digest, Md5};
use std::io::{self, Read, Seek, SeekFrom};

pub const KIB: u64 = 1024;

/// Where the samples are, in KiB from the start of a file. The first is 0, as
/// LuaJIT's `lshift(1024, -2)` is
pub const SAMPLES_KIB: [u64; 12] = [
    0, 1, 4, 16, 64, 256, 1024, 4096, 16_384, 65_536, 262_144, 1_048_576,
];

/// How much is read at each of them
pub const SAMPLE_BYTES: u64 = KIB;

fn hex(digest: impl IntoIterator<Item = u8>) -> String {
    digest.into_iter().map(|b| format!("{b:02x}")).collect()
}

/// The checksum of samples read elsewhere, one after the other
pub fn digest(samples: &[u8]) -> String {
    hex(Md5::digest(samples))
}

/// The checksum of a file, which ends at the first place past its end
pub fn partial_md5(file: &mut (impl Read + Seek)) -> io::Result<String> {
    let mut md5 = Md5::new();
    let mut sample = Vec::with_capacity(SAMPLE_BYTES as usize);
    for offset in SAMPLES_KIB {
        file.seek(SeekFrom::Start(offset * KIB))?;
        sample.clear();
        file.by_ref().take(SAMPLE_BYTES).read_to_end(&mut sample)?;
        if sample.is_empty() {
            break;
        }
        md5.update(&sample);
    }
    Ok(hex(md5.finalize()))
}
