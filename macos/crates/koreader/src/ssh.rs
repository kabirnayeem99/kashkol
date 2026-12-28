//! Reaches KOReader through its SSH server, with the `ssh` that macOS has.
//!
//! One connection is kept open, and every command goes through it. The device
//! only needs `sh`, `find`, `ls`, `cat`, `wc`, `mv`, `rm` and `df`, as `scp`
//! is missing on some e-readers. KOReader's own files are only read.

use crate::device::{check_path, DeviceBook, DeviceInfo, SPARE_SPACE};
use crate::kashkol::{self, KashkolBook};
use crate::link::{DeviceFile, Link};
use crate::lua;
use crate::sidecar::{parse_sidecar, sidecar_path, ReadingState};
use crate::{BookToSend, Error, Result};
use std::collections::HashMap;
use std::fs::{DirBuilder, File};
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const CHUNK: usize = 64 * 1024;
const PART: &str = ".kashkol-";
/// Where KOReader is on the e-readers that have its SSH server, and where books
/// are if its settings do not say
const PLACES: [(&str, &str, &[&str]); 3] = [
    (
        "Kindle",
        "/mnt/us/koreader",
        &["/mnt/us/books", "/mnt/us/documents"],
    ),
    ("Kobo", "/mnt/onboard/.adds/koreader", &["/mnt/onboard"]),
    (
        "PocketBook",
        "/mnt/ext1/applications/koreader",
        &["/mnt/ext1/Books", "/mnt/ext1"],
    ),
];
/// What KOReader keeps about its owner, in its own folder
const KEPT: &str = "settings.reader.lua defaults.custom.lua defaults.persistent.lua history.lua \
                    settings docsettings hashdocsettings history styletweaks patches";
const FORMATS: [&str; 9] = [
    "epub", "pdf", "mobi", "azw3", "azw", "fb2", "djvu", "cbz", "cbr",
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The private key
    pub key: PathBuf,
    /// Remembers which e-reader this is
    pub known_hosts: PathBuf,
    /// Where books are on the device. Found out if None.
    pub folder: Option<String>,
}

/// Ends the connection from another thread, whatever it is doing
#[derive(Clone, Default)]
pub struct SshStopper {
    stopped: Arc<AtomicBool>,
    master: Arc<Mutex<Option<Child>>>,
}

