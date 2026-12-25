// Developed by @davdxpx
//! The Devices tab and the panel from `devices`: the hub follows the adb server on a thread, probes each device that comes, and
//! the inventory reads it. Every answer comes back to the Qt thread (`qt.queue`), where only the hub changes.

use crate::objects::backend::qobject::Backend;
use devices::Adb;
use devices::devices::{Hub, HubEvent};
use devices::inventory::{Context, Look, Watch};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What the device side keeps on the Qt thread.
pub struct Devices {
    pub adb: Adb,
    pub hub: Hub,
    pub watch: Watch,
    pub stop: Arc<AtomicBool>,
    pub thread: Option<std::thread::JoinHandle<()>>,
}

impl Devices {
    pub fn new(data: &std::path::Path, peanuts: &str, on_connect: &str) -> Self {
        let mut hub = Hub::new(data, peanuts);
        hub.on_connect = on_connect.into();
        let watch = Watch::new(&mut hub);
        Self {
            adb: Adb::new(),
            hub,
            watch,
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        }
    }
}

type Qt = cxx_qt::CxxQtThread<Backend>;

/// Follows the adb server from now until the window closes. The bundled adb starts only when no server answers.
pub fn start(
    qt: Qt,
    adb: Adb,
    stop: Arc<AtomicBool>,
    adb_exe: Option<std::path::PathBuf>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        devices::devices::follow(
            &adb,
            || !stop.load(Ordering::SeqCst) && adb.start_server(adb_exe.as_deref()),
            || stop.load(Ordering::SeqCst),
            |found, gone| {
                let _ = qt.queue(move |_| crate::window::hub_seen(found, gone));
            },
        );
    })
}

/// A probe of a connection that came, on a thread.
pub fn probe(qt: Qt, adb: Adb, transport: String, wanted: String) {
    std::thread::spawn(move || {
        let got = devices::devices::probe(&adb, &transport, &wanted);
        let _ = qt.queue(move |_| crate::window::hub_probed(transport, wanted, got));
    });
}

/// A read of a device, on a thread, with what the PC knows now.
pub fn read(qt: Qt, adb: Adb, data: std::path::PathBuf, look: Look, ctx: Context) {
    std::thread::spawn(move || {
        // the watch keeps no state a read needs beyond what Look and Context carry
        let got = Watch::default().read(&adb, &data, &look, &ctx);
        let _ = qt.queue(move |_| crate::window::inventory_read(look, got));
    });
}

/// Peanuts Native's home on the device, through its control interface (it refuses while a game runs).
pub fn open_app(qt: Qt, adb: Adb, serial: String, transport: String, package: String) {
    std::thread::spawn(move || {
        let got = devices::adb::control::send(
            &adb,
            &transport,
            &package,
            "nav",
            &[("to", "home")],
            Duration::from_secs(20),
        )
        .map_err(Into::into);
        let _ = qt.queue(move |_| crate::window::app_opened(serial, got));
    });
}

/// Android's Pair device with pairing code, through the server's own pairing.
pub fn pair(qt: Qt, adb: Adb, command: String) {
    std::thread::spawn(move || {
        let got = adb
            .host(&command, Duration::from_secs(40))
            .map_err(Into::into);
        let _ = qt.queue(move |_| crate::window::device_paired(got));
    });
}

/// Clean up after its question, on a thread.
pub fn clean_up(qt: Qt, adb: Adb, job: devices::inventory::CleanUp) {
    std::thread::spawn(move || {
        let got = devices::transfers::remove(&adb, &job.transport, &job.package, &job.items, None);
        let _ = qt.queue(move |_| crate::window::cleaned(job, got));
    });
}

/// `backend.devices`: the 1.0 phone picker's list and whether the adb server answers.
pub fn phones(hub: &Hub) -> Map<String, Value> {
    match json!({ "state": hub.server, "list": hub.phones() }) {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// What the hub said since last time, for the window to act on.
pub fn events(hub: &mut Hub) -> Vec<HubEvent> {
    hub.take_events()
}

/// Copy to the phone after a build (`build::builder::Phone`), through the devices' copy: progress, Stop, and the device's own
/// words when it refuses.
pub struct PhoneLink {
    pub adb: Adb,
    pub data: std::path::PathBuf,
    pub adb_exe: Option<std::path::PathBuf>,
}

impl build::builder::Phone for PhoneLink {
    fn any_ready(&self) -> bool {
        self.adb
            .devices()
            .map(|d| d.iter().any(|c| c.ready))
            .unwrap_or(false)
    }

    fn to_phone(
        &self,
        serial: &str,
        pack: &std::path::Path,
        game: Option<&std::path::Path>,
        progress: &dyn Fn(build::builder::Copying),
        stop: &dyn Fn() -> bool,
    ) -> Result<build::builder::Copied, build::builder::CopyError> {
        copy(
            &self.adb,
            &self.data,
            serial,
            pack,
            game,
            self.adb_exe.as_deref(),
            progress,
            stop,
        )
    }
}

/// A pack (and its game file) to the phone: the build's copy and Library's Copy to the phone.
#[allow(clippy::too_many_arguments)]
pub fn copy(
    adb: &Adb,
    data: &std::path::Path,
    serial: &str,
    pack: &std::path::Path,
    game: Option<&std::path::Path>,
    adb_exe: Option<&std::path::Path>,
    progress: &dyn Fn(build::builder::Copying),
    stop: &dyn Fn() -> bool,
) -> Result<build::builder::Copied, build::builder::CopyError> {
    use build::builder::{Copied, CopyError, Copying};
    use devices::transfers::{self, CopyOptions};
    let mut on = |p: &transfers::Progress| {
        progress(Copying {
            done: p.done,
            total: p.total,
            words: transfers::speed_words(p),
        })
    };
    let opts = CopyOptions {
        progress: Some(&mut on),
        stop: Some(stop),
        ..Default::default()
    };
    match transfers::to_phone(adb, data, serial, pack, game, adb_exe, opts) {
        Ok(c) => Ok(Copied {
            files: c.files as u64,
            sent: transfers::size_words(c.sent),
            took: c.took,
            note: c.note,
        }),
        Err(e) if stop() => Err(CopyError::Stopped(e.to_string())),
        Err(
            e @ (devices::Error::Transfer(_)
            | devices::Error::NoRoom { .. }
            | devices::Error::LowBattery(_)),
        ) => Err(CopyError::Transfer(e.text().into())),
        Err(e) if e.game_running() => Err(CopyError::Transfer(e.text().into())),
        Err(e) => Err(CopyError::Other(e.to_string())),
    }
}
