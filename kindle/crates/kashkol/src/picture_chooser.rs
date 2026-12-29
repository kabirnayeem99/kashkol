//! What the chooser of sleep pictures looks through and what it does there:
//! where pictures may be, the folder in view, previews made on a thread of
//! their own, and sleeping on a picture.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use reading_data::SleepScreen;

use crate::device::events::Post;
use crate::picture::Failure;
use crate::screens::{Context, Shared};
use crate::sleep_pictures::{self, Preview, Previews};

/// The words said when a picture has become the sleep screen.
pub const SET: &str = "Sleep screen set";

/// What is looked at.
enum At {
    /// Where pictures may be, by name.
    StartFolders(Vec<(String, PathBuf)>),
    Folder(PathBuf),
}

/// The list of places, or one folder of the storage.
pub struct Listing {
    at: At,
    folders: Vec<PathBuf>,
    pub pictures: Vec<PathBuf>,
    /// The folder cannot be read.
    pub gone: bool,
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

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl Listing {
    pub fn places(shared: &Shared) -> Listing {
        Listing {
            at: At::StartFolders(start_folders(shared)),
            folders: Vec::new(),
            pictures: Vec::new(),
            gone: false,
        }
    }

    pub fn folder(folder: PathBuf) -> Listing {
        let found = sleep_pictures::list(&folder);
        let gone = found.is_none();
        let found = found.unwrap_or_default();
        Listing {
            at: At::Folder(folder),
            folders: found.folders,
            pictures: found.pictures,
            gone,
        }
    }

    /// Where the present picture is, else the list of places; and the picture.
    pub fn present(shared: &Shared) -> (Listing, Option<PathBuf>) {
        let own = sleep_pictures::own_folder(shared.sources.settings.as_deref());
        let setting = &shared.settings.sleep_picture;
        let (picture, folder) = sleep_pictures::chosen(setting, own.as_deref());
        let picture = picture.filter(|p| p.is_file());
        let listing = match folder.filter(|_| picture.is_some()) {
            Some(folder) => Listing::folder(folder),
            None => Listing::places(shared),
        };
        (listing, picture)
    }

    /// The folder above, or the places above the storage. Nothing when the
    /// places are in view already.
    pub fn above(&self, shared: &Shared) -> Option<Listing> {
        let At::Folder(folder) = &self.at else {
            return None;
        };
        let top = storage(shared);
        Some(match folder.parent() {
            Some(parent) if Some(folder) != top.as_ref() && top.is_some() => {
                Listing::folder(parent.to_owned())
            }
            _ => Listing::places(shared),
        })
    }

    /// The same folder, read again.
    pub fn again(&self) -> Option<Listing> {
        match &self.at {
            At::Folder(folder) => Some(Listing::folder(folder.clone())),
            At::StartFolders(_) => None,
        }
    }

    pub fn title(&self) -> String {
        match &self.at {
            At::StartFolders(_) => "Choose a picture".to_owned(),
            At::Folder(folder) => name_of(folder),
        }
    }

    /// How many places or folders there are to open.
    pub fn folders(&self) -> usize {
        match &self.at {
            At::StartFolders(places) => places.len(),
            At::Folder(_) => self.folders.len(),
        }
    }

    pub fn folder_name(&self, i: usize) -> String {
        match &self.at {
            At::StartFolders(places) => places[i].0.clone(),
            At::Folder(_) => name_of(&self.folders[i]),
        }
    }

    pub fn open(&self, i: usize) -> Option<Listing> {
        let folder = match &self.at {
            At::StartFolders(places) => places.get(i).map(|p| &p.1),
            At::Folder(_) => self.folders.get(i),
        };
        folder.map(|f| Listing::folder(f.clone()))
    }
}

/// Previews another thread made, and whether it has more to make.
pub struct Previewed {
    stop: Arc<AtomicBool>,
    made: Vec<(PathBuf, Preview)>,
    done: bool,
}

/// The previews in hand, and the thread making more.
#[derive(Default)]
pub struct Maker {
    previews: Vec<(PathBuf, Preview)>,
    /// Set to stop the thread.
    making: Option<Arc<AtomicBool>>,
}

impl Maker {
    pub fn get(&self, path: &Path) -> Option<&Preview> {
        self.previews.iter().find(|p| p.0 == path).map(|p| &p.1)
    }

