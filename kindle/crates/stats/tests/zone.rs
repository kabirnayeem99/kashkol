//! The days are those of the zone in use; what is stored is not touched. The
//! zone is set for the whole program, so this has a program of its own.

use kashkol_reading_data::zone::{self, Zone};
use kashkol_stats::{Settings, Statistics};

#[test]
fn days_follow_the_zone_also_at_half_hours_and_clock_changes() {
    let folder = std::env::temp_dir().join(format!("kashkol-zone-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let statistics = Statistics::new(&folder.join("statistics.sqlite3"), Settings::default());
    // 2026-07-01 18:45 UTC
    let evening = 1_782_864_000 + 18 * 3600 + 45 * 60;
    for (rule, day, midnight) in [
        ("UTC0", "2026-07-01", 1_782_864_000),
        ("IST-5:30", "2026-07-02", 1_782_864_000 + 66_600),
        ("<+0545>-5:45", "2026-07-02", 1_782_864_000 + 65_700),
        ("<-03>3:30", "2026-07-01", 1_782_864_000 + 12_600),
    ] {
        zone::set(Zone::from_posix(rule).unwrap());
        let date = statistics.date_of(evening).unwrap();
        assert_eq!(date.to_string(), day, "{rule}");
        assert_eq!(statistics.start_of(date).unwrap(), midnight, "{rule}");
    }
    // The clocks go forward on 2026-03-29: that day has 23 hours, the one the
    // clocks go back on has 25.
    zone::set(Zone::from_posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap());
    let length = |noon: i64| {
        let day = statistics.date_of(noon).unwrap();
        let next = statistics.date_of(noon + 86_400).unwrap();
        (statistics.start_of(next).unwrap() - statistics.start_of(day).unwrap()) / 3600
    };
    assert_eq!(length(1_774_746_000 + 36_000), 23);
    assert_eq!(length(1_792_890_000 + 36_000), 25);
    let _ = std::fs::remove_dir_all(folder);
}
