// Developed by @davdxpx
//! What the QObjects show and do. Only the Qt thread touches them; the crates' work runs on threads and is taken in by a timer.

use crate::objects::{
    backend::qobject::{self, Backend},
    build_queue::qobject::BuildQueue,
    entries::qobject::Entries,
    hub::qobject::Hub,
    kit_list::qobject::KitList,
    library::qobject::Library,
    live_lines::qobject::LiveLines,
    log::qobject::Log,
    moves::qobject::Moves,
    reports::qobject::Reports,
    saves::qobject::Saves,
    setup::qobject::Setup,
    storage::qobject::Storage,
    updates::qobject::Updates,
    watch::qobject::Watch,
    watched::qobject::Watched,
};
use cxx_qt::{CxxQtType, QObject, Threading};
use cxx_qt_lib::{
    QHash, QHashPair_i32_QByteArray, QList, QMap, QMapPair_QString_QVariant, QModelIndex, QString,
    QStringList, QVariant,
};

#[allow(non_camel_case_types)]
type QMap_QString_QVariant = QMap<QMapPair_QString_QVariant>;
#[allow(non_camel_case_types)]
type QList_QVariant = QList<QVariant>;
#[allow(non_camel_case_types)]
type QHash_i32_QByteArray = QHash<QHashPair_i32_QByteArray>;
use base::Settings;
use build::builder::{Builder, Setup as BuildSetup};
use build::game::{ImporterExe, Packer};
use core::pin::Pin;
use cxx_qt_lib::{QByteArray, QUrl};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

pub const RELEASES_URL: &str = "https://github.com/davdxpx/peanuts-native-builder/releases";
pub const PROJECT_URL: &str = "https://github.com/igawa6/peanuts-native";
pub const KITS_URL: &str = kits::KITS_REPO_URL;

/// The settings the window keeps (builder_app.PREFS), in 1.2's keys.
const PREFS: [&str; 10] = [
    "theme",
    "motion",
    "keys",
    "output",
    "jobs",
    "window",
    "onConnect",
    "backupSaves",
    "continueSaves",
    "liveLog",
];

// ---- Values for the QML ----

pub fn qs(s: &str) -> QString {
    QString::from(s)
}

/// A JSON value as the QVariant 1.2's Python gave the QML: maps, lists, numbers, strings, booleans.
pub fn qv(v: &Value) -> QVariant {
    match v {
        Value::Null => QVariant::default(),
        Value::Bool(b) => QVariant::from(b),
        Value::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => QVariant::from(&(i as i32)),
            Some(i) => QVariant::from(&i),
            None => QVariant::from(&n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => QVariant::from(&qs(s)),
        Value::Array(a) => QVariant::from(&qlist(a)),
        Value::Object(m) => QVariant::from(&qmap(m)),
    }
}

/// What the QML hands back, as JSON: the reverse of `qv`.
pub fn from_qvariant(v: &QVariant) -> Value {
    // by Qt's own type: asking can_convert would read a QString as a list, and a number as a string
    match v.type_name() {
        "QVariantMap" => v
            .value::<QMap_QString_QVariant>()
            .map(|m| Value::Object(from_qmap(&m)))
            .unwrap_or(Value::Null),
        "QVariantList" => v
            .value::<QList_QVariant>()
            .map(|l| Value::Array(l.iter().map(from_qvariant).collect()))
            .unwrap_or(Value::Null),
        "QString" => v
            .value::<QString>()
            .map(|s| Value::String(s.to_string()))
            .unwrap_or(Value::Null),
        "bool" => v.value::<bool>().map(Value::Bool).unwrap_or(Value::Null),
        "int" | "qlonglong" | "long long" | "uint" | "qulonglong" => {
            v.value::<i64>().map(Value::from).unwrap_or(Value::Null)
        }
        "double" | "float" => v.value::<f64>().map(Value::from).unwrap_or(Value::Null),
        _ => v
            .value::<QString>()
            .map(|s| Value::String(s.to_string()))
            .unwrap_or(Value::Null),
    }
}

pub fn from_qmap(m: &QMap_QString_QVariant) -> Map<String, Value> {
    m.iter()
        .map(|(k, v)| (k.to_string(), from_qvariant(v)))
        .collect()
}

pub fn qmap(m: &Map<String, Value>) -> QMap_QString_QVariant {
    let mut out = QMap_QString_QVariant::default();
    for (k, v) in m {
        out.insert(qs(k), qv(v));
    }
    out
}

pub fn qlist(a: &[Value]) -> QList_QVariant {
    let mut out = QList_QVariant::default();
    for v in a {
        out.append(qv(v));
    }
    out
}

fn obj(v: Value) -> QMap_QString_QVariant {
    match v {
        Value::Object(m) => qmap(&m),
        _ => QMap_QString_QVariant::default(),
    }
}

/// What a dialog or a drop names, as a local path: a file:// URL, or the path itself.
pub fn local_path(v: &QVariant) -> String {
    let text = v
        .value::<QUrl>()
        .and_then(|u| u.to_local_file())
        .map(|f| f.to_string())
        .filter(|s| !s.is_empty());
    text.or_else(|| v.value::<QString>().map(|s| s.to_string()))
        .map(|s| {
            s.strip_prefix("file:///")
                .map(|p| p.replace('/', std::path::MAIN_SEPARATOR_STR))
                .unwrap_or(s)
        })
        .unwrap_or_default()
}

// ---- The state the objects share ----

struct State {
    settings_file: PathBuf,
    settings: Settings,
    backend: *mut Backend,
    builder: Builder,
    /// A new number for each game picture, so the QML asks for it again (1.2's _cover_number).
    cover_number: u64,
    /// When the page's clock last moved.
    clock: Option<std::time::Instant>,
    devices: crate::hub::Devices,
    saves: devices::saves::SavesModel,
    reports: Reporting,
    tasks: Arc<crate::tasks::Shared>,
    plan: Planning,
    storage: Counting,
    /// Move to the PC: busy, words, question, detail, serial, package, name, and what was moved.
    moving: Map<String, Value>,
    updates: Option<base::update::Updates>,
    /// Whether a build or the task list runs, for the self-update's thread.
    busy: Arc<std::sync::atomic::AtomicBool>,
    /// Stops the Library's Copy to the phone when asked or when the window closes.
    library_copy_stop: Arc<std::sync::atomic::AtomicBool>,
    pclink: devices::pclink::PcLink,
    /// This PC's name in pc.json.
    pc_name: String,
    pc_looked: Option<std::time::Instant>,
    /// The setup sheet of one device at a time; a new sheet makes the answers for an older one go nowhere.
    sheet: Option<devices::setup::Sheet>,
    sheet_token: u64,
    sheet_looked: Option<std::time::Instant>,
    /// When the list looked last at what waits, and the devices' status was read last.
    pumped: Option<std::time::Instant>,
    status_read: Option<std::time::Instant>,
    /// The cards' Update Peanuts Native.
    app_updates: devices::setup::Updates,
    /// peanuts_apk of this builder's release.json, once read.
    apk: Option<devices::setup::ApkEntry>,
    after_kits: Option<AfterKits>,
}

/// Tools › Storage.
#[derive(Default)]
struct Counting {
    /// "", counting, done, deleting
    state: String,
    lines: Vec<build::storage::Line>,
    /// {title ID: its cover file}, for the rows' pictures.
    pictures: std::collections::BTreeMap<String, String>,
    summary: Map<String, Value>,
    progress: Map<String, Value>,
    result: Map<String, Value>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

/// The plan sheet (Bring it up to date).
#[derive(Default)]
struct Planning {
    /// What the sheet shows (`upNext.planSheet`): busy, auto, title, top, lines, notes; `{}` while closed.
    sheet: Map<String, Value>,
    plan: Option<devices::tasks::Plan>,
    records: std::collections::HashMap<String, Map<String, Value>>,
    /// Devices whose plan starts by itself once they are read (When a device connects › Bring it up to date without asking).
    auto: std::collections::HashSet<String>,
}

/// The problem reports and the live log of the device the Devices tab shows.
#[derive(Default)]
struct Reporting {
    fetching: std::collections::HashSet<String>,
    report: Map<String, Value>,
    live: devices::reports::Live,
    /// The device whose logcat is followed ("" for none), and how to stop it.
    following: String,
    stop: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Lines the logcat thread read, taken in by the drain.
    incoming: Arc<std::sync::Mutex<Vec<String>>>,
}

/// What the builder release says about itself (`release.json` beside the program): the Peanuts Native version it is based on and the
/// packer kit it needs. A copy without it (run from source) has neither.
pub fn release() -> (String, Option<kits::PackerKit>) {
    let Some(Ok(info)) = base::read_json::<Value>(&base::app_root().join("release.json")) else {
        return (String::new(), None);
    };
    let peanuts = info
        .get("peanuts_full")
        .or_else(|| info.get("peanuts"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let packer = info
        .get("packer")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    (peanuts, packer)
}

/// The builder with the window's settings. The packer runs from the packer kit on this PC, else from the program's folder (a 1.2
/// bundle, or a copy run from source).
fn engine(keys: &str, output: &str, jobs: &str) -> Builder {
    let (peanuts, kit) = release();
    let root = kit
        .and_then(|k| kits::Packer::default().path(&k))
        .unwrap_or_else(base::app_root);
    let python = if cfg!(windows) {
        root.join("env").join("python.exe")
    } else {
        root.join("env").join("bin").join("python3")
    };
    let repo = root.join("upstream");
    let peanuts = followed_app()
        .or(Some(peanuts))
        .filter(|v| !v.is_empty())
        .or_else(|| {
            std::fs::read_to_string(base::upstream_file(&repo, "VERSION", "peanuts/VERSION"))
                .ok()
                .map(|v| v.trim().to_string())
        })
        .unwrap_or_default();
    let data = base::data_dir();
    let mut b = Builder::new(BuildSetup {
        packer: Packer {
            python,
            repo,
            tables: game_tables(),
            ..Packer::default()
        },
        // the program's own first: a packer kit on this PC may carry an older one
        importer: ImporterExe::find(&base::app_root())
            .or_else(|| ImporterExe::find(&root))
            .map(|i| Arc::new(i) as Arc<dyn build::game::Importer>),
        tools: Some(root.join("tools")),
        covers: data.join("covers"),
        data,
        keys: keys.into(),
        output: output.into(),
        jobs: jobs.into(),
        builder_version: base::builder_version(&base::app_root()),
        peanuts,
    });
    b.kits = Some(kit_source());
    b
}

/// The game tables the builder reads: in a release, the signed `peanuts-kits` feed (None until synced);
/// a copy without `release.json` reads its packer folder's own.
fn game_tables() -> build::game::Tables {
    let (peanuts, floor) = release();
    if floor.is_none() {
        return build::game::Tables::Packer;
    }
    let app = followed_app().unwrap_or(peanuts);
    let feed = kits::PnkFeed::new(&app);
    let Some(snap) = feed.cached_snapshot() else {
        return build::game::Tables::Index(None);
    };
    let packer_repo = followed_packer_repo();
    let mut games = std::collections::BTreeMap::new();
    for entry in snap.entries {
        if entry.title_id.eq_ignore_ascii_case("fixes") {
            continue;
        }
        let builds = entry_builds(&feed, &entry.title_id, packer_repo.as_deref());
        games.insert(
            entry.title_id.clone(),
            build::game::Indexed {
                name: entry.name,
                builds,
            },
        );
    }
    build::game::Tables::Index(Some(Arc::new(games)))
}

fn entry_builds(
    feed: &kits::PnkFeed,
    title_id: &str,
    packer_repo: Option<&std::path::Path>,
) -> build::game::Builds {
    if let Some(inst) = feed.installed(title_id)
        && !inst.builds.is_empty()
    {
        return inst.builds.into_iter().collect();
    }
    packer_repo
        .map(|repo| build::game::profile_builds(repo, title_id))
        .unwrap_or_default()
}

fn followed_packer_repo() -> Option<PathBuf> {
    let f = base::read_json::<kits::Follow>(&kits::Packer::default().dir.join("followed.json"))
        .and_then(Result::ok)?;
    kits::Packer::default()
        .path(&f.kit)
        .map(|dir| dir.join("upstream"))
}

fn active_app() -> String {
    followed_app()
        .or_else(|| {
            let v = release().0;
            (!v.is_empty()).then_some(v)
        })
        .or_else(|| with(|s| s.builder.peanuts.clone()))
        .unwrap_or_default()
}

/// The kit index on this PC may have changed: the builder reads its game tables again (the game shown follows), and the Games
/// page too.
fn tables_changed() {
    let tables = game_tables();
    on_builder(|b| b.set_tables(tables));
    load_profiles();
}

/// The kits a build needs (prepare.rs), from this release's floor.
fn kit_source() -> Arc<crate::prepare::KitsPrep> {
    let (peanuts, floor) = release();
    let floor_url = floor
        .as_ref()
        .map(|k| k.url(&base::builder_version(&base::app_root())))
        .unwrap_or_default();
    Arc::new(crate::prepare::KitsPrep {
        floor,
        floor_url,
        peanuts,
        packers: kits::Packer::default(),
        feed: Box::new(|app: &str| kits::PnkFeed::new(app)),
        fallback: crate::prepare::packer_in(&base::app_root()),
    })
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

/// The backend object, while the window is open.
fn backend() -> Option<Pin<&'static mut Backend>> {
    // SAFETY: the backend is made before window_ready and dropped after window_closed, which clears the pointer; only the Qt thread
    // runs this
    with(|s| s.backend)
        .filter(|p| !p.is_null())
        .map(|p| unsafe { Pin::new_unchecked(&mut *p) })
}

/// The objects backend holds, each as it registered itself when Qt made it.
#[derive(Default)]
struct Objects {
    saves: Option<*mut Saves>,
    watched: Option<*mut Watched>,
    updates: Option<*mut Updates>,
    up_next: Option<*mut BuildQueue>,
    library: Option<*mut Library>,
    storage: Option<*mut Storage>,
    hub: Option<*mut Hub>,
    reports: Option<*mut Reports>,
    setup: Option<*mut Setup>,
    log: Option<*mut Log>,
    entries: Option<*mut Entries>,
    live: Option<*mut LiveLines>,
    moves: Option<*mut Moves>,
    kit_list: Option<*mut KitList>,
}

thread_local! {
    static OBJECTS: RefCell<Objects> = RefCell::new(Objects::default());
}

macro_rules! object {
    ($name:ident) => {
        // SAFETY: the objects are children of the backend, made before the window opens and dropped with it; only the Qt thread
        // reads the registry
        OBJECTS.with(|o| o.borrow().$name).map(|p| unsafe { Pin::new_unchecked(&mut *p) })
    };
}

macro_rules! registers {
    ($($f:ident: $ty:ident => $name:ident),*) => {$(
        pub fn $f(object: Pin<&mut $ty>) {
            // SAFETY: only the pointer is kept; see object!
            let p = unsafe { object.get_unchecked_mut() as *mut $ty };
            OBJECTS.with(|o| o.borrow_mut().$name = Some(p));
        }
    )*};
}

registers!(
    register_saves: Saves => saves,
    register_watched: Watched => watched,
    register_updates: Updates => updates,
    register_build_queue: BuildQueue => up_next,
    register_library: Library => library,
    register_storage: Storage => storage,
    register_hub: Hub => hub,
    register_reports: Reports => reports,
    register_setup: Setup => setup,
    register_log: Log => log,
    register_entries: Entries => entries,
    register_live_lines: LiveLines => live,
    register_moves: Moves => moves,
    register_kit_list: KitList => kit_list
);

fn toast(words: &str) {
    if let Some(b) = backend() {
        b.toast(qs(words));
    }
}

// ---- The window's start and end ----

pub fn window_ready(backend: Pin<&mut Backend>) {
    let settings_file = base::settings_file();
    let settings = Settings::load(&settings_file);
    // SAFETY: only the pointer is kept; see backend()
    let backend_ptr = unsafe { backend.get_unchecked_mut() as *mut Backend };
    let builder = engine(&keys_file(&settings.keys), &settings.output, &settings.jobs);
    let version = builder.peanuts.clone();
    let devices = crate::hub::Devices::new(&base::data_dir(), &version, &settings.on_connect);
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            settings_file,
            settings,
            backend: backend_ptr,
            builder,
            cover_number: 0,
            clock: None,
            devices,
            saves: Default::default(),
            reports: Default::default(),
            tasks: Default::default(),
            plan: Default::default(),
            storage: Default::default(),
            moving: Map::new(),
            updates: None,
            busy: Default::default(),
            library_copy_stop: Default::default(),
            pclink: Default::default(),
            pc_name: std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                // Linux: the shell keeps HOSTNAME to itself
                .or_else(|_| std::fs::read_to_string("/proc/sys/kernel/hostname"))
                .ok()
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "PC".into()),
            pc_looked: None,
            sheet: None,
            sheet_token: 0,
            sheet_looked: None,
            pumped: None,
            status_read: None,
            app_updates: Default::default(),
            apk: None,
            after_kits: None,
        })
    });
    let Some(mut b) = self::backend() else { return };
    b.as_mut()
        .set_builder_version(qs(&base::builder_version(&base::app_root())));
    b.as_mut().set_version(qs(base::shown(&version)));
    // what 1.2's Backend starts with (OPTIONS and the maps it sets in __init__)
    b.as_mut().set_state(qs("empty"));
    b.as_mut().set_options(obj(serde_json::json!({
        "update": "", "anyVersion": false, "forceNup": false, "noShaders": false, "dryRun": false, "push": false, "serial": ""
    })));
    b.as_mut()
        .set_tools(obj(serde_json::json!({ "state": "", "rows": [] })));
    b.as_mut().set_profiles(obj(serde_json::json!({
        "state": "", "message": "", "sha": "", "games": [], "missing": false, "getting": ""
    })));
    b.as_mut()
        .set_devices(obj(serde_json::json!({ "state": "", "list": [] })));
    b.as_mut()
        .set_progress(obj(serde_json::json!({ "elapsed": "0:00" })));
    start_updates();
    show_app_menu(b.as_mut(), true);
    show_watched();
    show_prefs(b.as_mut());
    if let Some(s) = object!(saves) {
        s.count();
    }
    // the devices: the adb server is followed from now until the window closes
    if let Some(qt) = self::backend().map(|b| b.qt_thread())
        && let Some((adb, stop)) = with(|s| (s.devices.adb.clone(), s.devices.stop.clone()))
    {
        let thread = crate::hub::start(
            qt,
            adb,
            stop,
            devices::devices::bundled_adb(&base::app_root()),
        );
        with(|s| s.devices.thread = Some(thread));
    }
    show_hub();
    show_reports();
    load_profiles();
    show_kits();
    with(|s| {
        // the device rows of the Tasks list, run by devices
        let output = if s.settings.output.is_empty() {
            base::data_dir()
        } else {
            PathBuf::from(&s.settings.output)
        };
        s.builder.queue.devices = Some(Box::new(crate::tasks::DeviceWork {
            adb: s.devices.adb.clone(),
            data: base::data_dir(),
            folder: output.join("Moved from devices"),
            shared: s.tasks.clone(),
        }));
        // Copy to the phone after a build, through the devices' copy
        s.builder.phone = Some(Arc::new(crate::hub::PhoneLink {
            adb: s.devices.adb.clone(),
            data: base::data_dir(),
            adb_exe: devices::devices::bundled_adb(&base::app_root()),
        }));
    });
}

