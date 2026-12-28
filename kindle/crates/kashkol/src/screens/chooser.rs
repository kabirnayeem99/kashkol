//! The chooser of sleep pictures: folders and pictures of the storage, a
//! picture held to sleep on it, tapped to see it as it will look. Previews are
//! made one after the other on a thread of their own, for what is in view.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use reading_data::SleepScreen;
use ui::canvas::{BLACK, PALE, WHITE};
use ui::draw::Retained;
use ui::icons::{self, Icon};
use ui::widgets::{Kind, Node, Row, ScreenSize};

use crate::canvas::{Canvas, Rect};
use crate::layout::ScreenMetrics;
use crate::picture::Failure;
use crate::screens::nodes::{self, Build};
use crate::screens::{Context, Refresh, Screen, ScreenRequest, Shared};
use crate::sleep_pictures::{self, Preview, Previews};

const HEAD: i32 = 112;
const FOOT: i32 = 1340;
const FOLDER_ROW: i32 = 110;
const PICTURE_ROW: i32 = 340;
const ACROSS: usize = 4;
/// A preview's size, and the corner of the first.
const PREVIEW: (i32, i32) = (206, 275);
const LEFT: i32 = 60;
const STEP: i32 = 248;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Back,
    /// A row of the places, or a folder of the listing.
    Folder(usize),
    Picture(usize),
}

/// Previews another thread made, and whether it has more to make.
struct Previewed {
    stop: Arc<AtomicBool>,
    made: Vec<(PathBuf, Preview)>,
    done: bool,
}

/// What is looked at.
enum At {
    /// Where pictures may be, by name.
    StartFolders(Vec<(String, PathBuf)>),
    Folder(PathBuf),
}

struct Chooser {
    at: At,
    folders: Vec<PathBuf>,
    pictures: Vec<PathBuf>,
    /// The folder cannot be read.
    gone: bool,
    /// The first row in view.
    top: usize,
    chosen: Option<PathBuf>,
    /// What a hold did, said at the foot.
    said: Option<&'static str>,
    previews: Vec<(PathBuf, Preview)>,
    /// Set to stop the thread that is making previews.
    making: Option<Arc<AtomicBool>>,
    /// Where the previews that just came are, to show no more than them.
    fresh: Vec<Rect>,
    screen: Retained,
    taps: Vec<(ui::canvas::Rect, Item)>,
}

fn start_folders(shared: &Shared) -> Vec<(String, PathBuf)> {
    let mut list = Vec::new();
    if let Some(own) = sleep_pictures::own_folder(shared.sources.settings.as_deref()) {
        list.push(("Kashkol's pictures".to_owned(), own));
    }
    if let Some(koreader) = &shared.koreader {
        for folder in sleep_pictures::koreader_folders(koreader) {
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            list.push((format!("KOReader: {name}"), folder));
        }
    }
    if let Some(storage) = storage(shared) {
        list.push(("Whole storage".to_owned(), storage));
    }
    list
}

/// The top of what can be looked through.
fn storage(shared: &Shared) -> Option<PathBuf> {
    let koreader = shared.koreader.as_deref().and_then(Path::parent);
    let own = || shared.sources.settings.as_deref()?.parent()?.parent();
    koreader.or_else(own).map(Path::to_owned)
}

/// Opens where the present picture is, else at the list of places.
pub(super) fn open(context: &mut Context) -> Box<dyn Screen> {
    let shared = &*context.shared;
    let own = sleep_pictures::own_folder(shared.sources.settings.as_deref());
    let setting = &shared.settings.sleep_picture;
    let (picture, folder) = sleep_pictures::chosen(setting, own.as_deref());
    let picture = picture.filter(|p| p.is_file());
    let mut screen = Chooser {
        at: At::StartFolders(Vec::new()),
        folders: Vec::new(),
        pictures: Vec::new(),
        gone: false,
        top: 0,
        chosen: picture.clone(),
        said: None,
        previews: Vec::new(),
        making: None,
        fresh: Vec::new(),
        screen: Retained::default(),
        taps: Vec::new(),
    };
    match folder.filter(|_| picture.is_some()) {
        Some(folder) => screen.enter(folder),
        None => screen.at = At::StartFolders(start_folders(shared)),
    }
    Box::new(screen)
}

