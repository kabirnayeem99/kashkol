//! The pictures a Kindle can sleep on: where they are looked for, how one is
//! read, and the one made ready for the next sleep. Pictures are read where
//! they lie; nothing of them is ever written.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use luadata::{Limits, Value};
use reading_data::AppSettings;

use crate::canvas::{HALF_OPAQUE, OPAQUE};
use crate::cover_cache::hash;
use crate::picture::{self, Failure, Grey, Layers};

const KINDS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
/// The picture made ready, kept for the next start of the app.
const NEXT: &str = "sleep-next.sheet";
/// Where it was before transparency was kept.
const OLD_NEXT: &str = "sleep-next.grey";
/// The small pictures made before, and how many of them are kept.
const PREVIEWS: &str = "sleep-previews";
const PREVIEWS_KEPT: usize = 300;
/// The picture last slept on, so that another one follows.
const LAST: &str = "sleep-last.path";
/// How many files that cannot be shown are passed over.
const TRIES: usize = 8;
/// The longest side a picture is decoded to, well above the screen's
const MOST_SCALED_SIDE: f64 = 4000.0;
/// Room for the head of the picture made ready, with its path
const MOST_HEAD_BYTES: u64 = 8192;
/// Pixels of a transparent picture looked at together, to pass what is clear
const CLEAR_STRETCH: usize = 32;
/// The light checks under a transparent picture, and how many go across
const CHECK_GREY: u8 = 0xdd;
const CHECKS_ACROSS: usize = 20;

// Where a GIF, a BMP and a WebP say how large they are
const GIF_WIDTH_AT: usize = 6;
const GIF_HEIGHT_AT: usize = 8;
const BMP_HEADER_SIZE_AT: usize = 14;
/// The oldest BMP header, told by its own size
const BMP_CORE_HEADER_BYTES: usize = 12;
const BMP_WIDTH_AT: usize = 18;
const BMP_CORE_HEIGHT_AT: usize = 20;
const BMP_HEIGHT_AT: usize = 22;
const RIFF_KIND: std::ops::Range<usize> = 8..12;
const WEBP_CHUNK: std::ops::Range<usize> = 12..16;
const VP8X_WIDTH_AT: usize = 24;
const VP8X_HEIGHT_AT: usize = 27;
const VP8_WIDTH_AT: usize = 26;
const VP8_HEIGHT_AT: usize = 28;
const VP8L_SIZE_AT: usize = 21;
/// VP8 and VP8L give a side in 14 bits
const WEBP_SIDE_BITS: u32 = 14;
const WEBP_SIDE: usize = (1 << WEBP_SIDE_BITS) - 1;

/// What a folder holds, each list in the order of the names.
#[derive(Debug, Default)]
pub struct Listing {
    pub folders: Vec<PathBuf>,
    pub pictures: Vec<PathBuf>,
}

fn hidden(name: &OsStr) -> bool {
    // Also the "._" files macOS leaves beside what it copies.
    name.as_bytes().starts_with(b".")
}