pub fn window_closed(_backend: Pin<&mut Backend>) {
    let device = with(|s| {
        s.devices
            .stop
            .store(true, std::sync::atomic::Ordering::SeqCst);
        s.library_copy_stop
            .store(true, std::sync::atomic::Ordering::SeqCst);
        (s.devices.adb.clone(), s.devices.thread.take())
    });
    STATE.with(|s| *s.borrow_mut() = None);
    if let Some((adb, thread)) = device {
        adb.stop_server();
        if let Some(t) = thread {
            let _ = t.join();
        }
    }
}

pub fn drain(_backend: Pin<&mut Backend>) {
    let events = with(|s| s.builder.drain()).unwrap_or_default();
    let mut changed = !events.is_empty();
    for e in events {
        match e {
            build::builder::Event::Toast(words) => toast(&words),
            build::builder::Event::MoreWanted => {
                if let Some(b) = backend() {
                    b.more_wanted();
                }
            }
            build::builder::Event::Finished => {
                if let Some(b) = backend() {
                    b.finished();
                }
            }
            build::builder::Event::PackBuilt(built) => {
                let game = serde_json::json!({ "app": built.app, "name": built.name, "version": built.version });
                if let Some(b) = backend() {
                    b.pack_built(obj(game));
                }
            }
            build::builder::Event::Changed => {}
        }
    }
    // the clock of a running tool moves once a second, as 1.2's
    let tick = with(|s| {
        let due =
            s.builder.started.is_some() && s.clock.is_none_or(|c| c.elapsed().as_millis() >= 1000);
        if due {
            s.clock = Some(std::time::Instant::now());
        }
        due
    })
    .unwrap_or(false);
    changed |= tick;
    changed |= take_task_ends();
    if changed {
        show_pages();
    }
    take_live();
    pc_link_tick();
    // a setup step that waits for a game or a build is tried again (setup._retry)
    let due = with(|s| {
        let due = s.sheet.is_some()
            && s.sheet_looked
                .is_none_or(|t| t.elapsed().as_secs_f64() >= devices::tasks::RECHECK);
        if due {
            s.sheet_looked = Some(std::time::Instant::now());
        }
        due
    })
    .unwrap_or(false);
    if due {
        setup_go();
    }
    look_at_devices();
}

/// A task that waits for a game to close is tried again, and connected devices say every 2 minutes whether a game runs, sooner
/// while one does.
fn look_at_devices() {
    let since = |t: Option<std::time::Instant>| t.map_or(f64::MAX, |t| t.elapsed().as_secs_f64());
    let (moved, looks) = with(|s| {
        let moved = s.builder.queue.running && since(s.pumped) >= devices::tasks::RECHECK;
        if moved {
            s.pumped = Some(std::time::Instant::now());
            s.builder.pump();
        }
        let d = &s.devices;
        let every = if d.watch.last.values().any(|i| i.running) {
            devices::tasks::RECHECK
        } else {
            120.0
        };
        if since(s.status_read) < every {
            return (moved, Vec::new());
        }
        let looks = d.watch.status_due(&d.hub);
        s.status_read = Some(std::time::Instant::now());
        (moved, looks)
    })
    .unwrap_or_default();
    for look in looks {
        read_device(look);
    }
    if moved {
        show_pages();
    }
}

/// The device tasks that ended and the progress of those that run; the list goes on (build_queue's `then`).
fn take_task_ends() -> bool {
    let Some((ended, rescans, was, now)) = with(|s| {
        let shared = s.tasks.clone();
        let q = &mut s.builder.queue;
        let was = q.running;
        let (ended, rescans) = crate::tasks::take_ends(&shared, &mut q.entries, &mut q.run);
        let moved = crate::tasks::show_progress(&shared, &mut q.entries);
        if ended {
            q.save();
            s.builder.pump();
        }
        (ended || moved, rescans, was, s.builder.queue.running)
    }) else {
        return false;
    };
    for serial in rescans {
        // the device's games as they are now
        let look = with(|s| {
            let d = &mut s.devices;
            d.watch.look_again(&d.hub, &serial)
        })
        .flatten();
        if let Some(look) = look {
            read_device(look);
        }
    }
    if was
        && !now
        && let Some(b) = backend()
    {
        b.finished();
    }
    ended
}

/// {serial: connection} of every device that can take tasks now: plugged in, allowed, its app answering.
fn update_links() -> bool {
    with(|s| {
        let h = &s.devices.hub;
        let links: std::collections::HashMap<String, String> = h
            .records
            .iter()
            .filter_map(|(serial, record)| {
                let transport = h.transport(serial);
                let ready = record
                    .as_object()
                    .is_some_and(|r| devices::devices::app_state(r) == "ready");
                (!transport.is_empty() && ready).then(|| (serial.clone(), transport))
            })
            .collect();
        let mut kept = s.tasks.links.lock().ok()?;
        let changed = *kept != links;
        *kept = links;
        Some(changed)
    })
    .flatten()
    .unwrap_or(false)
}

// ---- The PC link: pc.json on each connected device, and the requests its app makes ----

/// Every LOOK_EVERY seconds: a look at each connected device (pclink.tick).
fn pc_link_tick() {
    let Some(new) = with(|s| {
        let due = s
            .pc_looked
            .is_none_or(|t| t.elapsed().as_secs_f64() >= devices::pclink::LOOK_EVERY);
        if !due {
            return None;
        }
        s.pc_looked = Some(std::time::Instant::now());
        let links: Vec<(String, String)> = s
            .tasks
            .links
            .lock()
            .map(|l| l.iter().map(|(a, b)| (a.clone(), b.clone())).collect())
            .unwrap_or_default();
        Some((
            s.pclink.connected(&links),
            links
                .into_iter()
                .map(|(serial, _)| serial)
                .collect::<Vec<_>>(),
        ))
    })
    .flatten() else {
        return;
    };
    let (came, all) = new;
    for serial in came {
        pc_offers(serial);
    }
    for serial in all {
        pc_cycle(serial, true);
    }
}

/// A device task started or ended: the bar is written at once where it changed (pclink.moved).
fn pc_link_moved() {
    let serials: Vec<String> =
        with(|s| s.pclink.links.keys().cloned().collect()).unwrap_or_default();
    for serial in serials {
        pc_cycle(serial, false);
    }
}

/// One look at the device; pc.json is written when it is due, the bar changed or a request was taken.
fn pc_cycle(serial: String, look: bool) {
    let Some(job) = with(|s| {
        let package = s
            .devices
            .hub
            .record(&serial)
            .and_then(|r| r.get("app").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string();
        let q = &s.builder.queue;
        let rows: Vec<base::Task> = q.entries.iter().filter_map(crate::tasks::to_task).collect();
        let building = if s.builder.state == "building" {
            q.current.clone()
        } else {
            String::new()
        };
        let list = devices::pclink::ListNow {
            rows: &rows,
            run: &q.run,
            building: &building,
            overall: if building.is_empty() {
                0.0
            } else {
                s.builder.progress.overall
            },
            running: q.running,
            asking: s.after_kits.is_some(),
        };
        s.pclink.cycle(&serial, &package, &list, look)
    })
    .flatten() else {
        return;
    };
    let (Some((adb, pc)), Some(qt)) = (with(|s| (s.devices.adb.clone(), s.pc_name.clone())), qt())
    else {
        return;
    };
    std::thread::spawn(move || {
        let got = devices::pclink::cycle(&adb, &base::data_dir(), &pc, &job);
        let _ = qt.queue(move |_| {
            let Some(c) = with(|s| s.pclink.cycled(&job, got)) else {
                return;
            };
            if let Some(line) = c.trouble {
                with(|s| s.builder.log.add(&line, ""));
            }
            for request in c.take {
                pc_take(job.serial.clone(), request);
            }
            if c.again {
                pc_cycle(job.serial.clone(), true);
            }
        });
    });
}

/// A device of a request or of its offers: what the plan needs of it.
fn pc_device(s: &State, serial: &str) -> Option<devices::tasks::PlanDevice> {
    let h = &s.devices.hub;
    let record = h.record(serial)?;
    let findings = h
        .extra
        .get(serial)
        .and_then(|x| x.findings.clone())
        .or_else(|| record.get("inventory").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    crate::tasks::plan_device(
        &base::data_dir(),
        serial,
        record,
        Some(&findings),
        !h.transport(serial).is_empty(),
    )
}

/// The offers for a device, from the library judged on a thread; written with the next look.
fn pc_offers(serial: String) {
    let Some((device, library, watched, repo, peanuts)) = with(|s| {
        let device = pc_device(s, &serial)?;
        Some((
            device,
            s.builder.library.records.clone(),
            s.builder.watched.records(),
            s.builder.packer.repo.clone(),
            s.builder.peanuts.clone(),
        ))
    })
    .flatten() else {
        return;
    };
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let records = crate::tasks::judged(&library, &watched, &repo, &peanuts);
        let offers = devices::pclink::offers(&records, &device.games, device.free, &repo);
        let _ = qt.queue(move |_| {
            with(|s| s.pclink.set_offers(&serial, offers));
        });
    });
}

/// A new request becomes tasks for the device, once. Its id goes into handled once its tasks run (or at once when the PC cannot bring
/// it, with the bar saying why), so the app drops it.
fn pc_take(serial: String, request: devices::pclink::Request) {
    let Some((device, library, watched, repo, peanuts)) = with(|s| {
        let device = pc_device(s, &serial)?;
        Some((
            device,
            s.builder.library.records.clone(),
            s.builder.watched.records(),
            s.builder.packer.repo.clone(),
            s.builder.peanuts.clone(),
        ))
    })
    .flatten() else {
        return;
    };
    let version = device
        .games
        .iter()
        .find(|g| {
            g.get("title_id")
                .and_then(Value::as_str)
                .is_some_and(|t| t.eq_ignore_ascii_case(&request.title_id))
        })
        .and_then(|g| g.get("version").and_then(Value::as_u64));
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let records = crate::tasks::judged(&library, &watched, &repo, &peanuts);
        let plan = devices::pclink::request_plan(&device, &request, &records, version);
        let records: std::collections::HashMap<String, Map<String, Value>> = records
            .into_iter()
            .filter_map(|r| Some((r.get("id")?.as_str()?.to_string(), r)))
            .collect();
        let _ = qt.queue(move |_| {
            let rows: Vec<base::Task> = with(|s| {
                s.builder
                    .queue
                    .entries
                    .iter()
                    .filter_map(crate::tasks::to_task)
                    .collect()
            })
            .unwrap_or_default();
            use devices::pclink::Take;
            match devices::pclink::take_plan(&rows, &serial, &device.name, &request, &plan) {
                Take::Run => {
                    let ids = run_plan(&plan, &records);
                    with(|s| s.pclink.started(&serial, &request, ids));
                }
                Take::Listed(ids) => {
                    with(|s| s.pclink.started(&serial, &request, ids));
                }
                Take::Cannot { log, bar } => {
                    with(|s| {
                        s.builder.log.add(&log, "");
                        s.pclink.refused(&serial, &request, &bar);
                    });
                }
            }
            pc_cycle(serial, false);
            show_pages();
        });
    });
}

// ---- Set up ----

/// A GET of a small file by the self-update's client, as devices::setup asks for it.
fn http_get(url: &str) -> devices::setup::Got {
    use base::update::GetError;
    use devices::setup::Got;
    match base::update::get(url) {
        Ok(body) => Got::Body(body),
        Err(GetError::NotFound) => Got::NotFound,
        Err(GetError::Status(_)) => Got::Refused,
        Err(GetError::Offline) => Got::Offline,
    }
}

/// Step 2 and the card's Update: this builder's Peanuts Native, fetched once and installed when the device's is older.
fn app_step(
    adb: &Adb,
    transport: &str,
    entry: Option<devices::setup::ApkEntry>,
    say: &mut dyn FnMut(&str),
) -> (
    Option<devices::setup::ApkEntry>,
    devices::Result<devices::setup::AppStep>,
) {
    let entry = match entry {
        Some(e) => e,
        None => {
            say("Looking for this builder's Peanuts Native");
            match devices::setup::fetch_entry(
                &base::builder_version(&base::app_root()),
                &http_get,
                &base::signature::update_keys(),
            ) {
                Ok(e) => e,
                Err(e) => return (None, Err(e)),
            }
        }
    };
    let folder = base::data_dir().join("setup");
    let download = |url: &str, dest: &std::path::Path, sha: &str| {
        base::update::download(url, dest, sha, &mut |_, _| true).map_err(|e| e.to_string())
    };
    let apk = |e: &devices::setup::ApkEntry| devices::setup::get_apk(e, &folder, &download);
    let got = devices::setup::app_step(adb, transport, &entry, &apk, say);
    (Some(entry), got)
}

use devices::Adb;

/// `backend.setup`: the sheet (1.2's keys, its steps) and the cards' words while Update Peanuts Native runs.
fn show_setup() {
    let Some((sheet, updating)) = with(|s| {
        let sheet = s.sheet.as_ref().map(|sh| {
            serde_json::json!({
                "serial": sh.serial, "name": sh.name, "step": sh.step, "busy": sh.busy, "bad": sh.bad, "templates": sh.templates,
                "template": sh.template, "lines": sh.lines, "saves": sh.saves, "notes": sh.notes, "top": sh.top, "done": sh.done,
                "ids": sh.ids, "picks": devices::setup::PICKS, "steps": sh.steps(),
            })
        });
        (
            sheet,
            serde_json::to_value(&s.app_updates.words).unwrap_or_default(),
        )
    }) else {
        return;
    };
    if let Some(mut st) = object!(setup) {
        st.as_mut().set_sheet(obj(sheet.unwrap_or(Value::Null)));
        st.as_mut().set_updating(obj(updating));
        st.changed();
    }
}

/// Runs the step the sheet is at, when it runs by itself (1 to 3) and nothing runs yet.
fn setup_go() {
    let Some((job, token, adb, entry)) = with(|s| {
        let job = s.sheet.as_mut()?.go(&s.devices.hub)?;
        Some((job, s.sheet_token, s.devices.adb.clone(), s.apk.clone()))
    })
    .flatten() else {
        show_setup();
        return;
    };
    show_setup();
    run_sheet_job(job, token, adb, entry);
}

fn run_sheet_job(
    job: devices::setup::SheetJob,
    token: u64,
    adb: Adb,
    entry: Option<devices::setup::ApkEntry>,
) {
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || match job {
        devices::setup::SheetJob::App { transport } => {
            let said = qt.clone();
            let mut say = move |words: &str| {
                let words = words.to_string();
                let _ = said.queue(move |_| {
                    with(|s| {
                        if s.sheet_token == token
                            && let Some(sh) = s.sheet.as_mut()
                        {
                            sh.words.insert(2, words);
                        }
                    });
                    show_setup();
                });
            };
            let (entry, got) = app_step(&adb, &transport, entry, &mut say);
            let _ = qt.queue(move |_| {
                let refresh = with(|s| {
                    if entry.is_some() {
                        s.apk = entry;
                    }
                    if s.sheet_token != token {
                        return None;
                    }
                    let sh = s.sheet.as_mut()?;
                    Some((sh.app_done(&s.devices.hub, got), sh.serial.clone()))
                })
                .flatten();
                if let Some((true, serial)) = refresh {
                    refresh_apps(serial);
                }
                setup_go();
            });
        }
        devices::setup::SheetJob::FirstStart { transport } => {
            let stop = || with_token_changed(token);
            let every = std::time::Duration::from_secs_f64(devices::setup::EVERY);
            let got = devices::setup::first_start(
                &adb,
                &transport,
                devices::adb::control::RELEASE,
                &stop,
                every,
            );
            let _ = qt.queue(move |_| {
                let to_plan = with(|s| {
                    if s.sheet_token != token {
                        return false;
                    }
                    let Some(sh) = s.sheet.as_mut() else {
                        return false;
                    };
                    sh.first_start_done(&s.devices.hub, got);
                    sh.step == 4
                })
                .unwrap_or(false);
                if to_plan {
                    setup_plan();
                }
                setup_go();
            });
        }
        devices::setup::SheetJob::Saves { transport, lines } => {
            let got = devices::setup::saves_lines(
                &adb,
                &base::data_dir(),
                &transport,
                devices::adb::control::RELEASE,
                &lines,
            );
            let _ = qt.queue(move |_| {
                with(|s| {
                    if s.sheet_token == token
                        && let Some(sh) = s.sheet.as_mut()
                    {
                        sh.saves_done(got);
                    }
                });
                show_setup();
            });
        }
    });
}

/// Whether the sheet the job was for is gone (step 3's stop): asked from its thread, so through a flag the window keeps.
fn with_token_changed(token: u64) -> bool {
    SHEET_TOKEN.load(std::sync::atomic::Ordering::SeqCst) != token
}

static SHEET_TOKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Step 4's plan: the template's games, or the library's to pick by hand, judged as a plan needs them.
fn setup_plan() {
    let Some((library, watched, repo, peanuts, token)) = with(|s| {
        if let Some(sh) = s.sheet.as_mut() {
            sh.busy = true;
            sh.top = "Looking at what fits".into();
        }
        (
            s.builder.library.records.clone(),
            s.builder.watched.records(),
            s.builder.packer.repo.clone(),
            s.builder.peanuts.clone(),
            s.sheet_token,
        )
    }) else {
        return;
    };
    show_setup();
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let records = crate::tasks::judged(&library, &watched, &repo, &peanuts);
        let _ = qt.queue(move |_| {
            with(|s| {
                if s.sheet_token != token {
                    return;
                }
                if let Some(sh) = s.sheet.as_mut() {
                    sh.busy = false;
                    sh.make_plan(&s.devices.hub, &base::data_dir(), &records);
                }
                s.plan.records = records
                    .into_iter()
                    .filter_map(|r| Some((r.get("id")?.as_str()?.to_string(), r)))
                    .collect();
            });
            show_setup();
        });
    });
}

