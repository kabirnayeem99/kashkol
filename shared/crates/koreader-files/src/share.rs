//! How much of a book Kashkol says is read, when the reader leaves the notes at
//! its end out

/// Two shares of a book closer than this are the same place: KOReader writes
/// 14 digits
const SAME_SHARE: f64 = 1e-9;

/// The share without notes, from the record's `kashkol.without_notes` table:
/// its `share`, and the `whole` share it was made with. It only counts while
/// `percent_finished` is still that one, as KOReader may have read on since.
/// All are from 0 to 1.
pub fn share_without_notes(
    share: Option<f64>,
    whole: Option<f64>,
    percent_finished: Option<f64>,
) -> Option<f64> {
    let same = (whole? - percent_finished?).abs() < SAME_SHARE;
    share.filter(|_| same)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_only_for_the_same_place() {
        assert_eq!(
            share_without_notes(Some(0.94), Some(0.8), Some(0.8)),
            Some(0.94)
        );
        assert_eq!(share_without_notes(Some(0.94), Some(0.8), Some(0.81)), None);
        assert_eq!(share_without_notes(Some(0.94), None, Some(0.8)), None);
        assert_eq!(share_without_notes(None, Some(0.8), Some(0.8)), None);
    }
}
