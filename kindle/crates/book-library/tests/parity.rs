//! Compares listings with KOReader's own Lua on synthetic folders.
//! Needs `luajit` and `KOREADER_DIR`, a KOReader source folder; skipped without.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use book_library::{Kind, ListedStatus, MetadataFolder, Options, ReadingStatus, SortBy};
use common::{scratch, write};

const SORTS: &[(&str, SortBy)] = &[
    ("strcoll", SortBy::Name),
    ("natural", SortBy::NaturalName),
    ("access", SortBy::LastRead),
    ("date", SortBy::DateModified),
    ("size", SortBy::Size),
    ("type", SortBy::Type),
    ("percent_unopened_first", SortBy::PercentUnopenedFirst),
    ("percent_unopened_last", SortBy::PercentUnopenedLast),
    ("percent_natural", SortBy::PercentFinishedLast),
    ("title", SortBy::Title),
    ("authors", SortBy::Authors),
    ("series", SortBy::Series),
    ("keywords", SortBy::Keywords),
    ("rating", SortBy::Rating),
];

/// Few values of each, so that ties are common.
const WORDS: &[&str] = &[
    "a",
    "A",
    "b",
    "B",
    "_",
    "-",
    " ",
    ".",
    "0",
    "00",
    "1",
    "2",
    "10",
    "é",
    "e\u{301}",
    "Ä",
    "ñ",
    "\u{9DF}",
    "\u{9AF}\u{9BC}",
    "অ",
    "ব",
    "য",
    "ا",
    "ب",
    "پ",
    "ک",
    "ی",
    "[",
    "~",
];
const ENDINGS: &[&str] = &[".epub", ".EPUB", ".pdf", ".fb2.zip", ".txt", ".lua", ""];

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }

    fn name(&mut self) -> String {
        (0..=self.below(5)).map(|_| self.pick(WORDS)).collect()
    }
}

fn set_times(path: &Path, random: &mut Random) {
    let time = |random: &mut Random| {
        let seconds = [0, 2, 1_700_000_000, 1_700_000_002, 4_000_000_000];
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds[random.below(seconds.len())])
    };
    let times = fs::FileTimes::new()
        .set_accessed(time(random))
        .set_modified(time(random));
    fs::File::open(path).unwrap().set_times(times).unwrap();
}

/// A progress file as KOReader serialises it.
fn metadata(body: &str) -> Vec<u8> {
    format!("-- synthetic\nreturn {{\n{body}\n}}\n").into_bytes()
}

fn progress(random: &mut Random, book: &str) -> Vec<u8> {
    let mut body = format!("[\"doc_path\"] = \"{}\",", book.len());
    let percent = [
        "0", "0.004", "0.5", "0.501", "0.509", "0.57", "0.99999", "1",
    ];
    if random.below(4) > 0 {
        write!(body, "[\"percent_finished\"] = {},", random.pick(&percent)).unwrap();
    }
    let status = ["reading", "complete", "abandoned", "new", "all", "odd"];
    if random.below(4) > 0 {
        write!(
            body,
            "[\"summary\"] = {{[\"status\"] = \"{}\", [\"rating\"] = {},}},",
            random.pick(&status),
            random.below(3)
        )
        .unwrap();
    }
    if random.below(2) == 0 {
        body.push_str("[\"doc_props\"] = {");
        for key in ["title", "authors", "series", "keywords"] {
            if random.below(3) > 0 {
                write!(body, "[\"{key}\"] = \"{}\",", random.pick(WORDS)).unwrap();
            }
        }
        // All or none per series keeps KOReader's series order consistent.
        body.push_str("[\"series_index\"] = 2,},");
    }
    metadata(&body)
}

