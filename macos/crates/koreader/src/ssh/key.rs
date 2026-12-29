//! The SSH key of Kashkol

use crate::{Error, Result};
use std::fs::DirBuilder;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::{Command, Stdio};

const OWNER_ONLY: u32 = 0o700;

/// Makes a key for Kashkol alone, unless there is one, and returns its public half
pub fn make_key(path: &Path) -> Result<String> {
    let public = path.with_extension("pub");
    if !path.exists() {
        if let Some(folder) = path.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(OWNER_ONLY)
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
