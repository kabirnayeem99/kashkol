//! Choosing a sleep picture: through the real app with a finger, and what is
//! shown when the Kindle sleeps. All pictures and names are made up.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kashkol::app::{App, Limits};
use kashkol::canvas::{Canvas, Rect};
use kashkol::cover_cache::CoverCache;
use kashkol::device::Device;
use kashkol::device::events::Event;
use kashkol::device::events::Post;
use kashkol::device::refresh::Refresh;
use kashkol::device::touch::Gesture;
use kashkol::layout::{ScreenMetrics, ScreenShape};
use kashkol::log::Log;
use kashkol::screens::registry::{self, ScreenName};
use kashkol::screens::{Context, Shared, Sources, TestPageFacts};
use kashkol::sleep_pictures::{self, PreparedSleepPicture, Previews, SleepPictureRequest};
use kashkol::text::Fonts;
use reading_data::{AppSettings, SleepScreen};

fn fonts_folder() -> PathBuf {
    std::env::var_os("KASHKOL_FONTS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts"),
        PathBuf::from,
    )
}

/// A made-up picture: a shade with a dark block, so that each is told apart.
fn picture(path: &Path, shade: u8) {
    let mut canvas = Canvas::new(300, 400);
    canvas.fill(Rect::new(0, 0, 300, 400), shade);
    let at = i32::from(shade);
    canvas.fill(Rect::new(at, at, 40 + at / 2, 60), 0);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    kashkol::device::desktop::write_png(path, &canvas).unwrap();
}

/// A storage with Kashkol's folder, KOReader's and one of the reader's own.
struct Storage(PathBuf);

