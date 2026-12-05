// Developed by @davdxpx
//! The PC that looks after devices (docs/plan): the hub's records, the inventory, copies, saves, problem reports, set up and the PC
//! link, without a window. Every function that reaches a device blocks: the window runs it on a thread. The hub's model takes the
//! results back and queues events ([`devices::HubEvent`]) for the window to drain.
//!
//! Every file is the one 1.2 reads and writes in `pnb_core::data_dir()`; each function takes that folder as `data`, so tests use
//! their own.

pub mod devices;
pub mod inventory;
pub mod pclink;
pub mod reports;
pub mod saves;
pub mod setup;
pub mod tasks;
pub mod transfers;

pub use pnb_adb::{self, Adb};

use serde_json::{Map, Value};
use std::fmt;
use std::path::Path;
use std::time::Duration;

/// What did not happen, with words for the screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// From adb or the app's control interface: no server, no answer, a game running ([`pnb_adb::Error::GameRunning`]), no control
    /// interface.
    Adb(pnb_adb::Error),
    /// A copy, move or removal that did not happen.
    Transfer(String),
    /// Stopped on the user's word, or a cable pulled.
    Stopped,
    /// Not enough space: the bytes still needed.
    NoRoom { needed: u64, text: String },
    /// Copies over 1 GB to a device below 20 % that is not charging ask first.
    LowBattery(String),
    /// A backup or a restore that did not happen.
    Save(String),
    /// The app builds a game on the device: nothing is backed up or put back until it is done.
    AppBuilding(String),
    /// adb may not read a file of the save.
    Unreadable(String),
    /// A step of the setup that did not happen.
    Setup(String),
}

impl Error {
    pub fn text(&self) -> &str {
        match self {
            Error::Adb(e) => e.text(),
            Error::Stopped => "Stopped",
            Error::NoRoom { text, .. } => text,
            Error::Transfer(t)
            | Error::LowBattery(t)
            | Error::Save(t)
            | Error::AppBuilding(t)
            | Error::Unreadable(t)
            | Error::Setup(t) => t,
        }
    }

    /// A game runs on the device: the work waits until it is closed.
    pub fn game_running(&self) -> bool {
        matches!(self, Error::Adb(pnb_adb::Error::GameRunning(_)))
    }

    /// What 1.2 raised as an adb.AdbError: the device, the app, a save or a setup step said no.
    pub fn is_adb(&self) -> bool {
        matches!(
            self,
            Error::Adb(_)
                | Error::Save(_)
                | Error::AppBuilding(_)
                | Error::Unreadable(_)
                | Error::Setup(_)
        )
    }

    pub(crate) fn game(text: &str) -> Self {
        Error::Adb(pnb_adb::Error::GameRunning(text.into()))
    }

    pub(crate) fn adb(text: impl Into<String>) -> Self {
        Error::Adb(pnb_adb::Error::Adb(text.into()))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

impl std::error::Error for Error {}

impl From<pnb_adb::Error> for Error {
    fn from(e: pnb_adb::Error) -> Self {
        match e {
            pnb_adb::Error::Stopped => Error::Stopped,
            e => Error::Adb(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) const SHELL: Duration = Duration::from_secs(30);

/// Seconds since 1970, as Python's `time.time()`.
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// `time.strftime(format, time.localtime(t))`.
pub fn local(t: f64, format: &str) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(t.floor() as i64, 0).single() {
        Some(at) => at.format(format).to_string(),
        None => String::new(),
    }
}

/// Seconds since 1970 of a local `%Y-%m-%dT%H:%M:%S`.
pub fn parse_local(text: &str) -> Option<f64> {
    use chrono::TimeZone;
    let naive = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S").ok()?;
    Some(
        chrono::Local
            .from_local_datetime(&naive)
            .earliest()?
            .timestamp() as f64,
    )
}

/// The local day of a time.
pub(crate) fn local_date(t: f64) -> chrono::NaiveDate {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(t.floor() as i64, 0)
        .single()
        .map_or(chrono::NaiveDate::MIN, |at| at.date_naive())
}

/// The SHA-256 of a PC file, as hex; `stop()` true stops at the next MB.
pub fn sha256_file(path: &Path, stop: Option<&dyn Fn() -> bool>) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let cannot =
        |e: std::io::Error| Error::Transfer(format!("{} cannot be read ({e})", path.display()));
    let mut f = std::fs::File::open(path).map_err(cannot)?;
    let mut h = Sha256::new();
    let mut block = vec![0u8; 1 << 20];
    loop {
        if stop.is_some_and(|s| s()) {
            return Err(Error::Stopped);
        }
        let n = f.read(&mut block).map_err(cannot)?;
        if n == 0 {
            break;
        }
        h.update(&block[..n]);
    }
    Ok(hex(&h.finalize()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The data folder's `devices/<serial>/`: copy records and fetched logs of one device.
pub fn device_dir(data: &Path, serial: &str) -> std::path::PathBuf {
    data.join("devices").join(pnb_core::serial_dir(serial))
}

/// A file written whole beside it, then put in its place.
pub(crate) fn write_text(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// A file's time in seconds; 0 when it cannot be read.
pub(crate) fn mtime(path: &Path) -> f64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Gives a PC file a time (`os.utime`).
pub(crate) fn set_mtime(path: &Path, secs: f64) {
    if let Ok(f) = std::fs::File::options().write(true).open(path) {
        let _ = f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs_f64(secs.max(0.0)));
    }
}

// ---- reading JSON as 1.2's dicts are read ----

/// A JSON object's field as a string ("" for anything else).
pub(crate) fn s<'a>(m: &'a Map<String, Value>, key: &str) -> &'a str {
    m.get(key).and_then(Value::as_str).unwrap_or("")
}

/// A JSON object's field as an object (empty for anything else).
pub(crate) fn obj<'a>(m: &'a Map<String, Value>, key: &str) -> &'a Map<String, Value> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    m.get(key)
        .and_then(Value::as_object)
        .unwrap_or_else(|| EMPTY.get_or_init(Map::new))
}

/// A JSON object's field as a list (empty for anything else).
pub(crate) fn list<'a>(m: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    m.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Python's truth of a field.
pub(crate) fn truthy(m: &Map<String, Value>, key: &str) -> bool {
    m.get(key).is_some_and(pnb_adb::control::truthy)
}

/// A field as a number (0 for anything else).
pub(crate) fn num(m: &Map<String, Value>, key: &str) -> f64 {
    m.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}
