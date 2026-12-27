//! Against KOReader's own code. Runs only with `KOREADER_DIR` naming a
//! KOReader folder; the recording rules also need `luajit`.

mod common;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use common::{Folder, NOW, Random, made_up};
use kashkol_stats::{Book, Date, Settings, Statistics, partial_md5};
use rusqlite::{Connection, params};

fn koreader() -> Option<PathBuf> {
    std::env::var_os("KOREADER_DIR").map(PathBuf::from)
}

fn source() -> Option<String> {
    let path = koreader()?.join("plugins/statistics.koplugin/main.lua");
    Some(std::fs::read_to_string(path).unwrap())
}

/// The first long string after `head`.
fn statement<'a>(source: &'a str, head: &str) -> &'a str {
    let from = source.find(head).unwrap_or_else(|| panic!("no {head}"));
    let from = from + source[from..].find("[[").unwrap() + 2;
    &source[from..from + source[from..].find("]]").unwrap()]
}

/// Fills in a Lua format string.
fn format(statement: &str, numbers: &[i64]) -> String {
    let mut out = statement.replace("%%", "\u{1}");
    for number in numbers {
        out = out.replacen("%d", &number.to_string(), 1);
    }
    out.replace('\u{1}', "%")
}

type Rows = Vec<Vec<String>>;