/// The device's apps read again after an install, and its games after the inventory read it (as when it came).
fn refresh_apps(serial: String) {
    let Some((adb, transport)) =
        with(|s| (s.devices.adb.clone(), s.devices.hub.transport(&serial)))
    else {
        return;
    };
    if transport.is_empty() {
        return;
    }
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let got = devices::setup::refresh(&adb, &transport);
        let _ = qt.queue(move |_| {
            with(|s| devices::setup::refreshed(&mut s.devices.hub, &serial, &transport, got));
            after_hub();
        });
    });
}

/// The sheet's step 6 follows its tasks on the list.
fn setup_tasks_changed() {
    with(|s| {
        let Some(sh) = s.sheet.as_mut() else { return };
        if sh.step != 6 {
            return;
        }
        let rows: std::collections::BTreeMap<String, devices::setup::TaskRow> = s
            .builder
            .queue
            .entries
            .iter()
            .filter(|e| sh.ids.contains(&e.id))
            .map(|e| {
                let size = e.extra.get("size").and_then(Value::as_u64).unwrap_or(0);
                (
                    e.id.clone(),
                    devices::setup::TaskRow {
                        kind: e.kind.clone(),
                        state: e.state.clone(),
                        size,
                    },
                )
            })
            .collect();
        sh.tasks_changed(&rows);
    });
}

/// The card's Update Peanuts Native, on a thread; one that waits for a game or a build is tried again later.
fn update_app(serial: String) {
    let Some((transport, adb, entry)) = with(|s| {
        s.app_updates
            .update(&s.devices.hub, &serial)
            .map(|t| (t, s.devices.adb.clone(), s.apk.clone()))
    })
    .flatten() else {
        show_setup();
        return;
    };
    show_setup();
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let (entry, got) = app_step(&adb, &transport, entry, &mut |_| {});
        let _ = qt.queue(move |_| {
            let Some((words, refresh)) = with(|s| {
                if entry.is_some() {
                    s.apk = entry;
                }
                s.app_updates.done(&s.devices.hub, &serial, got)
            }) else {
                return;
            };
            match words {
                Some(words) => toast(&words),
                None => {
                    // it waits: tried again after a while
                    let again = serial.clone();
                    let qt = self::qt();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs_f64(
                            devices::tasks::RECHECK,
                        ));
                        if let Some(qt) = qt {
                            let _ = qt.queue(move |_| update_app(again));
                        }
                    });
                }
            }
            if refresh {
                refresh_apps(serial);
            }
            show_setup();
        });
    });
}

// ---- Kits ----

/// The kit-download question of Update profiles (docs/plan/rust.md, Asking first): the list of games now, the rest when a build
/// needs it. `packer`: the packer kit's size, when the builder fetches one.
pub fn kits_question(packer: Option<u64>) -> String {
    let packer = packer
        .map(|n| format!(" ({})", crate::prepare::size_words(n)))
        .unwrap_or_default();
    format!(
        "The list of games Peanuts Native builds comes from GitHub now. The packer{packer} and a game's build kit (a few hundred KB) follow when you build it. Nothing is fetched before you allow it."
    )
}

/// What waits for the answer to the kit-download question.
#[derive(Clone, Debug, PartialEq)]
enum AfterKits {
    Profiles,
    /// A game's Get kit on the Games page.
    Kit(String),
    /// The Build page's build.
    Build,
    /// The Tasks list's Start.
    List,
}

/// The kit-download question when a build of these games needs kits that are not on this PC and the user has not allowed kit
/// downloads; None when it can go on (with what is on the PC, or allowed to fetch). No builds need no kits: a list of copies alone
/// never waits on the question.
fn build_question(title_ids: &[String]) -> Option<String> {
    if title_ids.is_empty() || kits::allowed(&base::settings_file()) == Some(true) {
        return None;
    }
    let (packer, size, count) = kit_source().missing(title_ids)?;
    Some(crate::prepare::question(packer, size, count))
}

/// Asks first when the kits are missing and not allowed; `then` runs once the user said yes (now when nothing is to ask).
fn ask_kits(title_ids: Vec<String>, then: AfterKits) {
    match build_question(&title_ids) {
        Some(words) => {
            with(|s| s.after_kits = Some(then));
            if let Some(mut b) = backend() {
                b.as_mut().set_kits_question(qs(&words));
            }
        }
        None => go_on(then),
    }
}

fn go_on(then: AfterKits) {
    match then {
        AfterKits::Profiles => refresh_kits(),
        AfterKits::Kit(title_id) => fetch_kit(title_id),
        AfterKits::Build => on_builder(|b| {
            b.build("");
        }),
        AfterKits::List => on_builder(|b| b.start_list()),
    }
}

/// The games of the builds that wait on the list.
fn waiting_games(b: &Builder) -> Vec<String> {
    b.queue
        .entries
        .iter()
        .filter(|e| e.is_build() && e.state == "waiting")
        .filter_map(|e| e.game.as_ref().map(|g| g.app.clone()))
        .filter(|a| !a.is_empty())
        .collect()
}

/// The Games page's words for a refresh of the kits (1.2's words for its profile update): its state, the notice, a toast.
/// `Ok(true)`: newer packers need a newer builder.
pub fn profiles_result(
    got: &Result<bool, kits::Error>,
) -> (&'static str, &'static str, Option<&'static str>) {
    match got {
        Ok(false) => ("done", "", Some("The profiles are up to date")),
        Ok(true) => (
            "release",
            "The new profiles need a newer builder. Install the latest release.",
            None,
        ),
        Err(kits::Error::NotAllowed) => ("", "", None),
        Err(_) => (
            "failed",
            "The update did not finish. The profiles are unchanged. Check the internet connection, then try again.",
            None,
        ),
    }
}

/// Syncs the signed `peanuts-kits` `.pnk` feed, updates installed `.pnk` kits, and checks `packers.json` in a release.
fn refresh_kits() {
    let Some(mut b) = backend() else { return };
    let mut profiles = from_qmap(&b.profiles().clone());
    profiles.insert("state".into(), Value::String("updating".into()));
    profiles.insert("message".into(), Value::String(String::new()));
    b.as_mut().set_profiles(qmap(&profiles));
    let (peanuts, floor) = release();
    let source_app = active_app();
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let (app, update_needed, refused) = match floor {
            Some(floor) => {
                let url = floor.url(&base::builder_version(&base::app_root()));
                let follow = kits::Packer::default()
                    .follow(floor, &url, &|v: &str| kits::PnkFeed::new(v).sync().is_ok());
                let app = if follow.kit.peanuts.is_empty() {
                    peanuts.clone()
                } else {
                    follow.kit.peanuts.clone()
                };
                (app, follow.update_needed, follow.refused)
            }
            None => (source_app, false, String::new()),
        };
        let feed = kits::PnkFeed::new(&app);
        let (trust_note, got) = match feed.sync() {
            Ok(snap) => {
                let note = snap.trust_note;
                let res = feed
                    .update_installed(&mut |_, _| true)
                    .map(|_| update_needed);
                (note, res)
            }
            Err(e) => (None, Err(e)),
        };
        let _ = qt.queue(move |_| {
            let (state, message, said) = profiles_result(&got);
            if !refused.is_empty() {
                with(|s| {
                    s.builder
                        .log
                        .add(&format!("[WARN] {}", refused_words(&refused)), "")
                });
            }
            if let Some(note) = trust_note {
                with(|s| {
                    s.builder
                        .log
                        .add(&format!("[WARN] Kit trust refresh: {note}"), "")
                });
            }
            if let Err(e) = &got {
                with(|s| {
                    s.builder
                        .log
                        .add(&format!("[ERROR] The kits could not be refreshed: {e}"), "")
                });
            }
            if let Some(mut b) = backend() {
                let mut profiles = from_qmap(&b.profiles().clone());
                profiles.insert("state".into(), Value::String(state.into()));
                profiles.insert("message".into(), Value::String(message.into()));
                b.as_mut().set_profiles(qmap(&profiles));
            }
            if let Some(words) = said {
                toast(words);
            }
            tables_changed();
            show_kits();
        });
    });
}

/// A game's build kit fetched for the Games page (kit downloads allowed), on a thread; one at a time.
fn fetch_kit(title_id: String) {
    let Some(mut b) = backend() else { return };
    let mut profiles = from_qmap(&b.profiles().clone());
    if profiles
        .get("getting")
        .and_then(Value::as_str)
        .is_some_and(|g| !g.is_empty())
    {
        return;
    }
    profiles.insert("getting".into(), Value::String(title_id.clone()));
    b.as_mut().set_profiles(qmap(&profiles));
    let app = active_app();
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let got = kits::PnkFeed::new(&app).get(&title_id, &mut |_, _| true);
        let _ = qt.queue(move |_| {
            if let Some(mut b) = backend() {
                let mut profiles = from_qmap(&b.profiles().clone());
                profiles.insert("getting".into(), Value::String(String::new()));
                b.as_mut().set_profiles(qmap(&profiles));
            }
            match got {
                Ok(_) => toast("Kit fetched"),
                Err(kits::Error::Refused(why)) => {
                    with(|s| {
                        s.builder
                            .log
                            .add(&format!("[ERROR] The kit of {title_id} was refused: {why}"), "")
                    });
                    toast(&why);
                }
                Err(e) => {
                    with(|s| {
                        s.builder
                            .log
                            .add(&format!("[ERROR] The kit of {title_id} could not be fetched: {e}"), "")
                    });
                    toast("The kit could not be fetched. Check the internet connection, then try again");
                }
            }
            tables_changed();
            show_kits();
        });
    });
}

// ---- Settings › Kits ----

#[derive(Default)]
pub struct KitListRust {
    pub(crate) allowed: bool,
    pub(crate) asked: bool,
    pub(crate) packer: QString,
    pub(crate) update_needed: bool,
    pub(crate) refused: QString,
    pub(crate) feed_status: QString,
    pub(crate) trust_status: QString,
    pub(crate) list: QList_QVariant,
    pub(crate) size: QString,
}

/// What Settings › Kits and the log say when the list of newer packers was refused.
pub fn refused_words(why: &str) -> String {
    format!("{why}. The builder keeps the packer it has.")
}

/// What Settings › Kits shows, worked out from what kits keeps on this PC.
pub struct KitView {
    pub packer: String,
    pub update_needed: bool,
    /// Why the list of newer packers was refused (docs/specs/signing.md); empty when it was not.
    pub refused: String,
    pub feed_status: String,
    pub trust_status: String,
    pub list: Vec<Value>,
    pub size: String,
}

/// A build kit's row: its version, size, optional tier/update label, and notes.
pub fn kit_words(version: &str, size: u64, notes: &[(String, String)]) -> String {
    let mut parts = Vec::new();
    if !version.is_empty() {
        parts.push(format!("Version {version}"));
    }
    parts.push(crate::prepare::size_words(size));
    let notes: Vec<&str> = notes.iter().map(|(_, s)| s.as_str()).collect();
    if !notes.is_empty() {
        parts.push(notes.join(" "));
    }
    parts.join("  ·  ")
}

/// Human-readable date part (`YYYY-MM-DD`) of an RFC 3339 feed timestamp.
fn feed_date(generated_at: &str) -> &str {
    generated_at.get(..10).unwrap_or(generated_at)
}

/// Settings › Kits, on a thread (the packer's follow may ask GitHub when kit downloads are allowed).
fn kit_view(names: std::collections::HashMap<String, String>) -> KitView {
    let source = kit_source();
    let follow = source.floor.clone().map(|floor| {
        source.packers.follow(floor, &source.floor_url, &|v: &str| {
            kits::PnkFeed::new(v).cached_snapshot().is_some()
        })
    });
    let (packer, update_needed, app) = match &follow {
        Some(f) => {
            let version = if f.kit.peanuts.is_empty() {
                source.peanuts.clone()
            } else {
                f.kit.peanuts.clone()
            };
            let words = match source.packers.path(&f.kit) {
                Some(dir) => format!(
                    "Peanuts Native {}  ·  {}",
                    base::shown(&version),
                    crate::prepare::size_words(folder_size(&dir))
                ),
                None => format!(
                    "Peanuts Native {}. Not on this PC yet ({}): it is fetched before the first build.",
                    base::shown(&version),
                    crate::prepare::size_words(f.kit.size)
                ),
            };
            (words, f.update_needed, version)
        }
        None => (
            "The packer of the builder's own folder (a copy without release.json)".to_string(),
            false,
            active_app(),
        ),
    };
    let refused = follow
        .map(|f| f.refused)
        .filter(|r| !r.is_empty())
        .map(|r| refused_words(&r))
        .unwrap_or_default();
    let feed = kits::PnkFeed::new(&app);
    let snap = feed.cached_snapshot();
    let feed_status = match &snap {
        Some(s) => format!(
            "peanuts-kits  ·  {} kits  ·  {}",
            s.entries
                .iter()
                .filter(|e| !e.title_id.eq_ignore_ascii_case("fixes"))
                .count(),
            feed_date(&s.generated_at)
        ),
        None => "Not synced yet".to_string(),
    };
    let trust = feed.trust_status();
    let mut trust_parts = Vec::new();
    if !trust.root_key_id.is_empty() {
        trust_parts.push(format!("Root key {}", trust.root_key_id));
    }
    if trust.delegations_serial > 0 {
        trust_parts.push(format!("Delegations {}", trust.delegations_serial));
    }
    if trust.revocations_serial > 0 {
        trust_parts.push(format!("Revocations {}", trust.revocations_serial));
    }
    if let Some(err) = trust.last_error.as_deref().filter(|s| !s.is_empty()) {
        trust_parts.push(err.to_string());
    }
    let trust_status = trust_parts.join("  ·  ");

    let listed = feed.list_installed();
    let total: u64 = listed.iter().map(|l| l.size).sum();
    let list = listed
        .iter()
        .map(|l| {
            let name = if l.name.is_empty() {
                names
                    .get(&l.title_id.to_uppercase())
                    .cloned()
                    .unwrap_or_else(|| l.title_id.clone())
            } else {
                l.name.clone()
            };
            let mut notes = Vec::new();
            if let Some(n) = l.notes.as_deref().filter(|s| !s.is_empty()) {
                notes.push(("note".to_string(), n.to_string()));
            }
            if let Some(e) = snap
                .as_ref()
                .and_then(|s| s.entries.iter().find(|e| e.title_id == l.title_id))
                && e.has_update
            {
                let badge = e.impact.badge_label();
                notes.push((
                    "update".to_string(),
                    if badge.is_empty() {
                        format!("Update {} available", e.kit_version)
                    } else {
                        format!("{badge}: {}", e.kit_version)
                    },
                ));
            }
            serde_json::json!({
                "titleId": l.title_id,
                "name": name,
                "words": kit_words(&l.version, l.size, &notes),
            })
        })
        .collect();
    KitView {
        packer,
        update_needed,
        refused,
        feed_status,
        trust_status,
        list,
        size: crate::prepare::size_words(total),
    }
}

fn folder_size(dir: &std::path::Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

/// Settings › Kits again: the answer at once, the packer and the kits from a thread.
fn show_kits() {
    let answer = kits::allowed(&base::settings_file());
    if let Some(mut k) = object!(kit_list) {
        k.as_mut().set_allowed(answer == Some(true));
        k.as_mut().set_asked(answer.is_some());
    }
    let names: std::collections::HashMap<String, String> = with(|s| {
        let mut names: std::collections::HashMap<String, String> = s
            .builder
            .library
            .records
            .iter()
            .map(|r| {
                (
                    build::library::text(r, "app").to_uppercase(),
                    build::library::text(r, "name").to_string(),
                )
            })
            .collect();
        for g in s.builder.packer.list_games() {
            names.entry(g.app.to_uppercase()).or_insert(g.name);
        }
        names
    })
    .unwrap_or_default();
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let view = kit_view(names);
        let _ = qt.queue(move |_| {
            if let Some(mut k) = object!(kit_list) {
                k.as_mut().set_packer(qs(&view.packer));
                k.as_mut().set_update_needed(view.update_needed);
                k.as_mut().set_refused(qs(&view.refused));
                k.as_mut().set_feed_status(qs(&view.feed_status));
                k.as_mut().set_trust_status(qs(&view.trust_status));
                k.as_mut().set_list(qlist(&view.list));
                k.as_mut().set_size(qs(&view.size));
                k.changed();
            }
            // keep the Games page and build tables in sync with any refreshed feed snapshot
            tables_changed();
        });
    });
}

impl KitList {
    /// Allow kit downloads, or turn them off again.
    pub fn allow(self: Pin<&mut Self>, on: bool) {
        if kits::set_allowed(&base::settings_file(), on).is_err() {
            toast("The answer could not be kept");
        }
        show_kits();
    }
    /// Removes a game's build kit from this PC; a pack built with it stays as it is.
    pub fn remove(self: Pin<&mut Self>, title_id: QString) {
        let app = active_app();
        match kits::PnkFeed::new(&app).remove(&title_id.to_string()) {
            Ok(_) => toast("Kit removed"),
            Err(_) => toast("The kit could not be removed"),
        }
        tables_changed();
        show_kits();
    }
    /// Import kits: signed `.pnk` kit files the user picked, verified offline against bundled root keys.
    pub fn import_kits(self: Pin<&mut Self>, urls: QList_QVariant) {
        let files: Vec<String> = urls
            .iter()
            .map(local_path)
            .filter(|p| !p.is_empty())
            .collect();
        if files.is_empty() {
            return;
        }
        let app = active_app();
        let feed = kits::PnkFeed::new(&app);
        let taken = files
            .iter()
            .filter(|f| feed.import(std::path::Path::new(f)).is_ok())
            .count();
        toast(&import_words(taken, files.len()));
        tables_changed();
        show_kits();
    }
}

/// The Peanuts Native version of the packer kit the builder follows now (the floor's when nothing newer was followed).
fn followed_app() -> Option<String> {
    let f = base::read_json::<kits::Follow>(&kits::Packer::default().dir.join("followed.json"))
        .and_then(Result::ok)?;
    // a builder update can bring a newer one than the last that was followed
    Some(f.kit.peanuts).filter(|p| base::version_key(p) > base::version_key(&release().0))
}

/// Tools' row for a packer that is not on this PC. A release fetches its packer kit (`kit_size`) before the first build, so that
/// is no fault; a copy without release.json (run from source) is missing its packer.
fn missing_packer(kit_size: Option<u64>) -> Value {
    let Some(size) = kit_size else {
        return serde_json::json!({ "name": "Packer", "ok": false, "detail": "scripts/packer_env.py is missing" });
    };
    let detail = format!(
        "Not on this PC yet. It is fetched before the first build ({})",
        crate::prepare::size_words(size)
    );
    serde_json::json!({ "name": "Packer", "ok": false, "later": true, "detail": detail })
}