fn a_picture(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Only names are read, so that a folder of a thousand is quick. `None` if the
/// folder cannot be read.
pub fn list(folder: &Path) -> Option<Listing> {
    let mut found = Listing::default();
    for entry in fs::read_dir(folder).ok()?.flatten() {
        if hidden(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type().ok();
        let folder = match kind {
            Some(kind) if kind.is_symlink() => path.is_dir(),
            kind => kind.is_some_and(|k| k.is_dir()),
        };
        if folder {
            found.folders.push(path);
        } else if a_picture(&path) {
            found.pictures.push(path);
        }
    }
    let order = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default();
        (name.to_string_lossy().to_lowercase(), name.to_owned())
    };
    found.folders.sort_by_cached_key(order);
    found.pictures.sort_by_cached_key(order);
    Some(found)
}

/// What a picture is called where it is chosen: Kashkol's own by what they
/// show, any other by its file.
pub fn shown_name(picture: &Path) -> String {
    let name = picture.file_name().unwrap_or_default().to_string_lossy();
    match &*name {
        "kashkol-cup.png" => "Cup and books".to_owned(),
        "kashkol-frame.png" => "Frame".to_owned(),
        "kashkol-lantern.png" => "Lantern and book".to_owned(),
        "kashkol-melon.png" => "Watermelon".to_owned(),
        "kashkol-moon.png" => "Moon and books".to_owned(),
        _ => name.into_owned(),
    }
}

/// Kashkol's own folder of pictures, beside its settings file.
pub fn own_folder(settings: Option<&Path>) -> Option<PathBuf> {
    Some(settings?.parent()?.join("sleep"))
}

/// The chosen picture, and the folder the pictures come from. An old setting
/// holds a name alone, which is in Kashkol's folder.
pub fn chosen(setting: &str, own: Option<&Path>) -> (Option<PathBuf>, Option<PathBuf>) {
    let path = Path::new(setting);
    if path.is_absolute() {
        return (Some(path.to_owned()), path.parent().map(Path::to_owned));
    }
    let picture = own.filter(|_| !setting.is_empty()).map(|o| o.join(setting));
    (picture, own.map(Path::to_owned))
}

/// KOReader's folders that hold pictures, read from its settings and never
/// written. The one it showed pictures of at random comes first.
pub fn koreader_folders(koreader: &Path) -> Vec<PathBuf> {
    let keys: [&[u8]; _] = [
        b"screensaver_dir",
        b"screensaver_document_cover",
        b"screensaver_type",
    ];
    let limits = Limits::default();
    let mut data = Vec::new();
    let read = File::open(koreader.join("settings.reader.lua"))
        .and_then(|f| f.take(limits.max_bytes as u64).read_to_end(&mut data));
    let parsed = read
        .ok()
        .and_then(|_| luadata::parse_selected(&data, limits, |k| keys.contains(&k)).ok());
    let text = |key: &str| {
        let value = parsed.as_ref()?.table.get(key).and_then(Value::as_bytes)?;
        Some(value.to_vec())
    };
    let path = |bytes: Vec<u8>| {
        let path = PathBuf::from(OsString::from_vec(bytes));
        koreader.join(path)
    };
    let random = text("screensaver_dir").map(path);
    let cover = text("screensaver_document_cover")
        .map(path)
        .filter(|p| a_picture(p))
        .and_then(|p| Some(p.parent()?.to_owned()));
    let mut folders: Vec<PathBuf> = [random, cover, Some(koreader.join("screensaver"))]
        .into_iter()
        .flatten()
        .collect();
    let mut seen = Vec::new();
    folders.retain(|f| {
        let new = !seen.contains(f) && list(f).is_some_and(|l| !l.pictures.is_empty());
        seen.push(f.clone());
        new
    });
    folders
}

/// The width and height a GIF, a BMP or a WebP says it has.
fn dimensions(data: &[u8]) -> Option<(usize, usize)> {
    let byte = |at: usize| data.get(at).map(|&b| usize::from(b));
    let two = |at| Some(byte(at)? | byte(at + 1)? << u8::BITS);
    let three = |at| Some(two(at)? | byte(at + 2)? << u16::BITS);
    let four = |at| {
        let bytes = data.get(at..at + size_of::<i32>())?.try_into().ok()?;
        Some(i32::from_le_bytes(bytes).unsigned_abs() as usize)
    };
    if data.starts_with(b"GIF8") {
        return Some((two(GIF_WIDTH_AT)?, two(GIF_HEIGHT_AT)?));
    }
    if data.starts_with(b"BM") {
        // The old header has 16 bits a side.
        return if four(BMP_HEADER_SIZE_AT)? == BMP_CORE_HEADER_BYTES {
            Some((two(BMP_WIDTH_AT)?, two(BMP_CORE_HEIGHT_AT)?))
        } else {
            Some((four(BMP_WIDTH_AT)?, four(BMP_HEIGHT_AT)?))
        };
    }
    if !data.starts_with(b"RIFF") || data.get(RIFF_KIND)? != b"WEBP" {
        return None;
    }
    match data.get(WEBP_CHUNK)? {
        b"VP8X" => Some((three(VP8X_WIDTH_AT)? + 1, three(VP8X_HEIGHT_AT)? + 1)),
        b"VP8 " => Some((
            two(VP8_WIDTH_AT)? & WEBP_SIDE,
            two(VP8_HEIGHT_AT)? & WEBP_SIDE,
        )),
        b"VP8L" => {
            let bits = four_bytes(data, VP8L_SIZE_AT)?;
            Some((
                (bits & WEBP_SIDE) + 1,
                ((bits >> WEBP_SIDE_BITS) & WEBP_SIDE) + 1,
            ))
        }
        _ => None,
    }
}

fn four_bytes(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at + size_of::<u32>())?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes) as usize)
}

