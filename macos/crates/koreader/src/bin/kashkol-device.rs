use kashkol_koreader::{BookToSend, Error, ServerConfig, WirelessDevice, WirelessServer};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "Usage: kashkol-device [--port N] [--password P] [--no-progress] [BOOK FILE]...

Waits for KOReader to connect, lists the books on it with their reading
progress, then sends the specified books. Nothing on the device is deleted.";

struct Options {
    port: Option<u16>,
    password: String,
    progress: bool,
    files: Vec<PathBuf>,
}

fn options() -> Result<Options, String> {
    let mut ans = Options {
        port: None,
        password: String::new(),
        progress: true,
        files: Vec::new(),
    };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .and_then(|v| v.into_string().ok())
                .ok_or_else(|| format!("{} needs a value", arg.to_string_lossy()))
        };
        match arg.to_str() {
            Some("--port") => ans.port = Some(value()?.parse().map_err(|_| "bad port number")?),
            Some("--password") => ans.password = value()?,
            Some("--no-progress") => ans.progress = false,
            Some(s) if s.starts_with('-') => return Err(USAGE.into()),
            _ => {
                let path = PathBuf::from(&arg);
                if !path.is_file() {
                    return Err(format!("not a file: {}", path.display()));
                }
                ans.files.push(path);
            }
        }
    }
    Ok(ans)
}

fn book_for(file: PathBuf) -> BookToSend {
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (title, author) = match stem.rsplit_once(" - ") {
        Some((title, author)) => (title.to_owned(), author.to_owned()),
        None => (stem, "Unknown".into()),
    };
    let path_on_ereader = file
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    BookToSend {
        uuid: format!("kashkol-prototype:{path_on_ereader}"),
        path_on_ereader,
        title,
        authors: vec![author],
        file,
        ..BookToSend::default()
    }
}

fn use_ereader(device: &mut WirelessDevice, options: Options) -> Result<(), Error> {
    let info = device.info();
    println!("Connected: {} (KOReader {})", info.name, info.app_version);
    println!("Free space: {} MB", device.free_space()? / 1_000_000);
    let books = device.books()?;
    println!("Books in its list: {}", books.len());
    for book in &books {
        println!(
            "  {} - {}  [{}]",
            book.title,
            book.authors.join(", "),
            book.path
        );
        if !options.progress {
            continue;
        }
        match device.sidecar(&book.path) {
            Ok(None) => println!("      not opened yet, or progress is stored elsewhere"),
            Ok(Some(s)) => println!(
                "      {:.0}%  status: {}  rating: {:?}  highlights: {}",
                s.progress.unwrap_or(0.0),
                format!("{:?}", s.status).replace("SetAside", "OnHold"),
                s.rating,
                s.highlights.len()
            ),
            Err(e @ Error::Sidecar(_)) => println!("      {e}"),
            Err(e) => return Err(e),
        }
    }
    for file in options.files {
        let book = book_for(file);
        println!("Sending {}", book.path_on_ereader);
        let mut shown = 0;
        device.send_book(&book, &mut |sent, total| {
            let percent = sent * 100 / total;
            if percent >= shown + 10 || sent == total {
                shown = percent;
                println!("  {percent}%");
            }
        })?;
        println!("  received by the device");
    }
    Ok(())
}

fn run(options: Options) -> Result<(), Error> {
    let server = WirelessServer::start(ServerConfig {
        port: options.port,
        password: options.password.clone(),
        library_name: "Kashkol".into(),
        library_uuid: "kashkol-prototype".into(),
        discoverable: true,
    })?;
    println!("Waiting for KOReader on port {}.", server.port());
    if !server.is_first_to_be_found() {
        println!("Another program, probably calibre, is also answering KOReader. Close it first.");
    }
    let mut device = server.accept()?;
    use_ereader(&mut device, options)?;
    device.eject()?;
    println!("Done, disconnected.");
    Ok(())
}

fn main() -> ExitCode {
    let ans = options().and_then(|o| run(o).map_err(|e| e.to_string()));
    match ans {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