/// Import kits' toast.
pub fn import_words(taken: usize, picked: usize) -> String {
    match (taken, picked) {
        (n, m) if n == m && n == 1 => "Kit imported".into(),
        (n, m) if n == m => format!("{n} kits imported"),
        (0, _) => "No picked file is a valid signed .pnk kit.".into(),
        (n, m) => format!("{n} of {m} kits imported. The others are not valid signed .pnk kits."),
    }
}

// ---- Games ----

/// The Games page's rows from a verified `peanuts-kits` `.pnk` feed snapshot.
pub fn feed_game_rows(
    entries: &[kits::FeedEntry],
    versions_for: impl Fn(&str) -> String,
) -> Vec<Value> {
    let mut rows: Vec<(String, Value)> = entries
        .iter()
        .filter(|e| !e.title_id.eq_ignore_ascii_case("fixes"))
        .map(|e| {
            let versions = {
                let v = versions_for(&e.title_id);
                if v.is_empty() {
                    format!("Kit {}", e.kit_version)
                } else {
                    v
                }
            };
            let badge = if !e.compatible {
                e.min_app_version
                    .as_deref()
                    .map(|v| format!("Needs {v}"))
                    .unwrap_or_else(|| "Needs newer app".into())
            } else if e.has_update {
                e.impact.badge_label().to_string()
            } else {
                String::new()
            };
            (
                e.name.to_lowercase(),
                serde_json::json!({
                    "app": e.title_id,
                    "name": e.name,
                    "versions": versions,
                    "kitVersion": e.kit_version,
                    "kit": crate::prepare::size_words(e.size),
                    "here": e.installed && !e.has_update,
                    "installed": e.installed,
                    "hasUpdate": e.has_update,
                    "compatible": e.compatible,
                    "badge": badge,
                    "installedVersion": e.installed_version.clone().unwrap_or_default(),
                }),
            )
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().map(|(_, v)| v).collect()
}

/// Fallback Games page rows from local packer tables when no `.pnk` feed snapshot is cached yet.
pub fn game_rows(games: &[build::game::ProfileGame]) -> Vec<Value> {
    games
        .iter()
        .map(|g| {
            serde_json::json!({
                "app": g.app,
                "name": g.name,
                "versions": g.versions,
                "kitVersion": "",
                "kit": "",
                "here": false,
                "installed": false,
                "hasUpdate": false,
                "compatible": true,
                "badge": "",
                "installedVersion": "",
            })
        })
        .collect()
}

/// The Games page list, read on a thread: prefers the verified `peanuts-kits` `.pnk` feed snapshot,
/// falls back to the local packer's game folders in source builds, or sets `missing` in a release without a feed.
fn load_profiles() {
    let (Some(packer), Some(qt)) = (with(|s| s.builder.packer.clone()), qt()) else {
        return;
    };
    let is_release = release().1.is_some();
    let app = active_app();
    std::thread::spawn(move || {
        let feed = kits::PnkFeed::new(&app);
        let (sha, rows, missing) = if let Some(snap) = feed.cached_snapshot() {
            let repo = packer.repo.clone();
            let rows = feed_game_rows(&snap.entries, |id| {
                let builds = entry_builds(&feed, id, Some(&repo));
                builds.values().cloned().collect::<Vec<_>>().join(", ")
            });
            let sha = format!("peanuts-kits ({})", feed_date(&snap.generated_at));
            (sha, rows, false)
        } else if is_release {
            (String::new(), Vec::new(), true)
        } else {
            let games = packer.list_games();
            (packer.profile_sha(), game_rows(&games), false)
        };
        let _ = qt.queue(move |_| {
            if let Some(mut b) = backend() {
                let mut profiles = from_qmap(&b.profiles().clone());
                profiles.insert("sha".into(), Value::String(sha));
                profiles.insert("games".into(), Value::Array(rows));
                profiles.insert("missing".into(), Value::Bool(missing));
                b.as_mut().set_profiles(qmap(&profiles));
            }
        });
    });
}

// ---- Tools › Storage ----

/// Where the builder keeps what it makes, for the count.
fn places(s: &State) -> build::storage::Places {
    build::storage::Places {
        output: s.settings.output.clone(),
        data: base::data_dir(),
        builder: s.builder.packer.repo.clone(),
        temp: std::env::temp_dir(),
        keep: vec![s.builder.covers.to_string_lossy().into_owned()],
        names: s
            .builder
            .library
            .records
            .iter()
            .map(|r| {
                (
                    build::library::text(r, "app").to_string(),
                    build::library::text(r, "name").to_string(),
                )
            })
            .collect(),
    }
}

fn row(r: &build::storage::Row) -> Value {
    serde_json::json!({
        "kind": r.kind, "label": r.label, "path": r.path, "paths": r.paths, "size": r.size, "sizeText": r.size_text,
        "app": r.app, "name": r.name, "deletable": r.deletable,
    })
}

/// The section's summary, in 1.2's map.
fn storage_summary(got: &build::storage::Scan) -> Map<String, Value> {
    let s = build::storage::summarise(got);
    let games: Vec<Value> = s
        .games
        .iter()
        .map(|g| {
            let picture = if g.picture.is_empty() { String::new() } else { format!("image://cover/{}", g.app) };
            serde_json::json!({ "app": g.app, "name": g.name, "lines": g.rows.iter().map(row).collect::<Vec<_>>(), "size": g.size, "sizeText": g.size_text, "picture": picture })
        })
        .collect();
    let groups: Vec<Value> = s.groups.iter().map(|(title, rows)| serde_json::json!({ "title": title, "lines": rows.iter().map(row).collect::<Vec<_>>() })).collect();
    match serde_json::json!({
        "total": s.total, "empty": s.empty, "games": games, "groups": groups, "free": s.free, "freeText": s.free_text,
        "freeCachesText": s.free_caches_text, "caches": s.caches,
    }) {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn show_storage() {
    let Some((state, summary, progress, result, blocked)) = with(|s| {
        let c = &s.storage;
        (
            c.state.clone(),
            c.summary.clone(),
            c.progress.clone(),
            c.result.clone(),
            s.builder.building(),
        )
    }) else {
        return;
    };
    if let Some(mut st) = object!(storage) {
        st.as_mut().set_state(qs(&state));
        st.as_mut().set_summary(qmap(&summary));
        st.as_mut().set_progress(qmap(&progress));
        st.as_mut().set_result(qmap(&result));
        st.as_mut().set_blocked(blocked);
        st.changed();
    }
}

fn count_storage() {
    let Some(places) = with(|s| {
        if matches!(s.storage.state.as_str(), "counting" | "deleting") {
            return None;
        }
        s.storage.state = "counting".into();
        Some(places(s))
    })
    .flatten() else {
        return;
    };
    show_storage();
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let got = build::storage::scan(&places);
        let _ = qt.queue(move |_| {
            with(|s| {
                s.storage.state = "done".into();
                s.storage.summary = storage_summary(&got);
                s.storage.lines = got.lines;
                s.storage.pictures = got.pictures;
            });
            show_storage();
        });
    });
}

// ---- Bring it up to date ----

fn show_plan() {
    let sheet = with(|s| s.plan.sheet.clone()).unwrap_or_default();
    if let Some(mut q) = object!(up_next) {
        q.as_mut().set_plan_sheet(qmap(&sheet));
        q.plan_changed();
    }
}

/// The plan of these devices: made on a thread, then the sheet shows it (or, made by itself, it starts).
fn make_plan(serials: Vec<String>, auto: bool) {
    let data = base::data_dir();
    let Some(found) = with(|s| {
        let h = &s.devices.hub;
        serials
            .iter()
            .filter_map(|serial| {
                let record = h.record(serial)?;
                let findings = h
                    .extra
                    .get(serial)
                    .and_then(|x| x.findings.clone())
                    .or_else(|| record.get("inventory").and_then(Value::as_object).cloned());
                crate::tasks::plan_device(
                    &data,
                    serial,
                    record,
                    findings.as_ref(),
                    !h.transport(serial).is_empty(),
                )
            })
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    if found.is_empty() {
        if !auto {
            toast("Plug the device in once so the PC can see what it needs");
        }
        return;
    }
    let open = with(|s| {
        s.plan
            .sheet
            .get("busy")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || (auto && !s.plan.sheet.is_empty())
    })
    .unwrap_or(true);
    if open {
        return; // one plan at a time; the sheet that is open stays
    }
    let title = if found.len() == 1 {
        format!("Bring the {} up to date", found[0].name)
    } else {
        "Bring all devices up to date".into()
    };
    let sheet = serde_json::json!({ "busy": true, "auto": auto, "title": title, "lines": [], "notes": [], "top": "Looking at what is needed" });
    let Some((library, watched, repo, peanuts)) = with(|s| {
        s.plan.sheet = sheet.as_object().cloned().unwrap_or_default();
        (
            s.builder.library.records.clone(),
            s.builder.watched.records(),
            s.builder.packer.repo.clone(),
            s.builder.peanuts.clone(),
        )
    }) else {
        return;
    };
    show_plan();
    let Some(qt) = qt() else { return };
    std::thread::spawn(move || {
        let records = crate::tasks::judged(&library, &watched, &repo, &peanuts);
        let plan = devices::tasks::plan(&found, &records);
        let _ = qt.queue(move |_| {
            let start = with(|s| {
                if !s
                    .plan
                    .sheet
                    .get("busy")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    return false; // closed meanwhile
                }
                let mut sheet = serde_json::to_value(&plan)
                    .ok()
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                sheet.insert("busy".into(), Value::Bool(false));
                sheet.insert("auto".into(), Value::Bool(auto));
                sheet.insert("title".into(), Value::String(title));
                sheet.insert("top".into(), Value::String(devices::tasks::summary(&plan)));
                s.plan.sheet = sheet;
                s.plan.records = records
                    .into_iter()
                    .filter_map(|r| Some((r.get("id")?.as_str()?.to_string(), r)))
                    .collect();
                s.plan.plan = Some(plan);
                auto
            })
            .unwrap_or(false);
            show_plan();
            if start {
                start_plan();
            }
        });
    });
}

/// Start: the ticked lines become tasks on the list, and the list runs.
fn start_plan() {
    let taken = with(|s| {
        s.plan.sheet.clear();
        s.plan
            .plan
            .take()
            .map(|p| (p, std::mem::take(&mut s.plan.records)))
    })
    .flatten();
    if let Some((plan, records)) = taken {
        run_plan(&plan, &records);
    }
    show_plan();
    show_pages();
}

/// A plan's ticked lines become tasks on the list, and the list runs (build_queue.run_plan).
fn run_plan(
    plan: &devices::tasks::Plan,
    records: &std::collections::HashMap<String, Map<String, Value>>,
) -> Vec<String> {
    let ids = with(|s| {
        let made = crate::tasks::plan_entries(plan, records, &s.builder.options);
        if made.is_empty() {
            return Vec::new();
        }
        let ids: Vec<String> = made.into_iter().map(|e| s.builder.queue.push(e)).collect();
        s.builder.queue.save();
        // the Build page's own game stays where it is; a build that runs on its own is waited for
        if s.builder.queue.running {
            s.builder.pump();
        }
        ids
    })
    .unwrap_or_default();
    // an idle list starts once, after the kit-download question when it needs one
    if !ids.is_empty() && with(|s| !s.builder.queue.running).unwrap_or(false) {
        let games = with(|s| waiting_games(&s.builder)).unwrap_or_default();
        ask_kits(games, AfterKits::List);
    }
    ids
}

/// The Build page, the Tasks list, the log, the Library tab and the watched folders, as the builder has them now.
pub fn show_pages() {
    struct Shown {
        state: String,
        busy: String,
        game: Map<String, Value>,
        progress: Map<String, Value>,
        problem: Map<String, Value>,
        result: Map<String, Value>,
        more: Map<String, Value>,
        options: Map<String, Value>,
        entries: Vec<Value>,
        waiting: i32,
        finished: i32,
        running: bool,
        restored: i32,
        summary: Map<String, Value>,
        building: String,
        lines: Vec<(String, String)>,
        packs: Vec<Value>,
    }
    let Some(got) = with(|s| {
        let b = &s.builder;
        if b.game.picture_file.is_some() && s.cover_number == 0 {
            s.cover_number = 1;
        }
        let shelf = s.cover_number;
        Shown {
            state: b.state.into(),
            busy: b.busy.into(),
            game: crate::pages::game(b, s.cover_number),
            progress: crate::pages::progress(b, std::time::Instant::now()),
            problem: crate::pages::problem(b),
            result: crate::pages::result(b),
            more: crate::pages::more(b),
            options: crate::pages::options(b),
            entries: b.queue.entries.iter().map(crate::pages::entry).collect(),
            waiting: b.queue.waiting() as i32,
            finished: b.queue.entries.iter().filter(|e| e.finished()).count() as i32,
            running: b.queue.running,
            restored: b.queue.restored as i32,
            summary: crate::pages::summary(b),
            building: if b.state == "building" {
                b.queue.current.clone()
            } else {
                String::new()
            },
            lines: b
                .log
                .lines
                .iter()
                .map(|l| (l.clone(), build::build::Log::tone(l).to_string()))
                .collect(),
            packs: b
                .library
                .rows()
                .iter()
                .map(|r| crate::pages::pack(r, shelf))
                .collect(),
        }
    }) else {
        return;
    };
    if let Some(mut b) = backend() {
        if b.state().to_string() != got.state {
            b.as_mut().set_state(qs(&got.state));
        }
        if b.busy().to_string() != got.busy {
            b.as_mut().set_busy(qs(&got.busy));
        }
        b.as_mut().set_game(qmap(&got.game));
        b.as_mut().set_progress(qmap(&got.progress));
        b.as_mut().set_problem(qmap(&got.problem));
        b.as_mut().set_result(qmap(&got.result));
        b.as_mut().set_more(qmap(&got.more));
        b.as_mut().set_options(qmap(&got.options));
    }
    if let Some(mut q) = object!(up_next) {
        q.as_mut().set_waiting(got.waiting);
        q.as_mut().set_finished_count(got.finished);
        q.as_mut().set_is_running(got.running);
        q.as_mut().set_restored_count(got.restored);
        q.as_mut().set_summary_card(qmap(&got.summary));
        q.as_mut().set_building(qs(&got.building));
        q.changed();
    }
    if let Some(mut e) = object!(entries)
        && e.entries != got.entries
    {
        let same_rows = e.entries.len() == got.entries.len()
            && e.entries
                .iter()
                .zip(&got.entries)
                .all(|(a, b)| a.get("id") == b.get("id"));
        if same_rows {
            let changed_rows: Vec<i32> = e
                .entries
                .iter()
                .zip(&got.entries)
                .enumerate()
                .filter_map(|(i, (a, b))| (a != b).then_some(i as i32))
                .collect();
            e.as_mut().rust_mut().entries = got.entries;
            let parent = QModelIndex::default();
            let mut roles = QList::<i32>::default();
            roles.append(USER_ROLE + 1);
            for row in changed_rows {
                // SAFETY: row is in range of entries and parent is invalid (flat list model)
                let idx = unsafe { e.index(row, 0, &parent) };
                unsafe { e.as_mut().data_changed(&idx, &idx, &roles) };
            }
        } else {
            // SAFETY: the reset brackets the change of the rows, as Qt's models want
            unsafe { e.as_mut().begin_reset_model() };
            e.as_mut().rust_mut().entries = got.entries;
            unsafe { e.as_mut().end_reset_model() };
            let n = e.entries.len() as i32;
            e.as_mut().set_count(n);
        }
    }
    if let Some(mut l) = object!(log)
        && l.lines != got.lines
    {
        // SAFETY: as above
        unsafe { l.as_mut().begin_reset_model() };
        l.as_mut().rust_mut().lines = got.lines;
        unsafe { l.as_mut().end_reset_model() };
        let n = l.lines.len() as i32;
        l.as_mut().set_count(n);
    }
    if let Some(mut lib) = object!(library) {
        lib.as_mut().set_packs(qlist(&got.packs));
    }
    show_watched();
    show_storage();
    pc_link_moved();
    setup_tasks_changed();
    let now = got.state == "building" || got.running;
    let flipped =
        with(|s| s.busy.swap(now, std::sync::atomic::Ordering::SeqCst) != now).unwrap_or(false);
    if flipped {
        with_updates(|u| u.builds_changed());
        // a build may have fetched the packer or a kit
        show_kits();
        // and made a pack a device can be offered
        let linked: Vec<String> =
            with(|s| s.pclink.links.keys().cloned().collect()).unwrap_or_default();
        for serial in linked {
            pc_offers(serial);
        }
    }
}

// ---- The devices ----

fn qt() -> Option<cxx_qt::CxxQtThread<Backend>> {
    backend().map(|b| b.qt_thread())
}

/// The whole list of connections, after every change: probes for the ones that came.
pub fn hub_seen(found: Vec<devices::adb::Connection>, gone: bool) {
    let Some((probes, adb)) = with(|s| (s.devices.hub.seen(&found, gone), s.devices.adb.clone()))
    else {
        return;
    };
    if let Some(qt) = qt() {
        for (transport, wanted) in probes {
            crate::hub::probe(qt.clone(), adb.clone(), transport, wanted);
        }
    }
    after_hub();
}

pub fn hub_probed(
    transport: String,
    wanted: String,
    got: devices::Result<devices::devices::Probe>,
) {
    with(|s| s.devices.hub.probed(&transport, &wanted, got));
    after_hub();
}

/// What the PC knows now, for a read of a device on a thread.
fn context(s: &State) -> devices::inventory::Context {
    let b = &s.builder;
    let packer = b.packer.clone();
    devices::inventory::Context {
        peanuts: b.peanuts.clone(),
        packer: packer.profile_sha(),
        chain: devices::inventory::chain(&packer.repo),
        repo: packer.repo.clone(),
        records: b
            .library
            .records
            .iter()
            .filter_map(|r| serde_json::to_value(r).ok()?.as_object().cloned())
            .collect(),
        downloaded: b.watched.versions().into_iter().collect(),
        phone_only: Arc::new(move |app: &str| packer.phone_only_reason(app)),
    }
}

fn read_device(look: devices::inventory::Look) {
    let Some((adb, ctx)) = with(|s| (s.devices.adb.clone(), context(s))) else {
        return;
    };
    if let Some(qt) = qt() {
        crate::hub::read(qt, adb, base::data_dir(), look, ctx);
    }
}

pub fn inventory_read(
    look: devices::inventory::Look,
    got: devices::Result<(devices::inventory::Inventory, devices::inventory::Findings)>,
) {
    let serial = look.serial.clone();
    let linked = with(|s| {
        let d = &mut s.devices;
        d.watch.read_done(&mut d.hub, &look, got);
        s.pclink.links.contains_key(&serial)
    })
    .unwrap_or(false);
    after_hub();
    // what the device has now: a copied game is offered no more, an update the PC has is offered
    if linked {
        pc_offers(serial);
    }
}

pub fn app_opened(serial: String, got: devices::Result<Map<String, Value>>) {
    with(|s| s.devices.hub.opened(&serial, got));
    after_hub();
}

pub fn device_paired(got: devices::Result<String>) {
    with(|s| s.devices.hub.paired(got));
    after_hub();
}

pub fn cleaned(job: devices::inventory::CleanUp, got: devices::Result<Vec<String>>) {
    let again = with(|s| {
        let d = &mut s.devices;
        d.watch.cleaned(&mut d.hub, &job, got)
    })
    .flatten();
    if let Some(look) = again {
        read_device(look);
    }
    after_hub();
}

/// Acts on what the hub said, then shows the Devices tab and the panel again.
fn after_hub() {
    let events = with(|s| crate::hub::events(&mut s.devices.hub)).unwrap_or_default();
    for e in events {
        match e {
            devices::devices::HubEvent::DeviceReady {
                serial,
                transport,
                package,
            } => {
                let look = with(|s| s.devices.watch.look(&serial, &transport, &package)).flatten();
                if let Some(look) = look {
                    read_device(look);
                }
                if let Some(h) = object!(hub) {
                    h.device_ready(qs(&serial), qs(&transport), qs(&package));
                }
            }
            devices::devices::HubEvent::Settled {
                serial,
                transport,
                package,
            } => {
                if let Some(h) = object!(hub) {
                    h.settled(qs(&serial), qs(&transport), qs(&package));
                }
            }
            devices::devices::HubEvent::Found(serial) => {
                if with(|s| s.plan.auto.remove(&serial)).unwrap_or(false) {
                    make_plan(vec![serial.clone()], true);
                }
                let job = with(|s| {
                    let carry = s.settings.continue_saves != "off";
                    s.saves.found(&s.devices.hub, &serial, carry)
                })
                .flatten();
                if let Some(job) = job {
                    back_up(job);
                }
                if let Some(h) = object!(hub) {
                    h.found(qs(&serial));
                }
            }
            devices::devices::HubEvent::Arrived => {
                if let Some(h) = object!(hub) {
                    h.arrived();
                }
            }
            devices::devices::HubEvent::Paired(ok) => {
                if let Some(h) = object!(hub) {
                    h.paired(ok);
                }
            }
            devices::devices::HubEvent::Toast(words) => toast(&words),
            devices::devices::HubEvent::Log(line) => {
                with(|s| s.builder.log.add(&line, ""));
            }
            devices::devices::HubEvent::Changed => {}
        }
    }
    if update_links() {
        with(|s| s.builder.pump());
        show_pages();
    }
    show_hub();
    setup_go();
}

/// The Devices tab's cards, the panel, and `backend.devices` for the phone pickers.
fn show_hub() {
    let Some((cards, panel, busy, phones)) = with(|s| {
        let h = &s.devices.hub;
        (
            serde_json::to_value(h.cards()).unwrap_or_default(),
            serde_json::to_value(h.panel()).unwrap_or_default(),
            h.busy().to_string(),
            crate::hub::phones(h),
        )
    }) else {
        return;
    };
    if let Some(mut h) = object!(hub) {
        h.as_mut().set_cards(qlist(
            cards.as_array().map(Vec::as_slice).unwrap_or_default(),
        ));
        h.as_mut().set_panel(obj(panel));
        h.as_mut().set_busy(qs(&busy));
    }
    if let Some(mut b) = backend() {
        b.as_mut().set_devices(qmap(&phones));
    }
}

// ---- Saves ----

/// A backup of a device that settled, on a thread.
fn back_up(job: devices::saves::BackupJob) {
    let (Some(adb), Some(qt)) = (with(|s| s.devices.adb.clone()), qt()) else {
        return;
    };
    std::thread::spawn(move || {
        let got = devices::saves::backup_settled(&adb, &base::data_dir(), &job);
        let _ = qt.queue(move |_| backed_up(job, got));
    });
}

fn backed_up(job: devices::saves::BackupJob, got: devices::Result<devices::saves::Settled>) {
    let line = with(|s| s.saves.backed_up(&s.devices.hub, &job, got)).flatten();
    if let Some(line) = line {
        with(|s| s.builder.log.add(&line, ""));
    }
    show_saves();
}

/// `backend.saves`: Settings › Saves' line, busy, and the Continue question shown now.
fn show_saves() {
    let space = devices::saves::space(&base::data_dir());
    let mut summary = serde_json::to_value(&space)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    summary.insert(
        "words".into(),
        Value::String(devices::saves::summary_words(&space)),
    );
    let Some((busy, offer)) = with(|s| {
        (
            s.saves.busy.clone(),
            s.saves
                .offers
                .first()
                .and_then(|q| serde_json::to_value(q).ok()),
        )
    }) else {
        return;
    };
    if let Some(mut sv) = object!(saves) {
        sv.as_mut().set_summary(qmap(&summary));
        sv.as_mut().set_busy(qs(&busy));
        sv.as_mut().set_offer(obj(offer.unwrap_or(Value::Null)));
        sv.changed();
    }
}

fn save_put(serial: String, got: devices::Result<devices::saves::Put>) {
    let done = with(|s| s.saves.put_done(&s.devices.hub, &serial, &got));
    if let Some((words, ok)) = done {
        toast(&words);
        if ok {
            // its game's save time, and a backup of the save it has now
            let look = with(|s| {
                let d = &mut s.devices;
                d.watch.look_again(&d.hub, &serial)
            })
            .flatten();
            if let Some(look) = look {
                read_device(look);
            }
        }
    }
    show_saves();
}

// ---- Problem reports and the live log ----

/// A device's logs, fetched when it settled (a failed fetch is tried again when it next settles).
fn fetch_logs(serial: String, transport: String, package: String) {
    if !with(|s| s.reports.fetching.insert(serial.clone())).unwrap_or(false) {
        return;
    }
    let (Some(adb), Some(qt)) = (with(|s| s.devices.adb.clone()), qt()) else {
        return;
    };
    std::thread::spawn(move || {
        let _ = devices::reports::fetch(&adb, &base::data_dir(), &serial, &transport, &package);
        let _ = qt.queue(move |_| {
            with(|s| s.reports.fetching.remove(&serial));
            show_reports();
        });
    });
}

/// `backend.reports`: the stops of each device, the report made, the live log's state.
fn show_reports() {
    let data = base::data_dir();
    let Some((serials, report, live, paused)) = with(|s| {
        let serials: Vec<String> = s.devices.hub.records.keys().cloned().collect();
        let r = &s.reports;
        (
            serials,
            r.report.clone(),
            r.following.clone(),
            r.live.paused,
        )
    }) else {
        return;
    };
    let stops: Map<String, Value> = serials
        .iter()
        .map(|serial| {
            (
                serial.clone(),
                serde_json::to_value(devices::reports::stops(&data, serial)).unwrap_or_default(),
            )
        })
        .collect();
    if let Some(mut r) = object!(reports) {
        r.as_mut().set_stops(qmap(&stops));
        r.as_mut().set_report(qmap(&report));
        let state =
            serde_json::json!({ "serial": live, "paused": paused, "following": !live.is_empty() });
        r.as_mut().set_live_state(obj(state));
    }
}

/// Follows the watched device's logcat while Show the device's live log is on and it is connected; stops otherwise. Then takes in
/// what the logcat thread read.
fn take_live() {
    let watching = object!(reports)
        .map(|r| r.watching().to_string())
        .unwrap_or_default();
    let Some((want, transport, following)) = with(|s| {
        let want = if s.settings.live_log == "on" {
            watching.clone()
        } else {
            String::new()
        };
        let transport = if want.is_empty() {
            String::new()
        } else {
            s.devices.hub.transport(&want)
        };
        (want, transport, s.reports.following.clone())
    }) else {
        return;
    };
    let target = if transport.is_empty() {
        String::new()
    } else {
        want
    };
    if target != following {
        with(|s| {
            if let Some(stop) = s.reports.stop.take() {
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            s.reports.live.clear();
            s.reports.following = target.clone();
        });
        if !target.is_empty()
            && let Some((adb, incoming)) =
                with(|s| (s.devices.adb.clone(), s.reports.incoming.clone()))
        {
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            with(|s| s.reports.stop = Some(stop.clone()));
            std::thread::spawn(move || {
                devices::reports::follow_live(
                    &adb,
                    &transport,
                    || stop.load(std::sync::atomic::Ordering::SeqCst),
                    |line| {
                        if let Ok(mut lines) = incoming.lock() {
                            lines.push(line);
                        }
                    },
                );
            });
        }
        show_reports();
        show_live();
    }
    let came = with(|s| {
        s.reports
            .incoming
            .lock()
            .map(|mut l| std::mem::take(&mut *l))
            .unwrap_or_default()
    })
    .unwrap_or_default();
    if !came.is_empty() {
        with(|s| s.reports.live.add(came));
        show_live();
    }
}

/// The live log's lines, with their tones.
fn show_live() {
    let Some(lines) = with(|s| {
        s.reports
            .live
            .lines
            .iter()
            .map(|l| (l.clone(), devices::reports::tone(l).to_string()))
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    let Some(mut l) = object!(live) else { return };
    if l.lines != lines {
        // SAFETY: the reset brackets the change of the rows
        unsafe { l.as_mut().begin_reset_model() };
        l.as_mut().rust_mut().lines = lines;
        unsafe { l.as_mut().end_reset_model() };
        let n = l.lines.len() as i32;
        l.as_mut().set_count(n);
    }
}

/// Runs a change on the hub, then shows it again.
fn on_hub(f: impl FnOnce(&mut crate::hub::Devices)) {
    with(|s| f(&mut s.devices));
    after_hub();
}

/// Runs a change on the builder, then shows the pages again.
fn on_builder(f: impl FnOnce(&mut Builder)) {
    with(|s| f(&mut s.builder));
    show_pages();
}

/// Settings › Library › Watched folders, and the notice of game files that landed in one.
fn show_watched() {
    let Some((rows, notice)) = with(|s| {
        (
            s.builder.watched.folder_rows(),
            s.builder.watched.notice.clone(),
        )
    }) else {
        return;
    };
    let Some(mut w) = object!(watched) else {
        return;
    };
    let folders: Vec<Value> = rows
        .iter()
        .map(|r| serde_json::json!({ "path": r.path, "words": r.words }))
        .collect();
    w.as_mut().set_folders(qlist(&folders));
    w.as_mut().set_notice(obj(notice.map(|n| serde_json::json!({ "title": n.title, "detail": n.detail, "copy": n.copy, "count": n.count })).unwrap_or(Value::Null)));
    w.changed();
}

pub fn look_again(backend: Pin<&mut Backend>) {
    if let Some(s) = with(|s| s.settings.clone()) {
        show_look(backend, &s);
    }
}

pub fn cover_file(key: &QString) -> QString {
    let key = key.to_string();
    let file = with(|s| {
        let b = &s.builder;
        if let Some(id) = key.strip_prefix('q') {
            // a row of the Tasks list
            return b
                .queue
                .get(id)
                .map(|e| e.picture.clone())
                .unwrap_or_default();
        }
        if let Some(app) = key.strip_prefix("shelf:") {
            return b
                .library
                .covers()
                .join(format!("{app}.png"))
                .to_string_lossy()
                .into_owned();
        }
        if let Some(file) = s.storage.pictures.get(&key) {
            // a game of Tools › Storage
            return file.clone();
        }
        if key.chars().all(|c| c.is_ascii_digit()) {
            // the chosen game's picture
            return b.game.picture_file.clone().unwrap_or_default();
        }
        String::new()
    })
    .unwrap_or_default();
    qs(&file)
}

pub fn picture_pages() -> QStringList {
    let mut pages = QStringList::default();
    for page in ["build", "library", "devices", "games", "tools", "settings"] {
        pages.append(qs(page));
    }
    pages
}

// ---- Settings and the look ----

fn pref<'a>(s: &'a mut Settings, name: &str) -> Option<&'a mut String> {
    Some(match name {
        "theme" => &mut s.theme,
        "motion" => &mut s.motion,
        "keys" => &mut s.keys,
        "output" => &mut s.output,
        "jobs" => &mut s.jobs,
        "window" => &mut s.window,
        "onConnect" => &mut s.on_connect,
        "backupSaves" => &mut s.backup_saves,
        "continueSaves" => &mut s.continue_saves,
        "liveLog" => &mut s.live_log,
        _ => return None,
    })
}

/// Writes the window's settings over what the file holds now, so what others kept there meanwhile stays (the kit-download answer,
/// which `kits` writes).
fn save_settings(settings: &mut Settings, path: &std::path::Path) -> std::io::Result<()> {
    settings.file = Settings::load(path).file;
    settings.save(path)
}

/// The prod.keys in use: the chosen one while it is there, else `NX_KEYS` or `~/.switch/prod.keys` when that is there (as 1.2).
fn keys_file(saved: &str) -> String {
    if !saved.is_empty() && std::path::Path::new(saved).is_file() {
        return saved.into();
    }
    let found = std::env::var("NX_KEYS")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| base::home().join(".switch").join("prod.keys"));
    if found.is_file() {
        found.to_string_lossy().into_owned()
    } else {
        String::new()
    }
}

fn show_prefs(mut b: Pin<&mut Backend>) {
    let Some(mut s) = with(|s| s.settings.clone()) else {
        return;
    };
    if !["System", "Light", "Dark"].contains(&s.theme.as_str()) {
        s.theme = "System".into();
    }
    let mut map = Map::new();
    for name in PREFS {
        if let Some(v) = pref(&mut s, name) {
            map.insert(name.into(), Value::String(v.clone()));
        }
    }
    b.as_mut().set_prefs(qmap(&map));
    b.as_mut().set_keys_file(qs(&keys_file(&s.keys)));
    show_look(b, &s);
}

fn show_look(mut b: Pin<&mut Backend>, s: &Settings) {
    qobject::set_color_scheme(match s.theme.as_str() {
        "Light" => 1,
        "Dark" => 2,
        _ => 0,
    });
    let dark = match s.theme.as_str() {
        "Dark" => true,
        "Light" => false,
        _ => qobject::system_dark(),
    };
    let reduced = s.motion == "Reduced" || !qobject::system_animations();
    if *b.dark() != dark || *b.reduced() != reduced {
        b.as_mut().set_dark(dark);
        b.as_mut().set_reduced(reduced);
        b.look_changed();
    }
}

// ---- Backend ----

#[derive(Default)]
pub struct BackendRust {
    pub(crate) state: QString,
    pub(crate) game: QMap_QString_QVariant,
    pub(crate) problem: QMap_QString_QVariant,
    pub(crate) result: QMap_QString_QVariant,
    pub(crate) options: QMap_QString_QVariant,
    pub(crate) prefs: QMap_QString_QVariant,
    pub(crate) tools: QMap_QString_QVariant,
    pub(crate) profiles: QMap_QString_QVariant,
    pub(crate) devices: QMap_QString_QVariant,
    pub(crate) busy: QString,
    pub(crate) more: QMap_QString_QVariant,
    pub(crate) progress: QMap_QString_QVariant,
    pub(crate) dark: bool,
    pub(crate) reduced: bool,
    pub(crate) builder_version: QString,
    pub(crate) keys_file: QString,
    pub(crate) version: QString,
    pub(crate) kits_question: QString,
    pub(crate) app_menu: QString,
    pub(crate) log: *mut QObject,
    pub(crate) up_next: *mut QObject,
    pub(crate) library: *mut QObject,
    pub(crate) storage: *mut QObject,
    pub(crate) updates: *mut QObject,
    pub(crate) hub: *mut QObject,
    pub(crate) watch: *mut QObject,
    pub(crate) saves: *mut QObject,
    pub(crate) reports: *mut QObject,
    pub(crate) watched: *mut QObject,
    pub(crate) setup: *mut QObject,
    pub(crate) kits: *mut QObject,
}

impl qobject::Backend {
    pub fn set_pref(self: Pin<&mut Self>, name: QString, value: QVariant) {
        let name = name.to_string();
        let value = value
            .value::<QString>()
            .map(|v| v.to_string())
            .unwrap_or_default();
        let saved = with(|s| {
            if let Some(field) = pref(&mut s.settings, &name) {
                *field = value;
            }
            // as 1.2: the settings file keeps what else is in it; one that cannot be written is still used until the window closes
            let _ = save_settings(&mut s.settings, &s.settings_file);
            match name.as_str() {
                "keys" => s.builder.set_keys(&keys_file(&s.settings.keys)),
                "output" => s.builder.set_output(&s.settings.output),
                "jobs" => s.builder.jobs = s.settings.jobs.clone(),
                _ => {}
            }
        });
        if saved.is_some() {
            show_prefs(self);
        }
    }

    pub fn set_option(self: Pin<&mut Self>, name: QString, value: QVariant) {
        let name = name.to_string();
        on_builder(|b| {
            let mut o = b.options.clone();
            let on = value.value::<bool>().unwrap_or(false);
            let text = value
                .value::<QString>()
                .map(|v| v.to_string())
                .unwrap_or_default();
            match name.as_str() {
                "update" => o.update = text,
                "serial" => o.serial = text,
                "anyVersion" => o.any_version = on,
                "forceNup" => o.force_nup = on,
                "noShaders" => o.no_shaders = on,
                "dryRun" => o.dry_run = on,
                "push" => o.push = on,
                _ => return,
            }
            b.set_options(o);
        });
    }

    pub fn open(self: Pin<&mut Self>, link: QString) {
        let url = match link.to_string().as_str() {
            "releases" => RELEASES_URL,
            "kits" => KITS_URL,
            _ => PROJECT_URL,
        };
        qobject::open_url(&qs(url));
    }

    pub fn choose_keys(self: Pin<&mut Self>, url: QVariant) {
        let path = local_path(&url);
        if !path.is_empty() {
            self.set_pref(qs("keys"), QVariant::from(&qs(&path)));
        }
    }

    pub fn choose_output(self: Pin<&mut Self>, url: QVariant) {
        let path = local_path(&url);
        if !path.is_empty() {
            self.set_pref(qs("output"), QVariant::from(&qs(&path)));
        }
    }

    pub fn copy_log(self: Pin<&mut Self>) {
        let text = with(|s| s.builder.log.lines.join("\n")).unwrap_or_default();
        qobject::copy_text(&qs(&text));
        toast("Log copied");
    }
    pub fn add_files(self: Pin<&mut Self>, urls: QList_QVariant) {
        let paths: Vec<String> = urls
            .iter()
            .map(local_path)
            .filter(|p| !p.is_empty())
            .collect();
        on_builder(|b| b.add_files(paths));
    }
    pub fn add_more(self: Pin<&mut Self>, urls: QList_QVariant) {
        let paths: Vec<String> = urls
            .iter()
            .map(local_path)
            .filter(|p| !p.is_empty())
            .collect();
        on_builder(|b| b.add_more(paths));
    }
    pub fn add_found(self: Pin<&mut Self>) {
        on_builder(|b| b.add_found());
    }
    pub fn remove_file(self: Pin<&mut Self>, file: QString) {
        on_builder(|b| b.remove_file(&file.to_string()));
    }
    pub fn clear_game(self: Pin<&mut Self>) {
        on_builder(|b| b.clear_game());
        with(|s| s.cover_number += 1);
    }
    pub fn build(self: Pin<&mut Self>) {
        let app = with(|s| s.builder.game.app.clone()).unwrap_or_default();
        ask_kits(vec![app], AfterKits::Build);
    }
    pub fn stop(self: Pin<&mut Self>) {
        on_builder(|b| b.stop());
    }
    pub fn stop_now(self: Pin<&mut Self>) {
        with(|s| {
            s.library_copy_stop
                .store(true, std::sync::atomic::Ordering::SeqCst);
        });
        on_builder(|b| b.stop_now());
    }
    pub fn check_files(self: Pin<&mut Self>) {
        on_builder(|b| b.check_files());
    }
    pub fn export_to(self: Pin<&mut Self>, url: QVariant) {
        let target = local_path(&url);
        on_builder(|b| b.export_to(&target));
    }
    pub fn copy_to_phone(self: Pin<&mut Self>) {
        on_builder(|b| b.copy_to_phone());
    }
    pub fn open_output(self: Pin<&mut Self>) {
        if let Some(folder) = with(|s| s.builder.output_folder()).flatten() {
            qobject::open_url(&qs(&folder.to_string_lossy()));
        }
    }
    // the game profiles and the tools come with the packer kit (kits); the devices with pnb-devices in the next pull request
    /// Games › Update profiles: the game tables come as build kits, so this refreshes the kits (the newest packer of packers.json
    /// and its signed manifest, index and history), after the kit-download question when kit downloads are not allowed.
    pub fn update_profiles(mut self: Pin<&mut Self>) {
        if from_qmap(&self.profiles().clone())
            .get("state")
            .and_then(Value::as_str)
            == Some("updating")
        {
            return;
        }
        if kits::allowed(&base::settings_file()) != Some(true) {
            with(|s| s.after_kits = Some(AfterKits::Profiles));
            let packer = release().1.map(|k| k.size);
            self.as_mut().set_kits_question(qs(&kits_question(packer)));
            return;
        }
        refresh_kits();
    }
    /// Games › Get kit: the game's `.pnk` build kit, after the kit-download question when kit downloads are not allowed.
    pub fn get_kit(mut self: Pin<&mut Self>, title_id: QString) {
        let id = title_id.to_string();
        if kits::allowed(&base::settings_file()) != Some(true) {
            let app = active_app();
            let upper = id.to_uppercase();
            let size = kits::PnkFeed::new(&app)
                .cached_snapshot()
                .and_then(|s| s.entries.into_iter().find(|e| e.title_id == upper))
                .map(|e| e.size)
                .unwrap_or(0);
            with(|s| s.after_kits = Some(AfterKits::Kit(id)));
            self.as_mut()
                .set_kits_question(qs(&crate::prepare::question(None, size, 1)));
            return;
        }
        fetch_kit(id);
    }
    pub fn answer_kits(mut self: Pin<&mut Self>, allow: bool) {
        self.as_mut().set_kits_question(QString::default());
        let then = with(|s| s.after_kits.take()).flatten();
        if !allow {
            if matches!(then, Some(AfterKits::Build | AfterKits::List)) {
                // Not now: the build stops, with a line that says why
                on_builder(|b| {
                    b.problem = build::queue::Problem {
                        title: "The kits are not fetched".into(),
                        advice: "A build needs the packer and the game's build kit. Build again to allow kit downloads, or import kits in Settings › Kits.".into(),
                        keys: false,
                        stopped: false,
                    };
                    if matches!(b.state, "ready" | "done" | "failed") && !b.game.app.is_empty() {
                        b.state = "failed";
                    }
                });
                toast("Nothing was built: kit downloads are not allowed");
            }
            return;
        }
        if kits::set_allowed(&base::settings_file(), true).is_err() {
            toast("The answer could not be kept");
        }
        show_kits();
        if let Some(then) = then {
            go_on(then);
        }
    }
    pub fn choose_app_menu(self: Pin<&mut Self>, on: bool) {
        let Some(menu) = base::desktop::Menu::for_builder() else {
            return;
        };
        if base::desktop::set(&menu, &base::settings_file(), on).is_err() {
            toast(if on {
                "The app menu entry could not be written"
            } else {
                "The app menu entry could not be removed"
            });
        }
        show_app_menu(self, false);
    }
    /// Tools: the importer, the adb server, and the packer's own check of its Python, .NET and scripts (builder_app.checkTools).
    pub fn check_tools(mut self: Pin<&mut Self>) {
        if from_qmap(&self.tools().clone())
            .get("state")
            .and_then(Value::as_str)
            == Some("checking")
        {
            return;
        }
        self.as_mut()
            .set_tools(obj(serde_json::json!({ "state": "checking", "rows": [] })));
        let (Some(job), Some(qt)) = (
            with(|s| {
                (
                    s.builder.packer.clone(),
                    s.builder.importer.clone(),
                    s.builder.tools.clone(),
                    s.devices.adb.clone(),
                )
            }),
            qt(),
        ) else {
            return;
        };
        let kit_size = release().1.map(|k| k.size);
        std::thread::spawn(move || {
            let (packer, importer, tools, adb) = job;
            let server = adb.running();
            let importer = importer.and_then(|i| i.path().map(|p| p.to_path_buf()));
            let mut rows = vec![
                serde_json::json!({ "name": "Game importer", "ok": importer.is_some(), "detail": importer.map_or("missing".to_string(), |p| p.to_string_lossy().into_owned()) }),
                serde_json::json!({ "name": "Phone connection (adb)", "ok": server, "detail": if server {
                    format!("An adb server answers on port {}", adb.port())
                } else {
                    "No adb server answers. The builder starts its own when it looks for devices".to_string()
                } }),
            ];
            let script = base::upstream_file(
                &packer.repo,
                "scripts/packer_env.py",
                "scripts/bananative_env.py",
            );
            if !script.is_file() {
                rows.push(missing_packer(kit_size));
            } else {
                let env = build::build::tool_env(&packer, tools.as_deref(), std::env::vars());
                let mut cmd = std::process::Command::new(&packer.python);
                cmd.arg(&script)
                    .current_dir(&packer.repo)
                    .env_clear()
                    .envs(env);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
                }
                match cmd.output() {
                    Ok(out) => {
                        let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
                        rows.extend(build::game::parse_tool_check(&text).iter().filter_map(|r| serde_json::to_value(r).ok()));
                    }
                    Err(e) => rows.push(serde_json::json!({ "name": "Tool check", "ok": false, "detail": e.to_string() })),
                }
            }
            let _ = qt.queue(move |_| {
                if let Some(mut b) = backend() {
                    b.as_mut()
                        .set_tools(obj(serde_json::json!({ "state": "done", "rows": rows })));
                }
            });
        });
    }
}

// ---- The models ----

const USER_ROLE: i32 = 0x0100;

#[derive(Default)]
pub struct LogRust {
    pub(crate) count: i32,
    pub lines: Vec<(String, String)>,
}

#[derive(Default)]
pub struct LiveLinesRust {
    pub(crate) count: i32,
    pub lines: Vec<(String, String)>,
}

fn log_data(lines: &[(String, String)], index: &QModelIndex, role: i32) -> QVariant {
    match (lines.get(index.row() as usize), role - USER_ROLE) {
        (Some((line, _)), 1) => QVariant::from(&qs(line)),
        (Some((_, tone)), 2) => QVariant::from(&qs(tone)),
        _ => QVariant::default(),
    }
}

fn log_roles() -> QHash_i32_QByteArray {
    let mut roles = QHash_i32_QByteArray::default();
    roles.insert(USER_ROLE + 1, QByteArray::from("line"));
    roles.insert(USER_ROLE + 2, QByteArray::from("tone"));
    roles
}

impl Log {
    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.lines.len() as i32
    }
    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        log_data(&self.lines, index, role)
    }
    pub fn role_names(&self) -> QHash_i32_QByteArray {
        log_roles()
    }
}

