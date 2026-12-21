//! Tiny logger. Headless runs have no window to print into, so log lines also
//! go to a file when one is configured.

use std::{
    fs::OpenOptions,
    io::Write,
    path::Path,
    sync::{Mutex, OnceLock},
};
use time::{format_description::BorrowedFormatItem, macros::format_description, OffsetDateTime};

static LOG_FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

const TIMESTAMP: &[BorrowedFormatItem<'_>] =
    format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");

/// Starts appending log lines to `path` as well as stdout/stderr.
pub fn init_log_file(path: &Path) -> Result<(), String> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("could not open the log file {}: {}", path.display(), e))?;
    let _ = LOG_FILE.set(Mutex::new(file));
    Ok(())
}

fn timestamp() -> String {
    OffsetDateTime::now_utc()
        .format(TIMESTAMP)
        .unwrap_or_else(|_| "--------- --:--:--".to_string())
}

fn write_line(level: &str, message: &str) -> String {
    let line = format!("{} [{}] {}", timestamp(), level, message);
    if let Some(file) = LOG_FILE.get() {
        if let Ok(mut file) = file.lock() {
            let _ = writeln!(file, "{}", line);
            let _ = file.flush();
        }
    }
    line
}

pub fn info(message: impl AsRef<str>) {
    println!("{}", write_line("info", message.as_ref()));
}

pub fn warn(message: impl AsRef<str>) {
    eprintln!("{}", write_line("warn", message.as_ref()));
}

pub fn error(message: impl AsRef<str>) {
    eprintln!("{}", write_line("error", message.as_ref()));
}
