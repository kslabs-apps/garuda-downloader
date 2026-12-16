//! The DEV build's log file, so a tester can send what happened (DM-009's slow tiny download left nothing to read
//! on Windows). Lines are `unix-seconds.millis message`, in `<data folder>/logs/ksdm.log`; the file is cut back when it
//! passes 1 MB. The production build writes nothing.
#![cfg_attr(not(feature = "dev"), allow(dead_code))]
use std::io::Write;
use std::path::{Path, PathBuf};

const LIMIT: u64 = 1_000_000;

/// Where the log is for this build: the app's data folder, `logs/ksdm.log`.
pub fn path() -> Option<PathBuf> {
    crate::handoff::data_dir_without_tauri().map(|d| d.join("logs").join("ksdm.log"))
}

/// Adds one line to `file`; failures are ignored (a log must never break a download).
pub fn append(file: &Path, message: &str) {
    let _ = (|| -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if std::fs::metadata(file).map(|m| m.len() > LIMIT).unwrap_or(false) {
            std::fs::remove_file(file)?;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
        writeln!(f, "{}.{:03} {message}", now.as_secs(), now.subsec_millis())
    })();
}

/// A line in the DEV build's log (and on stderr); nothing in a production build.
#[allow(unused_variables)]
pub fn line(message: &str) {
    #[cfg(feature = "dev")]
    {
        eprintln!("{message}");
        if let Some(file) = path() {
            append(&file, message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("devlog_test.rs");
}