impl LiveLines {
    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.lines.len() as i32
    }
    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        log_data(&self.lines, index, role)
    }
    pub fn role_names(&self) -> QHash_i32_QByteArray {
        log_roles()
    }
}

#[derive(Default)]
pub struct EntriesRust {
    pub(crate) count: i32,
    pub entries: Vec<Value>,
}

impl Entries {
    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.entries.len() as i32
    }
    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        match self.entries.get(index.row() as usize) {
            Some(e) if role == USER_ROLE + 1 => qv(e),
            _ => QVariant::default(),
        }
    }
    pub fn role_names(&self) -> QHash_i32_QByteArray {
        let mut roles = QHash_i32_QByteArray::default();
        roles.insert(USER_ROLE + 1, QByteArray::from("entry"));
        roles
    }
}

// ---- The objects backend holds; the pages that use them come in the next pull requests ----

#[derive(Default)]
pub struct BuildQueueRust {
    pub(crate) model: *mut QObject,
    pub(crate) waiting: i32,
    pub(crate) finished_count: i32,
    pub(crate) is_running: bool,
    pub(crate) restored_count: i32,
    pub(crate) summary_card: QMap_QString_QVariant,
    pub(crate) building: QString,
    pub(crate) plan_sheet: QMap_QString_QVariant,
}

