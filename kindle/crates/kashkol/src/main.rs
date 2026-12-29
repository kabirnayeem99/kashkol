//! `kashkol [options]`: the launcher passes the paths. `--pictures DIR` draws
//! into PNG files instead of the screen and takes its touches from `--script`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use kashkol::app::{App, Ended, Limits, memory};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::desktop::{self, Pictures};
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::model::{self, Lights, Model};
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::loading;
use kashkol::log::Log;
use kashkol::reader::layout_job;
use kashkol::screens::logo;
use kashkol::screens::{Shared, Sources, TestPageFacts, WorkerAnswered, reading};
use kashkol::text::Fonts;
use kashkol_services::ssh::{Places, Programs};
use kashkol_services::{Config, Ssh, Workers};
use reading_data::import::Import;

const HUNDREDTHS: u64 = 100;
const MS_PER_HUNDREDTH: u64 = 10;
/// The exit of `--screen` if the screen cannot be drawn on
const NO_SCREEN: u8 = 3;
/// Where an option stands after the three paths of `--logo`
const AFTER_PATHS: usize = 3;

#[derive(Default)]
struct Arguments {
    books: PathBuf,
    fonts: PathBuf,
    cache: Option<PathBuf>,
    log: Option<PathBuf>,
    fbink: PathBuf,
    mode: String,
    awesome: bool,
    /// The Kindle draws its own sleep screen.
    ads: bool,
    layout: Option<PathBuf>,
    /// For laid out books.
    pages: Option<PathBuf>,
    koreader: Option<PathBuf>,
    /// Kashkol's own reading data.
    data: Option<PathBuf>,
    settings: Option<PathBuf>,
    /// Where the launcher's guard looks for a hang.
    busy: Option<PathBuf>,
    /// The size the desktop pictures pretend to be.
    screen: Option<ScreenShape>,
    untested: bool,
    /// The model the desktop pictures stand for.
    model: Option<u16>,
    power_pid: Option<PathBuf>,
    pictures: Option<PathBuf>,
    script: String,
    /// With `--pictures`: the program that lays books out in a second
    /// process, so that this can be tried without the Kindle's screen.
    preparer: Option<PathBuf>,
    /// A folder in memory for the SSH server.
    ssh_run: Option<PathBuf>,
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
            "--ads" => parsed.ads = true,
            "--layout" => parsed.layout = Some(rest.next()?.into()),
            "--pages" => parsed.pages = Some(rest.next()?.into()),
            "--koreader" => parsed.koreader = Some(rest.next()?.into()),
            "--data" => parsed.data = Some(rest.next()?.into()),
            "--settings" => parsed.settings = Some(rest.next()?.into()),
            "--busy" => parsed.busy = Some(rest.next()?.into()),
            "--screen" => parsed.screen = Some(screen_size(rest.next()?.to_str()?)?),
            "--untested" => parsed.untested = true,
            "--model" => parsed.model = Some(model_number(rest.next()?.to_str()?)?),
            "--power-pid" => parsed.power_pid = Some(rest.next()?.into()),
            "--pictures" => parsed.pictures = Some(rest.next()?.into()),
            "--script" => parsed.script = rest.next()?.into_string().ok()?,
            "--preparer" => parsed.preparer = Some(rest.next()?.into()),
            "--ssh-run" => parsed.ssh_run = Some(rest.next()?.into()),
            _ => return None,
        }
    }
    Some(parsed)
}

/// `WIDTHxHEIGHT@DPI`.
fn screen_size(text: &str) -> Option<ScreenShape> {
    let (size, dpi) = text.split_once('@')?;
    let (width, height) = size.split_once('x')?;
    Some(ScreenShape {
        width: width.parse().ok()?,
        height: height.parse().ok()?,
        dpi: dpi.parse().ok()?,
        rotation: 0,
    })
}

/// The base of the models' numbers, as `model.rs` writes them
const HEX: u32 = 16;

/// A model's number.
fn model_number(text: &str) -> Option<u16> {
    u16::from_str_radix(text.trim_start_matches("0x"), HEX).ok()
}

/// A line for the log and the report about the screen.
#[cfg(target_os = "linux")]
fn describe(geometry: &kashkol::device::screen_info::Geometry) -> String {
    let shape = geometry.screen;
    let name = geometry.model.map_or(model::NOT_KNOWN, |m| m.name);
    let not_tried = if geometry.tested { "" } else { ", not tried" };
    format!(
        "{}x{}, {} ppi, line {}, rotation {}, {name}{not_tried}",
        shape.width, shape.height, shape.dpi, geometry.stride, shape.rotation
    )
}

/// On a real Kindle: its own programs answer too, and an unknown model is
/// called that.
#[cfg(target_os = "linux")]
fn tell_kindle(app: &mut App, model: Option<&'static Model>) {
    tell_model(app, model);
    app.shared.model_name.get_or_insert(model::NOT_KNOWN);
    app.shared.tools = Some(kashkol::device::hardware::Tools {
        warm: model.is_some_and(|m| m.lights == Lights::Warm),
        ..Default::default()
    });
}

