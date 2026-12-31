// Developed by @davdxpx
//! The files 1.2 keeps, typed. Each record keeps the fields it does not name in `extra`, and writes them back, so a newer or an
//! older builder never loses what the other wrote. A field is typed here only when the Python builder always writes it.

use crate::json::{read_json, set_aside, write_json};
use crate::{LINUX, data_dir, env_var, home_from, xdg_dir};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

pub fn settings_file() -> PathBuf {
    settings_file_from(&env_var, LINUX)
}
/// The settings file: on Linux `$XDG_CONFIG_HOME/PeanutsNativeBuilder/settings.json`, on Windows `%USERPROFILE%\.peanuts_builder_win.json`
/// as 1.2 keeps it.
pub fn settings_file_from(
    var: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    linux: bool,
) -> PathBuf {
    if linux {
        xdg_dir(var, "XDG_CONFIG_HOME", ".config")
            .join("PeanutsNativeBuilder")
            .join("settings.json")
    } else {
        home_from(var).join(".peanuts_builder_win.json")
    }
}
pub fn library_file() -> PathBuf {
    data_dir().join("library.json")
}
pub fn devices_file() -> PathBuf {
    data_dir().join("devices.json")
}
pub fn queue_file() -> PathBuf {
    data_dir().join("queue.json")
}
pub fn watched_file() -> PathBuf {
    data_dir().join("watched.json")
}
pub fn saves_dir() -> PathBuf {
    data_dir().join("saves")
}
pub fn saves_index_file() -> PathBuf {
    saves_dir().join("seen.json")
}
/// `devices/<serial>/`, the serial made safe for a folder name.
pub fn device_dir(serial: &str) -> PathBuf {
    data_dir().join("devices").join(serial_dir(serial))
}

/// A serial as a folder name: every character but letters, digits, `_`, `.` and `-` becomes `_` (Python's `[^\w.-]`),
/// avoiding empty names, `.`/`..`, trailing dots/spaces, and Windows reserved device names (`CON`, `NUL`, `COM1`..`9`, `LPT1`..`9`).
pub fn serial_dir(serial: &str) -> String {
    let mut out: String = serial
        .trim_end_matches(['.', ' '])
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    while out.ends_with(['.', ' ']) {
        out.pop();
    }
    if out.is_empty() || out == "." || out == ".." {
        return "_device".into();
    }
    let stem = out.split('.').next().unwrap_or(&out).to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    if reserved {
        out.push('_');
    }
    out
}

/// (the file's content, whether the file was there). A file that cannot be read, or fails `ok`, is set aside as `<name>.broken`
/// and the default is given.
fn load_or_set_aside<T: DeserializeOwned + Default>(
    path: &Path,
    ok: impl Fn(&T) -> bool,
) -> (T, bool) {
    match read_json::<T>(path) {
        None => (T::default(), false),
        Some(Ok(v)) if ok(&v) => (v, true),
        Some(_) => {
            set_aside(path);
            (T::default(), true)
        }
    }
}

// ---- Settings: settings_file() ----

macro_rules! settings {
    ($($field:ident $key:literal $default:literal,)*) => {
        /// The settings (`PREFS` in `builder_app.py`). Every one is a string; a missing or non-string value is its default.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings {
            $(pub $field: String,)*
            /// The whole file as it was read; the fields above replace their keys on write.
            pub file: Map<String, Value>,
        }

        impl Default for Settings {
            fn default() -> Self {
                Self::from_map(Map::new())
            }
        }

        impl Settings {
            fn from_map(file: Map<String, Value>) -> Self {
                let get = |key: &str, default: &str| match file.get(key) {
                    Some(Value::String(s)) => s.clone(),
                    _ => default.to_string(),
                };
                Self { $($field: get($key, $default),)* file }
            }

            fn to_map(&self) -> Map<String, Value> {
                let mut map = self.file.clone();
                $(
                    if $key != "gameFolder" || map.contains_key($key) || self.$field != $default {
                        map.insert($key.to_string(), Value::String(self.$field.clone()));
                    }
                )*
                map
            }
        }
    };
}