impl BuildQueue {
    pub fn add_current(self: Pin<&mut Self>) {
        on_builder(|b| b.add_current());
    }
    pub fn move_up(self: Pin<&mut Self>, id: QString) {
        on_builder(|b| {
            b.queue.move_by(&id.to_string(), -1);
        });
    }
    pub fn move_down(self: Pin<&mut Self>, id: QString) {
        on_builder(|b| {
            b.queue.move_by(&id.to_string(), 1);
        });
    }
    pub fn remove(self: Pin<&mut Self>, id: QString) {
        on_builder(|b| {
            b.queue.remove(&id.to_string());
        });
    }
    pub fn clear_finished(self: Pin<&mut Self>) {
        on_builder(|b| b.queue.clear_finished());
    }
    pub fn clear_waiting(self: Pin<&mut Self>) {
        on_builder(|b| b.queue.clear_waiting());
    }
    pub fn dismiss_summary(self: Pin<&mut Self>) {
        on_builder(|b| b.queue.summary = None);
    }
    pub fn open_entry(self: Pin<&mut Self>, id: QString) {
        on_builder(|b| b.open_entry(&id.to_string()));
        with(|s| s.cover_number += 1);
    }
    pub fn add_to(self: Pin<&mut Self>, id: QString) {
        on_builder(|b| b.add_to(&id.to_string()));
    }
    pub fn start(self: Pin<&mut Self>) {
        let games = with(|s| waiting_games(&s.builder)).unwrap_or_default();
        ask_kits(games, AfterKits::List);
    }
    pub fn stop_all(self: Pin<&mut Self>) {
        on_builder(|b| b.stop_all());
    }
    /// Stop on a device row: it ends at its next block.
    pub fn stop_task(self: Pin<&mut Self>, id: QString) {
        with(|s| {
            if let Some(stop) = s
                .tasks
                .stops
                .lock()
                .ok()
                .and_then(|st| st.get(&id.to_string()).cloned())
            {
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        });
    }
    /// Bring it up to date, on one device or the ones the panel shows: the plan sheet opens once the plan is made.
    pub fn bring(self: Pin<&mut Self>, serials: QList_QVariant) {
        make_plan(serials.iter().map(local_path).collect(), false);
    }
    /// Bring all devices up to date: one plan for every known device, plugged in or not.
    pub fn bring_all(self: Pin<&mut Self>) {
        let all = with(|s| s.devices.hub.records.keys().cloned().collect()).unwrap_or_default();
        make_plan(all, false);
    }
    pub fn tick(self: Pin<&mut Self>, key: QString, on: bool) {
        let key = key.to_string();
        with(|s| {
            let Some(plan) = s.plan.plan.as_mut() else {
                return;
            };
            for line in plan.lines.iter_mut().filter(|l| l.key == key) {
                line.ticked = on && line.can;
            }
            if let Ok(Value::Array(lines)) = serde_json::to_value(&plan.lines) {
                s.plan.sheet.insert("lines".into(), Value::Array(lines));
            }
            s.plan
                .sheet
                .insert("top".into(), Value::String(devices::tasks::summary(plan)));
        });
        show_plan();
    }
    pub fn close_plan(self: Pin<&mut Self>) {
        with(|s| {
            s.plan.sheet.clear();
            s.plan.plan = None;
        });
        show_plan();
    }
    pub fn start_plan(self: Pin<&mut Self>) {
        start_plan();
    }
}

#[derive(Default)]
pub struct LibraryRust {
    pub(crate) busy: QString,
    pub(crate) moves: *mut QObject,
    pub(crate) copying: QMap_QString_QVariant,
    pub(crate) packs: QList_QVariant,
}

impl Library {
    /// The builder adds every pack it makes to the library itself.
    pub fn add(self: Pin<&mut Self>, _game: QMap_QString_QVariant) {}
    pub fn refresh(self: Pin<&mut Self>) {
        // sizes and states: a walk of the pack folders, as 1.2's thread did; it is short and runs when the tab opens
        on_builder(|b| {
            let (repo, peanuts) = (b.packer.repo.clone(), b.peanuts.clone());
            b.library.refresh(&repo, &peanuts);
        });
    }
    /// Copy to the phone: the pack and its game file to the phone picked (or the one connected), on a thread.
    pub fn copy_to_phone(mut self: Pin<&mut Self>, id: QString) {
        let job = with(|s| {
            let r = s.builder.library.record(&id.to_string())?;
            let (pack, game) = (r.pack.clone(), build::library::text(r, "game").to_string());
            s.library_copy_stop
                .store(false, std::sync::atomic::Ordering::SeqCst);
            Some((
                pack,
                game,
                s.builder.options.serial.clone(),
                s.devices.adb.clone(),
                s.library_copy_stop.clone(),
            ))
        })
        .flatten();
        let (Some((pack, game, serial, adb, stop)), Some(qt)) = (job, qt()) else {
            return;
        };
        if !self.busy().is_empty() {
            return;
        }
        self.as_mut().set_busy(qs("copy"));
        std::thread::spawn(move || {
            let qt2 = qt.clone();
            let progress = move |c: build::builder::Copying| {
                let _ = qt2.queue(move |_| {
                    if let Some(lib) = object!(library) {
                        lib.set_copying(obj(serde_json::json!({ "done": c.done, "total": c.total, "words": c.words })));
                    }
                });
            };
            let game = Some(std::path::PathBuf::from(&game))
                .filter(|g| !g.as_os_str().is_empty() && g.exists());
            let got = crate::hub::copy(
                &adb,
                &base::data_dir(),
                &serial,
                std::path::Path::new(&pack),
                game.as_deref(),
                devices::devices::bundled_adb(&base::app_root()).as_deref(),
                &progress,
                &|| stop.load(std::sync::atomic::Ordering::SeqCst),
            );
            let _ = qt.queue(move |_| {
                if let Some(mut lib) = object!(library) {
                    lib.as_mut().set_busy(QString::default());
                    lib.as_mut().set_copying(QMap_QString_QVariant::default());
                }
                use build::builder::CopyError;
                let (line, words) = match got {
                    Ok(c) => (
                        format!("Copied {} changed files ({}) in {:.0} s.", c.files, c.sent, c.took),
                        format!("Copied to the phone{}", if c.note.is_empty() { String::new() } else { format!(". {}", c.note) }),
                    ),
                    Err(CopyError::Transfer(e)) => (format!("[ERROR] {e}"), format!("The pack was not copied. {e}")),
                    Err(CopyError::Stopped(_)) => (
                        "Stopped copying to the phone.".into(),
                        "Stopped copying to the phone".into(),
                    ),
                    Err(CopyError::Other(e)) => {
                        (format!("[ERROR] {e}"), "The pack was not copied. Check the cable and that USB debugging is allowed".into())
                    }
                };
                with(|s| s.builder.log.add(&line, ""));
                toast(&words);
            });
        });
    }
    /// Stops an ongoing Library copy to the phone.
    pub fn stop_copy(self: Pin<&mut Self>) {
        with(|s| {
            s.library_copy_stop
                .store(true, std::sync::atomic::Ordering::SeqCst);
        });
    }
    pub fn export_to(mut self: Pin<&mut Self>, id: QString, url: QVariant) {
        let target = local_path(&url);
        let Some((pack, game)) = with(|s| {
            s.builder
                .library
                .record(&id.to_string())
                .map(|r| (r.pack.clone(), build::library::text(r, "game").to_string()))
        })
        .flatten() else {
            return;
        };
        if target.is_empty() {
            return;
        }
        let Some(qt) = backend().map(|b| b.qt_thread()) else {
            return;
        };
        self.as_mut().set_busy(qs("export"));
        // a pack is large: it is copied on a thread, and the window hears back on its own
        std::thread::spawn(move || {
            let ok = build::build::export_for_phone(
                &game,
                std::path::Path::new(&pack),
                std::path::Path::new(&target),
            )
            .is_ok();
            let _ = qt.queue(move |_| {
                if let Some(lib) = object!(library) {
                    lib.set_busy(QString::default());
                }
                toast(if ok {
                    "Exported"
                } else {
                    "The export did not finish"
                });
            });
        });
    }
    pub fn show_folder(self: Pin<&mut Self>, id: QString) {
        let pack = with(|s| {
            s.builder
                .library
                .record(&id.to_string())
                .map(|r| r.pack.clone())
        })
        .flatten();
        if let Some(pack) = pack {
            let folder = std::path::Path::new(&pack)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| pack.clone().into());
            qobject::open_url(&qs(&folder.to_string_lossy()));
        }
    }
    /// Build again: the files are read on the Build page, or the ones that are gone are given back.
    pub fn build_again(self: Pin<&mut Self>, id: QString) -> QList_QVariant {
        let got = with(|s| s.builder.library.build_again(&id.to_string()));
        match got {
            Some(Ok(inputs)) => {
                on_builder(|b| {
                    b.clear_game();
                    b.add_files(inputs);
                });
                QList_QVariant::default()
            }
            Some(Err(gone)) => qlist(&gone.into_iter().map(Value::String).collect::<Vec<_>>()),
            None => QList_QVariant::default(),
        }
    }
    pub fn remove(self: Pin<&mut Self>, id: QString, delete_pack: bool) {
        let got = with(|s| s.builder.library.remove(&id.to_string(), delete_pack));
        if let Some(Err(e)) = got {
            toast(&e);
        }
        show_pages();
    }
}

