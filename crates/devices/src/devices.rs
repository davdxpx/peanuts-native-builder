// Developed by @davdxpx
//! Devices: every phone or handheld that plays Peanuts Native, known by its ro.serialno while it is plugged in and while it is away
//! (docs/plan/devices.md). It reaches devices only through adb.
//!
//! [`Hub`] is the window's model: the devices the adb server sees, joined with the ones the PC remembers. It does no device work
//! itself: [`Hub::seen`] names the connections to [`probe`] on a thread, [`Hub::probed`] takes the answer, and the hub queues
//! [`HubEvent`]s for the window to drain with [`Hub::take_events`].

use crate::{Adb, Result, SHELL, device_dir, list, num, s, truthy};
use adb::{Connection, control, words};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// The first Peanuts Native with the control interface.
pub const FIRST_CONTROL: [u64; 3] = [0, 1, 10];
/// Settings › Devices › When a device connects.
pub const SHOW: &str = "Show what it needs";
pub const BRING: &str = "Bring it up to date without asking";
pub const NOTHING: &str = "Do nothing";

pub type Record = Map<String, Value>;

// ---- Records, without a window ----

pub fn devices_file(data: &Path) -> PathBuf {
    data.join("devices.json")
}

/// The records. A file that cannot be read is set aside as `<name>.broken` and the list starts empty.
pub fn load(path: &Path) -> Vec<Record> {
    base::Devices::load(path)
        .devices
        .into_iter()
        .filter_map(|d| match serde_json::to_value(d) {
            Ok(Value::Object(m)) => Some(m),
            _ => None,
        })
        .collect()
}

/// Written whole beside it, then put in its place, so a crash never leaves half a file.
pub fn save(path: &Path, records: &[Record]) -> std::io::Result<()> {
    base::write_json(path, &json!({ "devices": records }), 2)
}

// ---- What a device says ----

/// 192.168.1.5:5555 or adb-<id>._adb-tls-connect._tcp: a connection over the network, not the cable.
pub fn over_wifi(transport: &str) -> bool {
    transport.contains(':') || transport.contains("._adb-tls")
}

/// getprop's lines, `[ro.serialno]: [7f4b4626]`.
pub fn props(text: &str) -> HashMap<String, String> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\[([^\]]+)\]: \[(.*)\]\s*$").unwrap());
    RE.captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

/// The numbers of a version up to a hotfix number (0.2.2.1), a missing one 0, compared as Python compares tuples; empty when
/// it has no number.
pub fn version_of(name: &str) -> Vec<u64> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(\.\d+){0,3}").unwrap());
    let mut v: Vec<u64> = RE.find(name).map_or(Vec::new(), |m| {
        m.as_str()
            .split('.')
            .filter_map(|p| p.parse().ok())
            .collect()
    });
    if !v.is_empty() {
        v.resize(4, 0);
    }
    v
}

pub fn app_version(adb: &Adb, transport: &str, package: &str) -> Result<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"versionName=(\S+)").unwrap());
    let out = adb
        .shell(
            transport,
            &format!("dumpsys package {}", words::quote(package)),
            SHELL,
        )?
        .out;
    Ok(RE
        .captures(&out)
        .map(|c| c[1].to_string())
        .unwrap_or_default())
}

/// (free, whole) bytes of `path`, from df's 1K blocks; (0, 0) when df says nothing useful.
fn free_space_of(adb: &Adb, transport: &str, path: &str) -> Result<(u64, u64)> {
    let out = adb
        .shell(transport, &format!("df -k {}", words::quote(path)), SHELL)?
        .out;
    let lines: Vec<&str> = out.trim().lines().collect();
    if lines.len() < 2 {
        return Ok((0, 0));
    }
    let f: Vec<&str> = lines[lines.len() - 1].split_whitespace().collect();
    match (
        f.get(3).and_then(|v| v.parse::<u64>().ok()),
        f.get(1).and_then(|v| v.parse::<u64>().ok()),
    ) {
        (Some(free), Some(whole)) => Ok((free * 1024, whole * 1024)),
        _ => Ok((0, 0)),
    }
}

/// (free, whole) bytes of internal storage, from df's 1K blocks; (0, 0) when df says nothing useful.
pub fn free_space(adb: &Adb, transport: &str) -> Result<(u64, u64)> {
    free_space_of(adb, transport, crate::inventory::INTERNAL)
}

/// One storage volume on the device (internal storage or a mounted SD card).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Storage {
    pub path: String,
    pub free: u64,
    pub whole: u64,
}

/// One storage row shown on the Devices tab.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StorageRow {
    pub label: String,
    pub path: String,
    pub space: String,
    pub used: f64,
    pub games_here: bool,
}

/// Internal storage and every mounted SD card with its free and total bytes.
pub fn storages(adb: &Adb, transport: &str) -> Result<Vec<Storage>> {
    let mut out = Vec::new();
    let (free, whole) = free_space_of(adb, transport, crate::inventory::INTERNAL)?;
    if whole > 0 {
        out.push(Storage {
            path: crate::inventory::INTERNAL.into(),
            free,
            whole,
        });
    }
    for path in crate::inventory::sd_cards(adb, transport).unwrap_or_default() {
        let path = crate::inventory::norm(&path);
        if out.iter().any(|s| s.path == path) {
            continue;
        }
        if let Ok((free, whole)) = free_space_of(adb, transport, &path)
            && whole > 0
        {
            out.push(Storage { path, free, whole });
        }
    }
    Ok(out)
}