fn query(db: &Connection, sql: &str, values: &[&dyn rusqlite::ToSql]) -> Rows {
    let mut statement = db.prepare(sql).unwrap();
    let columns = statement.column_count();
    let rows = statement
        .query_map(values, |row| {
            (0..columns)
                .map(|at| {
                    Ok(match row.get_ref(at)? {
                        rusqlite::types::ValueRef::Integer(n) => n.to_string(),
                        rusqlite::types::ValueRef::Text(t) => {
                            String::from_utf8_lossy(t).into_owned()
                        }
                        other => format!("{other:?}"),
                    })
                })
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn the_schema_is_koreaders() {
    let Some(source) = source() else {
        return;
    };
    let folder = Folder::new("schema");
    Statistics::new(&folder.database(), Settings::default())
        .is_read_only()
        .unwrap();
    let ours = Connection::open(folder.database()).unwrap();
    let theirs = Connection::open_in_memory().unwrap();
    let create = "function ReaderStatistics:createDB";
    let book = statement(&source, create);
    let index = statement(&source[source.find(create).unwrap()..], "-- Index");
    theirs.execute_batch(book).unwrap();
    theirs.execute_batch(index).unwrap();
    for name in [
        "local STATISTICS_DB_PAGE_STAT_DATA_SCHEMA",
        "local STATISTICS_DB_PAGE_STAT_DATA_INDEX",
        "local STATISTICS_DB_PAGE_STAT_VIEW_SCHEMA",
    ] {
        theirs.execute_batch(statement(&source, name)).unwrap();
    }
    for sql in [
        "SELECT m.name, p.* FROM sqlite_master m, pragma_table_xinfo(m.name) p ORDER BY 1, 2",
        "SELECT m.name, p.seqno, p.name FROM sqlite_master m, pragma_index_info(m.name) p
         ORDER BY 1, 2",
        "SELECT type, name, tbl_name FROM sqlite_master ORDER BY 1, 2",
        "SELECT count(*), sum(number) FROM numbers",
    ] {
        assert_eq!(query(&ours, sql, &[]), query(&theirs, sql, &[]), "{sql}");
    }
    assert!(source.contains("local DB_SCHEMA_VERSION = 20221111"));
}

#[test]
fn answers_match_koreaders_queries() {
    let Some(source) = source() else {
        return;
    };
    let folder = Folder::new("queries");
    let db = made_up(&folder, 12, 6000);
    for day_start in [0, 4 * 3600] {
        let settings = Settings {
            day_start,
            ..Settings::default()
        };
        let mut stats = Statistics::new(&folder.database(), settings);
        compare(&source, &db, &mut stats, i64::from(day_start));
    }
}

fn compare(source: &str, db: &Connection, stats: &mut Statistics, shift: i64) {
    let strings = |values: &[u64]| values.iter().map(u64::to_string).collect::<Vec<_>>();
    let today = stats.date_of(NOW).unwrap();
    let from = Date {
        year: today.year - 1,
        month: 1,
        day: 1,
    };
    let to = Date {
        year: today.year + 1,
        month: 1,
        day: 1,
    };

    // KOReader applies the day's start hour in its calendar only.
    if shift == 0 {
        let start = stats.start_of(from).unwrap();
        for (head, ours) in [
            ("local function sqlDaily()", stats.days(from, to).unwrap()),
            (
                "local function sqlMonthly()",
                stats.months(from, to).unwrap(),
            ),
        ] {
            let mut theirs = query(db, &format(statement(source, head), &[start]), &[]);
            theirs.reverse();
            assert!(theirs.len() > 3);
            assert_eq!(theirs.len(), ours.len(), "{head}");
            for (row, (date, totals)) in theirs.iter().zip(ours) {
                assert!(date.to_string().starts_with(&row[0]));
                assert_eq!(
                    row[1..3],
                    strings(&[totals.pages, totals.seconds])[..],
                    "{head}"
                );
            }
        }
        // A day well inside the made-up reading, so that it is not empty.
        let time: i64 = db
            .query_row("SELECT max(start_time) FROM page_stat_data", [], |r| {
                r.get(0)
            })
            .unwrap();
        let start = stats.start_of(stats.date_of(time).unwrap()).unwrap();
        let sql = format(
            statement(source, "function ReaderStatistics:getTodayBookStats"),
            &[start],
        );
        let ours = stats.today(time).unwrap();
        assert!(ours.pages > 0);
        assert_eq!(
            query(db, &sql, &[])[0],
            strings(&[ours.pages, ours.seconds])
        );
    }

    let month = stats.date_of(NOW - 40 * 86_400).unwrap();
    let text = format!("{:04}-{:02}-01", month.year, month.month);
    let sql = statement(source, "function ReaderStatistics:getReadBookByDay");
    // East of UTC, KOReader's month runs some hours into the next one.
    let theirs: Rows = query(db, sql, params![shift, text, text])
        .into_iter()
        .filter(|row| row[0][..7] == text[..7])
        .collect();
    let ours: Rows = stats
        .calendar(month.year, month.month)
        .unwrap()
        .into_iter()
        .flat_map(|(day, books)| {
            books.into_iter().map(move |book| {
                vec![
                    day.to_string(),
                    book.seconds.to_string(),
                    book.id.to_string(),
                    book.title,
                ]
            })
        })
        .collect();
    assert!(!ours.is_empty());
    // KOReader takes a month's visits by their unshifted time; away from the
    // two ends the days are the same.
    let inner = |rows: &Rows| {
        rows.iter()
            .filter(|r| !r[0].ends_with("-01") && r[0][8..] < *"28")
            .cloned()
            .collect::<Rows>()
    };
    // East or west of UTC, KOReader's ends are off by those hours.
    let at_utc: bool = db
        .query_row(
            "SELECT strftime('%s', ?1) = strftime('%s', ?1, 'utc')",
            [&text],
            |r| r.get(0),
        )
        .unwrap();
    if shift == 0 && at_utc {
        assert_eq!(ours, theirs);
    }
    assert_eq!(inner(&ours), inner(&theirs));

    let capped = statement(source, "local STATISTICS_SQL_BOOK_CAPPED_TOTALS_QUERY");
    let totals = statement(source, "local STATISTICS_SQL_BOOK_TOTALS_QUERY");
    let dates = statement(source, "function ReaderStatistics:getDatesForBook");
    for id in 1..=12 {
        let summary = stats.book(id).unwrap().unwrap();
        let theirs = query(db, &format(totals, &[id]), &[]);
        assert_eq!(theirs[0], strings(&[summary.pages_read, summary.seconds]));
        if shift == 0 {
            let days = query(db, &format(dates, &[id]), &[]);
            assert_eq!(days.len(), summary.days as usize);
        }
        let theirs = query(db, &format(capped, &[120, id]), &[]);
        let book = Book {
            title: format!("Book {id}"),
            authors: Some("Nobody".into()),
            md5: format!("Book {id}"),
            ..Book::default()
        };
        let mut session = stats.start(book, summary.pages, NOW);
        let [pages, seconds] = [0, 1].map(|at| theirs[0][at].parse::<f64>().unwrap());
        let ours = stats.seconds_per_page(&mut session).unwrap();
        assert_eq!(ours, seconds / pages);
    }
}

/// KOReader's page-turn, pause and resume functions, fed the events on stdin.
const SCRIPT: &str = r#"
local dir = ...
local source = assert(io.open(dir .. "/plugins/statistics.koplugin/main.lua", "rb")):read("*a")
local now = 0
os = { time = function() return now end }
logger = { dbg = function() end }
UIManager = { tickAfterNext = function() end }
MAX_PAGETURNS_BEFORE_FLUSH = 50
ReaderStatistics = {}
for _, name in ipairs{"onPageUpdate", "onReadingPaused", "onReadingResumed"} do
    local from = assert(source:find("\nfunction ReaderStatistics:" .. name .. "(", 1, true))
    local _, to = source:find("\nend\n", from, true)
    assert(loadstring(source:sub(from, to)))()
end
local self
for line in io.lines() do
    local event, a, b = line:match("^(%a) ?(%d*) ?(%d*)$")
    if event == "n" then
        self = setmetatable({ settings = { min_sec = 5, max_sec = 120 }, page_stat = {}, curr_page = 0,
            pageturn_count = 0, mem_read_time = 0, mem_read_pages = 0, book_read_pages = 0,
            book_read_time = 0, isEnabledAndNotFrozen = function() return true end },
            { __index = ReaderStatistics })
    elseif event == "t" then now = tonumber(b); self:onPageUpdate(tonumber(a))
    elseif event == "p" then now = tonumber(a); self:onReadingPaused()
    elseif event == "r" then now = tonumber(a); self:onReadingResumed()
    elseif event == "c" then
        now = tonumber(a); self:onPageUpdate(false)
        local rows = {}
        for page, visits in pairs(self.page_stat) do
            for _, visit in ipairs(visits) do
                if visit[2] > 0 then table.insert(rows, { visit[1], page, visit[2] }) end
            end
        end
        table.sort(rows, function(x, y) return x[1] < y[1] end)
        for _, row in ipairs(rows) do io.write(row[1], " ", row[2], " ", row[3], ";") end
        io.write(self.mem_read_pages, " ", self.mem_read_time, "\n")
    end
end
"#;

#[test]
fn records_as_koreader_does() {
    let Some(dir) = koreader() else {
        return;
    };
    let folder = Folder::new("rules");
    let mut stats = Statistics::new(&folder.database(), Settings::default());
    let db = Connection::open(folder.database()).unwrap();
    let mut random = Random(3);
    let (mut events, mut ours) = (String::new(), Vec::new());
    for case in 0..300 {
        let book = Book {
            title: format!("Case {case}"),
            ..Book::default()
        };
        let mut now = NOW;
        let mut session = stats.start(book, 100, now);
        events += "n\n";
        let mut page = 1;
        let mut paused = false;
        for _ in 0..1 + random.below(40) {
            now += [1, 4, 5, 6, 30, 119, 120, 121, 900][random.below(9) as usize];
            match random.below(8) {
                0 if !paused => {
                    session.pause(now);
                    events += &format!("p {now}\n");
                    paused = true;
                    // Sometimes a page is turned meanwhile, to another one.
                    if random.below(3) == 0 {
                        page = 1 + page % 6;
                        let _ = session.turn(page, now);
                        events += &format!("t {page} {now}\n");
                    }
                }
                0 | 1 if paused => {
                    session.resume(now);
                    events += &format!("r {now}\n");
                    paused = false;
                }
                _ if !paused => {
                    page = 1 + random.below(6) as u32;
                    let _ = session.turn(page, now);
                    events += &format!("t {page} {now}\n");
                }
                _ => {}
            }
        }
        if paused {
            session.resume(now);
            events += &format!("r {now}\n");
        }
        now += 17;
        session.close(now);
        events += &format!("c {now}\n");
        // Nothing read before, so this is the time of this session per page.
        let average = stats.seconds_per_page(&mut session).unwrap();
        stats.flush(&mut session, now).unwrap();
        let rows = query(
            &db,
            "SELECT start_time, page, duration FROM page_stat_data WHERE id_book = ?1
             ORDER BY start_time",
            params![session.book_id()],
        );
        ours.push((rows, average));
    }

    let script = folder.0.join("rules.lua");
    std::fs::write(&script, SCRIPT).unwrap();
    let mut child = Command::new("luajit")
        .arg(&script)
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("luajit");
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(events.as_bytes()));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert!(output.status.success());
    let theirs = String::from_utf8(output.stdout).unwrap();
    assert_eq!(theirs.lines().count(), ours.len());
    let mut compared = 0;
    for (case, (line, (rows, average))) in theirs.lines().zip(ours).enumerate() {
        let mut parts: Vec<&str> = line.split(';').collect();
        let memory = parts.pop().unwrap();
        let theirs: Rows = parts
            .iter()
            .map(|row| row.split(' ').map(str::to_owned).collect())
            .collect();
        compared += theirs.len();
        assert_eq!(rows, theirs, "case {case}");
        let (pages, seconds) = memory.split_once(' ').unwrap();
        let (pages, seconds): (f64, f64) = (pages.parse().unwrap(), seconds.parse().unwrap());
        let expected = if pages > 0.0 { seconds / pages } else { 60.0 };
        assert_eq!(average, expected, "case {case}");
    }
    assert!(compared > 1000);
}

#[test]
fn partial_md5_is_koreaders() {
    let Some(dir) = koreader() else {
        return;
    };
    let source = std::fs::read_to_string(dir.join("frontend/util.lua")).unwrap();
    // The offsets hashed: 1024 << 2i for i from -1 to 10, in 32 bits.
    assert!(source.contains("for i = -1, 10 do") && source.contains("lshift(step, 2*i)"));
    let folder = Folder::new("partial");
    let path = folder.0.join("file");
    let mut random = Random(1);
    let bytes: Vec<u8> = (0..300_000).map(|_| random.below(256) as u8).collect();
    std::fs::write(&path, &bytes).unwrap();
    let script = "local ffi = require('ffi'); local bit = require('bit')
        for i = -1, 10 do io.write(bit.lshift(1024, 2*i), '\\n') end";
    let output = Command::new("luajit")
        .args(["-e", script])
        .output()
        .expect("luajit");
    let mut expected = Vec::new();
    for offset in String::from_utf8(output.stdout).unwrap().lines() {
        let offset: usize = offset.parse().unwrap();
        if offset >= bytes.len() {
            break;
        }
        expected.extend_from_slice(&bytes[offset..bytes.len().min(offset + 1024)]);
    }
    let sample = folder.0.join("sample");
    std::fs::write(&sample, expected).unwrap();
    let md5 = Command::new("md5")
        .arg("-q")
        .arg(&sample)
        .output()
        .expect("md5");
    assert_eq!(
        partial_md5(&path).unwrap(),
        String::from_utf8_lossy(&md5.stdout).trim()
    );
}
