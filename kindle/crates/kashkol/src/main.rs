//! `kashkol [options]`: the launcher passes the paths. `--pictures DIR` draws
//! into PNG files instead of the screen and takes its touches from `--script`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use kashkol::app::{App, Device, Ended, Event, Limits, memory};
use kashkol::desktop::{self, Pictures};
use kashkol::layout::{Key, Layout};
use kashkol::library::Library;
use kashkol::loading;
use kashkol::log::Log;
use kashkol::screens::Stats;
use kashkol::text::Fonts;

/// The program ends itself this long after its limit, should the loop hang.
const HANG_MARGIN: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Arguments {
    books: PathBuf,
    fonts: PathBuf,
    cache: Option<PathBuf>,
    log: Option<PathBuf>,
    fbink: PathBuf,
    mode: String,
    awesome: bool,
    layout: Option<PathBuf>,
    /// The size the desktop pictures pretend to be.
    screen: Option<Key>,
    untested: bool,
    power_pid: Option<PathBuf>,
    pictures: Option<PathBuf>,
    script: String,
}

fn arguments() -> Option<Arguments> {
    let mut parsed = Arguments {
        books: "/mnt/us/books".into(),
        fonts: "/mnt/us/kashkol/fonts".into(),
        fbink: "/var/tmp/kashkol-run/fbink".into(),
        mode: "unknown".into(),
        ..Arguments::default()
    };
    let mut rest = std::env::args_os().skip(1);
    while let Some(name) = rest.next() {
        match name.to_str()? {
            "--books" => parsed.books = rest.next()?.into(),
            "--fonts" => parsed.fonts = rest.next()?.into(),
            "--cache" => parsed.cache = Some(rest.next()?.into()),
            "--log" => parsed.log = Some(rest.next()?.into()),
            "--fbink" => parsed.fbink = rest.next()?.into(),
            "--mode" => parsed.mode = rest.next()?.into_string().ok()?,
            "--awesome-stopped" => parsed.awesome = true,
            "--layout" => parsed.layout = Some(rest.next()?.into()),
            "--screen" => parsed.screen = Some(screen_size(rest.next()?.to_str()?)?),
            "--untested" => parsed.untested = true,
            "--power-pid" => parsed.power_pid = Some(rest.next()?.into()),
            "--pictures" => parsed.pictures = Some(rest.next()?.into()),
            "--script" => parsed.script = rest.next()?.into_string().ok()?,
            _ => return None,
        }
    }
    Some(parsed)
}

/// `WIDTHxHEIGHT@DPI`.
fn screen_size(text: &str) -> Option<Key> {
    let (size, dpi) = text.split_once('@')?;
    let (width, height) = size.split_once('x')?;
    Some(Key {
        width: width.parse().ok()?,
        height: height.parse().ok()?,
        dpi: dpi.parse().ok()?,
        rotation: 0,
    })
}

/// The app for a screen. The book list is read on the side: if it is there
/// soon, the app starts with it, and otherwise it says what it is doing.
fn app(
    arguments: (PathBuf, Option<PathBuf>, Option<PathBuf>),
    key: Key,
    fonts: Fonts,
    stats: Stats,
    log: Log,
    events: mpsc::Sender<Event>,
) -> App {
    let (books, cache, layout) = arguments;
    // Kept covers are forgotten when the layout is a new one.
    let (layout, fresh) = Layout::load(layout.as_deref(), key);
    let loading = loading::start(books, cache, fresh, events);
    let listed = loading.take(loading::UNNOTICED);
    let waiting = listed.is_none();
    let library = listed.unwrap_or_else(Library::empty);
    let mut app = App::new(fonts, library, stats, log, layout);
    if waiting {
        app.wait_for_books(loading);
    }
    app
}

/// Milliseconds since the launcher noted the time, given in hundredths of a
/// second of uptime.
fn since_launch() -> Option<u64> {
    let start: u64 = std::env::var("KASHKOL_T0").ok()?.parse().ok()?;
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let (seconds, hundredths) = uptime.split_whitespace().next()?.split_once('.')?;
    let now = seconds.parse::<u64>().ok()? * 100 + hundredths.parse::<u64>().ok()?;
    Some(now.checked_sub(start)? * 10)
}

