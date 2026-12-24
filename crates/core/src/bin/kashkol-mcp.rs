use kashkol_core::mcp::McpServer;
use kashkol_library::Library;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(folder), None) = (args.next(), args.next()) else {
        eprintln!("Usage: kashkol-mcp LIBRARY_FOLDER");
        return ExitCode::FAILURE;
    };
    let library = match Library::open(PathBuf::from(folder)) {
        Ok(library) => library,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let ans = McpServer::new(library).run(std::io::stdin().lock(), std::io::stdout().lock());
    match ans {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