fn storage_list(record: &Record) -> Vec<Storage> {
    let mut list: Vec<Storage> =
        serde_json::from_value(record.get("storages").cloned().unwrap_or(Value::Null))
            .unwrap_or_default();
    if list.is_empty() {
        let (whole, free) = (num(record, "whole"), num(record, "free"));
        if whole > 0.0 {
            list.push(Storage {
                path: crate::inventory::INTERNAL.into(),
                free: free as u64,
                whole: whole as u64,
            });
        }
    }
    list
}

fn storage_index_for(list: &[Storage], game_dir: &str) -> Option<usize> {
    if game_dir.is_empty() {
        return None;
    }
    list.iter()
        .enumerate()
        .filter(|(_, st)| game_dir == st.path || game_dir.starts_with(&format!("{}/", st.path)))
        .max_by_key(|(_, st)| st.path.len())
        .map(|(i, _)| i)
}

/// Free bytes on the volume holding the app's game folder (SD card or internal storage).
pub fn game_storage_free(record: &Record) -> u64 {
    let list = storage_list(record);
    let game_dir = crate::inventory::norm(s(record, "gameDir"));
    if let Some(idx) = storage_index_for(&list, &game_dir) {
        return list[idx].free;
    }
    record.get("free").and_then(Value::as_u64).unwrap_or(0)
}

/// One Peanuts Native app on a device.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub package: String,
    pub version: String,
}

fn apps_of(record: &Record) -> Vec<App> {
    serde_json::from_value(record.get("apps").cloned().unwrap_or(Value::Null)).unwrap_or_default()
}

/// The app the card looks after: the one picked before, else the only one, else the release app, else the first.
pub fn choose_app(apps: &[App], wanted: &str) -> String {
    let names: Vec<&str> = apps.iter().map(|a| a.package.as_str()).collect();
    if names.contains(&wanted) {
        return wanted.into();
    }
    if names.len() == 1 {
        return names[0].into();
    }
    if names.contains(&control::RELEASE) {
        control::RELEASE.into()
    } else {
        names.first().map(|n| n.to_string()).unwrap_or_default()
    }
}

/// Who a device is, its Peanuts Native apps and whether a game runs.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Probe {
    pub serial: String,
    pub model: String,
    pub maker: String,
    pub android: String,
    pub gpu: String,
    pub apps: Vec<App>,
    pub app: String,
    pub free: u64,
    pub whole: u64,
    pub storages: Vec<Storage>,
    pub game: bool,
}

/// On a thread: who the device is, its Peanuts Native apps and whether a game runs. Sends no command to the app.
pub fn probe(adb: &Adb, transport: &str, wanted: &str) -> Result<Probe> {
    let p = props(&adb.shell(transport, "getprop", SHELL)?.out);
    let mut apps = Vec::new();
    for package in control::packages(adb, transport)? {
        let version = app_version(adb, transport, &package)?;
        apps.push(App { package, version });
    }
    let app = choose_app(&apps, wanted);
    let found_storages = storages(adb, transport)?;
    let (free, whole) = found_storages
        .iter()
        .find(|s| s.path == crate::inventory::INTERNAL)
        .map_or((0, 0), |s| (s.free, s.whole));
    let get = |k: &str| p.get(k).cloned().unwrap_or_default();
    let model = p
        .get("ro.product.model")
        .filter(|m| !m.is_empty())
        .cloned()
        .unwrap_or_else(|| transport.to_string());
    let game = (!app.is_empty() && control::game_running(adb, transport, &app)?)
        || control::game_in_front(adb, transport)?;
    Ok(Probe {
        serial: p
            .get("ro.serialno")
            .filter(|v| !v.is_empty())
            .cloned()
            .unwrap_or_else(|| transport.to_string()),
        model: model.replace('_', " "),
        maker: get("ro.product.manufacturer"),
        android: get("ro.build.version.release"),
        gpu: [get("ro.soc.model"), get("ro.hardware.vulkan")]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        apps,
        app,
        free,
        whole,
        storages: found_storages,
        game,
    })
}

// ---- Words ----

/// noapp, lostapp (the app the PC looks after is not on the device, other Peanuts Native apps are), oldapp (older than 0.1.10, no
/// control interface) or ready.
pub fn app_state(record: &Record) -> &'static str {
    let wanted = s(record, "app");
    let apps = apps_of(record);
    match apps.iter().find(|a| a.package == wanted) {
        None if !wanted.is_empty() && !apps.is_empty() => "lostapp",
        None => "noapp",
        Some(a) if version_of(&a.version) >= FIRST_CONTROL.to_vec() => "ready",
        Some(_) => "oldapp",
    }
}

pub fn ago(seconds: f64) -> String {
    let (minutes, hours, days) = (
        (seconds / 60.0).floor() as i64,
        (seconds / 3600.0).floor() as i64,
        (seconds / 86400.0).floor() as i64,
    );
    if minutes < 1 {
        "just now".into()
    } else if hours < 1 {
        if minutes == 1 {
            "1 minute ago".into()
        } else {
            format!("{minutes} minutes ago")
        }
    } else if days < 1 {
        if hours == 1 {
            "1 hour ago".into()
        } else {
            format!("{hours} hours ago")
        }
    } else if days == 1 {
        "yesterday".into()
    } else {
        format!("{days} days ago")
    }
}

