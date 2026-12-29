//! The time zone: the Kindle's own, with its daylight saving, or one offset
//! chosen by hand. The C library is not asked, as a static program's knows
//! nothing of where the Kindle keeps its zone; the zone's file is read here.
//!
//! The app and the statistics use the one set with [`set`].

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::time::*;

/// What is used when the Kindle's zone cannot be told: six hours east.
pub const FALLBACK_MINUTES: i32 = 360;
/// Where the Kindle keeps the zone it was registered in, the usual link to
/// it, and where zones are by name.
const KINDLE: &str = "/var/local/system/tz";
const LOCALTIME: &str = "/etc/localtime";
const ZONES: &str = "/usr/share/zoneinfo";
/// A zone's file is a few KiB.
const MOST_BYTES: u64 = 1 << 16;
const MOST_TRANSITIONS: usize = 4000;
const MOST_OFFSET: i32 = 26 * HOUR_SECONDS;
const MINUTE_SECONDS: i32 = SECONDS_PER_MINUTE as i32;
const HOUR_SECONDS: i32 = SECONDS_PER_HOUR as i32;
/// The clock is moved at 2 in the morning if a rule names no time
const CHANGE_SECOND: i32 = 2 * HOUR_SECONDS;
/// What the rule of the United States says: the second Sunday of March and
/// the first of November, which is meant where a rule names no dates
const US_SUMMER_START: Day = Day::Week(3, 2, 0);
const US_SUMMER_END: Day = Day::Week(11, 1, 0);
/// The farthest hour a rule may name for a change, as TZif allows
const MOST_CHANGE_HOURS: i32 = 167;
const MOST_MINUTE_OR_SECOND: i32 = SECONDS_PER_MINUTE as i32 - 1;
/// A week of 5 in a rule is the last of its month
const LAST_WEEK: i32 = 5;
const SATURDAY: i32 = 6;
const DAYS_PER_WEEK: i64 = 7;
/// 1970-01-01 was a Thursday, counted from Sunday
const EPOCH_WEEKDAY: i64 = 4;
const EPOCH_YEAR: i64 = 1970;
const LEAP_FEBRUARY_DAYS: i64 = 29;
/// The first day of March in the count that never has February 29
const FIRST_JULIAN_DAY_OF_MARCH: u16 = 60;
/// No calendar is kept further off than this many seconds
const MOST_MOMENT: u64 = 1 << 40;
/// No rule is longer than this
const MOST_RULE_BYTES: usize = 100;
/// A zone's name in a rule has at least this many letters
const SHORTEST_NAME: usize = 3;
const MOST_DIGITS: u32 = 3;
const DECIMAL: i32 = 10;

// The layout of a TZif file (RFC 8536): a header of the magic, the version,
// unused bytes and six counts, then the data, once with short times and
// from version 2 on again with long ones.
const HEADER_BYTES: usize = 44;
const VERSION_AT: usize = 4;
const COUNTS_AT: usize = 20;
const COUNT_BYTES: usize = size_of::<u32>();
// Which of the six counts is which: the first three are of the indicators
// and the leap seconds
const TIMES_COUNT: usize = 3;
const TYPES_COUNT: usize = 4;
const CHARS_COUNT: usize = 5;
const SHORT_TIME_BYTES: usize = size_of::<i32>();
const LONG_TIME_BYTES: usize = size_of::<i64>();
/// An offset, whether it is summer time, and the place of the name
const TYPE_BYTES: usize = size_of::<i32>() + 2;
/// A type is named by one byte
const MOST_TYPES: usize = 1 << u8::BITS;

/// When the clock is moved in each year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    /// Month, week of 1 to 5 where 5 is the last, day of the week from Sunday.
    Week(u8, u8, u8),
    /// 1 to 365, February 29 never counted.
    Julian(u16),
    /// 0 to 365, February 29 counted.
    Ordinal(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Summer {
    offset: i32,
    /// The day and the second of it, in the time then showing.
    start: (Day, i32),
    end: (Day, i32),
}

/// The offsets of a POSIX TZ text, east of UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rule {
    offset: i32,
    summer: Option<Summer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    /// Before the first change.
    first: i32,
    /// When the offset became what.
    changes: Vec<(i64, i32)>,
    /// From the last change on.
    rule: Option<Rule>,
}