    /// A touch comes before any preview.
    pub fn stop(&mut self) {
        if let Some(stop) = self.making.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn forget(&mut self) {
        self.stop();
        self.previews = Vec::new();
    }

    /// Takes what was made before of `shown`, which is there at once.
    pub fn take_kept<'a>(&mut self, shown: impl Iterator<Item = &'a PathBuf>, from: &Previews) {
        let missing: Vec<(PathBuf, Preview)> = shown
            .filter(|path| self.get(path).is_none())
            .filter_map(|path| Some((path.clone(), from.kept(path)?)))
            .collect();
        self.previews.extend(missing);
    }

    /// Has the missing ones of `wanted` made, `together` at a time, and drops
    /// the rest.
    pub fn ask(&mut self, wanted: &[&PathBuf], together: usize, previews: Previews, post: &Post) {
        self.previews.retain(|p| wanted.contains(&&p.0));
        if self.making.is_some() || !post.is_set() {
            return;
        }
        let missing: Vec<PathBuf> = wanted
            .iter()
            .filter(|path| self.get(path).is_none())
            .map(|path| (*path).clone())
            .collect();
        if missing.is_empty() {
            return;
        }
        let post = post.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let made = thread::Builder::new().spawn(move || {
            let groups = missing.chunks(together);
            let count = groups.len();
            for (at, group) in groups.enumerate() {
                let made = group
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

    /// Takes what the thread made: the paths that came, and whether it has
    /// ended. Nothing from a thread that was stopped.
    pub fn receive<'a>(&mut self, came: &'a Previewed) -> Option<(Vec<&'a PathBuf>, bool)> {
        if !self
            .making
            .as_ref()
            .is_some_and(|m| Arc::ptr_eq(m, &came.stop))
        {
            return None;
        }
        self.previews.extend(came.made.iter().cloned());
        if came.done {
            self.making = None;
        }
        Some((came.made.iter().map(|m| &m.0).collect(), came.done))
    }
}

/// One picture at the screen's size, made on a thread of its own.
pub struct Decoded(pub PathBuf, pub Result<Vec<u8>, Failure>);

/// Has `path` made as the sleep screen will show it, `size` pixels.
pub fn decode(path: &Path, size: (usize, usize), context: &Context) {
    let (path, post) = (path.to_owned(), context.shared.post.clone());
    let whole = context.shared.settings.show_whole_picture;
    // Without a thread the words stay until a tap.
    let _ = thread::Builder::new().spawn(move || {
        let made = sleep_pictures::decode(&path, size.0, size.1)
            .map(|s| sleep_pictures::screen(&s, size.0, size.1, whole));
        post.send(Decoded(path, made));
    });
}

/// Sleeps on `picture` from now on, and makes it ready, from the screenful
/// already made if there is one. The words to say.
pub fn sleep_on(picture: &Path, pixels: Option<Vec<u8>>, context: &mut Context) -> &'static str {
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
    SET
}

/// The picture another screen has chosen, if it is not `known`.
pub fn newly_chosen(known: Option<&Path>, shared: &Shared) -> Option<PathBuf> {
    let setting = Path::new(&shared.settings.sleep_picture);
    let new = known != Some(setting)
        && setting.is_file()
        && shared.settings.sleep_screen == SleepScreen::Pictures;
    new.then(|| setting.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_is_not_there_is_said_to_be_gone() {
        let root = std::env::temp_dir().join(format!("kashkol-chooser-{}", std::process::id()));
        std::fs::create_dir_all(root.join("inside")).unwrap();
        let listing = Listing::folder(root.clone());
        assert!(!listing.gone);
        assert_eq!(listing.folders(), 1);
        assert_eq!(listing.folder_name(0), "inside");
        assert!(listing.open(0).is_some_and(|l| !l.gone));
        assert!(listing.open(1).is_none());
        std::fs::remove_dir_all(&root).unwrap();
        assert!(listing.again().is_some_and(|l| l.gone));
    }
}