/// The picture in greys, to fill at least `width` x `height` where it is large
/// enough, and what of it shows. A file beyond the limits of covers is not
/// tried.
pub fn decode(file: &Path, width: usize, height: usize) -> Result<Layers, Failure> {
    let unreadable = |_| Failure::Unreadable;
    let meta = fs::metadata(file).map_err(unreadable)?;
    if !meta.is_file() {
        return Err(Failure::Unreadable);
    }
    if meta.len() > picture::MAX_FILE_BYTES {
        return Err(Failure::TooLarge);
    }
    let mut data = Vec::new();
    File::open(file)
        .and_then(|f| f.take(picture::MAX_FILE_BYTES + 1).read_to_end(&mut data))
        .map_err(unreadable)?;
    if data.starts_with(b"\x89PNG") {
        return picture::png_layers(&data);
    }
    if data.starts_with(b"\xff\xd8") {
        return Ok((picture::decode_for(&data, width, height)?, None));
    }
    let (w, h) = dimensions(&data).ok_or(Failure::Unreadable)?;
    if w == 0 || h == 0 {
        return Err(Failure::Unreadable);
    }
    let side = picture::MAX_SIDE;
    if w > side || h > side || w.saturating_mul(h) > picture::MAX_PIXELS {
        return Err(Failure::TooLarge);
    }
    // No larger than is needed to fill the screen, in its own shape.
    let scale = (width as f64 / w as f64)
        .max(height as f64 / h as f64)
        .min(1.0)
        .min(MOST_SCALED_SIDE / w.max(h) as f64);
    let small = |side: usize| ((side as f64 * scale).round() as usize).max(1);
    let (w, h) = (small(w), small(h));
    // MuPDF knows no BMP's transparency, and its greys alone are enough.
    let both = kashkol_engine::grey_alpha(&data, w as u32, h as u32).ok_or(Failure::Unreadable)?;
    let pixels = both.iter().step_by(2).copied().collect();
    let alpha: Vec<u8> = both.iter().skip(1).step_by(2).copied().collect();
    let picture = Grey {
        width: w,
        height: h,
        pixels,
    };
    Ok((
        picture,
        alpha
            .iter()
            .any(|&a| u32::from(a) < OPAQUE)
            .then_some(alpha),
    ))
}

/// The whole screen of `source`: filled, or all of it with white around.
///
/// One grey a pixel; a picture with transparency has after them one alpha a
/// pixel, and nothing around it.
pub fn screen(source: &Layers, width: usize, height: usize, whole: bool) -> Vec<u8> {
    let (source, alpha) = source;
    let (w, h) = if whole {
        let scale = (width as f64 / source.width as f64).min(height as f64 / source.height as f64);
        (
            ((source.width as f64 * scale) as usize).clamp(1, width),
            ((source.height as f64 * scale) as usize).clamp(1, height),
        )
    } else {
        (width, height)
    };
    let centred = |small: Vec<u8>, around: u8| {
        if (w, h) == (width, height) {
            return small;
        }
        let mut all = vec![around; width * height];
        let (x, y) = ((width - w) / 2, (height - h) / 2);
        for (row, line) in small.chunks(w).enumerate() {
            let at = (y + row) * width + x;
            all[at..at + w].copy_from_slice(line);
        }
        all
    };
    let Some(alpha) = alpha else {
        return centred(picture::cover(source, w, h), crate::canvas::WHITE);
    };
    // Scaled with each grey weighed by how much of it shows, so that what
    // does not show gives no grey to its neighbours.
    let weighed = source.pixels.iter().zip(alpha);
    let weighed = Grey {
        width: source.width,
        height: source.height,
        pixels: weighed
            .map(|(&g, &a)| ((u32::from(g) * u32::from(a) + HALF_OPAQUE) / OPAQUE) as u8)
            .collect(),
    };
    let shown = Grey {
        width: source.width,
        height: source.height,
        pixels: alpha.clone(),
    };
    let alpha = picture::shrink(&shown, w, h);
    let mut pixels = picture::shrink(&weighed, w, h);
    for (grey, &a) in pixels.iter_mut().zip(&alpha) {
        let a = u32::from(a);
        *grey = (u32::from(*grey) * OPAQUE + a / 2)
            .checked_div(a)
            .map_or(crate::canvas::WHITE, |g| g.min(OPAQUE) as u8);
    }
    picture::dither(&mut pixels, w);
    let mut sheet = centred(pixels, crate::canvas::WHITE);
    sheet.extend(centred(alpha, 0));
    sheet
}