/// "As of 3 days ago" for an inventory read at `read` (%Y-%m-%dT%H:%M:%S); "" when unknown.
pub fn as_of(read: &str) -> String {
    crate::parse_local(read)
        .map_or_else(String::new, |t| format!("As of {}", ago(crate::now() - t)))
}

pub fn size_words(n: u64) -> String {
    let n = n as f64;
    if n >= (1u64 << 30) as f64 {
        format!("{:.1} GB", n / (1u64 << 30) as f64)
    } else {
        format!("{:.0} MB", n / (1u64 << 20) as f64)
    }
}

/// The inventory's line for games with an update waiting; "" for none.
pub fn update_line(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "1 game needs an update".into(),
        n => format!("{n} games need an update"),
    }
}

/// The panel's words for one device. lines: what the inventory found, None while it was not read.
pub fn headline(name: &str, state: &str, lines: Option<&[String]>) -> String {
    match state {
        "game" => format!("A game is running on the {name}. The PC waits until you close it."),
        "looking" => format!("Looking at the {name}…"),
        _ if lines.is_some_and(<[String]>::is_empty) => format!("The {name} is up to date"),
        _ => format!("The {name} is here"),
    }
}

/// The card's line for a state that says it all.
pub fn state_line(state: &str) -> Option<&'static str> {
    Some(match state {
        "game" => "A game is running. The PC waits until you close it.",
        "unauthorized" => "Allow USB debugging on the device",
        "noperm" => "Add the udev rules for Android, then plug it in again",
        "offline" => "Unplug it and plug it in again",
        "looking" => "Looking at it…",
        "noapp" => "Peanuts Native is not on this device",
        "lostapp" => "The app the PC looks after is not on this device",
        "oldapp" => "Update Peanuts Native on the device",
        "broken" => "It does not answer. Unplug it and plug it in again",
        _ => return None,
    })
}

/// The drawing for the card: a handheld for the game handhelds the builder knows, otherwise a plain phone.
pub fn picture(model: &str) -> &'static str {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(AYN|Thor|Odin|Retroid|AYANEO|Anbernic)\b").unwrap());
    if RE.is_match(model) {
        "handheld"
    } else {
        "phone"
    }
}

pub fn app_label(app: &App) -> String {
    let kind = if app.package == control::RELEASE {
        String::new()
    } else {
        let parts: Vec<&str> = app.package.rsplitn(3, '.').collect();
        format!(" ({})", parts.get(1).copied().unwrap_or(""))
    };
    format!("Peanuts Native{kind} {}", app.version)
        .trim()
        .to_string()
}

/// The adb that comes with the builder (tools/ beside it, else the PATH's); only its server is ever started, and only when none
/// answers.
pub fn bundled_adb(root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "adb.exe" } else { "adb" };
    let tools = root.join("tools").join(name);
    if tools.is_file() {
        return Some(tools);
    }
    std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(name))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.is_file())
}