impl Zone {
    pub fn fixed(minutes: i32) -> Zone {
        let offset = minutes
            .saturating_mul(MINUTE_SECONDS)
            .clamp(-MOST_OFFSET, MOST_OFFSET);
        Zone {
            first: offset,
            changes: Vec::new(),
            rule: None,
        }
    }

    /// Seconds east of UTC at that moment.
    pub fn offset(&self, utc: i64) -> i32 {
        let after = self.changes.partition_point(|c| c.0 <= utc);
        if after == self.changes.len() {
            if let Some(rule) = &self.rule {
                return rule.offset(utc);
            }
        }
        match after.checked_sub(1).and_then(|i| self.changes.get(i)) {
            Some(change) => change.1,
            None => self.first,
        }
    }

    /// The local time of a moment, as seconds counted like UTC's.
    pub fn local(&self, utc: i64) -> i64 {
        utc.saturating_add(self.offset(utc).into())
    }

    /// The moment a local time shows. Of an hour that comes twice one is
    /// taken; a time that is skipped goes to beside it.
    pub fn utc(&self, local: i64) -> i64 {
        let near = local.saturating_sub(self.offset(local).into());
        local.saturating_sub(self.offset(near).into())
    }

    /// Whether it is UTC all the time.
    fn is_utc(&self) -> bool {
        self.first == 0
            && self.changes.iter().all(|c| c.1 == 0)
            && self
                .rule
                .is_none_or(|r| r.offset == 0 && r.summer.is_none())
    }

    /// The content of a TZif file, or none if it is not sound.
    pub fn from_tzif(bytes: &[u8]) -> Option<Zone> {
        let mut at = Reader(bytes);
        let mut header = Header::read(&mut at)?;
        let version = header.version;
        let mut width = SHORT_TIME_BYTES;
        if version >= b'2' {
            // The first part is the old one, with short times.
            at.take(header.length(SHORT_TIME_BYTES)?)?;
            header = Header::read(&mut at)?;
            width = LONG_TIME_BYTES;
        }
        let Header { times, types, .. } = header;
        if times > MOST_TRANSITIONS || types == 0 || types > MOST_TYPES {
            return None;
        }
        let mut moments = Vec::with_capacity(times);
        for _ in 0..times {
            let bytes = at.take(width)?;
            let moment = match width {
                SHORT_TIME_BYTES => i64::from(i32::from_be_bytes(bytes.try_into().ok()?)),
                _ => i64::from_be_bytes(bytes.try_into().ok()?),
            };
            moments.push(moment);
        }
        let kinds = at.take(times)?;
        let mut offsets = Vec::with_capacity(types);
        for _ in 0..types {
            let entry = at.take(TYPE_BYTES)?;
            let offset = i32::from_be_bytes(entry.get(..size_of::<i32>())?.try_into().ok()?);
            if offset.checked_abs()? > MOST_OFFSET {
                return None;
            }
            offsets.push(offset);
        }
        let rest = header
            .chars
            .checked_add(header.leaps.checked_mul(width + size_of::<i32>())?)?
            .checked_add(header.standard)?
            .checked_add(header.universal)?;
        at.take(rest)?;
        let mut changes = Vec::with_capacity(times);
        for (moment, &kind) in moments.into_iter().zip(kinds) {
            if changes.last().is_some_and(|l: &(i64, i32)| l.0 >= moment) {
                return None;
            }
            changes.push((moment, *offsets.get(usize::from(kind))?));
        }
        // The rule for the years after the last change, between newlines.
        let rule = if width == LONG_TIME_BYTES {
            let text = at.0.strip_prefix(b"\n")?;
            let text = text.get(..text.iter().position(|&b| b == b'\n')?)?;
            std::str::from_utf8(text).ok().and_then(Rule::parse)
        } else {
            None
        };
        Some(Zone {
            first: *offsets.first()?,
            changes,
            rule,
        })
    }

    /// A POSIX TZ text such as `<+06>-6` or `CET-1CEST,M3.5.0,M10.5.0/3`.
    pub fn from_posix(text: &str) -> Option<Zone> {
        let rule = Rule::parse(text)?;
        Some(Zone {
            first: rule.offset,
            changes: Vec::new(),
            rule: Some(rule),
        })
    }