fn populate(folder: &Path, data: &Path, random: &mut Random, books: usize, depth: usize) {
    fs::create_dir_all(folder).unwrap();
    // The host may ignore case and normalisation where the fake `lfs` does not.
    let mut stems = BTreeMap::new();
    let folded = |s: &str| {
        s.to_lowercase()
            .replace("e\u{301}", "é")
            .replace("\u{9AF}\u{9BC}", "\u{9DF}")
    };
    for _ in 0..books {
        let name = format!("{}{}", random.name(), random.pick(ENDINGS));
        let path = folder.join(&name);
        let stem = name.rsplit_once('.').map_or(&*name, |(stem, _)| stem);
        let clashes = *stems.entry(folded(stem)).or_insert_with(|| stem.to_owned()) != stem;
        if name.trim_matches('.').is_empty() || path.exists() || clashes {
            continue;
        }
        write(&path, &vec![b'x'; [0, 1, 5000][random.below(3)]]);
        set_times(&path, random);
        let Some((stem, suffix)) = name.rsplit_once('.') else {
            continue;
        };
        let file = format!("metadata.{suffix}.lua");
        let beside = folder.join(format!("{stem}.sdr"));
        let mirrored = PathBuf::from(format!(
            "{}{}/{stem}.sdr",
            data.join("docsettings").display(),
            folder.display()
        ));
        let history = data.join("history").join(format!(
            "[{}] {name}.lua",
            format!("{}/", folder.display()).replace('/', "#")
        ));
        match random.below(12) {
            0 | 1 => write(&beside.join(&file), &progress(random, &name)),
            2 => {
                let damaged: &[u8] =
                    [&b""[..], b"\0\0\0", b"return {", b"return {}"][random.below(4)];
                write(&beside.join(&file), damaged);
                write(
                    &beside.join(format!("{file}.old")),
                    &progress(random, &name),
                );
            }
            3 => write(
                &beside.join(format!("{file}.old")),
                &progress(random, &name),
            ),
            4 => write(
                &beside.join("custom_metadata.lua"),
                &metadata(
                    "[\"custom_props\"] = {[\"title\"] = \"b\",}, [\"doc_props\"] = {[\"authors\"] = \"a\",},",
                ),
            ),
            5 if name.len() < 80 && history.as_os_str().len() < 1000 => {
                write(&history, &progress(random, &name));
            }
            6 => write(&mirrored.join(&file), &progress(random, &name)),
            7 => {
                // Several places at once: the newest one wins.
                for path in [
                    beside.join(&file),
                    mirrored.join(&file),
                    beside.join(format!("{name}.lua")),
                ] {
                    write(&path, &progress(random, &name));
                    set_times(&path, random);
                }
            }
            _ => {}
        }
    }
    if depth > 0 {
        for _ in 0..12 {
            let name = random.name();
            if name.trim_matches('.').is_empty() || folder.join(&name).exists() {
                continue;
            }
            populate(&folder.join(&name), data, random, 6, depth - 1);
            set_times(&folder.join(&name), random);
        }
    }
}

fn quote(bytes: &[u8]) -> String {
    let escaped: String = bytes.iter().map(|b| format!("\\{b:03}")).collect();
    format!("\"{escaped}\"")
}

/// Per path: its `lfs` attributes, the names in a folder, and its access time.
type Tree = BTreeMap<PathBuf, (String, Option<String>, SystemTime)>;

/// Listing a folder may update its access time, which would then differ between
/// the description given to Lua and what is read afterwards.
fn restore_access_times(tree: &Tree) {
    for (path, (_, names, accessed)) in tree {
        if names.is_some() {
            let times = fs::FileTimes::new().set_accessed(*accessed);
            fs::File::open(path).unwrap().set_times(times).unwrap();
        }
    }
}

/// The folder as `lfs` would describe it, in the order the system lists it.
fn describe(path: &Path, spec: &mut Tree) {
    let Ok(meta) = fs::metadata(path) else { return };
    let mode = if meta.is_dir() { "directory" } else { "file" };
    let attributes = format!(
        "{{mode=\"{mode}\",size={},access={},modification={}}}",
        meta.size(),
        meta.atime(),
        meta.mtime()
    );
    let names = meta.is_dir().then(|| {
        let children: Vec<_> = fs::read_dir(path).unwrap().map(|e| e.unwrap()).collect();
        for child in &children {
            describe(&child.path(), spec);
        }
        let names: Vec<_> = children
            .iter()
            .map(|e| quote(e.file_name().as_bytes()))
            .collect();
        format!("{{{}}}", names.join(","))
    });
    spec.insert(
        path.to_owned(),
        (attributes, names, meta.accessed().unwrap()),
    );
}

fn lua_spec(tree: &Tree, folder: &Path, data: &Path, sort: &str, options: &Options) -> String {
    let mut attributes = String::new();
    let mut folders = String::new();
    for (path, (attribute, names, _)) in tree {
        let path = quote(path.as_os_str().as_bytes());
        writeln!(attributes, "[{path}]={attribute},").unwrap();
        if let Some(names) = names {
            writeln!(folders, "[{path}]={names},").unwrap();
        }
    }
    let location = match options.metadata_folder {
        MetadataFolder::BesideBook => "doc",
        MetadataFolder::DataFolder => "dir",
        MetadataFolder::ContentHash => "hash",
    };
    let filter = if options.statuses.is_some() {
        "{status={new=true,reading=true,abandoned=true}}"
    } else {
        "{}"
    };
    format!(
        "return {{ folder={}, data_dir={}, case_insensitive={},\n settings={{ collate=\"{sort}\", \
         reverse_collate={}, collate_mixed={}, show_flat_view={}, show_hidden={}, \
         show_unsupported={}, document_metadata_folder=\"{location}\", show_filter={filter} }},\n \
         fake={{ attr={{{attributes}}}, dirs={{{folders}}} }} }}\n",
        quote(folder.as_os_str().as_bytes()),
        quote(data.as_os_str().as_bytes()),
        options.case_insensitive,
        options.reverse,
        options.mixed,
        options.flat,
        options.show_hidden,
        options.show_unsupported,
    )
}