/// A prepared picture's greys and, for a screen of `pixels` pixels with
/// transparency in it, its alphas; an opaque one has none.
pub fn parts(sheet: &[u8], pixels: usize) -> (&[u8], &[u8]) {
    sheet.split_at(pixels.min(sheet.len()))
}

/// Lays `greys`, `wide` pixels a line, onto `screen` of `across` pixels a line
/// at `at`, each as much as its alpha says, or all of it with no `alphas`.
/// What reaches past the screen is left out. With `night` the display shows
/// everything inverted, so the picture is turned round first and looks as it
/// was drawn.
pub fn paste(
    screen: &mut [u8],
    across: usize,
    (greys, alphas): (&[u8], &[u8]),
    wide: usize,
    (x, y): (usize, usize),
    night: bool,
) {
    let turn = if night { crate::canvas::WHITE } else { 0 };
    let shown = wide.min(across.saturating_sub(x));
    let lines = screen.chunks_mut(across.max(1)).skip(y);
    for (row, (line, greys)) in lines.zip(greys.chunks_exact(wide.max(1))).enumerate() {
        let under = &mut line[x..x + shown];
        let greys = &greys[..shown];
        if alphas.is_empty() {
            for (under, &grey) in under.iter_mut().zip(greys) {
                *under = grey ^ turn;
            }
            continue;
        }
        let alphas = &alphas[row * wide..][..shown];
        // Most of such a picture is clear: a stretch of it costs one look.
        for ((under, greys), alphas) in (under
            .chunks_mut(CLEAR_STRETCH)
            .zip(greys.chunks(CLEAR_STRETCH)))
        .zip(alphas.chunks(CLEAR_STRETCH))
        {
            if alphas.iter().fold(0, |all, &a| all | a) == 0 {
                continue;
            }
            for ((under, &grey), &a) in under.iter_mut().zip(greys).zip(alphas) {
                let (g, a) = (u32::from(grey ^ turn), u32::from(a));
                *under = ((g * a + u32::from(*under) * (OPAQUE - a) + HALF_OPAQUE) / OPAQUE) as u8;
            }
        }
    }
}

/// The light checks a transparent picture is shown on where there is no page.
pub fn ground(width: usize, height: usize, side: usize) -> Vec<u8> {
    let side = side.max(1);
    (0..width * height)
        .map(|i| {
            let odd = (i % width / side + i / width / side) % 2 == 1;
            if odd {
                CHECK_GREY
            } else {
                crate::canvas::WHITE
            }
        })
        .collect()
}

/// A sheet of this screen as it is looked at: what is clear shows the checks.
pub fn on_ground(sheet: Vec<u8>, width: usize, height: usize) -> Vec<u8> {
    if sheet.len() != 2 * width * height {
        return sheet;
    }
    let mut shown = ground(width, height, width / CHECKS_ACROSS);
    let all = parts(&sheet, width * height);
    paste(&mut shown, width, all, width, (0, 0), false);
    shown
}

/// What tells a changed file from the one read before.
fn stamp(file: &Path) -> Option<u64> {
    let meta = fs::metadata(file).ok()?;
    let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let parts = [time.as_nanos() as u64, meta.len()].map(u64::to_le_bytes);
    Some(hash(&[&parts.concat()]))
}

/// Writes a file of the cache whole or not at all. It can be made again, so a
/// failure is not told.
fn keep(file: &Path, data: &[u8]) {
    static PARTS: AtomicUsize = AtomicUsize::new(0);
    let part = file.with_extension(format!("part{}", PARTS.fetch_add(1, Ordering::Relaxed)));
    let made = file.parent().map(fs::create_dir_all);
    if made.is_some_and(|m| m.is_ok())
        && fs::write(&part, data)
            .and_then(|()| fs::rename(&part, file))
            .is_err()
    {
        let _ = fs::remove_file(part);
    }
}

/// The small picture of a file, or why there is none.
pub type Preview = Result<Vec<u8>, Failure>;

/// Where the previews of one size are kept.
#[derive(Clone, Debug)]
pub struct Previews {
    folder: Option<PathBuf>,
    size: (usize, usize),
}

impl Previews {
    pub fn new(cache: Option<&Path>, size: (usize, usize)) -> Previews {
        Previews {
            folder: cache.map(|c| c.join(PREVIEWS)),
            size,
        }
    }