    /// A zone file, or a file holding a POSIX TZ text.
    fn from_file(path: &Path) -> Option<Zone> {
        use std::io::Read;
        let file = std::fs::File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MOST_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MOST_BYTES {
            return None;
        }
        if bytes.starts_with(b"TZif") {
            Zone::from_tzif(&bytes)
        } else {
            Zone::from_posix(std::str::from_utf8(&bytes).ok()?.trim())
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }
}

#[derive(Clone, Copy)]
struct Header {
    version: u8,
    universal: usize,
    standard: usize,
    leaps: usize,
    times: usize,
    types: usize,
    chars: usize,
}

impl Header {
    fn read(at: &mut Reader) -> Option<Header> {
        let bytes = at.take(HEADER_BYTES)?;
        if !bytes.starts_with(b"TZif") {
            return None;
        }
        let count = |i: usize| {
            let at = COUNTS_AT + COUNT_BYTES * i;
            let four = bytes.get(at..at + COUNT_BYTES)?;
            usize::try_from(u32::from_be_bytes(four.try_into().ok()?)).ok()
        };
        Some(Header {
            version: *bytes.get(VERSION_AT)?,
            universal: count(0)?,
            standard: count(1)?,
            leaps: count(2)?,
            times: count(TIMES_COUNT)?,
            types: count(TYPES_COUNT)?,
            chars: count(CHARS_COUNT)?,
        })
    }

    /// The bytes of the part after it, with times `width` bytes long.
    fn length(&self, width: usize) -> Option<usize> {
        self.times
            .checked_mul(width + 1)?
            .checked_add(self.types.checked_mul(TYPE_BYTES)?)?
            .checked_add(self.chars)?
            .checked_add(self.leaps.checked_mul(width + size_of::<i32>())?)?
            .checked_add(self.standard)?
            .checked_add(self.universal)
    }
}

/// Days since 1970 of a date.
fn days_of(year: i64, month: i64, day: i64) -> i64 {
    // After Howard Hinnant's days_from_civil.
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(YEARS_PER_ERA);
    let of_era = year.rem_euclid(YEARS_PER_ERA);
    let month = if month > 2 {
        month - MARCH
    } else {
        month + (MONTHS_PER_YEAR - MARCH)
    };
    let of_year = (DAYS_PER_FIVE_MONTHS * month + 2) / MONTHS_PER_CYCLE + day - 1;
    era * DAYS_PER_ERA + of_era * DAYS_PER_YEAR + of_era / YEARS_PER_LEAP
        - of_era / YEARS_PER_CENTURY
        + of_year
        - DAYS_BEFORE_1970
}

fn year_of(day: i64) -> i64 {
    let mut year = EPOCH_YEAR + day.div_euclid(DAYS_PER_YEAR + 1);
    while days_of(year + 1, 1, 1) <= day {
        year += 1;
    }
    while days_of(year, 1, 1) > day {
        year -= 1;
    }
    year
}

impl Day {
    /// Days since 1970 of this day in `year`.
    fn in_year(self, year: i64) -> i64 {
        let first = days_of(year, 1, 1);
        match self {
            Day::Julian(n) => {
                let leap = days_of(year, MARCH, 1) - days_of(year, 2, 1) == LEAP_FEBRUARY_DAYS;
                first + i64::from(n) - 1 + i64::from(leap && n >= FIRST_JULIAN_DAY_OF_MARCH)
            }
            Day::Ordinal(n) => first + i64::from(n),
            Day::Week(month, week, weekday) => {
                let month = i64::from(month);
                let start = days_of(year, month, 1);
                let next = if month == MONTHS_PER_YEAR {
                    days_of(year + 1, 1, 1)
                } else {
                    days_of(year, month + 1, 1)
                };
                let to_first =
                    (i64::from(weekday) - (start + EPOCH_WEEKDAY)).rem_euclid(DAYS_PER_WEEK);
                let mut day = start + to_first + DAYS_PER_WEEK * (i64::from(week) - 1);
                while day >= next {
                    day -= DAYS_PER_WEEK;
                }
                day
            }
        }
    }
}

impl Rule {
    fn offset(&self, utc: i64) -> i32 {
        let Some(summer) = self.summer else {
            return self.offset;
        };
        if utc.unsigned_abs() > MOST_MOMENT {
            return self.offset;
        }
        let year = year_of(
            utc.saturating_add(self.offset.into())
                .div_euclid(SECONDS_PER_DAY),
        );
        let moment = |(day, second): (Day, i32), shown: i32| {
            day.in_year(year) * SECONDS_PER_DAY + i64::from(second) - i64::from(shown)
        };
        let start = moment(summer.start, self.offset);
        let end = moment(summer.end, summer.offset);
        // South of the equator summer runs over the new year.
        let on = if start <= end {
            (start..end).contains(&utc)
        } else {
            !(end..start).contains(&utc)
        };
        if on {
            summer.offset
        } else {
            self.offset
        }
    }