impl SshStopper {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.close();
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn close(&self) {
        if let Some(mut master) = self.lock().take() {
            let _ = master.kill();
            let _ = master.wait();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Child>> {
        self.master.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_open(&self) -> bool {
        matches!(self.lock().as_mut().map(Child::try_wait), Some(Ok(None)))
    }
}

/// A folder only for the socket of the connection
struct SocketFolder(PathBuf);

impl SocketFolder {
    fn new() -> Result<Self> {
        // The path of a socket can only have about 100 bytes, and ssh adds some
        let id = crate::device::random_id()?;
        let folder = std::env::temp_dir().join(format!("kashkol-{}", &id[..8]));
        DirBuilder::new().mode(0o700).create(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for SocketFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct SshDevice {
    config: SshConfig,
    stopper: SshStopper,
    socket: SocketFolder,
    info: DeviceInfo,
    koreader: String,
    folder: String,
}

/// For the shell of the device
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn check(config: &SshConfig) -> Result<()> {
    let is_plain = |text: &str, also: &str| {
        !text.is_empty()
            && !text.starts_with('-')
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
    };
    if !is_plain(&config.host, ".-:_%") {
        return Err(Error::Setup("the address is not a valid one".into()));
    }
    if !is_plain(&config.user, "._-") {
        return Err(Error::Setup("the user name is not a valid one".into()));
    }
    if !config.key.is_file() {
        return Err(Error::Setup("the key file is not there".into()));
    }
    match &config.folder {
        Some(folder) if !folder.starts_with('/') || folder.contains(['\n', '\0']) => Err(
            Error::Setup("the folder for books has to start with a /".into()),
        ),
        _ => Ok(()),
    }
}

/// Where the disk that a computer sees by USB begins, such as `/mnt/us`
fn disk_of(koreader: &str) -> &str {
    koreader
        .match_indices('/')
        .nth(2)
        .map_or(koreader, |(end, _)| &koreader[..end])
}

/// What ssh says when it cannot connect
fn connect_error(message: &str) -> Error {
    let has = |words: &[&str]| words.iter().any(|w| message.contains(w));
    if has(&["HOST IDENTIFICATION HAS CHANGED", "Host key verification"]) {
        Error::IdentityChanged
    } else if has(&["UNPROTECTED PRIVATE KEY", "bad permissions"]) {
        Error::Setup(
            "macOS refuses the key file, as others could read it. Run chmod 600 on it".into(),
        )
    } else if has(&["Permission denied", "Too many authentication"]) {
        Error::KeyRefused
    } else {
        let last = message.lines().map(str::trim).rfind(|l| !l.is_empty());
        Error::NotReachable(last.unwrap_or("no answer").to_owned())
    }
}

impl SshDevice {
    pub fn connect(config: SshConfig, stopper: SshStopper) -> Result<Self> {
        check(&config)?;
        let socket = open(&config, &stopper)?;
        let mut device = Self {
            info: DeviceInfo {
                name: "KOReader".into(),
                model: String::new(),
                app_version: String::new(),
                uuid: None,
                address: config.host.clone(),
                accepted_extensions: FORMATS.map(str::to_owned).to_vec(),
            },
            config,
            stopper,
            socket,
            koreader: String::new(),
            folder: String::new(),
        };
        device.look_around()?;
        Ok(device)
    }

    fn look_around(&mut self) -> Result<()> {
        let mut candidates: Vec<String> = self.config.folder.iter().cloned().collect();
        for (name, koreader, folders) in PLACES {
            let Some(settings) = self.koreader_settings(koreader)? else {
                continue;
            };
            self.info.name = name.into();
            self.info.model = name.into();
            self.koreader = koreader.into();
            if candidates.is_empty() {
                let settings = lua::parse(&settings).ok();
                let known = ["inbox_dir", "home_dir"]
                    .into_iter()
                    .filter_map(|key| settings.as_ref()?.str(key).map(str::to_owned));
                candidates.extend(known);
                candidates.extend(folders.iter().map(|f| (*f).to_owned()));
            }
            break;
        }
        if candidates.is_empty() {
            return Err(Error::Setup(
                "KOReader was not found there. Enter the folder for books in Settings".into(),
            ));
        }
        let list: Vec<String> = candidates.iter().map(|c| quote(c)).collect();
        let found = self.run(
            &format!(
                "for d in {}; do if [ -d \"$d\" ]; then echo \"$d\"; break; fi; done",
                list.join(" ")
            ),
            &[],
        )?;
        let found = String::from_utf8_lossy(&found);
        let folder = found.trim_end_matches('\n').trim_end_matches('/');
        if folder.is_empty() {
            return Err(Error::Setup(format!(
                "there is no folder {} on the e-reader",
                candidates[0]
            )));
        }
        self.folder = folder.to_owned();
        // What an earlier connection left behind when it was lost
        self.run(
            &format!(
                "find {} -type f -name '{PART}*.part' -exec rm -f {{}} \\; ; true",
                quote(&self.folder)
            ),
            &[],
        )?;
        Ok(())
    }

    /// None if KOReader is not there
    fn koreader_settings(&self, folder: &str) -> Result<Option<String>> {
        let folder = quote(folder);
        let ans = self.run(
            &format!("cd {folder} 2>/dev/null && echo there && cat settings.reader.lua 2>/dev/null; true"),
            &[],
        )?;
        let ans = String::from_utf8_lossy(&ans);
        Ok(ans.strip_prefix("there\n").map(str::to_owned))
    }

    fn command(&self, command: &str) -> Command {
        let mut ssh = ssh(&self.config, &self.socket.0);
        // Never a second connection of its own, should the first be gone
        ssh.args([
            "-o",
            "ControlMaster=no",
            "-o",
            "ProxyCommand=/usr/bin/false",
        ]);
        ssh.arg("--").arg(target(&self.config)).arg(command);
        ssh.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        ssh
    }

    fn failed(&self, status: ExitStatus, message: &[u8]) -> Error {
        if self.stopper.is_stopped() {
            return Error::Stopped;
        }
        if status.code() == Some(255) || status.code().is_none() || !self.stopper.is_open() {
            return Error::Disconnected;
        }
        Error::Protocol(String::from_utf8_lossy(message).trim().to_owned())
    }

    fn run(&self, command: &str, input: &[u8]) -> Result<Vec<u8>> {
        let mut child = self.command(command).spawn()?;
        let mut stdin = child.stdin.take();
        let output = std::thread::scope(|scope| {
            // At the same time, as the answer may begin before all is read
            scope.spawn(move || {
                if let Some(stdin) = &mut stdin {
                    let _ = stdin.write_all(input);
                }
            });
            child.wait_with_output()
        })?;
        if !output.status.success() {
            return Err(self.failed(output.status, &output.stderr));
        }
        Ok(output.stdout)
    }

    fn list(&self) -> Result<Vec<u8>> {
        let names: Vec<String> = FORMATS.iter().map(|f| format!("-iname '*.{f}'")).collect();
        let find = format!(
            "find . \\( -name '.?*' -o -name koreader \\) -prune -o -type f \\( {} \\)",
            names.join(" -o ")
        );
        // Not every e-reader has `stat`. `ls` starts once for each book, but
        // unlike `wc` it does not read them.
        self.run(
            &format!(
                "cd {} && if find . -prune -exec stat -c '%s %n' {{}} + >/dev/null 2>&1; \
                 then {find} -exec stat -c '%s %n' {{}} +; \
                 else {find} -print | while IFS= read -r f; do \
                 ls -lnd \"$f\" | {{ read -r a b c d size rest; printf '%s %s\\n' \"$size\" \"$f\"; }}; done; fi; true",
                quote(&self.folder)
            ),
            &[],
        )
    }

    /// When each file was last changed, None for those that are not there
    fn times(&self, paths: &[String]) -> Result<Vec<Option<i64>>> {
        let list: String = paths.iter().map(|path| format!("{path}\n")).collect();
        let ans = self.run(
            "while IFS= read -r f; do stat -c %Y \"$f\" 2>/dev/null || echo -; done",
            list.as_bytes(),
        )?;
        let ans = String::from_utf8_lossy(&ans);
        let mut lines = ans.lines();
        Ok(paths
            .iter()
            .map(|_| lines.next().and_then(|line| line.trim().parse().ok()))
            .collect())
    }

    /// The files with the reading progress: by where they would be beside the
    /// book, the full path of where they are. KOReader can also keep them in a
    /// folder of its own.
    fn sidecars(&self) -> Result<HashMap<String, String>> {
        let beside = format!("{}/", self.folder);
        let central = format!("{}/docsettings{beside}", self.koreader);
        let ans = self.run(
            &format!(
                "find {} {} -type f -name 'metadata.*.lua' 2>/dev/null; true",
                quote(&central),
                quote(&beside)
            ),
            &[],
        )?;
        Ok(String::from_utf8_lossy(&ans)
            .lines()
            .filter_map(|path| {
                let name = path
                    .strip_prefix(&central)
                    .or_else(|| path.strip_prefix(&beside))?;
                Some((name.to_owned(), path.to_owned()))
            })
            .collect())
    }

    /// What calibre and Kashkol wrote about books that came by Wi-Fi
    fn calibre_list(&self) -> Result<HashMap<String, serde_json::Value>> {
        let ans = self.run(
            &format!(
                "cd {} && cat metadata.calibre 2>/dev/null || cat .metadata.calibre 2>/dev/null; true",
                quote(&self.folder)
            ),
            &[],
        )?;
        let list: Vec<serde_json::Value> = serde_json::from_slice(&ans).unwrap_or_default();
        Ok(list
            .into_iter()
            .filter_map(|b| Some((b.get("lpath")?.as_str()?.to_owned(), b)))
            .collect())
    }

    fn put(
        &self,
        book: &BookToSend,
        file: &mut File,
        size: u64,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<()> {
        let path = &book.path_on_device;
        let folder = path.rsplit_once('/').map_or(".", |(folder, _)| folder);
        let part = format!("{folder}/{PART}{}.part", crate::device::random_id()?);
        let (part, folder) = (quote(&part), quote(folder));
        let mut child = self
            .command(&format!(
                "cd {} && mkdir -p {folder} && {{ cat > {part} && [ $(wc -c < {part}) -eq {size} ] \
                 && mv -f {part} {} || {{ rm -f {part}; exit 4; }}; }}",
                quote(&self.folder),
                quote(&format!("./{path}")),
            ))
            .spawn()?;
        let mut stdin = child.stdin.take();
        let mut buffer = vec![0; CHUNK];
        let mut sent = 0;
        while let Some(out) = &mut stdin {
            let got = file.read(&mut buffer)?;
            if got == 0 {
                break;
            }
            // Why it broke off is what the end of the command tells
            if out.write_all(&buffer[..got]).is_err() {
                break;
            }
            sent += got as u64;
            progress(sent.min(size), size);
        }
        drop(stdin);
        let output = child.wait_with_output()?;
        if output.status.success() {
            return Ok(());
        }
        match self.failed(output.status, &output.stderr) {
            Error::Protocol(message) => Err(Error::Refused {
                path: path.clone(),
                message: if message.is_empty() {
                    "not all of the book arrived".into()
                } else {
                    message
                },
            }),
            e => Err(e),
        }
    }
}

fn target(config: &SshConfig) -> String {
    format!("{}@{}", config.user, config.host)
}

/// With no settings but these, so that nothing of the user's own SSH setup is
/// used or changed
fn ssh(config: &SshConfig, socket: &Path) -> Command {
    let mut ssh = Command::new("/usr/bin/ssh");
    ssh.args(["-F", "none", "-T", "-x", "-a"]);
    ssh.arg("-S").arg(socket.join("s"));
    ssh.arg("-p").arg(config.port.to_string());
    ssh.arg("-i").arg(&config.key);
    let known = config.known_hosts.to_string_lossy().replace('"', "");
    ssh.arg("-o").arg(format!("UserKnownHostsFile=\"{known}\""));
    for option in [
        "GlobalKnownHostsFile=/dev/null",
        "StrictHostKeyChecking=accept-new",
        // By a name of its own, as routers hand out new addresses
        "HostKeyAlias=kashkol-ereader",
        "CheckHostIP=no",
        "UpdateHostKeys=no",
        "BatchMode=yes",
        "IdentitiesOnly=yes",
        "PreferredAuthentications=publickey",
        "ConnectTimeout=10",
        "ServerAliveInterval=8",
        "ServerAliveCountMax=3",
        "LogLevel=ERROR",
    ] {
        ssh.args(["-o", option]);
    }
    ssh
}

fn open(config: &SshConfig, stopper: &SshStopper) -> Result<SocketFolder> {
    let socket = SocketFolder::new()?;
    if let Some(folder) = config.known_hosts.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut command = ssh(config, &socket.0);
    command.args(["-o", "ControlMaster=yes", "-o", "ControlPersist=no"]);
    // It ends when its input does, so also when this program is killed
    command
        .arg("--")
        .arg(target(config))
        .arg("cat > /dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let start = Instant::now();
    loop {
        if stopper.is_stopped() || start.elapsed() > CONNECT_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if stopper.is_stopped() {
                Error::Stopped
            } else {
                Error::NotReachable("no answer".into())
            });
        }
        if child.try_wait()?.is_some() {
            let mut message = String::new();
            if let Some(err) = &mut child.stderr {
                let _ = err.read_to_string(&mut message);
            }
            return Err(connect_error(&message));
        }
        if socket.0.join("s").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    *stopper.lock() = Some(child);
    if stopper.is_stopped() {
        stopper.close();
        return Err(Error::Stopped);
    }
    Ok(socket)
}

impl Drop for SshDevice {
    fn drop(&mut self) {
        self.stopper.close();
    }
}

impl Link for SshDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn free_space(&mut self) -> Result<u64> {
        let ans = self.run(&format!("df -k {}", quote(&self.folder)), &[])?;
        free_from_df(&String::from_utf8_lossy(&ans))
            .ok_or_else(|| Error::Protocol("no free space in the answer".into()))
    }

    fn books(&mut self) -> Result<Vec<DeviceBook>> {
        let list = self.list()?;
        let known = self.calibre_list()?;
        let mut books = Vec::new();
        // A name that is not text cannot be one that came from here
        for line in list
            .split(|b| *b == b'\n')
            .filter_map(|l| std::str::from_utf8(l).ok())
        {
            let Some((size, path)) = line.split_once(" ./") else {
                continue;
            };
            let name = path.rsplit('/').next().unwrap_or(path);
            let entry = known.get(path);
            let text = |key: &str| Some(entry?.get(key)?.as_str()?.to_owned());
            books.push(DeviceBook {
                uuid: text("uuid"),
                title: text("title")
                    .unwrap_or_else(|| name.rsplit_once('.').map_or(name, |(n, _)| n).to_owned()),
                authors: entry
                    .and_then(|e| e.get("authors")?.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a.as_str().map(str::to_owned))
                    .collect(),
                size: size.trim().parse().ok(),
                path: path.to_owned(),
            });
        }
        books.sort_by_key(|b| b.title.to_lowercase());
        Ok(books)
    }

    fn send_book(&mut self, book: &BookToSend, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        let invalid = |reason: &str| Error::InvalidBook {
            path: book.path_on_device.clone(),
            reason: reason.into(),
        };
        check_path(&book.path_on_device, &self.info.accepted_extensions).map_err(invalid)?;
        let mut file = File::open(&book.file)?;
        let size = file.metadata()?.len();
        if size == 0 {
            return Err(invalid("the file is empty"));
        }
        let free = self.free_space()?;
        if free < size + SPARE_SPACE {
            return Err(Error::NoSpace { needed: size, free });
        }
        self.put(book, &mut file, size, progress)
    }

    fn finish_sending(&mut self) -> Result<()> {
        self.run("sync", &[]).map(|_| ())
    }

    fn delete_books(&mut self, paths: &[String]) -> Result<()> {
        let mut list = String::new();
        for path in paths {
            check_path(path, &self.info.accepted_extensions).map_err(|reason| {
                Error::InvalidBook {
                    path: path.clone(),
                    reason: reason.into(),
                }
            })?;
            if path.contains('\n') {
                return Err(Error::Protocol("a name with more than one line".into()));
            }
            list.push_str(path);
            list.push('\n');
        }
        self.run(
            &format!(
                "cd {} && while IFS= read -r f; do rm -f \"./$f\" || exit 1; done",
                quote(&self.folder)
            ),
            list.as_bytes(),
        )
        .map(|_| ())
    }

    fn reading_states(&mut self, paths: &[&str]) -> Result<Vec<Result<Option<ReadingState>>>> {
        // Anew each time, as books are read while the connection is open
        let sidecars = self.sidecars()?;
        let places: Vec<Option<&String>> = paths
            .iter()
            .map(|path| sidecars.get(&sidecar_path(path)))
            .collect();
        let there: Vec<&str> = places.iter().flatten().map(|p| p.as_str()).collect();
        let mut contents = self.read_files(&there)?.into_iter();
        Ok(places
            .iter()
            .map(
                |place| match place.and_then(|_| contents.next().flatten()) {
                    Some(text) if !text.is_empty() => parse_sidecar(&text).map(Some),
                    _ => Ok(None),
                },
            )
            .collect())
    }

    fn kashkol_books(&mut self, paths: &[&str]) -> Result<Vec<Option<KashkolBook>>> {
        let none = vec![None; paths.len()];
        // Kashkol runs on Kindles only
        if self.info.name != "Kindle" || self.koreader.is_empty() {
            return Ok(none);
        }
        let disk = disk_of(&self.koreader);
        let store = format!("{disk}/{}", kashkol::STORE);
        let done = format!("{store}/done");
        let history = format!("{store}/history.lua");
        let theirs = format!("{}/history.lua", self.koreader);
        let own: Vec<String> = paths
            .iter()
            .map(|path| {
                let full = format!("{}/{path}", self.folder);
                format!(
                    "{store}/docsettings{}",
                    sidecar_path(&kashkol::canonical(&full))
                )
            })
            .collect();
        let mut asked = vec![done.clone()];
        asked.extend(own.iter().cloned());
        let times = self.times(&asked)?;
        let Some(imported) = times[0] else {
            return Ok(none);
        };
        if times[1..].iter().all(Option::is_none) {
            return Ok(none);
        }
        let sidecars = self.sidecars()?;
        let other: Vec<String> = paths
            .iter()
            .map(|path| {
                sidecars
                    .get(&sidecar_path(path))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        let other_times = self.times(&other)?;
        let mut wanted: Vec<&str> = vec![&done, &history, &theirs];
        wanted.extend(
            own.iter()
                .zip(&times[1..])
                .filter(|(_, time)| time.is_some())
                .map(|(path, _)| path.as_str()),
        );
        let mut contents = self.read_files(&wanted)?.into_iter();
        let mut next = || contents.next().flatten().unwrap_or_default();
        if !kashkol::is_done(&next()) {
            return Ok(none);
        }
        let (history, theirs) = (kashkol::history(&next()), kashkol::history(&next()));
        Ok(paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let modified = times[i + 1]?;
                // A file that is damaged or half written says nothing
                let state = parse_sidecar(&next()).ok()?;
                let full = format!("{}/{path}", self.folder);
                let full = kashkol::canonical(&full);
                let newer = kashkol::is_newer(
                    (history.get(full.as_ref()).copied(), modified),
                    (theirs.get(full.as_ref()).copied(), other_times[i]),
                );
                Some(KashkolBook {
                    state,
                    newer,
                    imported,
                })
            })
            .collect())
    }

    fn files_to_back_up(&mut self) -> Result<Vec<DeviceFile>> {
        if self.koreader.is_empty() {
            return Err(Error::Protocol("KOReader was not found there".into()));
        }
        let disk = disk_of(&self.koreader);
        // Covers that KOReader can make again are left out, as they are large
        let ans = self.run(
            &format!(
                "cd {} && find {KEPT} -type f ! -name 'bookinfo_cache*' ! -name '*-shm' 2>/dev/null | sed 's#^#'{}'/#'; \
                 find {} -name koreader -prune -o -type f \\( -name 'metadata.*.lua' -o -name custom_metadata.lua \\) -print 2>/dev/null; \
                 find {} -type f ! -name '*-shm' ! -name '*.part' ! -name '*.before-merge' 2>/dev/null; true",
                quote(&self.koreader),
                quote(&self.koreader),
                quote(&format!("{disk}/")),
                quote(&format!("{disk}/{}", kashkol::STORE)),
            ),
            &[],
        )?;
        let mut files: Vec<DeviceFile> = ans
            .split(|b| *b == b'\n')
            .filter_map(|line| std::str::from_utf8(line).ok())
            .filter_map(|path| {
                // `find` keeps the / that its folder ended with
                let place = path.strip_prefix(disk)?.trim_start_matches('/');
                Some(DeviceFile {
                    path: path.to_owned(),
                    place: place.to_owned(),
                })
            })
            .collect();
        files.sort_by(|a, b| a.place.cmp(&b.place));
        // Kashkol's metadata files are found both ways
        files.dedup_by(|a, b| a.place == b.place);
        if files.is_empty() {
            return Err(Error::Protocol("KOReader has no files yet".into()));
        }
        Ok(files)
    }

    fn read_files(&mut self, paths: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let list: String = paths.iter().map(|path| format!("{path}\n")).collect();
        let mark = format!("kashkol-{}", crate::device::random_id()?);
        let ans = self.run(
            &format!("while IFS= read -r f; do cat \"$f\" 2>/dev/null; printf '\\n{mark} %s\\n' $?; done"),
            list.as_bytes(),
        )?;
        let mark = format!("\n{mark} ");
        let mut rest = ans.as_slice();
        paths
            .iter()
            .map(|_| {
                let end = rest
                    .windows(mark.len())
                    .position(|w| w == mark.as_bytes())
                    .ok_or(Error::Disconnected)?;
                let after = &rest[end + mark.len()..];
                let line = after
                    .iter()
                    .position(|b| *b == b'\n')
                    .ok_or(Error::Disconnected)?;
                let contents = (&after[..line] == b"0").then(|| rest[..end].to_vec());
                rest = &after[line + 1..];
                Ok(contents)
            })
            .collect()
    }

    fn keep_alive(&mut self) -> Result<()> {
        // ssh itself asks every few seconds
        if self.stopper.is_open() {
            Ok(())
        } else {
            Err(Error::Disconnected)
        }
    }

    fn eject(&mut self) -> Result<()> {
        self.stopper.close();
        Ok(())
    }

    fn can_return(&self) -> bool {
        true
    }

    fn reconnect(&mut self) -> Result<()> {
        self.stopper.close();
        self.socket = open(&self.config, &self.stopper)?;
        self.look_around()
    }
}

/// The number before the first percentage. Long device names push the numbers
/// to a line of their own.
fn free_from_df(text: &str) -> Option<u64> {
    let words: Vec<&str> = text
        .lines()
        .skip(1)
        .flat_map(str::split_whitespace)
        .collect();
    let percent = words.iter().position(|w| w.ends_with('%'))?;
    let kilobytes: u64 = words.get(percent.checked_sub(1)?)?.parse().ok()?;
    Some(kilobytes * 1024)
}

/// Makes a key for Kashkol alone, unless there is one, and returns its public half
pub fn make_key(path: &Path) -> Result<String> {
    let public = path.with_extension("pub");
    if !path.exists() {
        if let Some(folder) = path.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
        }
        // The kind that every version of KOReader's SSH server knows
        let output = Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ecdsa", "-N", "", "-C", "Kashkol", "-f"])
            .arg(path)
            .stdin(Stdio::null())
            .output()?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            return Err(Error::Setup(format!(
                "no key could be made: {}",
                message.trim()
            )));
        }
    }
    Ok(std::fs::read_to_string(public)?.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_space_from_df() {
        let kindle = "Filesystem           1K-blocks      Used Available Use% Mounted on\nfsp       6605804   1202320   5403484  18% /mnt/us\n";
        assert_eq!(free_from_df(kindle), Some(5_403_484 * 1024));
        let long = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/a-very-long-name\n   100 40 60 40% /mnt\n";
        assert_eq!(free_from_df(long), Some(60 * 1024));
        assert_eq!(free_from_df("df: no\n"), None);
    }

    #[test]
    fn disks() {
        for (disk, (_, koreader, _)) in ["/mnt/us", "/mnt/onboard", "/mnt/ext1"].iter().zip(PLACES)
        {
            assert_eq!(disk_of(koreader), *disk);
        }
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("It's $HOME"), r"'It'\''s $HOME'");
    }

    #[test]
    fn what_ssh_says() {
        let is = |text: &str| connect_error(text);
        assert!(matches!(
            is("root@1.2.3.4: Permission denied (publickey)."),
            Error::KeyRefused
        ));
        assert!(matches!(
            is("@@@\n@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed."),
            Error::IdentityChanged
        ));
        assert!(matches!(
            is("ssh: connect to host 1.2.3.4 port 2222: Host is down\r\n"),
            Error::NotReachable(m) if m.ends_with("Host is down")
        ));
    }

    #[test]
    fn settings_that_cannot_be() {
        let good = SshConfig {
            host: "192.168.1.50".into(),
            port: 2222,
            user: "root".into(),
            key: "/bin/sh".into(),
            ..SshConfig::default()
        };
        assert!(check(&good).is_ok());
        for bad in ["", "-oProxyCommand=x", "a b", "a;b"] {
            let host = SshConfig {
                host: bad.into(),
                ..good.clone()
            };
            let user = SshConfig {
                user: bad.into(),
                ..good.clone()
            };
            assert!(check(&host).is_err() && check(&user).is_err(), "{bad}");
        }
        let folder = Some("books".into());
        assert!(check(&SshConfig { folder, ..good }).is_err());
    }
}