    fn file(&self, picture: &Path) -> Option<PathBuf> {
        let size = [self.size.0, self.size.1].map(|s| (s as u32).to_le_bytes());
        let name = hash(&[
            // Those made before transparent parts showed the ground.
            b"2",
            picture.as_os_str().as_bytes(),
            &stamp(picture)?.to_le_bytes(),
            &size.concat(),
        ]);
        Some(self.folder.as_ref()?.join(format!("{name:016x}")))
    }

    /// The one made before, if the file is still the same.
    pub fn kept(&self, picture: &Path) -> Option<Preview> {
        let data = fs::read(self.file(picture)?).ok()?;
        match data[..] {
            [0] => Some(Err(Failure::TooLarge)),
            [1] => Some(Err(Failure::Unreadable)),
            _ => (data.len() == self.size.0 * self.size.1).then_some(Ok(data)),
        }
    }

    /// The one made before, else made now and kept.
    pub fn get(&self, picture: &Path) -> Preview {
        if let Some(kept) = self.kept(picture) {
            return kept;
        }
        let (width, height) = self.size;
        let file = self.file(picture);
        let made = decode(picture, width, height)
            .map(|s| on_ground(screen(&s, width, height, false), width, height));
        if let Some(file) = file {
            match &made {
                Ok(pixels) => keep(&file, pixels),
                Err(Failure::TooLarge) => keep(&file, &[0]),
                Err(_) => keep(&file, &[1]),
            }
        }
        made
    }

    /// Removes the oldest beyond the number that is kept.
    pub fn trim(&self) {
        let Some(entries) = self.folder.as_ref().and_then(|f| fs::read_dir(f).ok()) else {
            return;
        };
        let mut all: Vec<(SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        all.sort();
        let over = all.len().saturating_sub(PREVIEWS_KEPT);
        for (_, file) in &all[..over] {
            let _ = fs::remove_file(file);
        }
    }
}

/// The picture made ready for the next sleep. It is kept in memory, so that
/// it is there even with the storage away.
#[derive(Debug)]
struct Ready {
    key: u64,
    stamp: u64,
    path: PathBuf,
    pixels: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct PreparedSleepPicture(Arc<Mutex<Option<Ready>>>);

impl PreparedSleepPicture {
    fn lock(&self) -> MutexGuard<'_, Option<Ready>> {
        // What a thread that stopped left is whole or nothing.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a sleep picture is made after.
#[derive(Clone, Debug)]
pub struct SleepPictureRequest {
    setting: String,
    change: bool,
    whole: bool,
    own: Option<PathBuf>,
    cache: Option<PathBuf>,
    size: (usize, usize),
    next: PreparedSleepPicture,
}

impl SleepPictureRequest {
    pub fn new(
        settings: &AppSettings,
        settings_file: Option<&Path>,
        cache: Option<PathBuf>,
        size: (usize, usize),
        next: PreparedSleepPicture,
    ) -> SleepPictureRequest {
        SleepPictureRequest {
            setting: settings.sleep_picture.clone(),
            change: settings.change_picture_each_time,
            whole: settings.show_whole_picture,
            own: own_folder(settings_file),
            cache,
            size,
            next,
        }
    }

    fn key(&self) -> u64 {
        let size = [self.size.0 as u32, self.size.1 as u32].map(u32::to_le_bytes);
        hash(&[
            self.setting.as_bytes(),
            &[u8::from(self.change), u8::from(self.whole)],
            &size.concat(),
        ])
    }

    fn last(&self) -> Option<PathBuf> {
        let bytes = fs::read(self.cache.as_ref()?.join(LAST)).ok()?;
        Some(PathBuf::from(OsString::from_vec(bytes)))
    }

    /// The pictures to try, the wanted one first.
    fn order(&self) -> Vec<PathBuf> {
        let (picture, folder) = chosen(&self.setting, self.own.as_deref());
        let mut list = folder
            .and_then(|f| list(&f))
            .map_or_else(Vec::new, |l| l.pictures);
        if list.is_empty() {
            return list;
        }
        let first = if self.change {
            // Any but the last one.
            let last = self.last();
            let at = list.iter().position(|p| Some(p) == last.as_ref());
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos() as u64 ^ d.as_secs());
            let mixed = hash(&[&now.to_le_bytes()]) as usize;
            match at {
                Some(at) if list.len() > 1 => (at + 1 + mixed % (list.len() - 1)) % list.len(),
                _ => mixed % list.len(),
            }
        } else {
            (list.iter().position(|p| Some(p) == picture.as_ref())).unwrap_or(0)
        };
        list.rotate_left(first);
        list
    }

