//! MD5 (RFC 1321), only to find KOReader's hash-named progress folders.

pub(crate) fn hex_digest(data: &[u8]) -> String {
    const SHIFTS: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
    // Names and values as in the RFC: registers A to D, then four rounds of
    // sixteen operations, in which F, G, H and I mix and pick a word.
    const INITIAL_STATE: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    const BLOCK_BYTES: usize = 64;
    const PADDING_START: u8 = 0x80;
    const LENGTH_BYTES: usize = size_of::<u64>();
    const WORD_BYTES: usize = size_of::<u32>();
    const WORDS_PER_BLOCK: usize = BLOCK_BYTES / WORD_BYTES;
    const OPERATIONS: usize = 64;
    const PER_ROUND: usize = 16;
    const SHIFTS_PER_ROUND: usize = 4;
    const G_STEP: usize = 5;
    const H_STEP: usize = 3;
    const H_FIRST: usize = 5;
    const I_STEP: usize = 7;
    /// 2 to the power of 32.
    const SINE_SCALE: f64 = 4_294_967_296.0;
    let mut state = INITIAL_STATE;
    let mut message = data.to_vec();
    message.push(PADDING_START);
    message.resize(
        (data.len() + 1 + LENGTH_BYTES).div_ceil(BLOCK_BYTES) * BLOCK_BYTES - LENGTH_BYTES,
        0,
    );
    message.extend_from_slice(&(data.len() as u64 * u64::from(u8::BITS)).to_le_bytes());
    for block in message.as_chunks::<BLOCK_BYTES>().0 {
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..OPERATIONS {
            let (mixed, word) = match i / PER_ROUND {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (G_STEP * i + 1) % WORDS_PER_BLOCK),
                2 => (b ^ c ^ d, (H_STEP * i + H_FIRST) % WORDS_PER_BLOCK),
                _ => (c ^ (b | !d), (I_STEP * i) % WORDS_PER_BLOCK),
            };
            let sine = (((i + 1) as f64).sin().abs() * SINE_SCALE) as u32;
            let mut input = [0; WORD_BYTES];
            input.copy_from_slice(&block[WORD_BYTES * word..WORD_BYTES * word + WORD_BYTES]);
            let sum = a
                .wrapping_add(mixed)
                .wrapping_add(sine)
                .wrapping_add(u32::from_le_bytes(input));
            (a, d, c) = (d, c, b);
            let shift = i / PER_ROUND * SHIFTS_PER_ROUND + i % SHIFTS_PER_ROUND;
            b = b.wrapping_add(sum.rotate_left(SHIFTS[shift]));
        }
        for (total, part) in state.iter_mut().zip([a, b, c, d]) {
            *total = total.wrapping_add(part);
        }
    }
    state
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::hex_digest;

    #[test]
    fn matches_rfc_1321() {
        assert_eq!(hex_digest(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex_digest(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex_digest(&b"1234567890".repeat(8)),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }
}
