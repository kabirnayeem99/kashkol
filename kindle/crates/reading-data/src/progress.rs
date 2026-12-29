/// How much of a book is read, in thousandths: the coarse form that lists keep
/// and show. A reading record keeps it as KOReader does, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Progress(pub u16);

impl Progress {
    pub const NONE: Progress = Progress(0);
    pub const FULL: Progress = Progress(1000);

    /// From the 0 to 1 of a reading record, rounded down.
    pub fn from_record(share: f64) -> Self {
        /// What a share may lack because of how it is stored.
        const INEXACT: f64 = 1e-6;
        let thousandths = share.clamp(0.0, 1.0) * f64::from(Self::FULL.0) + INEXACT;
        Progress(thousandths as u16)
    }

    /// In whole percent, rounded down: only the end of the book is 100%.
    pub fn percent(self) -> u16 {
        const PER_PERCENT: u16 = Progress::FULL.0 / 100;
        self.0 / PER_PERCENT
    }

    /// The same for a book that is begun, which is never at 0%.
    pub fn percent_begun(self) -> u16 {
        self.percent().max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_records_share_is_cut_to_thousandths() {
        assert_eq!(Progress::from_record(0.0), Progress::NONE);
        assert_eq!(Progress::from_record(1.0), Progress::FULL);
        assert_eq!(Progress::from_record(0.2509), Progress(250));
        assert_eq!(Progress::from_record(-1.0), Progress::NONE);
        assert_eq!(Progress::from_record(2.0), Progress::FULL);
        assert_eq!(Progress::from_record(f64::NAN), Progress::NONE);
        assert_eq!(Progress(455).percent(), 45);
        assert_eq!(Progress(999).percent(), 99);
        assert_eq!((Progress(4).percent(), Progress(4).percent_begun()), (0, 1));
        for percent in 1..=100_u16 {
            let share = f64::from(percent) / 100.0;
            assert_eq!(Progress::from_record(share).percent(), percent);
        }
    }
}