impl Chooser {
    fn enter(&mut self, folder: PathBuf) {
        let found = sleep_pictures::list(&folder);
        self.gone = found.is_none();
        let found = found.unwrap_or_default();
        (self.folders, self.pictures) = (found.folders, found.pictures);
        self.at = At::Folder(folder);
        self.top = 0;
        self.stop();
        self.previews = Vec::new();
    }

    /// A touch comes before any preview.
    fn stop(&mut self) {
        if let Some(stop) = self.making.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.fresh.clear();
    }

    fn leave(&mut self, shared: &Shared) -> ScreenRequest {
        let At::Folder(folder) = &self.at else {
            return ScreenRequest::Back;
        };
        let top = storage(shared);
        match folder.parent() {
            Some(parent) if Some(folder) != top.as_ref() && top.is_some() => {
                let parent = parent.to_owned();
                self.enter(parent);
            }
            _ => {
                self.at = At::StartFolders(start_folders(shared));
                (self.folders, self.pictures) = (Vec::new(), Vec::new());
                self.stop();
                self.previews = Vec::new();
                self.top = 0;
            }
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    fn folder_rows(&self) -> usize {
        match &self.at {
            At::StartFolders(places) => places.len(),
            At::Folder(_) => self.folders.len(),
        }
    }

    fn rows(&self) -> usize {
        self.folder_rows() + self.pictures.len().div_ceil(ACROSS)
    }

    /// The rows in view from `top`, each with its place down the screen.
    fn in_view(&self, top: usize) -> Vec<(usize, i32)> {
        let mut y = HEAD;
        (top..self.rows())
            .map_while(|row| {
                let high = if row < self.folder_rows() {
                    FOLDER_ROW
                } else {
                    PICTURE_ROW
                };
                let at = (row, y);
                y += high;
                (y <= FOOT).then_some(at)
            })
            .collect()
    }

    /// The pictures in view, with their corners.
    fn shown(&self) -> Vec<(usize, i32, i32)> {
        self.pictures_from(self.top)
    }

    fn pictures_from(&self, top: usize) -> Vec<(usize, i32, i32)> {
        let folders = self.folder_rows();
        self.in_view(top)
            .into_iter()
            .filter(|&(row, _)| row >= folders)
            .flat_map(|(row, y)| {
                let first = (row - folders) * ACROSS;
                let last = (first + ACROSS).min(self.pictures.len());
                (first..last).map(move |i| (i, LEFT + STEP * (i - first) as i32, y + 8))
            })
            .collect()
    }

    fn title(&self) -> String {
        match &self.at {
            At::StartFolders(_) => "Choose a picture".to_owned(),
            At::Folder(folder) => {
                let name = folder.file_name().unwrap_or(folder.as_os_str());
                name.to_string_lossy().into_owned()
            }
        }
    }

    fn build(&self, metrics: ScreenMetrics) -> Build<Item> {
        let shape = metrics.screen;
        let mut b: Build<Item> =
            Build::new(ScreenSize::new(shape.width, shape.height, shape.dpi), 0);
        let white = ui::canvas::Rect::new(0, 0, shape.width, shape.height);
        b.nodes.push(Node::new(white, Kind::Fill(WHITE)));
        let back = b.area(12, 0, 120, 110);
        let arrow = Kind::Icon(Icon(&icons::PREVP), b.screen.s(64));
        b.nodes.push(Node::new(back, arrow));
        b.taps.push((back, Item::Back));
        // Room for the count of a long folder.
        let wide = if self.rows() > 3 { 600 } else { 900 };
        b.text(&self.title(), (118, 10, wide, 90), 48, true, false);
        let folders = self.folder_rows();
        for (row, y) in self.in_view(self.top) {
            if row >= folders {
                continue;
            }
            let name = match &self.at {
                At::StartFolders(places) => places[row].0.clone(),
                At::Folder(_) => {
                    let name = self.folders[row].file_name().unwrap_or_default();
                    name.to_string_lossy().into_owned()
                }
            };
            let mut line = Row::new(&name);
            line.icon = Some(Icon(&icons::FOLDER));
            line.one_line = true;
            line.chevron = true;
            let area = b.area(50, y, 972, FOLDER_ROW);
            b.nodes.push(Node::new(area, Kind::Row(line)));
            b.taps.push((area, Item::Folder(row)));
        }
        for (i, x, y) in self.shown() {
            let path = &self.pictures[i];
            let chosen = self.chosen.as_ref() == Some(path);
            // The mark is a thick edge round the chosen one.
            let edge = if chosen { 12 } else { 3 };
            let ink = if chosen { BLACK } else { PALE };
            b.fill(
                x - edge,
                y - edge,
                PREVIEW.0 + 2 * edge,
                PREVIEW.1 + 2 * edge,
                ink,
            );
            b.fill(x, y, PREVIEW.0, PREVIEW.1, WHITE);
            let made = self.previews.iter().find(|p| p.0 == *path);
            let note = match made {
                Some((_, Err(Failure::TooLarge))) => Some("Too large"),
                Some((_, Err(_))) => Some("Damaged"),
                _ => None,
            };
            if let Some(note) = note {
                b.text(note, (x, y + 110, PREVIEW.0, 50), 32, false, true);
            }
            let name = sleep_pictures::shown_name(path);
            b.text(
                &name,
                (x - 8, y + PREVIEW.1 + 12, PREVIEW.0 + 16, 44),
                28,
                false,
                true,
            );
            let area = b.area(x - 12, y - 8, STEP - 8, PICTURE_ROW - 12);
            b.taps.push((area, Item::Picture(i)));
        }
        if self.rows() == 0 {
            let words = if self.gone {
                "This folder cannot be read."
            } else {
                "No pictures or folders here."
            };
            b.text(words, (60, 420, 952, 60), 40, false, true);
        }
        // More above or below.
        let last = self.in_view(self.top).last().map_or(0, |r| r.0 + 1);
        let shown = self.shown();
        if let (Some(first), Some(end)) = (shown.first(), shown.last())
            && (self.top > 0 || last < self.rows())
        {
            let words = format!("{}–{} of {}", first.0 + 1, end.0 + 1, self.pictures.len());
            b.text(&words, (730, 34, 300, 44), 28, false, true);
        }
        b.fill(0, FOOT + 8, 1072, 3, PALE);
        let words = self
            .said
            .unwrap_or("Hold a picture to use it as the sleep screen");
        b.text(words, (40, FOOT + 34, 992, 50), 32, false, true);
        b
    }

    fn render(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let previews = previews(context);
        // What was made before is read at once, so that a folder seen before
        // is there with its names.
        let missing: Vec<(PathBuf, Preview)> = self
            .shown()
            .iter()
            .map(|s| &self.pictures[s.0])
            .filter(|path| self.previews.iter().all(|p| p.0 != **path))
            .filter_map(|path| Some((path.clone(), previews.kept(path)?)))
            .collect();
        self.previews.extend(missing);
        let built = self.build(context.metrics);
        self.taps = built.taps;
        let screen = built.screen;
        // The previews are drawn over the nodes: all is painted again.
        self.screen.forget();
        nodes::render(&mut self.screen, canvas, context.fonts, screen, built.nodes);
        let size = (screen.s(PREVIEW.0) as usize, screen.s(PREVIEW.1) as usize);
        for (i, x, y) in self.shown() {
            let made = self.previews.iter().find(|p| p.0 == self.pictures[i]);
            if let Some((_, Ok(pixels))) = made
                && pixels.len() == size.0 * size.1
            {
                canvas.image(screen.s(x), screen.s(y), size.0 as u32, pixels);
            }
        }
        self.ask(context, previews);
        vec![context.whole()]
    }

    /// Has the missing previews of the rows in view made, a row at a time,
    /// and after them, with nothing else to do, those of the next screenful.
    fn ask(&mut self, context: &Context, previews: Previews) {
        let shown = self.shown();
        let past = self.in_view(self.top).last().map_or(0, |r| r.0 + 1);
        let next = self.pictures_from(past);
        let wanted: Vec<&PathBuf> = shown
            .iter()
            .chain(&next)
            .map(|s| &self.pictures[s.0])
            .collect();
        self.previews.retain(|p| wanted.contains(&&p.0));
        if self.making.is_some() || !context.shared.post.is_set() {
            return;
        }
        let missing: Vec<PathBuf> = wanted
            .into_iter()
            .filter(|path| self.previews.iter().all(|p| p.0 != **path))
            .cloned()
            .collect();
        if missing.is_empty() {
            return;
        }
        let post = context.shared.post.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let made = thread::Builder::new().spawn(move || {
            let rows = missing.chunks(ACROSS);
            let count = rows.len();
            for (at, row) in rows.enumerate() {
                let made = row
                    .iter()
                    .take_while(|_| !stopped.load(Ordering::Relaxed))
                    .map(|path| (path.clone(), previews.get(path)))
                    .collect();
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                post.send(Previewed {
                    stop: stopped.clone(),
                    made,
                    done: at + 1 == count,
                });
            }
            previews.trim();
        });
        if made.is_ok() {
            self.making = Some(stop);
        }
    }

    fn item(&self, x: i32, y: i32) -> Option<Item> {
        let found = self.taps.iter().rev().find(|(area, _)| area.contains(x, y));
        found.map(|t| t.1)
    }
}

fn previews(context: &Context) -> Previews {
    let side = |v| context.metrics.scale(v).max(1) as usize;
    let size = (side(PREVIEW.0), side(PREVIEW.1));
    Previews::new(context.shared.sources.cache.as_deref(), size)
}

/// Sleeps on `picture` from now on, and makes it ready, from the screenful
/// already made if there is one. The words to say.
fn sleep_on(picture: &Path, pixels: Option<Vec<u8>>, context: &mut Context) -> &'static str {
    let Some(name) = picture.to_str() else {
        return "This name cannot be saved. Rename the file.";
    };
    if !picture.is_file() {
        return "This picture is no longer there.";
    }
    let shared = &mut *context.shared;
    name.clone_into(&mut shared.settings.sleep_picture);
    shared.settings.sleep_screen = SleepScreen::Pictures;
    shared.save_settings();
    let shape = context.metrics.screen;
    if let Some(pixels) = pixels {
        shared
            .sleep_request(shape.width, shape.height)
            .hand(picture.to_owned(), pixels);
    }
    shared.prepare_sleep(shape.width, shape.height);
    "Sleep screen set"
}

impl Screen for Chooser {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        // Chosen on the full screen.
        let setting = &context.shared.settings.sleep_picture;
        if self.chosen.as_deref() != Some(Path::new(setting))
            && Path::new(setting).is_file()
            && context.shared.settings.sleep_screen == SleepScreen::Pictures
        {
            self.chosen = Some(PathBuf::from(setting));
            self.said = Some("Sleep screen set");
        }
        self.fresh.clear();
        self.render(canvas, context);
    }