fn ours(folder: &Path, options: &Options) -> (Vec<String>, bool) {
    let listing = book_library::list(folder, options).unwrap();
    let lines = listing
        .items
        .iter()
        .map(|e| {
            let percent = e.percent.map_or_else(String::new, |p| format!("{p:.6}"));
            let status = match e.status {
                Some(ListedStatus::New) => "new",
                Some(ListedStatus::Marked(ReadingStatus::Reading)) => "reading",
                Some(ListedStatus::Marked(ReadingStatus::SetAside)) => "abandoned",
                Some(ListedStatus::Marked(ReadingStatus::Finished)) => "complete",
                Some(ListedStatus::Other) => "all",
                None => "",
            };
            let kind = match e.kind {
                Kind::Folder => "folder",
                Kind::Book => "book",
            };
            let path = listing.path(e);
            format!(
                "{kind}\t{}\t{percent}\t{status}\t{}",
                u8::from(e.opened),
                path.display()
            )
        })
        .collect();
    (lines, listing.inconsistent_order)
}

#[test]
fn matches_koreader_lua() {
    if Command::new("luajit").arg("-v").output().is_err() {
        eprintln!("luajit not found: parity with KOReader not checked");
        return;
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let Some(koreader) = std::env::var_os("KOREADER_DIR").map(PathBuf::from) else {
        eprintln!("KOREADER_DIR not set: parity with KOReader not checked");
        return;
    };
    let harness = manifest.join("tests/koreader_harness.lua");
    let mut compared = 0;
    let mut inconsistent = 0;
    for seed in 1..=3_u64 {
        let base = scratch(&format!("parity-{seed}"));
        let (folder, data) = (base.join("books"), base.join("data"));
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        populate(&folder, &data, &mut random, 60 * seed as usize, 1);
        fs::create_dir_all(data.join("history")).unwrap();

        for (index, &(id, sort)) in SORTS.iter().enumerate() {
            // Every order, normal and reversed, with the other switches rotating.
            for variant in 0..4 {
                let bits = index + variant + seed as usize;
                let options = Options {
                    sort,
                    reverse: variant % 2 == 1,
                    mixed: variant >= 2,
                    flat: bits % 5 == 0,
                    show_hidden: bits % 3 == 0,
                    show_unsupported: bits % 4 == 0,
                    case_insensitive: bits % 7 != 0,
                    statuses: (bits % 6 == 0).then(|| {
                        vec![
                            ListedStatus::New,
                            ListedStatus::Marked(ReadingStatus::Reading),
                            ListedStatus::Marked(ReadingStatus::SetAside),
                        ]
                    }),
                    metadata_folder: if bits % 8 < 5 {
                        MetadataFolder::BesideBook
                    } else {
                        MetadataFolder::DataFolder
                    },
                    data_folder: Some(data.clone()),
                    with_progress: true,
                    ..Options::default()
                };
                let spec = base.join("spec.lua");
                let mut tree = Tree::new();
                describe(&folder, &mut tree);
                describe(&data, &mut tree);
                fs::write(&spec, lua_spec(&tree, &folder, &data, id, &options)).unwrap();
                let lua = Command::new("luajit")
                    .args([&harness, &koreader, &spec])
                    .env("LC_ALL", "en_US.UTF-8")
                    .output()
                    .unwrap();
                restore_access_times(&tree);
                let (lines, contradicted) = ours(&folder, &options);
                if lua.status.code() == Some(3) {
                    assert!(contradicted, "{id} {options:?}: only Lua found a bad order");
                    inconsistent += 1;
                    continue;
                }
                assert!(
                    lua.status.success(),
                    "{id}: {}",
                    String::from_utf8_lossy(&lua.stderr)
                );
                let expected: Vec<_> = std::str::from_utf8(&lua.stdout).unwrap().lines().collect();
                assert!(
                    expected.len() > 10,
                    "{id} {options:?}: too little to compare"
                );
                let differs = (0..expected.len().max(lines.len()))
                    .find(|&i| expected.get(i).copied() != lines.get(i).map(String::as_str));
                if let Some(at) = differs {
                    panic!(
                        "{id} seed {seed} line {at}: ours {:?}, KOReader {:?} ({} and {} entries), \
                         {options:?}",
                        lines.get(at),
                        expected.get(at),
                        lines.len(),
                        expected.len()
                    );
                }
                compared += 1;
            }
        }
    }
    eprintln!("{compared} listings identical, {inconsistent} rejected by both");
}