    fn parse(text: &str) -> Option<Rule> {
        if text.len() > MOST_RULE_BYTES || !text.is_ascii() {
            return None;
        }
        let mut text = Text(text.as_bytes());
        text.name()?;
        // The text counts west of UTC.
        let offset = -text.time(HOURS_PER_DAY as i32)?;
        if text.0.is_empty() {
            return Some(Rule {
                offset,
                summer: None,
            });
        }
        text.name()?;
        let summer_offset = match text.0.first() {
            Some(b',') | None => offset + HOUR_SECONDS,
            _ => -text.time(HOURS_PER_DAY as i32)?,
        };
        let (start, end) = if text.0.is_empty() {
            // What is meant by no dates: the rule of the United States.
            (
                (US_SUMMER_START, CHANGE_SECOND),
                (US_SUMMER_END, CHANGE_SECOND),
            )
        } else {
            (text.moment()?, text.moment()?)
        };
        text.0.is_empty().then_some(Rule {
            offset,
            summer: Some(Summer {
                offset: summer_offset,
                start,
                end,
            }),
        })
    }
}

struct Text<'a>(&'a [u8]);

impl Text<'_> {
    fn eat(&mut self, byte: u8) -> bool {
        match self.0.split_first() {
            Some((&first, rest)) if first == byte => {
                self.0 = rest;
                true
            }
            _ => false,
        }
    }

    /// Letters, or anything between angle brackets.
    fn name(&mut self) -> Option<()> {
        let length = if self.eat(b'<') {
            let end = self.0.iter().position(|&b| b == b'>')?;
            end + 1
        } else {
            let end = self.0.iter().position(|b| !b.is_ascii_alphabetic());
            end.unwrap_or(self.0.len())
        };
        if length < SHORTEST_NAME {
            return None;
        }
        self.0 = self.0.get(length..)?;
        Some(())
    }

    fn number(&mut self, most: i32) -> Option<i32> {
        let mut value: i32 = 0;
        let mut digits = 0;
        while let Some((&d, rest)) = self.0.split_first() {
            if !d.is_ascii_digit() || digits == MOST_DIGITS {
                break;
            }
            value = value * DECIMAL + i32::from(d - b'0');
            self.0 = rest;
            digits += 1;
        }
        (digits > 0 && value <= most).then_some(value)
    }

    /// `[+-]hours[:minutes[:seconds]]` in seconds.
    fn time(&mut self, most_hours: i32) -> Option<i32> {
        let back = self.eat(b'-');
        if !back {
            self.eat(b'+');
        }
        let mut seconds = self.number(most_hours)? * HOUR_SECONDS;
        if self.eat(b':') {
            seconds += self.number(MOST_MINUTE_OR_SECOND)? * MINUTE_SECONDS;
            if self.eat(b':') {
                seconds += self.number(MOST_MINUTE_OR_SECOND)?;
            }
        }
        Some(if back { -seconds } else { seconds })
    }

    /// `,day[/time]`
    fn moment(&mut self) -> Option<(Day, i32)> {
        if !self.eat(b',') {
            return None;
        }
        let day = if self.eat(b'M') {
            let month = self.number(MONTHS_PER_YEAR as i32)?;
            let week = self.eat(b'.').then(|| self.number(LAST_WEEK))??;
            let weekday = self.eat(b'.').then(|| self.number(SATURDAY))??;
            if month == 0 || week == 0 {
                return None;
            }
            Day::Week(month as u8, week as u8, weekday as u8)
        } else if self.eat(b'J') {
            let day = self.number(DAYS_PER_YEAR as i32)?;
            (day > 0).then_some(Day::Julian(day as u16))?
        } else {
            Day::Ordinal(self.number(DAYS_PER_YEAR as i32)? as u16)
        };
        let time = if self.eat(b'/') {
            self.time(MOST_CHANGE_HOURS)?
        } else {
            CHANGE_SECOND
        };
        Some((day, time))
    }
}

