//! scryned's log (spec 011 R6.5, R7.1): stderr, or for a detached daemon
//! `<state dir>/scryned.log`, rotated to `scryned.log.1` at 10 MB. It is
//! never the protocol stream.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The size at which the log file is rotated.
pub const ROTATE_AT: u64 = 10 << 20;
pub const LOG_FILE: &str = "scryned.log";

/// The log file stderr points to, when there is one.
static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Writes a log line: `scryned` and a [`format_args!`] message.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::line(format_args!($($arg)*)) };
}

/// Points stderr, which every log line and panic goes to, at `path`.
pub fn to_file(path: &Path) -> io::Result<()> {
    rotate_if_full(path, ROTATE_AT)?;
    redirect(path)?;
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.to_path_buf());
    Ok(())
}

fn redirect(path: &Path) -> io::Result<()> {
    let file = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    // SAFETY: both descriptors are open; dup2 replaces stderr atomically.
    if unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Moves `path` to `path.1` once it holds `max` bytes. Says whether it did.
pub fn rotate_if_full(path: &Path, max: u64) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(meta) if meta.len() >= max => {
            let mut old = path.as_os_str().to_owned();
            old.push(".1");
            fs::rename(path, old)?;
            Ok(true)
        }
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn line(args: fmt::Arguments) {
    eprintln!("{} scryned[{}]: {args}", utc_now(), std::process::id());
    let file = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(path) = file.as_deref()
        && rotate_if_full(path, ROTATE_AT).unwrap_or(false)
    {
        let _ = redirect(path);
    }
}

/// The time as `2026-11-14T09:30:00Z`.
fn utc_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (year, month, day) = civil(i64::try_from(days).unwrap_or(0));
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The proleptic Gregorian date `days` after 1970-01-01 (Howard Hinnant's
/// `civil_from_days`).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_days() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_771), (2026, 11, 14));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn a_full_log_moves_aside() {
        let dir = std::env::temp_dir().join(format!("scryned-log-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(LOG_FILE);
        fs::write(&path, b"12345").unwrap();
        assert!(!rotate_if_full(&path, 6).unwrap());
        assert!(rotate_if_full(&path, 5).unwrap());
        assert!(!path.exists());
        assert_eq!(fs::read(dir.join("scryned.log.1")).unwrap(), b"12345");
        assert!(!rotate_if_full(&path, 5).unwrap(), "a missing log is not full");
        fs::remove_dir_all(&dir).unwrap();
    }
}