/// What the screens are told of the Kindle they run on. A model that is not
/// known is taken to have a white light.
fn tell_model(app: &mut App, model: Option<&'static Model>) {
    app.shared.lights = model.map_or(Lights::White, |m| m.lights);
    app.shared.model_name = model.map(|m| m.name);
}

/// The app for a screen. The book list is read on the side: if it is there
/// soon, the app starts with it, and otherwise it says what it is doing.
fn app(
    arguments: (PathBuf, Option<PathBuf>, Option<PathBuf>),
    import: Option<Import>,
    shape: ScreenShape,
    fonts: Fonts,
    facts: TestPageFacts,
    log: Log,
    events: mpsc::Sender<Event>,
) -> App {
    let (books, cache, file) = arguments;
    // Kept covers are forgotten when the layout is a new one.
    let (metrics, fresh) = ScreenMetrics::load(file.as_deref(), shape);
    let loading = loading::start(books, cache, fresh, import, events);
    let listed = loading.take(loading::UNNOTICED);
    let waiting = listed.is_none();
    let covers = listed.unwrap_or_else(CoverCache::empty);
    let mut app = App::new(fonts, covers, facts, log, metrics);
    if waiting {
        app.wait_for_books(loading);
    }
    app
}

/// The workers, which open nothing until a screen asks.
fn workers(
    data: &Path,
    dictionaries: &Path,
    covers: Option<PathBuf>,
    events: mpsc::Sender<Event>,
) -> Workers {
    let post = Post::new(events);
    Workers::new(Config {
        dictionaries: dictionaries.to_owned(),
        statistics: reading_data::statistics_file(data),
        statistics_settings: Default::default(),
        data: data.to_owned(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        subject_overrides: Vec::new(),
        covers: Arc::new(move |book, _, _, jpeg| {
            if let Some(cache) = &covers {
                kashkol::cover_cache::keep_cover(cache, book, jpeg);
            }
        }),
        wake: Arc::new(move || post.send(WorkerAnswered)),
    })
}

/// Milliseconds since the launcher noted the time, given in hundredths of a
/// second of uptime.
fn since_launch() -> Option<u64> {
    let start: u64 = std::env::var("KASHKOL_T0").ok()?.parse().ok()?;
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let (seconds, hundredths) = uptime.split_whitespace().next()?.split_once('.')?;
    let now = seconds.parse::<u64>().ok()? * HUNDREDTHS + hundredths.parse::<u64>().ok()?;
    Some(now.checked_sub(start)? * MS_PER_HUNDREDTH)
}

/// What is taken over from KOReader, done once, before the books are listed
/// for the first time.
fn first_import(arguments: &Arguments) -> Option<Import> {
    let import = arguments.data.clone().map(|data| Import {
        koreader: arguments
            .koreader
            .clone()
            .unwrap_or_else(|| data.join("no-koreader")),
        books: arguments.books.clone(),
        settings: arguments.settings.clone(),
        data,
    });
    // Before the settings are first read, which would write the defaults.
    if let Some(import) = &import
        && !reading_data::import::is_done(&import.data)
    {
        // The rest is taken over off the event loop; this tries again there.
        let _ = import.take_settings();
    }
    import
}

/// The SSH server, where there is a folder to run it from. Its keys are kept
/// beside the settings.
fn ssh_server(
    settings: Option<&Path>,
    run: Option<PathBuf>,
    koreader: Option<PathBuf>,
    post: mpsc::Sender<Event>,
) -> Option<Ssh> {
    let places = Places {
        koreader,
        own: settings.and_then(Path::parent)?.join("ssh"),
        run: run?,
    };
    let post = Post::new(post);
    let wake = Arc::new(move || post.send(WorkerAnswered));
    Some(Ssh::new(places, Programs::default(), wake))
}

fn run(arguments: Arguments, log: Log) -> std::io::Result<Ended> {
    let started = Instant::now();
    let before = since_launch();
    let limits = Limits::default();
    if let Some(pages) = &arguments.pages {
        layout_job::clear(pages);
    }
    let fonts = Fonts::open(&arguments.fonts)
        .map_err(|e| std::io::Error::new(e.kind(), format!("fonts cannot be read: {e}")))?;
    let facts = TestPageFacts {
        mode: arguments.mode.clone(),
        memory: memory(),
        ..TestPageFacts::default()
    };
    let (sender, events) = mpsc::channel::<Event>();
    let import = first_import(&arguments);
    // What `app` cannot know: the places the launcher names.
    let post = sender.clone();
    let calibre_covers = arguments.cache.clone();
    let places = |app: &mut App| {
        app.shared = Shared::new(Sources {
            cache: arguments.pages.clone(),
            data: arguments.data.clone(),
            settings: arguments.settings.clone(),
            ..app.shared.sources.clone()
        });
        app.shared.post = Post::new(post.clone());
        app.shared.workers = arguments.data.as_deref().map(|data| {
            let dictionaries = arguments.koreader.as_deref().unwrap_or(data);
            let covers = calibre_covers.clone();
            workers(data, &dictionaries.join("data/dict"), covers, post.clone())
        });
        app.shared.koreader = arguments.koreader.clone();
        app.shared.ssh = ssh_server(
            arguments.settings.as_deref(),
            arguments.ssh_run.clone(),
            arguments.koreader.clone(),
            post.clone(),
        );
        app.beat = arguments.busy.clone();
        // A file that ends the program must not end it at every start.
        let data = arguments.data.as_deref();
        if let Some(said) = data.and_then(kashkol::screens::pages::ended_while_opening) {
            app.start_with(said);
        }
    };

    if let Some(folder) = arguments.pictures {
        std::fs::create_dir_all(&folder)?;
        let mut device = Pictures {
            folder,
            shown: 0,
            grabbed: false,
            night: false,
            events: sender.clone(),
        };
        let script = arguments.script;
        let shape = arguments.screen.unwrap_or(ScreenShape::PW4);
        let files = (arguments.books, arguments.cache, arguments.layout);
        let mut app = app(files, import, shape, fonts, facts, log, sender.clone());
        places(&mut app);
        tell_model(&mut app, arguments.model.and_then(model::of));
        app.shared.sources.preparer = arguments.preparer;
        let player = std::thread::spawn(move || desktop::play(script, sender));
        app.facts.screen = "desktop pictures".into();
        if arguments.untested {
            app.warn_untested();
        }
        let ended = app.run(&mut device, &events, limits, started, before);
        app.shared.ssh_close();
        // A panic in the script stands for a crash of the program.
        if player.join().is_err() {
            std::process::abort();
        }
        return ended;
    }

    #[cfg(target_os = "linux")]
    {
        use kashkol::device::kindle::{Kindle, PowerEvents};
        let mut device = Kindle::open(
            std::path::Path::new("/dev/fb0"),
            arguments.fbink,
            arguments.awesome,
            arguments.ads,
            sender.clone(),
            &log,
        )?;
        let geometry = &device.geometry;
        let (shape, tested) = (geometry.screen, geometry.tested);
        let model = geometry.model;
        let screen = describe(geometry);
        log.line(&screen);
        let _power = PowerEvents::start(sender.clone(), arguments.power_pid.as_deref(), &log);
        let files = (arguments.books, arguments.cache, arguments.layout);
        let mut app = app(files, import, shape, fonts, facts, log, sender);
        places(&mut app);
        app.shared.sources.preparer = std::env::current_exe().ok();
        tell_kindle(&mut app, model);
        app.facts.screen = screen;
        if !tested {
            app.warn_untested();
        }
        let ended = app.run(
            &mut device as &mut dyn Device,
            &events,
            limits,
            started,
            before,
        );
        app.shared.ssh_close();
        ended
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (
            arguments.fbink,
            arguments.awesome,
            arguments.ads,
            arguments.power_pid,
        );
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
        return match kashkol::device::kindle::screen(&fbink) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("kashkol: {error}");
                ExitCode::from(NO_SCREEN)
            }
        };
    }
    let _ = fbink;
    ExitCode::from(NO_SCREEN)
}