    fn update(&mut self, canvas: &mut Canvas, context: &mut Context) -> Vec<Rect> {
        let fresh = std::mem::take(&mut self.fresh);
        let all = self.render(canvas, context);
        // All was painted as before but for the previews that came.
        if fresh.is_empty() { all } else { fresh }
    }

    fn tap(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.stop();
        match self.item(x, y) {
            Some(Item::Back) => self.leave(context.shared),
            Some(Item::Folder(i)) => {
                let folder = match &self.at {
                    At::StartFolders(places) => places.get(i).map(|p| p.1.clone()),
                    At::Folder(_) => self.folders.get(i).cloned(),
                };
                let Some(folder) = folder else {
                    return ScreenRequest::Nothing;
                };
                self.said = None;
                self.enter(folder);
                ScreenRequest::Update(Refresh::Partial)
            }
            Some(Item::Picture(i)) => match self.pictures.get(i) {
                Some(path) if path.is_file() => {
                    ScreenRequest::Push(Box::new(Full::new(path.clone())))
                }
                // Taken away while the chooser was open.
                Some(_) => {
                    if let At::Folder(folder) = &self.at {
                        let (folder, top) = (folder.clone(), self.top);
                        self.enter(folder);
                        self.top = top.min(self.rows().saturating_sub(1));
                    }
                    self.said = Some("This picture is no longer there.");
                    ScreenRequest::Update(Refresh::Partial)
                }
                None => ScreenRequest::Nothing,
            },
            None => ScreenRequest::Nothing,
        }
    }