settings! {
    theme "theme" "System",
    motion "motion" "System",
    keys "keys" "",
    output "output" "",
    game_folder "gameFolder" "off",
    jobs "jobs" "",
    window "window" "",
    on_connect "onConnect" "Show what it needs",
    backup_saves "backupSaves" "on",
    continue_saves "continueSaves" "on",
    live_log "liveLog" "off",
}

impl Settings {
    /// A file that is missing or cannot be read gives the defaults; it is not set aside (as 1.2 does).
    pub fn load(path: &Path) -> Self {
        match read_json::<Value>(path) {
            Some(Ok(Value::Object(map))) => Self::from_map(map),
            _ => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_json(path, &self.to_map(), 2)
    }
}

// ---- The library: library.json ----

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub packs: Vec<Pack>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One built pack. 1.2 writes `app`, `name`, `version`, `kind`, `inputs`, `pack`, `game`, `options`, `took`, `finished`,
/// `builder`, `peanuts`, `dlc`, `profile`, `size` and `stamp` too (`library.record_from`); some may be null.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pack {
    pub id: String,
    /// The pack's folder.
    pub pack: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Library {
    /// (the library, whether the file was there).
    pub fn load(path: &Path) -> (Self, bool) {
        load_or_set_aside(path, |l: &Self| {
            l.packs
                .iter()
                .all(|p| !p.id.is_empty() && !p.pack.is_empty())
        })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_json(path, self, 2)
    }
}

// ---- The devices: devices.json ----

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Devices {
    pub devices: Vec<Device>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One device the PC knows. 1.2 writes `name`, `firstSeen`, `lastSeen`, `model`, `maker`, `android`, `gpu`, `apps`, `app`,
/// `appVersion`, `free`, `whole`, `inventory` and `link` as it learns them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Device {
    pub serial: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Devices {
    pub fn load(path: &Path) -> Self {
        load_or_set_aside(path, |d: &Self| {
            d.devices.iter().all(|d| !d.serial.is_empty())
        })
        .0
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_json(path, self, 2)
    }
}

// ---- The task list: queue.json, a list of the waiting tasks ----

/// The kinds of device task (`tasks.DEVICE_KINDS`).
pub const DEVICE_KINDS: [&str; 5] = ["copy", "clean", "move", "scan", "saves"];

/// One waiting task: a build (`inputs`, `game`, `options`) or a device task (`serial`, `package`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Task {
    pub id: String,
    /// 1.0 wrote builds without a kind: they read as "build".
    #[serde(default = "build_kind")]
    pub kind: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn build_kind() -> String {
    "build".into()
}

impl Task {
    /// What `build_queue.saved_ok` accepts.
    pub fn is_valid(&self) -> bool {
        let is = |key: &str, test: fn(&Value) -> bool| self.extra.get(key).is_some_and(test);
        if self.kind == "build" {
            is("inputs", Value::is_array)
                && is("game", Value::is_object)
                && is("options", Value::is_object)
        } else {
            DEVICE_KINDS.contains(&self.kind.as_str())
                && is("serial", Value::is_string)
                && is("package", Value::is_string)
        }
    }

    pub fn load_all(path: &Path) -> Vec<Self> {
        load_or_set_aside(path, |tasks: &Vec<Self>| tasks.iter().all(Self::is_valid)).0
    }

    pub fn save_all(path: &Path, tasks: &[Self]) -> io::Result<()> {
        write_json(path, tasks, 1)
    }
}

// ---- Watched folders: watched.json ----

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Watched {
    pub folders: Vec<String>,
    /// Every game file seen, by its path.
    pub files: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One game file seen in a watched folder. 1.2 writes `title` and `dismissed` too.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WatchedFile {
    pub size: u64,
    pub mtime: Number,
    /// The game's title ID; "" when the file could not be read.
    pub app: String,
    /// "base", "update", "dlc" or "".
    pub kind: String,
    pub version: u64,
    pub name: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Watched {
    /// An entry that lacks a field is left out: it is read again.
    pub fn load(path: &Path) -> Self {
        let (mut w, _) = load_or_set_aside(path, |_: &Self| true);
        w.files.retain(|_, f| WatchedFile::deserialize(&*f).is_ok());
        w
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_json(path, self, 1)
    }

    pub fn file(&self, path: &str) -> Option<WatchedFile> {
        self.files
            .get(path)
            .and_then(|f| WatchedFile::deserialize(f).ok())
    }

    pub fn set_file(&mut self, path: &str, file: &WatchedFile) {
        self.files.insert(
            path.to_string(),
            serde_json::to_value(file).expect("a WatchedFile is JSON"),
        );
    }
}

// ---- The saves store: saves/seen.json and saves/<TITLE ID>/<serial>/<time>.json ----

/// `seen.json`: {serial: {title ID: {"id", "no"}}}, kept as read so nothing in it is lost.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SavesIndex(pub Map<String, Value>);

/// For one game on one device: the backup the PC last saw on it or gave it (`id`), and another device's save the user did
/// not want there (`no`).
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub id: Option<String>,
    pub no: Option<String>,
}

impl SavesIndex {
    /// A file that is missing or cannot be read is empty; it is not set aside (as 1.2 does).
    pub fn load(path: &Path) -> Self {
        match read_json::<Value>(path) {
            Some(Ok(Value::Object(map))) => Self(map),
            _ => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_json(path, self, 1)
    }

    /// {title ID: what was seen} for one device; entries that are not objects are left out.
    pub fn seen(&self, serial: &str) -> BTreeMap<String, Seen> {
        let Some(Value::Object(games)) = self.0.get(serial) else {
            return BTreeMap::new();
        };
        games
            .iter()
            .filter(|(_, e)| e.is_object())
            .filter_map(|(t, e)| Some((t.clone(), Seen::deserialize(e).ok()?)))
            .collect()
    }

    /// Notes the backup the device holds now (`id`) or the save the user did not want on it (`no`).
    pub fn see(&mut self, serial: &str, title_id: &str, id: Option<&str>, no: Option<&str>) {
        let games = object(
            self.0
                .entry(serial)
                .or_insert_with(|| Value::Object(Map::new())),
        );
        let entry = object(
            games
                .entry(title_id.to_uppercase())
                .or_insert_with(|| Value::Object(Map::new())),
        );
        if let Some(id) = id {
            entry.insert("id".into(), id.into());
        }
        if let Some(no) = no {
            entry.insert("no".into(), no.into());
        }
    }
}

fn object(v: &mut Value) -> &mut Map<String, Value> {
    if !v.is_object() {
        *v = Value::Object(Map::new());
    }
    v.as_object_mut().expect("just made an object")
}

/// One backup of a game on a device. 1.2 writes `title_id`, `serial`, `package`, `made`, `changed` and `why` too.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveRecord {
    /// By path relative to the app's saves folder.
    pub files: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One file of a backup; its content is `saves/objects/<sha256>`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedFile {
    pub sha256: String,
    pub size: u64,
    pub time: Number,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl SaveRecord {
    /// None when the file is missing or cannot be read: the backup is left out, never set aside.
    pub fn load(path: &Path) -> Option<Self> {
        read_json(path)?.ok()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_json(path, self, 1)
    }

    /// The files whose entry reads as a `SavedFile`.
    pub fn saved_files(&self) -> Vec<(String, SavedFile)> {
        self.files
            .iter()
            .filter_map(|(p, f)| Some((p.clone(), SavedFile::deserialize(f).ok()?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_dir_blocks_traversal_and_reserved_names() {
        assert_eq!(serial_dir("THOR123"), "THOR123");
        assert_eq!(serial_dir("192.168.1.5:5555"), "192.168.1.5_5555");
        assert_eq!(serial_dir("emulator-5554"), "emulator-5554");
        assert_eq!(serial_dir(""), "_device");
        assert_eq!(serial_dir("."), "_device");
        assert_eq!(serial_dir(".."), "_device");
        assert_eq!(serial_dir("CON"), "CON_");
        assert_eq!(serial_dir("nul.txt"), "nul.txt_");
        assert_eq!(serial_dir("com1"), "com1_");
        assert_eq!(serial_dir("abc... "), "abc");
    }
}
