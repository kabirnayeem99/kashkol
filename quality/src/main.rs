// SPDX-License-Identifier: AGPL-3.0-only
//! The repository's own checks, whose limits may only tighten. Run by check.sh.

mod clippy;
mod lexer;
mod limits;
mod names;
mod numbers;
mod python;
mod repo;
mod words;

use std::io::{self, IsTerminal, Read, Write};
use std::process::{Command, ExitCode};

use repo::{Outcome, Result, root, unix_lines};

/// The exit status of a command line that cannot be read.
const USAGE_ERROR: u8 = 2;

const USAGE: &str = "usage: quality [-h] [--shrink] COMMAND ...";
const HELP: &str = "
Limits that may only tighten. Run by check.sh.

positional arguments:
  COMMAND
    files     source files over 800 lines, against large-files.txt
    clippy    cargo's JSON messages on stdin, against long-functions.txt
    numbers   unnamed numbers in Rust and Swift, against numbers.txt
    words     the names in the code, against the word list

options:
  -h, --help  show this help message and exit
  --shrink    lower or remove list entries, never add or raise one

example: ./check.sh --shrink files
";

/// The help of one command.
fn command_help(check: Check) -> String {
    let (name, what) = match check {
        Check::Files => (
            "files",
            "Source files over 800 lines, against large-files.txt.",
        ),
        Check::Clippy => (
            "clippy",
            "Cargo's JSON messages on stdin, against long-functions.txt. \
             On a terminal it runs check.sh clippy.",
        ),
        Check::Numbers => (
            "numbers",
            "Unnamed numbers in Rust and Swift, against numbers.txt.",
        ),
        Check::Words => (
            "words",
            "The names in the code, against the word list. Run by check.sh.",
        ),
    };
    let shrink = if check == Check::Words {
        "remove the lines of words.txt that nothing needs"
    } else {
        "lower or remove list entries, never add or raise one"
    };
    let new = if check == Check::Numbers {
        "  --new       write numbers.txt, only where there is none\n"
    } else {
        ""
    };
    let new_usage = if check == Check::Numbers {
        " [--new]"
    } else {
        ""
    };
    format!(
        "usage: quality {name} [-h] [--shrink]{new_usage}\n\n{what}\n\noptions:\n  \
         -h, --help  show this help message and exit\n  --shrink    {shrink}\n{new}\n\
         example: ./check.sh --shrink {name}\n"
    )
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Check {
    Files,
    Clippy,
    Numbers,
    Words,
}

#[derive(PartialEq, Debug)]
enum Asked {
    Help(Option<Check>),
    Run {
        check: Check,
        shrink: bool,
        new: bool,
    },
}

/// Whether `argument` is the option, which may be cut short.
fn is_option(argument: &str, option: &str) -> bool {
    argument.len() > "--".len() && option.starts_with(argument)
}

/// What the command line asks for; --shrink is taken before and after the command.
fn command_line(arguments: &[String]) -> Result<Asked> {
    let (mut check, mut shrink, mut new) = (None, false, false);
    let mut unknown = Vec::new();
    for argument in arguments {
        let text = argument.as_str();
        if text == "-h" || is_option(text, "--help") {
            return Ok(Asked::Help(check));
        }
        if is_option(text, "--shrink") {
            shrink = true;
        } else if check == Some(Check::Numbers) && is_option(text, "--new") {
            new = true;
        } else if check.is_some() || text.starts_with('-') {
            unknown.push(text);
        } else {
            check = Some(match text {
                "files" => Check::Files,
                "clippy" => Check::Clippy,
                "numbers" => Check::Numbers,
                "words" => Check::Words,
                _ => {
                    return Err(format!(
                        "argument COMMAND: invalid choice: '{text}' \
                         (choose from 'files', 'clippy', 'numbers', 'words')"
                    ));
                }
            });
        }
    }
    let Some(check) = check else {
        return Err("the following arguments are required: COMMAND".into());
    };
    if !unknown.is_empty() {
        return Err(format!("unrecognized arguments: {}", unknown.join(" ")));
    }
    Ok(Asked::Run { check, shrink, new })
}

/// Shrinking needs a fresh clippy run, which check.sh knows how to do.
fn run_check_sh(shrink: bool) -> Result<Outcome> {
    let mut command = Command::new(root().join("check.sh"));
    command.arg("clippy");
    if shrink {
        command.arg("--shrink");
    }
    let status = command.status().map_err(|error| error.to_string())?;
    Ok(Outcome {
        status: status
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .unwrap_or(1),
        ..Outcome::default()
    })
}

/// Does one check.
fn run(check: Check, shrink: bool, new: bool) -> Result<Outcome> {
    match check {
        Check::Files => limits::check_files(shrink),
        Check::Numbers => limits::check_numbers(shrink, new),
        Check::Words => words::check_words(shrink),
        Check::Clippy if io::stdin().is_terminal() => run_check_sh(shrink),
        Check::Clippy => {
            let mut input = String::new();
            io::stdin()
                .read_to_string(&mut input)
                .map_err(|error| error.to_string())?;
            clippy::check_clippy(&unix_lines(input), shrink)
        }
    }
}

/// The usage line above an error: the words check has one of its own.
fn usage(arguments: &[String]) -> &'static str {
    let command = arguments.iter().find(|a| !a.starts_with('-'));
    match command {
        Some(command) if command == "words" => "usage: quality words [-h] [--shrink]",
        _ => USAGE,
    }
}

/// What the command line's arguments come to.
fn outcome(arguments: &[String]) -> Outcome {
    let asked = match command_line(arguments) {
        Ok(asked) => asked,
        Err(error) => {
            let usage = usage(arguments);
            return Outcome {
                status: USAGE_ERROR,
                err: format!("{usage}\nquality: error: {error}\n"),
                ..Outcome::default()
            };
        }
    };
    let (check, shrink, new) = match asked {
        Asked::Run { check, shrink, new } => (check, shrink, new),
        Asked::Help(check) => {
            let help = check.map_or_else(|| format!("{USAGE}\n{HELP}"), command_help);
            return Outcome {
                out: help,
                ..Outcome::default()
            };
        }
    };
    run(check, shrink, new).unwrap_or_else(|error| Outcome {
        status: 1,
        err: format!("quality: {error}\n"),
        ..Outcome::default()
    })
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let said = outcome(&arguments);
    let mut out = io::stdout().lock();
    // Where nobody reads on, such as into head, there is nothing to say
    if out
        .write_all(said.out.as_bytes())
        .and_then(|()| out.flush())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    if io::stderr().write_all(said.err.as_bytes()).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(said.status)
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