#[derive(Default)]
pub struct MovesRust {
    pub(crate) state: QMap_QString_QVariant,
}

impl Moves {
    /// Move to the PC: the game files are pulled and checked on both sides, and only then the question whether they go from the
    /// device (1.2's order: serial, package, name, paths).
    pub fn start(
        mut self: Pin<&mut Self>,
        serial: QString,
        package: QString,
        name: QString,
        paths: QList_QVariant,
    ) {
        if from_qmap(&self.state().clone())
            .get("busy")
            .and_then(Value::as_str)
            .is_some_and(|b| !b.is_empty())
        {
            return;
        }
        let (serial, package, name) = (serial.to_string(), package.to_string(), name.to_string());
        let paths: Vec<String> = paths.iter().map(local_path).collect();
        let Some((adb, folder)) = with(|s| {
            let output = if s.settings.output.is_empty() {
                base::data_dir()
            } else {
                PathBuf::from(&s.settings.output)
            };
            (s.devices.adb.clone(), output.join("Moved from devices"))
        }) else {
            return;
        };
        let busy = serde_json::json!({ "busy": "move", "serial": serial, "package": package, "name": name });
        with(|s| s.moving = busy.as_object().cloned().unwrap_or_default());
        self.as_mut().set_state(obj(busy));
        self.as_mut().changed();
        let Some(qt) = qt() else { return };
        std::thread::spawn(move || {
            let shown = qt.clone();
            let mut on = move |p: &devices::transfers::Progress| {
                let words = devices::transfers::speed_words(p);
                let _ = shown.queue(move |_| {
                    set_move(|m| {
                        m.insert("words".into(), Value::String(words));
                    })
                });
            };
            let opts = devices::transfers::MoveOptions {
                progress: Some(&mut on),
                name: name.clone(),
                ..Default::default()
            };
            let got = devices::transfers::move_to_pc(&adb, &serial, &paths, &folder, opts);
            let _ = qt.queue(move |_| moved(serial, package, name, folder, got));
        });
    }
    pub fn answer(mut self: Pin<&mut Self>, remove: bool) {
        let state = with(|s| std::mem::take(&mut s.moving)).unwrap_or_default();
        self.as_mut().set_state(QMap_QString_QVariant::default());
        self.as_mut().changed();
        if !remove {
            return;
        }
        let s = |k: &str| {
            state
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let (serial, package, name) = (s("serial"), s("package"), s("name"));
        let items: Vec<devices::transfers::Confirmed> = state
            .get("moved")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|o| o.get("ok").and_then(Value::as_bool) == Some(true))
            .map(|o| devices::transfers::Confirmed {
                path: o
                    .get("device")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into(),
                size: o.get("size").and_then(Value::as_u64).unwrap_or(0),
                mtime: o.get("mtime").and_then(Value::as_u64).unwrap_or(0),
            })
            .collect();
        let (Some(adb), Some(qt)) = (with(|s| s.devices.adb.clone()), qt()) else {
            return;
        };
        std::thread::spawn(move || {
            let got = devices::transfers::remove(&adb, &serial, &package, &items, None);
            let _ = qt.queue(move |_| match got {
                Ok(gone) => toast(&format!("Removed {} game files from {name}", gone.len())),
                Err(e) => toast(&format!("Nothing was removed. {e}")),
            });
        });
    }
}

/// Changes what Move to the PC shows (`library.moves.state`); what it moved is kept on the Rust side only.
fn set_move(f: impl FnOnce(&mut Map<String, Value>)) {
    let Some(shown) = with(|s| {
        f(&mut s.moving);
        let mut shown = s.moving.clone();
        shown.remove("moved");
        shown
    }) else {
        return;
    };
    if let Some(mut m) = object!(moves) {
        m.as_mut().set_state(qmap(&shown));
        m.as_mut().changed();
    }
}