fn run(arguments: Arguments, log: Log) -> std::io::Result<Ended> {
    let started = Instant::now();
    let before = since_launch();
    let limits = Limits::default();
    // Not tied to the loop, so a hang cannot hold the touchscreen for ever.
    let hang = limits.total + HANG_MARGIN;
    let watchdog_log = log.clone();
    std::thread::Builder::new()
        .stack_size(64 << 10)
        .spawn(move || {
            std::thread::sleep(hang);
            watchdog_log.line("watchdog: the program hung");
            std::process::exit(70);
        })?;

    let fonts = Fonts::open(&arguments.fonts)
        .map_err(|e| std::io::Error::new(e.kind(), format!("fonts cannot be read: {e}")))?;
    let stats = Stats {
        mode: arguments.mode,
        memory: memory(),
        ..Stats::default()
    };
    let (sender, events) = mpsc::channel::<Event>();

    if let Some(folder) = arguments.pictures {
        std::fs::create_dir_all(&folder)?;
        let mut device = Pictures {
            folder,
            shown: 0,
            grabbed: false,
        };
        let script = arguments.script;
        let key = arguments.screen.unwrap_or(Key::PW4);
        let files = (arguments.books, arguments.cache, arguments.layout);
        let mut app = app(files, key, fonts, stats, log, sender.clone());
        let player = std::thread::spawn(move || desktop::play(script, sender));
        app.stats.screen = "desktop pictures".into();
        if arguments.untested {
            app.warn_untested();
        }
        let ended = app.run(&mut device, &events, limits, started, before);
        // A panic in the script stands for a crash of the program.
        if player.join().is_err() {
            std::process::abort();
        }
        return ended;
    }

    #[cfg(target_os = "linux")]
    {
        use kashkol::kindle::{Kindle, PowerEvents};
        let mut device = Kindle::open(
            std::path::Path::new("/dev/fb0"),
            arguments.fbink,
            arguments.awesome,
            sender.clone(),
        )?;
        let geometry = &device.geometry;
        let (key, tested) = (geometry.key, geometry.tested);
        let screen = format!(
            "{}x{}, {} ppi, line {}, rotation {}",
            key.width, key.height, key.dpi, geometry.stride, key.rotation
        );
        log.line(&screen);
        let _power = PowerEvents::start(sender.clone(), arguments.power_pid.as_deref(), &log);
        let files = (arguments.books, arguments.cache, arguments.layout);
        let mut app = app(files, key, fonts, stats, log, sender);
        app.stats.screen = screen;
        if !tested {
            app.warn_untested();
        }
        app.run(
            &mut device as &mut dyn Device,
            &events,
            limits,
            started,
            before,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (arguments.fbink, arguments.awesome, arguments.power_pid);
        let _: Option<&dyn Device> = None;
        Err(std::io::Error::other(
            "only --pictures works on this system",
        ))
    }
}

/// Succeeds if the screen is one the app can draw on. Nothing is drawn.
fn check_screen(fbink: Option<PathBuf>) -> ExitCode {
    #[cfg(target_os = "linux")]
    if let Some(fbink) = fbink {
        return match kashkol::kindle::screen(&fbink) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("kashkol: {error}");
                ExitCode::from(3)
            }
        };
    }
    let _ = fbink;
    ExitCode::from(3)
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("kashkol {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    // The launcher asks this before it pauses anything.
    if std::env::args().nth(1).as_deref() == Some("--check-screen") {
        return check_screen(std::env::args_os().nth(2).map(PathBuf::from));
    }
    let Some(arguments) = arguments() else {
        eprintln!("usage: kashkol [--books DIR] [--fonts DIR] [--pictures DIR --script TEXT]");
        return ExitCode::from(2);
    };
    let log = arguments.log.clone().map_or_else(Log::default, Log::new);
    // A panic message could quote a title, so only the place is kept.
    let panic_log = log.clone();
    std::panic::set_hook(Box::new(move |panic| {
        let place = panic
            .location()
            .map_or_else(String::new, |l| format!("{}:{}", l.file(), l.line()));
        panic_log.line(&format!("crashed at {place}"));
        eprintln!("kashkol crashed at {place}");
    }));
    match run(arguments, log.clone()) {
        Ok(ended) => {
            log.line(&format!("ended: {ended:?}, memory {}", memory()));
            ExitCode::SUCCESS
        }
        Err(error) => {
            log.line(&format!("failed: {error}"));
            eprintln!("kashkol: {error}");
            ExitCode::FAILURE
        }
    }
}