impl Storage {
    fn new(name: &str) -> Storage {
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("kashkol-sleeppick-{id}-{name}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("kashkol/sleep")).unwrap();
        Storage(root)
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.0.join(rest)
    }

    fn app(&self) -> App {
        let mut app = App::new(
            Fonts::open(&fonts_folder()).unwrap(),
            CoverCache::empty(),
            TestPageFacts::default(),
            Log::default(),
            ScreenMetrics::compute(ScreenShape::PW4),
        );
        app.shared = Shared::new(Sources {
            fonts: fonts_folder(),
            settings: Some(self.path("kashkol/settings")),
            cache: Some(self.path("kashkol/cache")),
            ..Sources::default()
        });
        app.shared.koreader = Some(self.path("koreader"));
        let screen = settings(&mut app.shared);
        app.start_with(screen);
        app
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The first page of the settings, over what `shared` holds.
fn settings(shared: &mut Shared) -> Box<dyn kashkol::screens::Screen> {
    let mut context = Context {
        fonts: &mut Fonts::open(&fonts_folder()).unwrap(),
        covers: &mut CoverCache::empty(),
        facts: &TestPageFacts::default(),
        metrics: ScreenMetrics::compute(ScreenShape::PW4),
        shared,
        book: None,
    };
    registry::open(ScreenName::Settings, &mut context).unwrap()
}

/// Keeps what the screen shows.
#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Vec<u8>>>);

impl Device for Screen {
    fn show(&mut self, canvas: &Canvas, _: Refresh) -> io::Result<()> {
        self.0.lock().unwrap().clone_from(&canvas.pixels);
        Ok(())
    }

    fn show_area(&mut self, canvas: &Canvas, _: Rect, refresh: Refresh) -> io::Result<()> {
        self.show(canvas, refresh)
    }

    fn grab(&mut self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

impl Screen {
    fn pixel(&self, x: usize, y: usize) -> u8 {
        self.0.lock().unwrap()[y * 1072 + x]
    }

    fn shot(&self, name: &str) {
        let Some(folder) = std::env::var_os("KASHKOL_SHOTS") else {
            return;
        };
        let mut canvas = Canvas::new(1072, 1448);
        canvas.pixels.clone_from(&self.0.lock().unwrap());
        let file = PathBuf::from(folder).join(format!("{name}.png"));
        kashkol::device::desktop::write_png(&file, &canvas).unwrap();
    }
}

enum Step {
    Tap(i32, i32),
    /// Down, still for long enough, and up.
    Hold(i32, i32),
    /// Down and still, then moved: the finger scrolls after it was held.
    HeldScroll(i32, i32),
    Swipe(i32),
    Sleep,
    Wake,
    Do(Box<dyn FnOnce(&Screen) + Send>),
}

struct Quit(mpsc::Sender<Event>);

impl Drop for Quit {
    fn drop(&mut self) {
        std::thread::sleep(Duration::from_millis(500));
        let _ = self.0.send(Event::Quit);
    }
}

/// Plays the steps with time for the screen to finish after each.
fn play(app: &mut App, steps: Vec<Step>) {
    let (sender, events) = mpsc::channel();
    app.shared.post = Post::new(sender.clone());
    let screen = Screen::default();
    let seen = screen.clone();
    let player = std::thread::spawn(move || {
        // Also when a step fails, so that the test ends.
        let _end = Quit(sender.clone());
        let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
        let touch = |g| sender.send(Event::Touch(g)).unwrap();
        for step in steps {
            pause(350);
            match step {
                Step::Tap(x, y) => {
                    touch(Gesture::Press { x, y });
                    touch(Gesture::Tap { x, y });
                }
                Step::Hold(x, y) => {
                    touch(Gesture::Press { x, y });
                    pause(900);
                    touch(Gesture::Lift { x, y });
                }
                Step::HeldScroll(x, y) => {
                    touch(Gesture::Press { x, y });
                    pause(900);
                    touch(Gesture::Move { x, y: y - 400 });
                    touch(Gesture::Lift { x, y: y - 400 });
                }
                Step::Swipe(dy) => {
                    touch(Gesture::Press { x: 500, y: 900 });
                    touch(Gesture::Swipe { x: 500, y: 900, dy });
                }
                Step::Sleep => sender.send(Event::Sleep).unwrap(),
                Step::Wake => sender.send(Event::Wake).unwrap(),
                Step::Do(act) => act(&seen),
            }
        }
    });
    let mut device = screen;
    app.run(
        &mut device,
        &events,
        Limits::default(),
        Instant::now(),
        None,
    )
    .unwrap();
    player.join().unwrap();
}

fn shot(name: &'static str) -> Step {
    Step::Do(Box::new(move |screen| screen.shot(name)))
}

fn does(act: impl FnOnce(&Screen) + Send + 'static) -> Step {
    Step::Do(Box::new(act))
}

/// From the first page of the settings to the chooser.
fn to_chooser() -> Vec<Step> {
    vec![
        Step::Tap(500, 1125),
        Step::Tap(500, 243),
        shot("sleep-folders-page"),
        Step::Tap(500, 1012),
    ]
}

/// The nth row of a list of places or folders, and the nth preview under
/// `folders` rows.
fn row(n: i32) -> (i32, i32) {
    (500, 167 + 110 * n)
}

fn preview(folders: i32, n: i32) -> (i32, i32) {
    (163 + 248 * (n % 4), 257 + 110 * folders + 340 * (n / 4))
}

fn tap((x, y): (i32, i32)) -> Step {
    Step::Tap(x, y)
}

fn hold((x, y): (i32, i32)) -> Step {
    Step::Hold(x, y)
}

const BACK: (i32, i32) = (70, 55);

fn library(name: &str) -> Storage {
    let storage = Storage::new(name);
    picture(&storage.path("kashkol/sleep/heron.png"), 120);
    picture(&storage.path("kashkol/sleep/kite.png"), 200);
    picture(&storage.path("kashkol/sleep/sea/wave.png"), 90);
    picture(&storage.path("kashkol/sleep/sea/বাংলা ছবি.png"), 100);
    picture(&storage.path("kashkol/sleep/sea/اردو تصویر.png"), 140);
    fs::write(storage.path("kashkol/sleep/._kite.png"), b"left by a Mac").unwrap();
    fs::write(storage.path("kashkol/sleep/torn.jpg"), b"not a picture").unwrap();
    picture(&storage.path("koreader/screensaver/owl.png"), 60);
    fs::create_dir_all(storage.path("empty")).unwrap();
    storage
}

#[test]
fn a_finger_goes_through_folders_and_holds_one_picture() {
    let storage = library("gestures");
    let mut app = storage.app();
    let mut steps = to_chooser();
    // Places: Kashkol's, KOReader's, the whole storage.
    steps.extend([shot("sleep-folders-places"), tap(row(0))]);
    // A folder in a folder, and back.
    steps.extend([
        shot("sleep-folders-folder"),
        tap(row(0)),
        shot("sleep-folders-inner"),
        tap(BACK),
    ]);
    // Heron, kite and the torn one. A tap shows kite in full, a tap returns.
    steps.extend([
        tap(preview(1, 1)),
        shot("sleep-folders-full"),
        does(|screen| assert_eq!(screen.pixel(1000, 1300), 204, "not full screen")),
        Step::Tap(500, 700),
    ]);
    // Neither does holding the damaged one.
    steps.push(hold(preview(1, 2)));
    // A finger held and then moved chooses nothing, a swipe neither.
    let (x, y) = preview(1, 0);
    steps.extend([Step::Swipe(-500), Step::HeldScroll(500, 900)]);
    steps.extend([
        Step::Tap(x, y),
        Step::Tap(500, 700),
        shot("sleep-folders-unchosen"),
    ]);
    play(&mut app, steps);
    assert_eq!(app.shared.settings.sleep_picture, "");
    assert_eq!(app.shared.settings.sleep_screen, SleepScreen::Statistics);

    let mut app = storage.app();
    let mut steps = to_chooser();
    steps.extend([tap(row(0)), hold(preview(1, 1)), shot("sleep-folders-set")]);
    play(&mut app, steps);
    let kite = storage.path("kashkol/sleep/kite.png");
    assert_eq!(Path::new(&app.shared.settings.sleep_picture), kite);
    assert_eq!(app.shared.settings.sleep_screen, SleepScreen::Pictures);

    // It opens in the folder of the chosen one; held in full, heron is chosen.
    // Then asleep, the screen is heron.
    let mut app = storage.app();
    app.shared.settings.sleep_picture = kite.to_string_lossy().into_owned();
    let mut steps = to_chooser();
    steps.extend([
        shot("sleep-folders-opened"),
        tap(preview(1, 0)),
        Step::Hold(500, 700),
        shot("sleep-folders-set-full"),
        Step::Sleep,
        does(|screen| {
            screen.shot("sleep-folders-asleep");
            assert_eq!(screen.pixel(1000, 1300), 119, "not the chosen one");
        }),
        Step::Wake,
    ]);
    play(&mut app, steps);
    assert_eq!(
        Path::new(&app.shared.settings.sleep_picture),
        storage.path("kashkol/sleep/heron.png")
    );
}

#[test]
fn a_picture_or_folder_that_goes_while_it_is_looked_at_chooses_nothing() {
    let storage = library("going");
    let mut app = storage.app();
    let kite = storage.path("kashkol/sleep/kite.png");
    let folder = storage.path("kashkol/sleep");
    let mut steps = to_chooser();
    let gone = kite.clone();
    steps.extend([
        tap(row(0)),
        does(move |_| fs::remove_file(gone).unwrap()),
        hold(preview(1, 1)),
        shot("sleep-folders-gone"),
        tap(preview(1, 1)),
        does(move |_| fs::remove_dir_all(folder).unwrap()),
        tap(row(0)),
        shot("sleep-folders-no-folder"),
        tap(BACK),
        tap(BACK),
    ]);
    play(&mut app, steps);
    assert_eq!(app.shared.settings.sleep_picture, "");
    assert_eq!(app.shared.settings.sleep_screen, SleepScreen::Statistics);
}

#[test]
fn many_pictures_scroll_by_whole_rows() {
    let storage = Storage::new("many");
    let folder = storage.path("kashkol/sleep");
    picture(&folder.join("0000.png"), 80);
    for n in 1..1000 {
        fs::copy(folder.join("0000.png"), folder.join(format!("{n:04}.png"))).unwrap();
    }
    let mut app = storage.app();
    let mut steps = to_chooser();
    steps.extend([tap(row(0)), shot("sleep-folders-many"), Step::Swipe(-600)]);
    steps.extend([shot("sleep-folders-many-next"), hold(preview(0, 0))]);
    play(&mut app, steps);
    assert_eq!(
        Path::new(&app.shared.settings.sleep_picture),
        folder.join("0012.png")
    );
}

/// What a sleep would show, with the settings as `change` leaves them.
struct Sleeper {
    settings: AppSettings,
    own: PathBuf,
    next: PreparedSleepPicture,
    cache: PathBuf,
}

impl Sleeper {
    fn new(storage: &Storage) -> Sleeper {
        fs::create_dir_all(storage.path("kashkol/cache")).unwrap();
        Sleeper {
            settings: AppSettings::default(),
            own: storage.path("kashkol/settings"),
            next: PreparedSleepPicture::default(),
            cache: storage.path("kashkol/cache"),
        }
    }

    fn wish(&self) -> SleepPictureRequest {
        let cache = Some(self.cache.clone());
        let next = self.next.clone();
        SleepPictureRequest::new(&self.settings, Some(&self.own), cache, (100, 140), next)
    }

    fn shade(&self) -> Option<u8> {
        self.wish().take().map(|pixels| pixels[pixels.len() - 1])
    }
}

#[test]
fn sleep_takes_what_can_be_shown() {
    let storage = Storage::new("sleep");
    let folder = storage.path("kashkol/sleep");
    let mut sleeper = Sleeper::new(&storage);
    assert_eq!(sleeper.shade(), None, "an empty folder");
    picture(&folder.join("a.png"), 102);
    picture(&folder.join("b.png"), 204);
    // A setting from before: a name alone, in Kashkol's folder.
    sleeper.settings.sleep_picture = "b.png".to_owned();
    assert_eq!(sleeper.shade(), Some(204));
    // Made ready, then taken away: the next one that can be shown.
    sleeper.wish().prepare();
    fs::remove_file(folder.join("b.png")).unwrap();
    fs::write(folder.join("b.png"), b"\x89PNG broken").unwrap();
    assert_eq!(sleeper.shade(), Some(102), "broken");
    // Too large by the file's size, and by what it says it holds.
    let huge = fs::File::create(folder.join("b.png")).unwrap();
    huge.set_len(64 << 20).unwrap();
    assert_eq!(sleeper.shade(), Some(102), "huge");
    let mut gif = b"GIF89a".to_vec();
    gif.extend([0xff, 0x7f, 0xff, 0x7f, 0, 0, 0]);
    fs::write(folder.join("c.gif"), gif).unwrap();
    sleeper.settings.sleep_picture = "c.gif".to_owned();
    assert_eq!(sleeper.shade(), Some(102), "too many pixels");
    // Taken away after it was made ready.
    sleeper.settings.sleep_picture = "a.png".to_owned();
    picture(&folder.join("d.png"), 51);
    sleeper.wish().prepare();
    fs::remove_file(folder.join("a.png")).unwrap();
    assert_eq!(sleeper.shade(), Some(51), "gone");
    // The storage is away, as over USB: what was made ready is shown.
    sleeper.wish().prepare();
    let away = storage.path("away");
    fs::rename(storage.path("kashkol"), &away).unwrap();
    assert_eq!(sleeper.shade(), Some(51), "storage away");
    fs::rename(&away, storage.path("kashkol")).unwrap();
    // The folder is gone, the storage is not: nothing old is shown.
    sleeper.wish().prepare();
    fs::remove_dir_all(&folder).unwrap();
    assert_eq!(sleeper.shade(), None, "no folder");
}

#[test]
fn a_different_picture_is_never_the_last_one() {
    let storage = Storage::new("random");
    let folder = storage.path("kashkol/sleep");
    for (name, shade) in [("a", 51), ("b", 102), ("c", 204)] {
        picture(&folder.join(format!("{name}.png")), shade);
    }
    let mut sleeper = Sleeper::new(&storage);
    sleeper.settings.change_picture_each_time = true;
    let mut last = 0;
    let mut seen = std::collections::BTreeSet::new();
    for turn in 0..60 {
        // Ready before, or made on the way to sleep.
        if turn % 2 == 0 {
            sleeper.wish().prepare();
        }
        let shade = sleeper.shade().unwrap();
        assert_ne!(shade, last);
        seen.insert(shade);
        last = shade;
    }
    assert_eq!(seen.len(), 3);
}

/// Every file with its size and time.
fn state(folder: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let meta = entry.metadata().unwrap();
        found.push((entry.path(), meta.len(), meta.modified().unwrap()));
        if meta.is_dir() {
            found.extend(state(&entry.path()));
        }
    }
    found.sort();
    found
}

#[test]
fn koreader_folders_are_found_and_nothing_of_it_is_written() {
    let storage = Storage::new("koreader");
    let koreader = storage.path("koreader");
    picture(&koreader.join("data/random/one.png"), 51);
    picture(&koreader.join("data/cover/two.png"), 102);
    picture(&koreader.join("screensaver/three.png"), 204);
    let lua = format!(
        "return {{\n    [\"screensaver_dir\"] = \"{0}/data/random\",\n    \
         [\"screensaver_document_cover\"] = \"{0}/data/cover/two.png\",\n    \
         [\"screensaver_type\"] = \"random_image\",\n}}\n",
        koreader.display()
    );
    fs::write(koreader.join("settings.reader.lua"), lua).unwrap();
    let before = state(&koreader);
    let found = sleep_pictures::koreader_folders(&koreader);
    let wanted = ["data/random", "data/cover", "screensaver"].map(|f| koreader.join(f));
    assert_eq!(found, wanted);

    let mut app = storage.app();
    let mut steps = to_chooser();
    // Kashkol's, then KOReader's three: the one it showed at random first.
    steps.extend([
        shot("sleep-folders-koreader"),
        tap(row(1)),
        hold(preview(0, 0)),
        Step::Sleep,
        Step::Wake,
    ]);
    play(&mut app, steps);
    assert_eq!(
        Path::new(&app.shared.settings.sleep_picture),
        koreader.join("data/random/one.png")
    );
    assert_eq!(state(&koreader), before, "KOReader's folder was written");

    // A folder that is gone is not offered, settings that are no Lua harm none.
    fs::remove_dir_all(koreader.join("data/random")).unwrap();
    assert_eq!(sleep_pictures::koreader_folders(&koreader).len(), 2);
    fs::write(koreader.join("settings.reader.lua"), "os.exit()").unwrap();
    assert_eq!(
        sleep_pictures::koreader_folders(&koreader),
        [koreader.join("screensaver")]
    );
}

#[test]
fn every_kind_is_listed_and_read_in_the_order_of_the_names() {
    let storage = Storage::new("kinds");
    let folder = storage.path("kashkol/sleep");
    picture(&folder.join("B.png"), 51);
    // A 2 x 2 picture in each of the other forms.
    let mut bmp = b"BM".to_vec();
    for value in [70u32, 0, 54, 40, 2, 2] {
        bmp.extend(value.to_le_bytes());
    }
    bmp.extend([1, 0, 24, 0]);
    bmp.extend([0; 24]);
    bmp.extend([102; 16]);
    fs::write(folder.join("a.BMP"), bmp).unwrap();
    let gif = b"GIF89a\x02\0\x02\0\x80\0\0\x33\x33\x33\0\0\0\
        ,\0\0\0\0\x02\0\x02\0\0\x02\x02\x04\x0a\0;";
    fs::write(folder.join("c.gif"), gif).unwrap();
    let webp = b"RIFF\x1a\0\0\0WEBPVP8L\x0d\0\0\0\x2f\0\0\0\x10\x07\x10\x11\x11\x88\x88\xfe\x07\0";
    fs::write(folder.join("e.webp"), webp).unwrap();
    for skipped in ["._a.png", ".hidden.png", "notes.txt", "d.svg"] {
        fs::write(folder.join(skipped), b"x").unwrap();
    }
    let found = sleep_pictures::list(&folder).unwrap().pictures;
    let names: Vec<_> = found.iter().filter_map(|p| p.file_name()).collect();
    assert_eq!(names, ["a.BMP", "B.png", "c.gif", "e.webp"]);
    for path in found {
        let grey = sleep_pictures::decode(&path, 100, 140);
        assert!(grey.is_ok(), "{path:?}: {:?}", grey.err());
    }
}

#[test]
fn what_was_made_is_kept_and_not_made_again() {
    let storage = Storage::new("kept");
    let folder = storage.path("kashkol/sleep");
    picture(&folder.join("a.png"), 102);
    let mut sleeper = Sleeper::new(&storage);
    sleeper.wish().prepare();
    // A new start of the app, and the file cannot be read: the copy on disk.
    sleeper.next = PreparedSleepPicture::default();
    let mode = |m| {
        fs::set_permissions(folder.join("a.png"), fs::Permissions::from_mode(m)).unwrap();
    };
    mode(0);
    assert_eq!(sleeper.shade(), Some(102), "decoded again");
    mode(0o644);
    // The same file name with another picture in it.
    picture(&folder.join("a.png"), 204);
    assert_eq!(sleeper.shade(), Some(204), "an old copy");

    let cache = storage.path("kashkol/cache");
    let previews = Previews::new(Some(&cache), (20, 30));
    let file = folder.join("a.png");
    assert!(previews.kept(&file).is_none());
    let made = previews.get(&file);
    assert_eq!(previews.kept(&file), Some(made));
    fs::write(folder.join("torn.jpg"), b"torn").unwrap();
    let torn = previews.get(&folder.join("torn.jpg"));
    assert_eq!(previews.kept(&folder.join("torn.jpg")), Some(torn));
    for n in 0..320 {
        fs::write(cache.join(format!("sleep-previews/old{n}")), b"x").unwrap();
    }
    previews.trim();
    let left = fs::read_dir(cache.join("sleep-previews")).unwrap().count();
    assert_eq!(left, 300);
}

/// Times to tell, not to check: run with `--ignored --nocapture`.
#[test]
#[ignore = "only prints times"]
fn how_long_it_takes() {
    let storage = Storage::new("times");
    let folder = storage.path("kashkol/sleep");
    let mut big = Canvas::new(2448, 3264);
    for (at, pixel) in big.pixels.iter_mut().enumerate() {
        *pixel = (at / 7 % 251) as u8;
    }
    fs::create_dir_all(&folder).unwrap();
    kashkol::device::desktop::write_png(&folder.join("big.png"), &big).unwrap();
    for n in 0..1000 {
        fs::write(folder.join(format!("{n}.jpg")), b"x").unwrap();
    }
    let mut sleeper = Sleeper::new(&storage);
    sleeper.settings.sleep_picture = "big.png".to_owned();
    let wish = || {
        let cache = Some(sleeper.cache.clone());
        let next = sleeper.next.clone();
        let own = Some(sleeper.own.as_path());
        SleepPictureRequest::new(&sleeper.settings, own, cache, (1072, 1448), next)
    };
    let timed = |what: &str, act: &mut dyn FnMut()| {
        let start = Instant::now();
        act();
        println!("{what}: {:?}", start.elapsed());
    };
    timed("names of 1001 files", &mut || {
        sleep_pictures::list(&folder).unwrap();
    });
    timed("8 MP to the screen, once", &mut || wish().prepare());
    timed("going to sleep", &mut || {
        wish().take().unwrap();
    });
    let previews = Previews::new(Some(&sleeper.cache), (206, 275));
    timed("a preview, first time", &mut || {
        previews.get(&folder.join("big.png")).unwrap();
    });
    timed("a preview, kept", &mut || {
        previews.get(&folder.join("big.png")).unwrap();
    });
}

#[test]
fn a_transparent_picture_is_looked_at_over_light_checks() {
    let storage = Storage::new("clear");
    let drawn = Path::new(env!("CARGO_MANIFEST_DIR")).join("pictures/sleep");
    for name in ["cup", "frame", "lantern", "melon", "moon"] {
        let file = format!("kashkol-{name}.png");
        fs::copy(drawn.join(&file), storage.path("kashkol/sleep").join(&file)).unwrap();
    }
    let mut app = storage.app();
    let mut steps = to_chooser();
    steps.extend([tap(row(0)), shot("sleep-clear-previews")]);
    // The frame in full: its middle is checks of two greys.
    steps.extend([
        tap(preview(0, 0)),
        shot("sleep-clear-full"),
        does(|screen| {
            let checks = [screen.pixel(530, 700), screen.pixel(583, 700)];
            assert!(checks == [255, 221] || checks == [221, 255], "{checks:?}");
        }),
        Step::Tap(500, 700),
    ]);
    play(&mut app, steps);
}