/// On a thread, until `stop()`: follows the adb server and calls `seen(connections, gone)` with the whole list after every change,
/// `gone` when the server went away. Starts a server with `start` only when none answers; looks again 2 s after a failure.
pub fn follow(
    adb: &Adb,
    start: impl Fn() -> bool,
    stop: impl Fn() -> bool,
    mut seen: impl FnMut(Vec<Connection>, bool),
) {
    while !stop() {
        if !adb.running() {
            if stop() {
                return;
            }
            start();
        }
        if adb.track(|found| seen(found, false), &stop).is_err() {
            if stop() {
                return;
            }
            adb.server_gone();
            seen(Vec::new(), true); // the server went away, or its socket broke
        }
        for _ in 0..20 {
            if stop() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

// ---- The window's model ----

/// What the hub tells the window.
#[derive(Debug, Clone, PartialEq)]
pub enum HubEvent {
    /// The cards and the panel changed.
    Changed,
    /// A device came: the window lights its taskbar button when it is not in front.
    Arrived,
    /// The inventory's hook: a device is allowed and its app found. The inventory reads it on a thread and answers with
    /// [`Hub::set_findings`].
    DeviceReady {
        serial: String,
        transport: String,
        package: String,
    },
    /// [`Hub::set_findings`] was called for this device.
    Found(String),
    /// The device was read and no game runs on it, after it came, after Look again, and when the game on it was closed. Work
    /// that must not run during a game (save backups, log fetches) starts from here.
    Settled {
        serial: String,
        transport: String,
        package: String,
    },
    Paired(bool),
    Toast(String),
    Log(String),
}

/// One connection the adb server sees.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    pub state: String,
    /// The device's own serial, once it was probed.
    pub serial: Option<String>,
    pub probing: bool,
}

/// What is not kept on disk.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extra {
    pub game: bool,
    pub findings: Option<Map<String, Value>>,
}

/// The 1.0 phone picker's row: adb's name for a connection, the device's name, ready.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Phone {
    pub serial: String,
    pub name: String,
    pub ready: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct AppChoice {
    pub key: String,
    pub label: String,
}

/// A device's card on the Devices tab.
#[derive(Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub serial: String,
    pub name: String,
    pub model: String,
    pub maker: String,
    pub android: String,
    pub gpu: String,
    pub app: String,
    pub picture: String,
    pub apps: Vec<AppChoice>,
    pub app_words: String,
    pub state: String,
    pub line: String,
    pub seen: String,
    pub connected: bool,
    pub used: f64,
    pub space: String,
    pub storages: Vec<StorageRow>,
    pub games: Vec<Value>,
    pub leftovers: Vec<Value>,
    pub clean_size: String,
    pub stale: String,
    pub as_of: String,
    /// setup.md: Set up, for a device with no Peanuts Native or no games in it.
    pub setup: bool,
    /// Update, for a release app older than the builder's.
    pub update: bool,
    /// A connection not known yet.
    pub new: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct PanelRow {
    pub serial: String,
    pub name: String,
    pub words: String,
    pub lines: Vec<String>,
    pub state: String,
    pub detail: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Panel {
    pub open: bool,
    pub rows: Vec<PanelRow>,
    /// Nothing to do: it closes by itself.
    pub quiet: bool,
}

/// The devices the adb server sees, joined with the ones the PC remembers. Only the window's thread changes it.
pub struct Hub {
    data: PathBuf,
    /// The Peanuts Native version the builder builds for.
    pub peanuts: String,
    /// Settings › Devices › When a device connects.
    pub on_connect: String,
    /// By serial, in the order they were first seen.
    pub records: Map<String, Value>,
    /// adb's name for each connection, in the server's order.
    pub live: Vec<(String, Live)>,
    pub extra: HashMap<String, Extra>,
    /// The panel's devices, in the order they came.
    pub shown: Vec<String>,
    /// The inventory sets it when it follows [`HubEvent::DeviceReady`].
    pub reads_inventory: bool,
    /// "gone" when the adb server went away, "done" otherwise.
    pub server: String,
    busy: String,
    events: Vec<HubEvent>,
}

impl Hub {
    pub fn new(data: &Path, peanuts: &str) -> Self {
        let records = load(&devices_file(data))
            .into_iter()
            .map(|r| (s(&r, "serial").to_string(), Value::Object(r)))
            .collect();
        Self {
            data: data.to_path_buf(),
            peanuts: peanuts.into(),
            on_connect: SHOW.into(),
            records,
            live: Vec::new(),
            extra: HashMap::new(),
            shown: Vec::new(),
            reads_inventory: false,
            server: "done".into(),
            busy: String::new(),
            events: Vec::new(),
        }
    }

    pub fn data(&self) -> &Path {
        &self.data
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<HubEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn busy(&self) -> &str {
        &self.busy
    }

    pub fn set_busy(&mut self, word: &str) {
        self.busy = word.into();
        self.events.push(HubEvent::Changed);
    }

    pub fn record(&self, serial: &str) -> Option<&Record> {
        self.records.get(serial).and_then(Value::as_object)
    }

    fn record_mut(&mut self, serial: &str) -> Option<&mut Record> {
        self.records.get_mut(serial).and_then(Value::as_object_mut)
    }

    fn live_of(&self, transport: &str) -> Option<&Live> {
        self.live
            .iter()
            .find(|(t, _)| t == transport)
            .map(|(_, l)| l)
    }

    fn live_mut(&mut self, transport: &str) -> Option<&mut Live> {
        self.live
            .iter_mut()
            .find(|(t, _)| t == transport)
            .map(|(_, l)| l)
    }

    fn changed(&mut self) {
        self.events.push(HubEvent::Changed);
    }

    fn save(&self) {
        let records: Vec<Record> = self
            .records
            .values()
            .filter_map(|r| r.as_object().cloned())
            .collect();
        let _ = save(&devices_file(&self.data), &records); // the record waits for the next change; the window goes on
    }

    /// The connection to talk to the device over: the cable before Wi-Fi; "" while it is away.
    pub fn transport(&self, serial: &str) -> String {
        let mut ours: Vec<&str> = self
            .live
            .iter()
            .filter(|(_, l)| l.serial.as_deref() == Some(serial))
            .map(|(t, _)| t.as_str())
            .collect();
        ours.sort_by_key(|t| over_wifi(t));
        ours.first().map(|t| t.to_string()).unwrap_or_default()
    }

    /// The connected devices: serial → the connection to use.
    pub fn connected(&self) -> Vec<(String, String)> {
        self.records
            .keys()
            .filter_map(|serial| {
                let t = self.transport(serial);
                (!t.is_empty()).then(|| (serial.clone(), t))
            })
            .collect()
    }

    // -- tracking --

    /// The whole list of connections, after every change. Returns the connections to [`probe`] on a thread, each with the app
    /// picked before (`(transport, wanted)`); hand each answer to [`Hub::probed`].
    pub fn seen(&mut self, found: &[Connection], gone: bool) -> Vec<(String, String)> {
        let before = std::mem::take(&mut self.live);
        self.live = found
            .iter()
            .map(|d| {
                let mut l = before
                    .iter()
                    .find(|(t, _)| *t == d.serial)
                    .map(|(_, l)| l.clone())
                    .unwrap_or_default();
                l.state = if d.state.is_empty() {
                    (if d.ready { "device" } else { "offline" }).into()
                } else {
                    d.state.clone()
                };
                (d.serial.clone(), l)
            })
            .collect();
        let mut probe = Vec::new();
        for (transport, l) in &mut self.live {
            if l.state != "device" {
                l.serial = None;
            } else if l.serial.is_none() && !l.probing {
                l.probing = true;
                let wanted = self
                    .records
                    .get(transport.as_str())
                    .and_then(Value::as_object)
                    .map(|r| s(r, "app").to_string())
                    .unwrap_or_default();
                probe.push((transport.clone(), wanted));
            }
        }
        let mut save = false;
        for (transport, l) in &before {
            if !self.live.iter().any(|(t, _)| t == transport)
                && let Some(serial) = &l.serial
            {
                if self.transport(serial).is_empty()
                    && let Some(e) = self.extra.get_mut(serial)
                {
                    e.findings = None;
                    e.game = false;
                }
                if let Some(r) = self.records.get_mut(serial).and_then(Value::as_object_mut) {
                    r.insert("lastSeen".into(), json!(crate::now()));
                    save = true;
                }
            }
        }
        if save {
            self.save();
        }
        self.mark_links();
        let kept: Vec<String> = self
            .shown
            .iter()
            .filter(|s| !self.transport(s).is_empty())
            .cloned()
            .collect();
        self.shown = kept;
        self.server = if gone { "gone" } else { "done" }.into();
        self.changed();
        probe
    }

    /// How each device is connected now; while it is away, how it was last.
    fn mark_links(&mut self) {
        let links: Vec<(String, &str)> = self
            .records
            .keys()
            .filter_map(|serial| {
                let t = self.transport(serial);
                (!t.is_empty())
                    .then(|| (serial.clone(), if over_wifi(&t) { "wifi" } else { "cable" }))
            })
            .collect();
        for (serial, link) in links {
            if let Some(r) = self.record_mut(&serial) {
                r.insert("link".into(), json!(link));
            }
        }
    }

    /// The answer of a [`probe`] of `transport` that [`Hub::seen`] asked for.
    pub fn probed(&mut self, transport: &str, wanted: &str, got: Result<Probe>) {
        let Some(l) = self.live_mut(transport) else {
            return; // it went away meanwhile
        };
        l.probing = false;
        let got = match got {
            Ok(got) => got,
            Err(_) => {
                l.state = "broken".into();
                self.changed();
                return;
            }
        };
        let (serial, now) = (got.serial.clone(), crate::now());
        let mut record = self.record(&serial).cloned().unwrap_or_else(|| {
            let mut r = Map::new();
            r.insert("serial".into(), json!(serial));
            r.insert("name".into(), json!(got.model));
            r.insert("firstSeen".into(), json!(now));
            r
        });
        // a device the PC knows keeps its app: while that app is not listed, the card asks which one to use (lostapp)
        let app = record
            .get("app")
            .and_then(Value::as_str)
            .filter(|a| !a.is_empty())
            .map_or_else(|| choose_app(&got.apps, wanted), str::to_string);
        for (k, v) in [
            ("model", json!(got.model)),
            ("maker", json!(got.maker)),
            ("android", json!(got.android)),
            ("gpu", json!(got.gpu)),
            ("apps", json!(got.apps)),
            ("free", json!(got.free)),
            ("whole", json!(got.whole)),
            ("storages", json!(got.storages)),
            ("app", json!(app)),
            (
                "appVersion",
                json!(
                    got.apps
                        .iter()
                        .find(|a| a.package == app)
                        .map_or("", |a| a.version.as_str())
                ),
            ),
            ("lastSeen", json!(now)),
        ] {
            record.insert(k.into(), v);
        }
        record.entry("inventory").or_insert(Value::Null);
        self.records.insert(serial.clone(), Value::Object(record));
        let came = self.transport(&serial).is_empty(); // its first connection: a second one (cable and Wi-Fi) is the same device
        if let Some(l) = self.live_mut(transport) {
            l.serial = Some(serial.clone());
        }
        let link = if over_wifi(&self.transport(&serial)) {
            "wifi"
        } else {
            "cable"
        };
        if let Some(r) = self.record_mut(&serial) {
            r.insert("link".into(), json!(link));
        }
        let extra = self.extra.entry(serial.clone()).or_default();
        if came {
            extra.findings = None;
        }
        extra.game = got.game;
        self.save();
        let _ = std::fs::create_dir_all(device_dir(&self.data, &serial));
        if came && self.on_connect != NOTHING && !self.shown.contains(&serial) {
            self.shown.push(serial.clone());
            self.events.push(HubEvent::Arrived);
        }
        self.changed();
        if came
            && self
                .record(&serial)
                .is_some_and(|r| app_state(r) == "ready")
        {
            self.events.push(HubEvent::DeviceReady {
                serial,
                transport: transport.into(),
                package: app,
            });
        }
    }

    /// The 1.0 phone picker's list.
    pub fn phones(&self) -> Vec<Phone> {
        self.live
            .iter()
            .map(|(t, l)| Phone {
                serial: t.clone(),
                name: l
                    .serial
                    .as_ref()
                    .and_then(|serial| self.record(serial))
                    .map_or_else(|| t.clone(), |r| s(r, "name").to_string()),
                ready: l.state == "device",
            })
            .collect()
    }

    // -- what the window reads --

    fn findings_of(&self, serial: &str) -> Option<Map<String, Value>> {
        self.extra
            .get(serial)
            .and_then(|e| e.findings.clone())
            .filter(|f| !f.is_empty())
    }

    pub fn card(&self, record: &Record) -> Card {
        let serial = s(record, "serial");
        let transport = self.transport(serial);
        let extra = self.extra.get(serial).cloned().unwrap_or_default();
        let live = self.live_of(serial);
        let raw = live.map_or("", |l| l.state.as_str()); // a cable connection is named by the serial: its state before it is allowed
        // away: what was found last time
        let findings = if transport.is_empty() {
            record
                .get("inventory")
                .and_then(Value::as_object)
                .cloned()
                .filter(|f| !f.is_empty())
        } else {
            self.findings_of(serial)
        };
        let state = if extra.game && !transport.is_empty() {
            "game"
        } else if !transport.is_empty() {
            app_state(record)
        } else if matches!(raw, "unauthorized" | "noperm" | "offline" | "broken") {
            raw
        } else if live.is_some_and(|l| l.probing) {
            "looking"
        } else {
            "away"
        };
        let (line, seen) = if state == "away" {
            let line = if s(record, "link") == "wifi" {
                "Turn on Wireless debugging on the device"
            } else {
                "Plug it in to see what it needs"
            };
            let last = record
                .get("lastSeen")
                .and_then(Value::as_f64)
                .unwrap_or_else(crate::now);
            (
                line.to_string(),
                format!("Last seen {}", ago(crate::now() - last)),
            )
        } else {
            let line = state_line(state)
                .map(str::to_string)
                .unwrap_or_else(|| match &findings {
                    Some(f) => list(f, "lines")
                        .first()
                        .and_then(Value::as_str)
                        .map_or_else(|| "Up to date".to_string(), str::to_string),
                    None => "Connected".into(),
                });
            (
                line,
                (if over_wifi(&transport) {
                    "Over Wi-Fi"
                } else {
                    "By cable"
                })
                .to_string(),
            )
        };
        let apps = apps_of(record);
        let app = apps.iter().find(|a| a.package == s(record, "app"));
        let (whole, free) = (num(record, "whole"), num(record, "free"));
        let older = app.is_some_and(|a| {
            let v = version_of(&a.version);
            a.package == control::RELEASE && !v.is_empty() && v < version_of(&self.peanuts)
        });
        let f = findings.clone().unwrap_or_default();
        let field = |k: &str| {
            record
                .get(k)
                .map(|v| {
                    v.as_str().map_or_else(
                        || {
                            if v.is_null() {
                                String::new()
                            } else {
                                v.to_string()
                            }
                        },
                        str::to_string,
                    )
                })
                .unwrap_or_default()
        };
        Card {
            serial: field("serial"),
            name: field("name"),
            model: field("model"),
            maker: field("maker"),
            android: field("android"),
            gpu: field("gpu"),
            app: field("app"),
            picture: picture(&format!("{} {}", s(record, "maker"), s(record, "model"))).into(),
            apps: apps
                .iter()
                .map(|a| AppChoice {
                    key: a.package.clone(),
                    label: app_label(a),
                })
                .collect(),
            app_words: match app {
                Some(a) => app_label(a),
                None if app_state(record) == "lostapp" => format!(
                    "{} is not on the device",
                    app_label(&App {
                        package: s(record, "app").into(),
                        version: String::new(),
                    })
                ),
                None => "No Peanuts Native".into(),
            },
            state: state.into(),
            line,
            seen,
            connected: !transport.is_empty(),
            used: if whole > 0.0 {
                (whole - free) / whole
            } else {
                0.0
            },
            space: if whole > 0.0 {
                format!(
                    "{} free of {}",
                    size_words(free as u64),
                    size_words(whole as u64)
                )
            } else {
                String::new()
            },
            storages: {
                let raw = storage_list(record);
                let sd_count = raw
                    .iter()
                    .filter(|st| st.path != crate::inventory::INTERNAL)
                    .count();
                let game_dir = crate::inventory::norm(s(record, "gameDir"));
                let games_idx = if raw.len() > 1 {
                    storage_index_for(&raw, &game_dir)
                } else {
                    None
                };
                raw.into_iter()
                    .enumerate()
                    .map(|(i, st)| {
                        let label = if st.path == crate::inventory::INTERNAL {
                            if sd_count == 0 {
                                "Storage".into()
                            } else {
                                "Internal storage".into()
                            }
                        } else if sd_count == 1 {
                            "SD card".into()
                        } else {
                            format!("SD card ({})", crate::inventory::name(&st.path))
                        };
                        StorageRow {
                            label,
                            path: st.path,
                            space: format!(
                                "{} free of {}",
                                size_words(st.free),
                                size_words(st.whole)
                            ),
                            used: if st.whole > 0 {
                                (st.whole.saturating_sub(st.free) as f64) / (st.whole as f64)
                            } else {
                                0.0
                            },
                            games_here: games_idx == Some(i),
                        }
                    })
                    .collect()
            },
            games: list(&f, "games").to_vec(),
            leftovers: list(&f, "leftovers").to_vec(),
            clean_size: s(&f, "cleanSize").into(),
            stale: s(&f, "stale").into(),
            as_of: if findings.is_some() && transport.is_empty() {
                as_of(s(&f, "read"))
            } else {
                String::new()
            },
            setup: !transport.is_empty()
                && (state == "noapp"
                    || (state == "ready"
                        && findings.is_some()
                        && list(&f, "games").is_empty()
                        && !truthy(&f, "stale"))),
            update: older,
            new: false,
        }
    }

    /// Every card: the connected devices first, then the ones seen last; then the connections not known yet.
    pub fn cards(&self) -> Vec<Card> {
        let mut records: Vec<&Record> =
            self.records.values().filter_map(Value::as_object).collect();
        records.sort_by(|a, b| {
            let key = |r: &Record| {
                (
                    self.transport(s(r, "serial")).is_empty(),
                    -num(r, "lastSeen"),
                )
            };
            key(a)
                .partial_cmp(&key(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut cards: Vec<Card> = records.into_iter().map(|r| self.card(r)).collect();
        // connections not known yet: not allowed, offline, or being looked at for the first time
        for (transport, l) in &self.live {
            if !self.records.contains_key(transport) && l.serial.is_none() {
                let state = if l.probing {
                    "looking".to_string()
                } else {
                    l.state.clone()
                };
                cards.push(Card {
                    serial: transport.clone(),
                    name: "A new device".into(),
                    line: state_line(&state).unwrap_or("").into(),
                    state,
                    seen: (if over_wifi(transport) {
                        "Over Wi-Fi"
                    } else {
                        "By cable"
                    })
                    .into(),
                    new: true,
                    picture: "phone".into(),
                    ..Card::default()
                });
            }
        }
        cards
    }

    pub fn panel(&self) -> Panel {
        let mut rows = Vec::new();
        for serial in &self.shown {
            let Some(record) = self.record(serial) else {
                continue;
            };
            let card = self.card(record);
            let findings = self.findings_of(serial);
            let state = if card.state == "game" {
                "game".to_string()
            } else if self.reads_inventory && findings.is_none() {
                "looking".to_string()
            } else {
                card.state.clone()
            };
            let lines: Option<Vec<String>> = findings.as_ref().map(|f| {
                list(f, "lines")
                    .iter()
                    .filter_map(|l| l.as_str().map(str::to_string))
                    .collect()
            });
            rows.push(PanelRow {
                serial: serial.clone(),
                words: headline(&card.name, &state, lines.as_deref()),
                name: card.name.clone(),
                lines: lines.unwrap_or_default(),
                state,
                detail: if self.reads_inventory {
                    String::new()
                } else if card.app.is_empty() {
                    "Connected".into()
                } else {
                    format!("Connected, {}", card.app_words)
                },
            });
        }
        let quiet = !rows.is_empty()
            && rows
                .iter()
                .all(|r| r.state == "ready" && r.words.ends_with("up to date"));
        Panel {
            open: !rows.is_empty(),
            rows,
            quiet,
        }
    }

    // -- the inventory's way in --

    /// Updates the device's storage volumes and active game folder from an inventory read.
    pub fn set_storages(
        &mut self,
        serial: &str,
        space: &[crate::inventory::Space],
        game_dir: &str,
    ) {
        let Some(r) = self.record_mut(serial) else {
            return;
        };
        let mut changed = false;
        let vols: Vec<Storage> = space
            .iter()
            .filter(|s| s.size > 0)
            .map(|s| Storage {
                path: crate::inventory::norm(&s.path),
                free: s.free,
                whole: s.size,
            })
            .collect();
        if !vols.is_empty() {
            if let Some(internal) = vols.iter().find(|v| v.path == crate::inventory::INTERNAL) {
                r.insert("free".into(), json!(internal.free));
                r.insert("whole".into(), json!(internal.whole));
            }
            r.insert("storages".into(), json!(vols));
            changed = true;
        }
        if !game_dir.is_empty() {
            r.insert("gameDir".into(), json!(crate::inventory::norm(game_dir)));
            changed = true;
        }
        if changed {
            self.save();
            self.changed();
        }
    }

    /// What the inventory found on the device: {"lines": the panel's and card's lines, "games": the device's games, ...}.
    pub fn set_findings(&mut self, serial: &str, findings: Map<String, Value>) {
        if !self.records.contains_key(serial) {
            return;
        }
        self.extra.entry(serial.into()).or_default().findings = Some(findings.clone());
        let mut kept = findings;
        kept.insert(
            "read".into(),
            json!(crate::local(crate::now(), "%Y-%m-%dT%H:%M:%S")),
        );
        if let Some(r) = self.record_mut(serial) {
            r.insert("inventory".into(), Value::Object(kept));
        }
        self.save();
        self.changed();
        self.events.push(HubEvent::Found(serial.into()));
    }

    /// Records that a game runs on a device, or no longer does.
    pub fn set_game(&mut self, serial: &str, game: bool) {
        let was = &mut self.extra.entry(serial.into()).or_default().game;
        if *was != game {
            *was = game;
            self.changed();
        }
    }

    /// Words for the window's toast.
    pub fn toast(&mut self, text: &str) {
        self.events.push(HubEvent::Toast(text.into()));
    }

    /// A record changed outside the hub (an install read the apps again): kept, and the cards drawn again.
    pub fn refresh_record(&mut self, _serial: &str) {
        self.save();
        self.changed();
    }

    /// The device can be read: the inventory follows.
    pub fn device_ready(&mut self, serial: &str, transport: &str, package: &str) {
        self.events.push(HubEvent::DeviceReady {
            serial: serial.into(),
            transport: transport.into(),
            package: package.into(),
        });
    }

    /// The device was read and no game runs on it.
    pub fn settled(&mut self, serial: &str, transport: &str, package: &str) {
        self.events.push(HubEvent::Settled {
            serial: serial.into(),
            transport: transport.into(),
            package: package.into(),
        });
    }

    // -- actions --

    pub fn close_panel(&mut self) {
        self.shown.clear();
        self.changed();
    }

    pub fn rename(&mut self, serial: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(r) = self.record_mut(serial) {
            r.insert("name".into(), json!(name));
            self.save();
            self.changed();
        }
    }

    /// The PC's record and its folder go. Nothing on the device changes.
    pub fn forget(&mut self, serial: &str) {
        if !self.records.contains_key(serial) || !self.transport(serial).is_empty() {
            return;
        }
        self.records.remove(serial);
        self.extra.remove(serial);
        self.save();
        let _ = std::fs::remove_dir_all(device_dir(&self.data, serial));
        self.changed();
    }

    pub fn choose_app(&mut self, serial: &str, package: &str) {
        let Some(r) = self.record_mut(serial) else {
            return;
        };
        let Some(version) = apps_of(r)
            .into_iter()
            .find(|a| a.package == package)
            .map(|a| a.version)
        else {
            return;
        };
        r.insert("app".into(), json!(package));
        r.insert("appVersion".into(), json!(version));
        if let Some(e) = self.extra.get_mut(serial) {
            e.findings = None; // what was found was for the other app
        }
        self.save();
        self.changed();
        let transport = self.transport(serial);
        if !transport.is_empty() && self.record(serial).is_some_and(|r| app_state(r) == "ready") {
            self.events.push(HubEvent::DeviceReady {
                serial: serial.into(),
                transport,
                package: package.into(),
            });
        }
    }

    /// Peanuts Native's home on the device: returns (transport, package) for [`open_app`] on a thread, whose answer goes to
    /// [`Hub::opened`]; None when it is not plugged in or something runs.
    pub fn open_app(&mut self, serial: &str) -> Option<(String, String)> {
        let transport = self.transport(serial);
        let package = self.record(serial).map(|r| s(r, "app").to_string())?;
        if transport.is_empty() || !self.busy.is_empty() {
            return None;
        }
        self.set_busy("open");
        Some((transport, package))
    }

    pub fn opened(&mut self, serial: &str, got: Result<Map<String, Value>>) {
        self.set_busy("");
        let toast = match got {
            Err(e) if e.game_running() => {
                self.extra.entry(serial.into()).or_default().game = true;
                self.changed();
                "A game is running on the device. Close it first".to_string()
            }
            Err(_) => "Peanuts Native did not open. Look at the device".into(),
            Ok(last) if !truthy(&last, "ok") => {
                let m = s(&last, "message");
                if m.is_empty() {
                    "Peanuts Native did not open".into()
                } else {
                    m.into()
                }
            }
            Ok(_) => return,
        };
        self.events.push(HubEvent::Toast(toast));
    }

    /// Android's Pair device with pairing code: the server's own pairing (adb pair). Returns the host request to send with
    /// [`pair`] on a thread, whose answer goes to [`Hub::paired`]; None after a toast when the code or the address is not right.
    pub fn pair(&mut self, code: &str, address: &str) -> Option<String> {
        static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{6}$").unwrap());
        static ADDRESS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[\w.\-\[\]:%]+:\d{1,5}$").unwrap());
        let (code, address) = (code.trim(), address.trim());
        if !self.busy.is_empty() {
            self.events.push(HubEvent::Toast(
                "Wait until the other device action finishes".into(),
            ));
            return None;
        }
        if !CODE.is_match(code) || !ADDRESS.is_match(address) {
            self.events.push(HubEvent::Toast(
                "Type the six digits and the IP address and port the device shows".into(),
            ));
            return None;
        }
        self.set_busy("pair");
        Some(format!("host:pair:{code}:{address}"))
    }

    pub fn paired(&mut self, got: Result<String>) {
        self.set_busy("");
        let ok = got
            .as_ref()
            .is_ok_and(|t| t.starts_with("Successfully paired"));
        self.events.push(HubEvent::Toast(
            if ok {
                "Paired. It connects by itself while Wireless debugging is on"
            } else {
                "Not paired. Check the code and try again"
            }
            .into(),
        ));
        if !ok {
            let why = match got {
                Ok(t) => t,
                Err(e) => e.to_string(),
            };
            self.events
                .push(HubEvent::Log(format!("[ERROR] Pairing: {why}")));
        }
        self.events.push(HubEvent::Paired(ok));
    }
}

/// On a thread: [`Hub::open_app`]'s command.
pub fn open_app(adb: &Adb, transport: &str, package: &str) -> Result<Map<String, Value>> {
    Ok(control::send(
        adb,
        transport,
        package,
        "nav",
        &[("to", "home")],
        SHELL,
    )?)
}

/// On a thread: [`Hub::pair`]'s request.
pub fn pair(adb: &Adb, request: &str) -> Result<String> {
    Ok(adb.host(request, Duration::from_secs(40))?)
}