    fn hold(&mut self, x: i32, y: i32, context: &mut Context) -> ScreenRequest {
        self.stop();
        let Some(Item::Picture(i)) = self.item(x, y) else {
            return ScreenRequest::Nothing;
        };
        let Some(path) = self.pictures.get(i).cloned() else {
            return ScreenRequest::Nothing;
        };
        // One that is known to show nothing is not chosen.
        let unshown = |p: &(PathBuf, Preview)| p.0 == path && p.1.is_err();
        if self.previews.iter().any(unshown) {
            self.said = Some("This picture cannot be shown.");
            return ScreenRequest::Update(Refresh::Partial);
        }
        self.said = Some(sleep_on(&path, None, context));
        if context.shared.settings.sleep_picture == path.to_string_lossy() {
            self.chosen = Some(path);
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    fn swipe(&mut self, dy: i32, _: &mut Context) -> ScreenRequest {
        self.stop();
        // By the rows in view, whole ones.
        let top = if dy < 0 {
            match self.in_view(self.top).last() {
                Some(&(last, _)) if last + 1 < self.rows() => last + 1,
                _ => self.top,
            }
        } else {
            let mut top = self.top;
            while top > 0 && self.in_view(top - 1).iter().any(|r| r.0 + 1 >= self.top) {
                top -= 1;
            }
            top
        };
        if top == self.top {
            return ScreenRequest::Nothing;
        }
        self.top = top;
        self.said = None;
        ScreenRequest::Update(Refresh::Partial)
    }

    fn event(&mut self, event: &dyn Any, context: &mut Context) -> ScreenRequest {
        let Some(Previewed { stop, made, done }) = event.downcast_ref() else {
            return ScreenRequest::Nothing;
        };
        // From a thread that was stopped.
        if !self.making.as_ref().is_some_and(|m| Arc::ptr_eq(m, stop)) {
            return ScreenRequest::Nothing;
        }
        self.previews.extend(made.iter().cloned());
        if *done {
            self.making = None;
        }
        let at = |v| context.metrics.scale(v);
        self.fresh = self
            .shown()
            .into_iter()
            .filter(|s| made.iter().any(|m| m.0 == self.pictures[s.0]))
            .map(|(_, x, y)| Rect::new(at(x), at(y), at(PREVIEW.0), at(PREVIEW.1)))
            .collect();
        if self.fresh.is_empty() {
            // The next screenful, which shows nothing yet.
            if *done {
                self.ask(context, previews(context));
            }
            return ScreenRequest::Nothing;
        }
        ScreenRequest::Update(Refresh::Partial)
    }

    fn free_memory(&mut self) {
        self.stop();
        self.screen.forget();
        self.previews = Vec::new();
    }
}

/// One picture as the sleep screen will show it.
struct Full {
    path: PathBuf,
    pixels: Option<Result<Vec<u8>, Failure>>,
    asked: bool,
}

struct Shown(PathBuf, Result<Vec<u8>, Failure>);

impl Full {
    fn new(path: PathBuf) -> Full {
        Full {
            path,
            pixels: None,
            asked: false,
        }
    }
}

impl Screen for Full {
    fn draw(&mut self, canvas: &mut Canvas, context: &mut Context) {
        let size = (canvas.width as usize, canvas.height as usize);
        match &self.pixels {
            Some(Ok(pixels)) if pixels.len() % (size.0 * size.1) == 0 => {
                canvas.pixels = sleep_pictures::on_ground(pixels.clone(), size.0, size.1);
                return;
            }
            _ => {}
        }
        let words = match self.pixels {
            Some(Err(Failure::TooLarge)) => "This picture is too large.",
            Some(_) => "This picture cannot be shown.",
            None => "Opening…",
        };
        let shape = context.metrics.screen;
        let mut b: Build<()> = Build::new(ScreenSize::new(shape.width, shape.height, shape.dpi), 0);
        b.text(words, (60, 660, 952, 60), 40, false, true);
        canvas.clear();
        let screen = b.screen;
        nodes::render(
            &mut Retained::default(),
            canvas,
            context.fonts,
            screen,
            b.nodes,
        );
        if !std::mem::replace(&mut self.asked, true) {
            let (path, post) = (self.path.clone(), context.shared.post.clone());
            let whole = context.shared.settings.show_whole_picture;
            // Without a thread the words stay until a tap.
            let _ = thread::Builder::new().spawn(move || {
                let made = sleep_pictures::decode(&path, size.0, size.1)
                    .map(|s| sleep_pictures::screen(&s, size.0, size.1, whole));
                post.send(Shown(path, made));
            });
        }
    }

    fn tap(&mut self, _: i32, _: i32, _: &mut Context) -> ScreenRequest {
        ScreenRequest::Back
    }

    fn hold(&mut self, _: i32, _: i32, context: &mut Context) -> ScreenRequest {
        if let Some(Ok(pixels)) = &self.pixels {
            sleep_on(&self.path, Some(pixels.clone()), context);
        }
        ScreenRequest::Back
    }

    fn event(&mut self, event: &dyn Any, _: &mut Context) -> ScreenRequest {
        match event.downcast_ref::<Shown>() {
            Some(Shown(path, made)) if *path == self.path => {
                self.pixels = Some(made.clone());
                ScreenRequest::Redraw(Refresh::Full)
            }
            _ => ScreenRequest::Nothing,
        }
    }
}