/// The files and the variable a zone is looked for in.
pub struct ZoneFiles {
    pub kindle: PathBuf,
    pub localtime: PathBuf,
    pub variable: Option<String>,
    pub zones: PathBuf,
}

impl Default for ZoneFiles {
    fn default() -> Self {
        ZoneFiles {
            kindle: KINDLE.into(),
            localtime: LOCALTIME.into(),
            variable: std::env::var("TZ").ok(),
            zones: ZONES.into(),
        }
    }
}

impl ZoneFiles {
    /// The zone and where it was found; none if nothing usable is there.
    pub fn find(&self) -> Option<(Zone, &'static str)> {
        if let Some(zone) = Zone::from_file(&self.kindle) {
            return Some((zone, KINDLE));
        }
        // A plain UTC in the usual places is what a system has that was never
        // told its zone.
        if let Some(zone) = Zone::from_file(&self.localtime).filter(|z| !z.is_utc()) {
            return Some((zone, LOCALTIME));
        }
        let variable = self.variable.as_deref()?.trim_start_matches(':');
        let named = || {
            let path = Path::new(variable);
            let plain = path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
            plain.then(|| Zone::from_file(&self.zones.join(path)))?
        };
        let zone = named().or_else(|| Zone::from_posix(variable))?;
        (!zone.is_utc()).then_some((zone, "TZ"))
    }
}

static CURRENT: RwLock<Option<Arc<Zone>>> = RwLock::new(None);

/// The zone in use. Before one was set it is the one found on this system.
pub fn current() -> Arc<Zone> {
    if let Some(zone) = CURRENT.read().ok().and_then(|z| z.clone()) {
        return zone;
    }
    let zone = ZoneFiles::default()
        .find()
        .map_or_else(|| Zone::fixed(FALLBACK_MINUTES), |z| z.0);
    let zone = Arc::new(zone);
    if let Ok(mut current) = CURRENT.write() {
        return current.get_or_insert(zone).clone();
    }
    zone
}