    /// The first of the pictures that can be shown, as a whole screen.
    fn make(&self) -> Option<Ready> {
        let (width, height) = self.size;
        self.order().into_iter().take(TRIES).find_map(|path| {
            let stamp = stamp(&path)?;
            let source = decode(&path, width, height).ok()?;
            Some(Ready {
                key: self.key(),
                stamp,
                pixels: screen(&source, width, height, self.whole),
                path,
            })
        })
    }

    /// Whether a picture made before may still be shown. One changed or
    /// taken away from a storage that is there may not; with all of it away,
    /// what was made is all there is.
    fn valid(&self, ready: &Ready) -> bool {
        let storage = self.own.as_deref().and_then(Path::parent);
        ready.key == self.key()
            && match stamp(&ready.path) {
                Some(now) => now == ready.stamp,
                None => storage.is_some_and(|s| !s.is_dir()),
            }
    }

    /// The copy an earlier run of the app made.
    fn saved(&self) -> Option<Ready> {
        let pixels = self.size.0 * self.size.1;
        let mut data = Vec::new();
        File::open(self.cache.as_ref()?.join(NEXT))
            .ok()?
            .take(2 * pixels as u64 + MOST_HEAD_BYTES)
            .read_to_end(&mut data)
            .ok()?;
        let (key, rest) = data.split_first_chunk()?;
        let (stamp, rest) = rest.split_first_chunk()?;
        let (length, rest) = rest.split_first_chunk()?;
        let (name, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        let ready = Ready {
            key: u64::from_le_bytes(*key),
            stamp: u64::from_le_bytes(*stamp),
            path: PathBuf::from(OsString::from_vec(name.to_vec())),
            pixels: rest.to_vec(),
        };
        let whole = rest.len() == pixels || rest.len() == 2 * pixels;
        (whole && self.valid(&ready)).then_some(ready)
    }

    fn save(&self, ready: &Ready) {
        let Some(cache) = &self.cache else {
            return;
        };
        let name = ready.path.as_os_str().as_bytes();
        let head = [ready.key.to_le_bytes(), ready.stamp.to_le_bytes()].concat();
        let length = (name.len() as u32).to_le_bytes();
        let data = [&head, &length[..], name, &ready.pixels].concat();
        keep(&cache.join(NEXT), &data);
        let _ = fs::remove_file(cache.join(OLD_NEXT));
    }

    /// Keeps a picture already scaled to the screen for the next sleep.
    pub fn hand(&self, path: PathBuf, pixels: Vec<u8>) {
        let screen = self.size.0 * self.size.1;
        if self.change || (pixels.len() != screen && pixels.len() != 2 * screen) {
            return;
        }
        let Some(stamp) = stamp(&path) else {
            return;
        };
        let ready = Ready {
            key: self.key(),
            stamp,
            path,
            pixels,
        };
        self.save(&ready);
        *self.next.lock() = Some(ready);
    }

    /// Makes the next sleep's picture and keeps it, while the Kindle is awake.
    pub fn prepare(&self) {
        if self.next.lock().as_ref().is_some_and(|r| self.valid(r)) {
            return;
        }
        let ready = self.saved().or_else(|| {
            let made = self.make()?;
            self.save(&made);
            Some(made)
        });
        *self.next.lock() = ready;
    }

    /// The screen to sleep on: the copy made ready, and only without one
    /// made now. `None` if no picture can be shown.
    pub fn take(&self) -> Option<Vec<u8>> {
        let kept = self.next.lock().take();
        let ready = match kept.filter(|r| self.valid(r)) {
            Some(ready) => ready,
            None => self.saved().or_else(|| self.make())?,
        };
        let (path, pixels) = (ready.path.clone(), ready.pixels.clone());
        if let Some(cache) = &self.cache {
            let _ = fs::write(cache.join(LAST), path.as_os_str().as_bytes());
        }
        // The same one serves again; another is made for the next sleep.
        if !self.change {
            *self.next.lock() = Some(ready);
        } else if let Some(cache) = &self.cache {
            let _ = fs::remove_file(cache.join(NEXT));
        }
        Some(pixels)
    }
}