fn moved(
    serial: String,
    package: String,
    name: String,
    folder: PathBuf,
    got: devices::Result<Vec<devices::transfers::Moved>>,
) {
    let clear = || set_move(|m| m.clear());
    let got = match got {
        Ok(got) => got,
        Err(e) => {
            clear();
            toast(&format!("Nothing was moved. {e}"));
            return;
        }
    };
    if !got.iter().any(|o| o.ok) {
        clear();
        toast("The copies on the PC did not check out. The files stay on the device");
        return;
    }
    let failed: Vec<String> = got
        .iter()
        .filter(|o| !o.ok)
        .map(|o| {
            std::path::Path::new(&o.device)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect();
    let detail = format!(
        "{}The PC's copy is in {}.",
        if failed.is_empty() {
            String::new()
        } else {
            format!(
                "{} did not check out and stays on {name}. ",
                failed.join(", ")
            )
        },
        folder.display()
    );
    let question = devices::transfers::removal_question(&got, &name);
    let moved: Vec<Value> = got.iter().map(|o| serde_json::json!({ "device": o.device, "size": o.size, "mtime": o.mtime, "ok": o.ok })).collect();
    set_move(|m| {
        *m = serde_json::json!({
            "busy": "", "words": "", "serial": serial, "package": package, "name": name, "question": question, "detail": detail, "moved": moved,
        })
        .as_object()
        .cloned()
        .unwrap_or_default();
    });
}

#[derive(Default)]
pub struct StorageRust {
    pub(crate) state: QString,
    pub(crate) summary: QMap_QString_QVariant,
    pub(crate) progress: QMap_QString_QVariant,
    pub(crate) result: QMap_QString_QVariant,
    pub(crate) blocked: bool,
}

impl Storage {
    pub fn count(self: Pin<&mut Self>) {
        count_storage();
    }
    /// What Free would delete: its paths, size and how many places.
    pub fn plan(self: Pin<&mut Self>, caches: bool) -> QMap_QString_QVariant {
        let lines = with(|s| s.storage.lines.clone()).unwrap_or_default();
        let (paths, size) = build::storage::plan(&lines, caches);
        let n = paths.len();
        obj(
            serde_json::json!({ "paths": paths, "size": size, "sizeText": build::storage::gigabytes(size), "count": n }),
        )
    }
    /// Deletes for good, file by file, what a fresh count still allows; never while the builder works.
    pub fn remove(self: Pin<&mut Self>, paths: QList_QVariant) {
        let wanted: Vec<String> = paths
            .iter()
            .map(local_path)
            .filter(|p| !p.is_empty())
            .collect();
        let Some((places, stop)) = with(|s| {
            if s.storage.state == "deleting" || s.builder.building() || wanted.is_empty() {
                return None;
            }
            s.storage.state = "deleting".into();
            s.storage.result.clear();
            s.storage.progress = serde_json::json!({ "fraction": 0.0, "name": "" })
                .as_object()
                .cloned()
                .unwrap_or_default();
            s.storage
                .stop
                .store(false, std::sync::atomic::Ordering::SeqCst);
            Some((places(s), s.storage.stop.clone()))
        })
        .flatten() else {
            return;
        };
        show_storage();
        let Some(qt) = qt() else { return };
        std::thread::spawn(move || {
            // every path is checked again against the disk as it is now
            let fresh = build::storage::scan(&places).lines;
            let shown = qt.clone();
            let got = build::storage::delete(
                &wanted,
                &fresh,
                || stop.load(std::sync::atomic::Ordering::SeqCst),
                move |done, all, name| {
                    let (fraction, name) = (
                        if all > 0 {
                            done as f64 / all as f64
                        } else {
                            0.0
                        },
                        name.to_string(),
                    );
                    let _ = shown.queue(move |_| {
                        with(|s| {
                            if s.storage.state == "deleting" {
                                s.storage.progress =
                                    serde_json::json!({ "fraction": fraction, "name": name })
                                        .as_object()
                                        .cloned()
                                        .unwrap_or_default();
                            }
                        });
                        show_storage();
                    });
                },
            );
            let _ = qt.queue(move |_| {
                let names: Vec<String> = got
                    .skipped
                    .iter()
                    .map(|p| {
                        std::path::Path::new(p)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    })
                    .collect();
                with(|s| {
                    s.storage.result = serde_json::json!({
                        "freed": got.freed, "skipped": got.skipped, "stopped": got.stopped,
                        "freedText": build::storage::gigabytes(got.freed), "skippedNames": names,
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                    s.storage.state = String::new();
                });
                show_storage();
                count_storage();
            });
        });
    }
    pub fn stop(self: Pin<&mut Self>) {
        with(|s| {
            s.storage
                .stop
                .store(true, std::sync::atomic::Ordering::SeqCst)
        });
    }
}

/// Bound to `base::update` once the switch lands it; until then it says it has not looked.
pub struct UpdatesRust {
    pub(crate) state: QString,
    pub(crate) release: QMap_QString_QVariant,
    pub(crate) message: QString,
    pub(crate) on_start: bool,
    pub(crate) shown: bool,
    pub(crate) building: bool,
    pub(crate) progress: QMap_QString_QVariant,
    pub(crate) last: QString,
}

impl Default for UpdatesRust {
    fn default() -> Self {
        Self {
            state: QString::default(),
            release: QMap_QString_QVariant::default(),
            message: QString::default(),
            on_start: false,
            shown: false,
            building: false,
            progress: QMap_QString_QVariant::default(),
            last: qs("Not looked yet"),
        }
    }
}

impl Updates {
    pub fn check(self: Pin<&mut Self>) {
        with_updates(|u| u.check());
    }
    pub fn set_on_start(self: Pin<&mut Self>, on: bool) {
        with_updates(|u| u.set_on_start(on));
    }
    pub fn dismiss(self: Pin<&mut Self>) {
        with_updates(|u| u.dismiss());
    }
    pub fn whats_new(self: Pin<&mut Self>) {
        if let Some(url) = with(|s| s.updates.as_ref().map(|u| u.whats_new_url())).flatten() {
            qobject::open_url(&qs(&url));
        }
    }
    pub fn update(self: Pin<&mut Self>) {
        with_updates(|u| u.update());
    }
    pub fn cancel(self: Pin<&mut Self>) {
        with_updates(|u| u.cancel());
    }
}

/// The app menu entry of the Linux AppImage: the question, the Settings row, and at the start the entry kept at the AppImage's
/// place while the answer is yes.
fn show_app_menu(b: Pin<&mut Backend>, start: bool) {
    let menu = base::desktop::Menu::for_builder();
    let settings = base::settings_file();
    if start && let Some(m) = &menu {
        let _ = base::desktop::follow(m, &settings);
    }
    b.set_app_menu(qs(base::desktop::state(menu.as_ref(), &settings)));
}

/// The self-update (base::update), as rust-switch.md binds it: its hooks queue onto the Qt thread.
fn start_updates() {
    let Some(qt) = qt() else { return };
    let busy = with(|s| s.busy.clone()).unwrap_or_default();
    let (changed, leave) = (qt.clone(), qt);
    let hooks = base::update::Hooks {
        changed: Box::new(move || {
            let _ = changed.queue(|_| show_updates());
        }),
        leave: Box::new(move || {
            let _ = leave.queue(|_| {
                if let Some(u) = object!(updates) {
                    u.leave();
                }
            });
        }),
        busy: Box::new(move || busy.load(std::sync::atomic::Ordering::SeqCst)),
        ..base::update::Hooks::new()
    };
    let updates = base::update::Updates::for_builder(hooks);
    with(|s| s.updates = Some(updates.clone()));
    show_updates();
    // the tidying after an update, then a look at most once a day
    updates.startup();
}

fn with_updates(f: impl FnOnce(&base::update::Updates)) {
    // cloned out first: its hooks may call back into the window
    if let Some(u) = with(|s| s.updates.clone()).flatten() {
        f(&u);
    }
}

/// `backend.updates` as base::update has it now.
fn show_updates() {
    let Some(u) = with(|s| s.updates.clone()).flatten() else {
        return;
    };
    let Some(mut q) = object!(updates) else {
        return;
    };
    let release = u.release().map(|r| serde_json::json!({ "builder": r.builder, "peanuts": base::shown(&r.peanuts), "upstream": r.upstream, "files": r.files }));
    let (fraction, words) = u.progress();
    q.as_mut().set_state(qs(&u.state()));
    q.as_mut().set_release(obj(release.unwrap_or(Value::Null)));
    q.as_mut().set_message(qs(&u.message()));
    if q.on_start != u.on_start() {
        q.as_mut().rust_mut().on_start = u.on_start();
        q.as_mut().on_start_changed();
    }
    q.as_mut().set_shown(u.shown());
    q.as_mut().set_building(u.building());
    q.as_mut().set_progress(obj(
        serde_json::json!({ "fraction": fraction, "words": words }),
    ));
    q.as_mut().set_last(qs(&u.last()));
    q.changed();
}

#[derive(Default)]
pub struct HubRust {
    pub(crate) cards: QList_QVariant,
    pub(crate) panel: QMap_QString_QVariant,
    pub(crate) busy: QString,
}

impl Hub {
    pub fn set_findings(self: Pin<&mut Self>, serial: QString, findings: QMap_QString_QVariant) {
        let map = crate::window::from_qmap(&findings);
        on_hub(|d| d.hub.set_findings(&serial.to_string(), map));
    }
    pub fn close_panel(self: Pin<&mut Self>) {
        on_hub(|d| d.hub.close_panel());
    }
    pub fn rename(self: Pin<&mut Self>, serial: QString, name: QString) {
        on_hub(|d| d.hub.rename(&serial.to_string(), &name.to_string()));
    }
    pub fn forget(self: Pin<&mut Self>, serial: QString) {
        on_hub(|d| d.hub.forget(&serial.to_string()));
    }
    pub fn choose_app(self: Pin<&mut Self>, serial: QString, package: QString) {
        on_hub(|d| d.hub.choose_app(&serial.to_string(), &package.to_string()));
    }
    pub fn open_app(self: Pin<&mut Self>, serial: QString) {
        let serial = serial.to_string();
        let job = with(|s| {
            s.devices
                .hub
                .open_app(&serial)
                .map(|(t, p)| (t, p, s.devices.adb.clone()))
        })
        .flatten();
        if let (Some((transport, package, adb)), Some(qt)) = (job, qt()) {
            crate::hub::open_app(qt, adb, serial, transport, package);
        }
        after_hub();
    }
    /// 1.2's order: the six digits, then the address.
    pub fn pair(self: Pin<&mut Self>, code: QString, address: QString) {
        let job = with(|s| {
            s.devices
                .hub
                .pair(code.to_string().trim(), address.to_string().trim())
                .map(|c| (c, s.devices.adb.clone()))
        })
        .flatten();
        if let (Some((command, adb)), Some(qt)) = (job, qt()) {
            crate::hub::pair(qt, adb, command);
        }
        after_hub();
    }
}

#[derive(Default)]
pub struct WatchRust;

impl Watch {
    pub fn look(self: Pin<&mut Self>, serial: QString, transport: QString, package: QString) {
        let look = with(|s| {
            s.devices.watch.look(
                &serial.to_string(),
                &transport.to_string(),
                &package.to_string(),
            )
        })
        .flatten();
        if let Some(look) = look {
            read_device(look);
        }
    }
    pub fn look_again(self: Pin<&mut Self>, serial: QString) {
        let look = with(|s| {
            let d = &mut s.devices;
            d.watch.look_again(&d.hub, &serial.to_string())
        })
        .flatten();
        if let Some(look) = look {
            read_device(look);
        }
        after_hub();
    }
    pub fn clean_up(self: Pin<&mut Self>, serial: QString, shown: QList_QVariant) {
        let shown: Vec<Value> = shown.iter().map(from_qvariant).collect();
        let job = with(|s| {
            let d = &mut s.devices;
            d.watch
                .clean_up(&mut d.hub, &serial.to_string(), &shown)
                .map(|j| (j, d.adb.clone()))
        })
        .flatten();
        if let (Some((job, adb)), Some(qt)) = (job, qt()) {
            crate::hub::clean_up(qt, adb, job);
        }
        after_hub();
    }
}

#[derive(Default)]
pub struct SavesRust {
    pub(crate) summary: QMap_QString_QVariant,
    pub(crate) busy: QString,
    pub(crate) offer: QMap_QString_QVariant,
}

impl Saves {
    pub fn settled(self: Pin<&mut Self>, serial: QString, transport: QString, package: QString) {
        let job = with(|s| {
            let (on, carry) = (
                s.settings.backup_saves != "off",
                s.settings.continue_saves != "off",
            );
            s.saves.settled(
                &serial.to_string(),
                &transport.to_string(),
                &package.to_string(),
                on,
                carry,
            )
        })
        .flatten();
        if let Some(job) = job {
            back_up(job);
        }
    }
    /// The answer to the Continue question: the other device's save is put, or not offered there again until it changes.
    pub fn carry_on(self: Pin<&mut Self>, ident: QString) {
        match with(|s| s.saves.carry_on(&ident.to_string())).flatten() {
            Some(devices::saves::CarryOn::Put {
                serial,
                title_id,
                ident,
            }) => start_put(serial, title_id, ident),
            Some(devices::saves::CarryOn::No {
                device,
                title_id,
                theirs,
            }) => {
                devices::saves::see(&base::data_dir(), &device, &title_id, None, Some(&theirs));
            }
            None => {}
        }
        show_saves();
    }
    pub fn count(self: Pin<&mut Self>) {
        show_saves();
    }
    pub fn for_game(
        self: Pin<&mut Self>,
        serial: QString,
        title_id: QString,
    ) -> QMap_QString_QVariant {
        let got = with(|s| {
            s.saves.for_game(
                &base::data_dir(),
                &serial.to_string(),
                &title_id.to_string(),
            )
        });
        obj(got
            .and_then(|g| serde_json::to_value(g).ok())
            .unwrap_or(Value::Null))
    }
    /// The restore question for one of forGame's rows.
    pub fn ask(
        self: Pin<&mut Self>,
        serial: QString,
        title_id: QString,
        game: QString,
        ident: QString,
    ) -> QString {
        let (serial, tid) = (serial.to_string(), title_id.to_string().to_uppercase());
        let words = with(|s| {
            let device = s
                .devices
                .hub
                .record(&serial)
                .and_then(|r| r.get("name").and_then(Value::as_str))
                .unwrap_or("device")
                .to_string();
            let save = s
                .devices
                .watch
                .last
                .get(&serial)
                .and_then(|inv| inv.games.iter().find(|g| g.title_id == tid))
                .and_then(|g| g.save)
                .map(|(_, time)| time as f64);
            s.saves.ask_restore(
                &base::data_dir(),
                &device,
                &tid,
                &game.to_string(),
                &ident.to_string(),
                save,
            )
        });
        qs(&words.unwrap_or_default())
    }
    /// Put this save on the device, after its question.
    pub fn put(self: Pin<&mut Self>, serial: QString, title_id: QString, ident: QString) {
        start_put(serial.to_string(), title_id.to_string(), ident.to_string());
    }
}

/// A save put on a device, on a thread.
fn start_put(serial: String, title_id: String, ident: String) {
    let job = with(|s| {
        s.saves
            .put(&s.devices.hub, &serial)
            .map(|(t, p)| (t, p, s.devices.adb.clone()))
    })
    .flatten();
    show_saves();
    let (Some((transport, package, adb)), Some(qt)) = (job, qt()) else {
        return;
    };
    std::thread::spawn(move || {
        let got = devices::saves::put(
            &adb,
            &base::data_dir(),
            &transport,
            &package,
            &title_id,
            &ident,
        );
        let _ = qt.queue(move |_| save_put(serial, got));
    });
}

#[derive(Default)]
pub struct ReportsRust {
    pub(crate) stops: QMap_QString_QVariant,
    pub(crate) report: QMap_QString_QVariant,
    pub(crate) live: *mut QObject,
    pub(crate) live_state: QMap_QString_QVariant,
    pub(crate) watching: QString,
}

impl Reports {
    pub fn fetch(self: Pin<&mut Self>, serial: QString, transport: QString, package: QString) {
        fetch_logs(
            serial.to_string(),
            transport.to_string(),
            package.to_string(),
        );
    }
    /// A report of one run: made on a thread, then its folder opens.
    pub fn make(self: Pin<&mut Self>, serial: QString, run: QString) {
        let (serial, run) = (serial.to_string(), run.to_string());
        let data = base::data_dir();
        let runs = devices::reports::read_runs(&data, &serial);
        let Some(job) = with(|s| {
            let record = s.devices.hub.record(&serial)?.clone();
            runs.get(&run)?;
            let pc = vec![
                base::home().to_string_lossy().into_owned(),
                s.settings.output.clone(),
                data.to_string_lossy().into_owned(),
            ];
            Some((
                devices::reports::DeviceInfo::of(&record),
                pc,
                s.builder.packer.repo.clone(),
            ))
        })
        .flatten() else {
            return;
        };
        let Some(qt) = qt() else { return };
        std::thread::spawn(move || {
            let (device, pc, repo) = job;
            let tid = run.get(..16).unwrap_or(&run).to_uppercase();
            let version = runs
                .get(&run)
                .and_then(|r| r.get("version"))
                .and_then(Value::as_u64);
            let label = version
                .and_then(|v| {
                    devices::inventory::profile_builds(&repo, &tid)
                        .get(&v)
                        .cloned()
                })
                .unwrap_or_default();
            let got = devices::reports::make(&data, &serial, &run, &device, &pc, &label).map(|folder| {
                let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                files.sort();
                let files: Vec<Value> = files
                    .iter()
                    .map(|f| serde_json::json!({ "name": f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), "size": devices::reports::size_words(f.metadata().map(|m| m.len()).unwrap_or(0)) }))
                    .collect();
                let name = runs.get(&run).and_then(|r| r.get("name")).and_then(Value::as_str).unwrap_or_default().to_string();
                let text = std::fs::read_to_string(folder.join("report.md")).unwrap_or_default();
                serde_json::json!({ "folder": folder.to_string_lossy(), "name": name, "files": files, "text": text })
            });
            let _ = qt.queue(move |_| match got {
                Ok(Value::Object(report)) => {
                    let folder = report
                        .get("folder")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    with(|s| s.reports.report = report);
                    show_reports();
                    qobject::open_url(&qs(&folder));
                }
                Ok(_) => {}
                Err(e) => toast(&format!("The report was not made. {e}")),
            });
        });
    }
    /// report.md as it is now on disk, with what the user wrote in it.
    pub fn copy_text(self: Pin<&mut Self>) {
        let folder = with(|s| {
            s.reports
                .report
                .get("folder")
                .and_then(Value::as_str)
                .map(String::from)
        })
        .flatten();
        match folder
            .and_then(|f| std::fs::read_to_string(std::path::Path::new(&f).join("report.md")).ok())
        {
            Some(text) => {
                qobject::copy_text(&qs(&text));
                toast("Report copied. Nothing was posted");
            }
            None => toast("The report is gone from its folder"),
        }
    }
    pub fn open_folder(self: Pin<&mut Self>) {
        if let Some(folder) = with(|s| {
            s.reports
                .report
                .get("folder")
                .and_then(Value::as_str)
                .map(String::from)
        })
        .flatten()
        {
            qobject::open_url(&qs(&folder));
        }
    }
    pub fn close_report(self: Pin<&mut Self>) {
        with(|s| s.reports.report.clear());
        show_reports();
    }
    pub fn pause_live(self: Pin<&mut Self>, paused: bool) {
        with(|s| s.reports.live.pause(paused));
        show_reports();
        show_live();
    }
    pub fn clear_live(self: Pin<&mut Self>) {
        with(|s| s.reports.live.clear());
        show_live();
    }
    pub fn save_live(self: Pin<&mut Self>, url: QVariant) {
        let path = local_path(&url);
        if path.is_empty() {
            return;
        }
        let text = with(|s| s.reports.live.text()).unwrap_or_default();
        toast(if std::fs::write(&path, text).is_ok() {
            "Saved"
        } else {
            "The live log was not saved"
        });
    }
}

#[derive(Default)]
pub struct WatchedRust {
    pub(crate) notice: QMap_QString_QVariant,
    pub(crate) folders: QList_QVariant,
}

impl Watched {
    pub fn read(self: Pin<&mut Self>) {
        with(|s| s.builder.read_watched());
    }
    pub fn add_folder(self: Pin<&mut Self>, url: QVariant) {
        add_watched(&local_path(&url));
    }
    pub fn watch_downloads(self: Pin<&mut Self>) {
        add_watched(&qobject::downloads_folder().to_string());
    }
    pub fn remove_folder(self: Pin<&mut Self>, path: QString) {
        with(|s| s.builder.watched.remove_folder(&path.to_string(), &[]));
        show_watched();
    }
    /// Not now: these files are not offered again.
    pub fn dismiss(self: Pin<&mut Self>) {
        let devices = device_games();
        with(|s| s.builder.watched.dismiss(&devices));
        show_pages();
    }
    /// Build and copy: Bring it up to date for the devices that need the files; a game no device has is built.
    pub fn build_and_copy(self: Pin<&mut Self>) {
        let devices = device_games();
        let Some((bring, rest)) = with(|s| {
            if !s.builder.busy.is_empty() {
                return None;
            }
            let groups = s.builder.watched.groups.clone();
            let mut bring: Vec<String> = groups.iter().flat_map(|g| g.devices.clone()).collect();
            bring.sort();
            bring.dedup();
            Some((bring, groups.iter().any(|g| g.devices.is_empty())))
        })
        .flatten() else {
            toast("Wait until the export or the check is done");
            return;
        };
        // shortcut: the plan judges the watched update as one to build ("old"), which brings it to the devices that have the game;
        // 1.2 also lifted a game that looks ready on a device (offered); move that into make_plan if a device skips one
        if !bring.is_empty() {
            make_plan(bring, false);
        }
        if rest {
            on_builder(|b| b.build_watched(&devices));
        } else {
            with(|s| {
                s.builder.watched.take(&devices);
            });
            show_pages();
        }
    }
    /// Build: the new game files read on the Build page and built (watched.build).
    pub fn build(self: Pin<&mut Self>) {
        let devices = device_games();
        on_builder(|b| b.build_watched(&devices));
    }
}

/// What each device has, for the watched folders' notice: its games and their versions, from the hub's findings.
fn device_games() -> Vec<build::watched::DeviceGames> {
    with(|s| {
        let h = &s.devices.hub;
        h.records
            .iter()
            .filter_map(|(serial, record)| {
                let findings = h
                    .extra
                    .get(serial)
                    .and_then(|x| x.findings.clone())
                    .or_else(|| record.get("inventory").and_then(Value::as_object).cloned())?;
                let games = findings
                    .get("games")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|g| {
                        Some((
                            g.get("title_id")?.as_str()?.to_uppercase(),
                            g.get("version").and_then(Value::as_u64),
                        ))
                    })
                    .collect();
                let name = record
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(serial)
                    .to_string();
                Some(build::watched::DeviceGames {
                    serial: serial.clone(),
                    name,
                    games,
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// A folder to watch: it is read at once (watched.addFolder).
fn add_watched(path: &str) {
    let path = path.trim_end_matches(['\\', '/']);
    if with(|s| s.builder.watched.add_folder(path)).unwrap_or(false) {
        with(|s| s.builder.read_watched());
        show_watched();
    }
}

#[derive(Default)]
pub struct SetupRust {
    pub(crate) sheet: QMap_QString_QVariant,
    pub(crate) updating: QMap_QString_QVariant,
}

impl Setup {
    pub fn open(self: Pin<&mut Self>, serial: QString) {
        with(|s| {
            if let Some(sheet) = devices::setup::Sheet::open(&s.devices.hub, &serial.to_string()) {
                s.sheet_token += 1;
                SHEET_TOKEN.store(s.sheet_token, std::sync::atomic::Ordering::SeqCst);
                s.sheet = Some(sheet);
            }
        });
        setup_go();
    }
    pub fn close(self: Pin<&mut Self>) {
        with(|s| {
            s.sheet_token += 1;
            SHEET_TOKEN.store(s.sheet_token, std::sync::atomic::Ordering::SeqCst);
            s.sheet = None;
        });
        show_setup();
    }
    /// Try again, after a step said why it did not happen.
    pub fn retry(self: Pin<&mut Self>) {
        let Some((job, token, adb, entry)) = with(|s| {
            let job = s.sheet.as_mut()?.retry(&s.devices.hub)?;
            Some((job, s.sheet_token, s.devices.adb.clone(), s.apk.clone()))
        })
        .flatten() else {
            show_setup();
            return;
        };
        show_setup();
        run_sheet_job(job, token, adb, entry);
    }
    /// Step 4: a template ("Like my Thor") or "" to pick by hand.
    pub fn pick(self: Pin<&mut Self>, key: QString) {
        let picked = with(|s| {
            let sh = s.sheet.as_mut().filter(|sh| sh.step == 4)?;
            sh.template = key.to_string();
            Some(())
        })
        .flatten();
        if picked.is_some() {
            setup_plan();
        }
    }
    pub fn tick(self: Pin<&mut Self>, key: QString, on: bool) {
        with(|s| {
            if let Some(sh) = s.sheet.as_mut() {
                sh.tick(&key.to_string(), on);
            }
        });
        show_setup();
    }
    /// Step 4 to 5 (the saves of the chosen games, read on the device), or 5 to 6 (Start: the tasks go on the list).
    pub fn next(self: Pin<&mut Self>) {
        let step = with(|s| s.sheet.as_ref().map(|sh| (sh.step, sh.busy))).flatten();
        match step {
            Some((4, false)) => {
                let Some((job, token, adb)) = with(|s| {
                    let job = s.sheet.as_mut()?.next_to_saves(&s.devices.hub)?;
                    Some((job, s.sheet_token, s.devices.adb.clone()))
                })
                .flatten() else {
                    show_setup();
                    return;
                };
                show_setup();
                run_sheet_job(job, token, adb, None);
            }
            Some((5, false)) => {
                let started = with(|s| {
                    s.sheet
                        .as_mut()
                        .and_then(|sh| sh.start())
                        .map(|p| (p, s.plan.records.clone()))
                })
                .flatten();
                if let Some((plan, records)) = started {
                    let ids = run_plan(&plan, &records);
                    with(|s| {
                        if let Some(sh) = s.sheet.as_mut() {
                            sh.started(ids);
                        }
                    });
                    setup_tasks_changed();
                }
                show_setup();
                show_pages();
            }
            _ => {}
        }
    }
    /// The card's Update Peanuts Native.
    pub fn update(self: Pin<&mut Self>, serial: QString) {
        update_app(serial.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_without_builds_asks_no_kit_question() {
        // a copy the device asked for never waits on the question, whatever kits are on this PC (pc-link gap 3)
        assert_eq!(build_question(&[]), None);
    }

    #[test]
    fn settings_kits_say_each_kit_and_what_an_import_took() {
        let notes = vec![("fix".to_string(), "Shaders for 1.3.0.".to_string())];
        assert_eq!(
            kit_words("2", 312 << 10, &notes),
            "Version 2  ·  312 KB  ·  Shaders for 1.3.0."
        );
        assert_eq!(kit_words("", 286 << 10, &[]), "286 KB");
        assert_eq!(import_words(1, 1), "Kit imported");
        assert_eq!(import_words(3, 3), "3 kits imported");
        assert!(import_words(0, 2).starts_with("No picked file is a valid signed .pnk kit"));
        assert!(import_words(1, 2).starts_with("1 of 2 kits imported"));
    }

    #[test]
    fn a_packer_kit_not_fetched_yet_is_no_fault() {
        let later = missing_packer(Some(113_666_971));
        assert_eq!(later["later"], true);
        assert_eq!(
            later["detail"],
            "Not on this PC yet. It is fetched before the first build (108 MB)"
        );
        let missing = missing_packer(None);
        assert!(missing.get("later").is_none() && missing["ok"] == false);
    }

    #[test]
    fn a_refresh_of_the_kits_reads_as_the_profile_update_of_1_2() {
        assert_eq!(
            profiles_result(&Ok(false)),
            ("done", "", Some("The profiles are up to date"))
        );
        assert_eq!(profiles_result(&Ok(true)).0, "release");
        let offline = profiles_result(&Err(kits::Error::Network("offline".into())));
        assert_eq!(offline.0, "failed");
        assert!(offline.1.contains("Check the internet connection"));
        assert_eq!(
            profiles_result(&Err(kits::Error::Refused("no signature".into()))).0,
            "failed"
        );
        assert_eq!(
            profiles_result(&Err(kits::Error::NotAllowed)),
            ("", "", None),
            "nothing to say before the question"
        );
    }

    #[test]
    fn the_games_page_says_each_kit_and_whether_it_is_on_this_pc() {
        let entry = |app: &str,
                     name: &str,
                     installed: bool,
                     has_update: bool,
                     compatible: bool,
                     impact: kits::UpdateImpact| kits::FeedEntry {
            title_id: app.into(),
            name: name.into(),
            kit_version: "1.2.3".into(),
            tier: "official".into(),
            tier_level: 0,
            engine_baseline: 0,
            core_api: 2,
            sha256: "a".repeat(64),
            download_url: "https://example.invalid/k.pnk".into(),
            min_app_version: (!compatible).then(|| "0.2.4".into()),
            size: 458_777,
            notes: None,
            installed,
            installed_version: installed.then(|| "1.2.2".into()),
            has_update,
            compatible,
            impact,
            action: kits::FeedActionKind::Install,
            reason: None,
            versions: vec![],
            changes: vec![],
        };
        let rows = feed_game_rows(
            &[
                entry(
                    "010051F0207B2000",
                    "Tomodachi Life: Living the Dream",
                    true,
                    false,
                    true,
                    kits::UpdateImpact::None,
                ),
                entry(
                    "0100000000010000",
                    "Super Mario Odyssey",
                    true,
                    true,
                    true,
                    kits::UpdateImpact::PlayOnly,
                ),
                entry(
                    "0100000000020000",
                    "Future Game",
                    false,
                    false,
                    false,
                    kits::UpdateImpact::NeedsNewerApp,
                ),
                entry(
                    "fixes",
                    "Cross-game fixes",
                    false,
                    false,
                    true,
                    kits::UpdateImpact::FreshInstall,
                ),
            ],
            |id| {
                if id == "010051F0207B2000" {
                    "1.0.4".into()
                } else {
                    String::new()
                }
            },
        );
        assert_eq!(rows.len(), 3, "fixes kit is hidden from the games table");
        assert_eq!(rows[0]["name"], "Future Game");
        assert_eq!(rows[0]["compatible"], false);
        assert_eq!(rows[0]["badge"], "Needs 0.2.4");
        assert_eq!(rows[1]["name"], "Super Mario Odyssey");
        assert_eq!(rows[1]["versions"], "Kit 1.2.3");
        assert_eq!(rows[1]["hasUpdate"], true);
        assert_eq!(rows[1]["badge"], "Play update");
        assert_eq!(rows[1]["here"], false);
        assert_eq!(rows[2]["name"], "Tomodachi Life: Living the Dream");
        assert_eq!(rows[2]["versions"], "1.0.4");
        assert_eq!(rows[2]["kit"], "448 KB");
        assert_eq!(rows[2]["here"], true);
    }

    #[test]
    fn update_profiles_asks_for_the_list_of_games_first() {
        assert_eq!(
            kits_question(Some(113_743_958)),
            "The list of games Peanuts Native builds comes from GitHub now. The packer (108 MB) and a game's build kit (a few hundred KB) follow when you build it. Nothing is fetched before you allow it."
        );
        assert!(kits_question(None).contains("The packer and a game's build kit"));
    }

    #[test]
    fn a_setting_saved_later_keeps_the_kit_download_answer() {
        let dir = std::env::temp_dir().join(format!("pnb-app-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".peanuts_builder_win.json");
        // the window read its settings before the question was answered
        let mut window = Settings::load(&file);
        kits::set_allowed(&file, true).unwrap();
        window.window = "1280,840,0".into();
        save_settings(&mut window, &file).unwrap();
        assert_eq!(kits::allowed(&file), Some(true));
        assert_eq!(Settings::load(&file).window, "1280,840,0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_setting_of_1_2_has_its_field() {
        let mut s = Settings::default();
        for name in PREFS {
            *pref(&mut s, name).unwrap() = format!("{name}!");
        }
        assert_eq!(
            (s.on_connect.as_str(), s.live_log.as_str()),
            ("onConnect!", "liveLog!")
        );
        assert!(pref(&mut s, "nothing").is_none());
    }
}
