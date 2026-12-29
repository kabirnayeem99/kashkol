//! A size as it is told to a reader: in thousands, as macOS shows it.

/// A thousand of one unit make the next, and a thousandth is what a unit is
/// compared in
const THOUSAND: u64 = 1_000;
/// From here macOS shows kilobytes
const LEAST_KB: u64 = 999;
/// In thousandths of a unit, from where the next unit is shown
const NEXT_UNIT_AT: u64 = 999_500;
/// The base the decimals are counted in
const DECIMAL: u64 = 10;
/// Name, bytes and decimals
const SIZE_UNITS: [(&str, u64, u32); 4] = [
    ("kB", 1_000, 0),
    ("MB", 1_000_000, 1),
    ("GB", 1_000_000_000, 2),
    ("TB", 1_000_000_000_000, 2),
];

/// "340 kB", "1.5 MB" or "5.58 GB": the decimals of the unit, without zeroes at
/// the end
pub fn file_size(bytes: u64) -> String {
    if bytes < LEAST_KB {
        let s = if bytes == 1 { "" } else { "s" };
        return format!("{bytes} byte{s}");
    }
    let [smaller @ .., largest] = SIZE_UNITS;
    // macOS goes on to the next unit a little before a thousand of one
    let fits = |&(_, unit, _): &(&str, u64, u32)| bytes < unit / THOUSAND * NEXT_UNIT_AT;
    let (name, unit, decimals) = smaller.into_iter().find(fits).unwrap_or(largest);
    let step = unit / DECIMAL.pow(decimals);
    // Half goes to the even one
    let (mut steps, rest) = (bytes / step, bytes % step);
    if rest * 2 > step || (rest * 2 == step && steps % 2 == 1) {
        steps += 1;
    }
    let number = format!(
        "{:.*}",
        decimals as usize,
        steps as f64 * step as f64 / unit as f64
    );
    let number = match number.contains('.') {
        true => number.trim_end_matches('0').trim_end_matches('.'),
        false => &number,
    };
    format!("{number} {name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_files_are_not_nought_megabytes() {
        assert_eq!(file_size(0), "0 bytes");
        assert_eq!(file_size(1), "1 byte");
        assert_eq!(file_size(999), "1 kB");
        assert_eq!(file_size(40_000), "40 kB");
        assert_eq!(file_size(999_499), "999 kB");
    }

    #[test]
    fn thousands_with_the_decimals_of_the_unit() {
        assert_eq!(file_size(999_500), "1 MB");
        assert_eq!(file_size(1_500_000), "1.5 MB");
        assert_eq!(file_size(10_000_000), "10 MB");
        assert_eq!(file_size(5_583_457_280), "5.58 GB");
        assert_eq!(file_size(2_000_000_000_000), "2 TB");
    }
}