/// `--logo FBINK FRAMEBUFFER FONTS [--night]`
fn show_logo(rest: Vec<std::ffi::OsString>) -> ExitCode {
    let [fbink, framebuffer, fonts, ..] = &rest[..] else {
        return ExitCode::from(2);
    };
    let night = rest.get(AFTER_PATHS).is_some_and(|a| a == "--night");
    match logo::write(fbink.as_ref(), framebuffer.as_ref(), fonts.as_ref(), night) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("kashkol: {error}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("kashkol {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    // The second process of a book's first opening.
    if std::env::args().nth(1).as_deref() == Some(layout_job::LAY_OUT) {
        let rest: Vec<_> = std::env::args_os().skip(2).collect();
        kashkol_engine::end_process(layout_job::lay_out(&rest, reading::LAYOUT_CACHE));
    }
    // The launcher asks this before it pauses anything.
    if std::env::args().nth(1).as_deref() == Some("--check-screen") {
        return check_screen(std::env::args_os().nth(2).map(PathBuf::from));
    }
    // Kashkol's drawing for the launcher's screens.
    if std::env::args().nth(1).as_deref() == Some("--logo") {
        return show_logo(std::env::args_os().skip(2).collect());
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
    log.install();
    // The app is gone after this, and with it everything is written.
    match run(arguments, log.clone()) {
        Ok(ended) => {
            log.line(&format!("ended: {ended:?}, memory {}", memory()));
            kashkol_engine::end_process(0)
        }
        Err(error) => {
            log.line(&format!("failed: {error}"));
            eprintln!("kashkol: {error}");
            kashkol_engine::end_process(1)
        }
    }
}
