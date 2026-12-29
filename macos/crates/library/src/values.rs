//! Values that are easily mixed up, each with a type of its own. They are
//! stored and written as the plain value they hold.

use std::fmt;

use rusqlite::types::{Assign, FromSql, FromSqlResult, ToSql, ValueRef};
use serde::{Deserialize, Serialize};

/// Read from and written to the database as what it holds
macro_rules! stored_as_value {
    ($($name:ident($value:ty)),*) => {$(
        impl ToSql for $name {
            fn to_sql(&self, assign: Assign) -> rusqlite::Result<()> {
                self.0.to_sql(assign)
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                <$value>::column_result(value).map(Self)
            }
        }
    )*};
}

/// How much of a book is read, in percent. A value out of range is kept, so
/// that it can be refused where it is saved.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default, Serialize, Deserialize)]
pub struct Progress(pub f64);

impl Progress {
    pub const NONE: Progress = Progress(0.0);
    pub const FULL: Progress = Progress(100.0);

    /// `part` of a book of length `total`, which is not zero
    pub fn of_part(part: usize, total: usize) -> Self {
        Progress(part as f64 * Self::FULL.0 / total as f64)
    }

    /// Whether it is from none to full
    pub fn is_valid(self) -> bool {
        (Self::NONE..=Self::FULL).contains(&self)
    }

    /// To a whole percent
    pub fn rounded(self) -> Self {
        Progress(self.0.round())
    }

    /// The page reached in a book of `pages`, the nearest one
    pub fn of_pages(self, pages: i64) -> i64 {
        let full = Self::FULL.0 as i64;
        (pages * self.0.round() as i64 + full / 2) / full
    }
}

/// The number alone, with the precision asked for
impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// A rating in the library, in half stars up to 10, as calibre keeps it. 0 is
/// no rating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct HalfStars(pub u8);

impl HalfStars {
    pub const NONE: HalfStars = HalfStars(0);
    pub const FULL: HalfStars = HalfStars(10);
    pub const PER_STAR: u8 = 2;

    pub fn is_valid(self) -> bool {
        self <= Self::FULL
    }

    /// A typed number as the library keeps it: in half stars if it is a
    /// rating in stars
    pub fn count_if(is_rating: bool, typed: f64) -> f64 {
        if is_rating {
            typed * f64::from(Self::PER_STAR)
        } else {
            typed
        }
    }

    /// As a number of stars, which may end in a half
    pub fn stars(self) -> f32 {
        f32::from(self.0) / f32::from(Self::PER_STAR)
    }

    /// The whole stars, and whether a half follows
    pub fn whole_and_half(self) -> (u8, bool) {
        (
            self.0 / Self::PER_STAR,
            !self.0.is_multiple_of(Self::PER_STAR),
        )
    }
}

/// The person's own rating in KOReader, 1 to 5 whole stars
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KoreaderStars(pub u8);

impl KoreaderStars {
    pub const LEAST: KoreaderStars = KoreaderStars(1);
    pub const FULL: KoreaderStars = KoreaderStars(5);

    pub fn is_valid(self) -> bool {
        (Self::LEAST..=Self::FULL).contains(&self)
    }
}