pub fn set(zone: Zone) {
    if let Ok(mut current) = CURRENT.write() {
        *current = Some(Arc::new(zone));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JANUARY: i64 = 1_767_225_600; // 2026-01-01
    const JULY: i64 = 1_782_864_000; // 2026-07-01
    const HOUR: i32 = 3600;

    /// A version 2 file that goes from `first` to `second` at `moment`, with
    /// `rule` after it.
    fn tzif(first: i32, moment: i64, second: i32, rule: &str) -> Vec<u8> {
        let header = |times: u32, types: u32, chars: u32| {
            let mut out = b"TZif2".to_vec();
            out.resize(20, 0);
            for count in [0, 0, 0, times, types, chars] {
                out.extend(u32::to_be_bytes(count));
            }
            out
        };
        // The short part of the old version is skipped whatever it says.
        let mut out = header(0, 1, 1);
        out.extend([0; 7]);
        out.extend(header(1, 2, 1));
        out.extend(moment.to_be_bytes());
        out.push(1);
        for offset in [first, second] {
            out.extend(offset.to_be_bytes());
            out.extend([0, 0]);
        }
        out.push(0);
        out.extend(format!("\n{rule}\n").bytes());
        out
    }

    #[test]
    fn a_file_gives_each_moment_its_own_offset() {
        let zone = Zone::from_tzif(&tzif(5 * HOUR, JANUARY, 6 * HOUR, "<+06>-6")).unwrap();
        assert_eq!(zone.offset(JANUARY - 1), 5 * HOUR);
        assert_eq!(zone.offset(JANUARY), 6 * HOUR);
        assert_eq!(zone.offset(JULY), 6 * HOUR);
        assert_eq!(zone.local(0), i64::from(5 * HOUR));
        assert_eq!(zone.utc(zone.local(JULY)), JULY);
    }

    #[test]
    fn a_damaged_file_is_refused_without_harm() {
        let whole = tzif(0, JANUARY, HOUR, "UTC0");
        for length in 0..whole.len() {
            assert_eq!(Zone::from_tzif(&whole[..length]), None, "{length}");
        }
        for at in 0..whole.len() {
            for byte in [0, 1, 0x7f, 0xff] {
                let mut bytes = whole.clone();
                bytes[at] = byte;
                // Whatever it makes of it, it does not fail.
                if let Some(zone) = Zone::from_tzif(&bytes) {
                    let _ = (zone.offset(i64::MIN), zone.offset(i64::MAX));
                    let _ = (zone.utc(i64::MIN), zone.utc(i64::MAX));
                }
            }
        }
    }

    #[test]
    fn a_rule_moves_the_clocks_on_both_sides_of_the_equator() {
        let north = Zone::from_posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let (spring, autumn) = (1_774_746_000, 1_792_890_000);
        for (at, hours) in [(spring - 1, 1), (spring, 2), (autumn - 1, 2), (autumn, 1)] {
            assert_eq!(north.offset(at), hours * HOUR, "{at}");
        }
        let half = Zone::from_posix("<+1030>-10:30<+11>-0:00,M10.1.0,M4.1.0");
        // Written the other way, its summer is UTC: only the shape matters.
        assert!(half.is_some());
        let lord_howe = Zone::from_posix("<+1030>-10:30<+11>-11,M10.1.0,M4.1.0").unwrap();
        assert_eq!(lord_howe.offset(JANUARY), 11 * HOUR);
        assert_eq!(lord_howe.offset(JULY), 10 * HOUR + 1800);
        let india = Zone::from_posix("IST-5:30").unwrap();
        assert_eq!(india.offset(JULY), 5 * HOUR + 1800);
        let west = Zone::from_posix("EST5EDT").unwrap();
        assert_eq!(west.offset(JANUARY), -5 * HOUR);
        assert_eq!(west.offset(JULY), -4 * HOUR);
        for text in [
            "",
            "UT",
            "CET",
            "CET-99",
            "CET-1CEST,M13.1.0,M1.1.0",
            "<+06-6",
        ] {
            assert_eq!(Zone::from_posix(text), None, "{text}");
        }
    }

    /// The zones of the system this is run on.
    #[test]
    fn real_zone_files_are_read() {
        let read = |name: &str| Zone::from_file(&Path::new(ZONES).join(name));
        let Some(london) = read("Europe/London") else {
            return;
        };
        assert_eq!(london.offset(JANUARY), 0);
        assert_eq!(london.offset(JULY), HOUR);
        assert_eq!(read("Asia/Dhaka").unwrap().offset(JULY), 6 * HOUR);
        let kolkata = read("Asia/Kolkata").unwrap();
        assert_eq!(kolkata.offset(JANUARY), 5 * HOUR + 1800);
        let new_york = read("America/New_York").unwrap();
        // 2040, past what the file lists, and 1990.
        assert_eq!(new_york.offset(2_224_713_600), -4 * HOUR);
        assert_eq!(new_york.offset(2_208_988_800), -5 * HOUR);
        assert_eq!(new_york.offset(646_790_400), -4 * HOUR);
    }

    #[test]
    fn the_kindles_file_comes_first_and_a_factory_utc_counts_for_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        let mut places = ZoneFiles {
            kindle: at("tz"),
            localtime: at("localtime"),
            variable: None,
            zones: at("zoneinfo"),
        };
        assert_eq!(places.find(), None);
        std::fs::write(at("localtime"), tzif(0, 0, 0, "UTC0")).unwrap();
        assert_eq!(places.find(), None);
        places.variable = Some("UTC".into());
        assert_eq!(places.find(), None);
        places.variable = Some("<+04>-4".into());
        assert_eq!(places.find().unwrap().1, "TZ");
        std::fs::create_dir_all(at("zoneinfo/Made")).unwrap();
        std::fs::write(at("zoneinfo/Made/Up"), tzif(0, 0, 7 * HOUR, "")).unwrap();
        places.variable = Some(":Made/Up".into());
        assert_eq!(places.find().unwrap().0.offset(JULY), 7 * HOUR);
        std::fs::write(at("localtime"), tzif(0, 0, HOUR, "CET-1")).unwrap();
        assert_eq!(places.find().unwrap().1, LOCALTIME);
        // A damaged file of the Kindle's is passed over, a sound one is taken.
        std::fs::write(at("tz"), b"TZif2 cut").unwrap();
        assert_eq!(places.find().unwrap().1, LOCALTIME);
        std::fs::write(at("tz"), "<+06>-6\n").unwrap();
        let (zone, place) = places.find().unwrap();
        assert_eq!((zone.offset(JULY), place), (6 * HOUR, KINDLE));
    }
}