/// Hardcover's ids are positive numbers
macro_rules! hardcover_id {
    ($($(#[$doc:meta])* $name:ident),*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub struct $name(pub i64);

        impl $name {
            pub fn is_valid(self) -> bool {
                self.0 > 0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }
    )*};
}

hardcover_id!(
    /// A book at hardcover.app, not one of this library
    HardcoverId,
    /// One edition of a book at hardcover.app
    EditionId
);

stored_as_value!(
    Progress(f64),
    HalfStars(u8),
    KoreaderStars(u8),
    HardcoverId(i64),
    EditionId(i64)
);

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    /// What the database makes of `value` in a column of type `kind`, and what
    /// is read back
    fn stored<T: ToSql + FromSql>(kind: &str, value: T) -> (String, T) {
        let db = Connection::open_in_memory().unwrap();
        db.execute(&format!("CREATE TABLE t (v {kind})"), [])
            .unwrap();
        db.execute("INSERT INTO t VALUES (?1)", [value]).unwrap();
        db.query_row("SELECT quote(v), v FROM t", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
    }

    #[test]
    fn progress_ends() {
        assert!(Progress::NONE.is_valid() && Progress::FULL.is_valid());
        assert_eq!(Progress::default(), Progress::NONE);
        for wrong in [-0.1, 100.1, f64::NAN, f64::INFINITY] {
            assert!(!Progress(wrong).is_valid(), "{wrong}");
        }
        assert_eq!(Progress::of_part(0, 8), Progress::NONE);
        assert_eq!(Progress::of_part(8, 8), Progress::FULL);
        assert_eq!(Progress::of_part(1, 8), Progress(12.5));
        assert_eq!(Progress(41.5).rounded(), Progress(42.0));
        assert_eq!(Progress::NONE.of_pages(300), 0);
        assert_eq!(Progress::FULL.of_pages(300), 300);
        assert_eq!(Progress(50.0).of_pages(301), 151);
        assert_eq!(format!("{:.0}%", Progress(41.6)), "42%");
    }

    #[test]
    fn rating_ends() {
        assert!(HalfStars::NONE.is_valid() && HalfStars::FULL.is_valid());
        assert!(!HalfStars(11).is_valid());
        assert_eq!(HalfStars::default(), HalfStars::NONE);
        assert_eq!(HalfStars::NONE.stars(), 0.0);
        assert_eq!(HalfStars(7).stars(), 3.5);
        assert_eq!(HalfStars::FULL.stars(), 5.0);
        assert_eq!(HalfStars::count_if(true, 3.5), 7.0);
        assert_eq!(HalfStars::count_if(false, 3.5), 3.5);
        assert_eq!(HalfStars(7).whole_and_half(), (3, true));
        assert_eq!(HalfStars::FULL.whole_and_half(), (5, false));
        assert!(KoreaderStars::LEAST.is_valid() && KoreaderStars::FULL.is_valid());
        assert!(!KoreaderStars(0).is_valid() && !KoreaderStars(6).is_valid());
    }

    #[test]
    fn ratings_are_stored_and_written_as_their_numbers() {
        assert_eq!(stored("INTEGER", HalfStars(7)), ("7".into(), HalfStars(7)));
        assert_eq!(
            stored("INTEGER", KoreaderStars(5)),
            ("5".into(), KoreaderStars(5))
        );
        let db = Connection::open_in_memory().unwrap();
        let unrated: (Option<HalfStars>, Option<KoreaderStars>) = db
            .query_row("SELECT NULL, NULL", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(unrated, (None, None));
        assert_eq!(serde_json::to_string(&HalfStars(7)).unwrap(), "7");
        assert_eq!(
            serde_json::from_str::<KoreaderStars>("4").unwrap(),
            KoreaderStars(4)
        );
    }

    #[test]
    fn hardcover_ids_there_and_back() {
        assert!(HardcoverId(1).is_valid() && EditionId(i64::MAX).is_valid());
        assert!(!HardcoverId(0).is_valid() && !EditionId(-1).is_valid());
        assert_eq!(
            stored("INTEGER", HardcoverId(31)),
            ("31".into(), HardcoverId(31))
        );
        assert_eq!(stored("INTEGER", EditionId(7)), ("7".into(), EditionId(7)));
        let db = Connection::open_in_memory().unwrap();
        let unknown: Option<EditionId> = db.query_row("SELECT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(unknown, None);
        assert_eq!(serde_json::to_string(&EditionId(7)).unwrap(), "7");
        assert_eq!(
            serde_json::from_str::<HardcoverId>("31").unwrap(),
            HardcoverId(31)
        );
        assert_eq!(format!("book/{}", HardcoverId(31)), "book/31");
    }

    #[test]
    fn progress_is_stored_and_written_as_its_number() {
        assert_eq!(
            stored("REAL", Progress(42.5)),
            ("42.5".into(), Progress(42.5))
        );
        // The whole percent sent to Hardcover
        assert_eq!(
            stored("INTEGER", Progress(42.0)),
            ("42".into(), Progress(42.0))
        );
        let db = Connection::open_in_memory().unwrap();
        let unknown: Option<Progress> = db.query_row("SELECT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(unknown, None);
        let json = serde_json::to_string(&Progress(42.5)).unwrap();
        assert_eq!(json, "42.5");
        assert_eq!(
            serde_json::from_str::<Progress>(&json).unwrap(),
            Progress(42.5)
        );
    }
}
