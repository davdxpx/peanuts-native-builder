// Developed by @davdxpx
//! The Peanuts Native app's control interface over adb (peanuts-docs/development/CONTROL.md upstream): its status.json and its commands.
//!
//! Commands go as `am start -n <package>/dev.peanuts.ctl.Command -e cmd ... -e id <token>`; the answer is status.json's
//! last_result with that id and pending false. No command is sent while a game runs on the device: even an activity that draws
//! nothing could pause it, and so could a command to another app while a game is in front. [`send`] checks both right before every
//! command, not once per visit.

use crate::{Adb, Error, Result, words};
use serde_json::{Map, Value};
use std::time::{Duration, Instant};

pub const COMMAND: &str = "dev.peanuts.ctl.Command";
/// The release app; test builds use other dev.nxnative.android.* names.
pub const RELEASE: &str = "dev.nxnative.android.peanuts";

const SHELL: Duration = Duration::from_secs(30);

/// The app's own folder on shared storage, as adb's shell reaches it.
pub fn app_dir(package: &str) -> String {
    format!("/storage/emulated/0/Android/data/{package}/files")
}

/// The Peanuts Native apps on the device (dev.nxnative.android and its variants), release app first.
pub fn packages(adb: &Adb, serial: &str) -> Result<Vec<String>> {
    let r = adb.shell(serial, "pm list packages dev.nxnative.android", SHELL)?;
    if !r.ok() {
        // a package manager that did not answer lists nothing: that is not "no app"
        return Err(Error::Adb(format!(
            "pm list packages: {}",
            [r.err.trim(), r.out.trim()].join(" ").trim()
        )));
    }
    let mut found: Vec<String> = r
        .out
        .lines()
        .filter(|line| line.starts_with("package:dev.nxnative.android"))
        .filter_map(|line| line.split_once(':').map(|(_, p)| p.trim().to_string()))
        .collect();
    found.sort();
    found.dedup();
    found.sort_by_key(|p| p != RELEASE);
    Ok(found)
}

/// True when the app's game process runs. Works before the app ever wrote a status.json.
pub fn game_running(adb: &Adb, serial: &str, package: &str) -> Result<bool> {
    let r = adb.shell(
        serial,
        &format!("pidof {}", words::quote(&format!("{package}:game"))),
        SHELL,
    )?;
    Ok(r.ok() && !r.out.trim().is_empty())
}

/// True when a game of any Peanuts Native app is the activity in front. Starting any activity then, even another app's that draws
/// nothing, pauses that game for a moment, so no command goes to any app.
pub fn game_in_front(adb: &Adb, serial: &str) -> Result<bool> {
    let r = adb.shell(
        serial,
        "dumpsys activity activities | grep -m1 topResumedActivity",
        SHELL,
    )?;
    Ok(r.out.contains("dev.nxnative.android") && r.out.contains("GameActivity"))
}

/// The app's ctl/status.json, quoted for the shell.
pub fn status_path(package: &str) -> String {
    words::quote(&format!("{}/ctl/status.json", app_dir(package)))
}

/// The app's ctl/status.json, None when there is none yet (it is written after the first command of an app process) or it cannot
/// be read. Reading sends nothing to the app.
pub fn read_status(adb: &Adb, serial: &str, package: &str) -> Result<Option<Map<String, Value>>> {
    let r = adb.shell(serial, &format!("cat {}", status_path(package)), SHELL)?;
    if !r.ok() || r.out.trim().is_empty() {
        return Ok(None);
    }
    Ok(match serde_json::from_str::<Value>(&r.out) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    })
}

/// Reads status.json; returns `(status, permission_denied)` so callers do not need a second `cat`.
fn read_status_or_closed(
    adb: &Adb,
    serial: &str,
    package: &str,
) -> Result<(Option<Map<String, Value>>, bool)> {
    let r = adb.shell(serial, &format!("cat {}", status_path(package)), SHELL)?;
    if !r.ok() || r.out.trim().is_empty() {
        return Ok((None, r.err.contains("Permission denied")));
    }
    Ok((
        match serde_json::from_str::<Value>(&r.out) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        },
        false,
    ))
}

fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.write_u64(SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    format!("pnbw-{:08x}", h.finish() as u32)
}

/// Sends one command and returns its last_result (ok, error, message, data). `args` are the command's `-e key value` pairs, a
/// bool written as true or false. Fails with [`Error::GameRunning`] without sending when a game runs, [`Error::NoControl`] when the
/// app has no control interface, and [`Error::Adb`] when no answer comes within `timeout`.
pub fn send(
    adb: &Adb,
    serial: &str,
    package: &str,
    cmd: &str,
    args: &[(&str, &str)],
    timeout: Duration,
) -> Result<Map<String, Value>> {
    if game_running(adb, serial, package)? || game_in_front(adb, serial)? {
        return Err(Error::GameRunning(
            "A game is running on the device. The PC waits until it is closed.".into(),
        ));
    }
    let token = token();
    let component = format!("{package}/{COMMAND}");
    let mut line: Vec<&str> = vec!["am", "start", "-n", &component, "-e", "cmd", cmd];
    for (key, value) in args {
        line.extend(["-e", key, value]);
    }
    line.extend(["-e", "id", &token]);
    let r = adb.shell(serial, &words::join(&line), SHELL)?;
    let said = format!("{}{}", r.out, r.err).trim().to_string();
    let failed_output = said.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("Error:")
            || l.starts_with("Error type ")
            || l.starts_with("Exception")
            || l.contains("SecurityException")
    });
    if !r.ok() || failed_output {
        if said.contains("does not exist") || said.contains("Unable to resolve") {
            return Err(Error::NoControl(
                "This Peanuts Native has no control interface. Update it to 0.1.10 or later."
                    .into(),
            ));
        }
        return Err(Error::Adb(if said.is_empty() {
            format!(
                "am start ended with {}",
                r.code.map_or("None".into(), |c| c.to_string())
            )
        } else {
            said
        }));
    }
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        let (status, denied) = read_status_or_closed(adb, serial, package)?;
        if status.is_none() && denied {
            let ctl = format!("{}/ctl", app_dir(package));
            return Err(Error::Adb(format!(
                "The app answers, but adb may not read {ctl}/status.json (Permission denied): that folder was not made by the app. \
                 Run adb shell chmod 2770 '{ctl}' once, then look again."
            )));
        }
        if let Some(Value::Object(last)) = status.as_ref().and_then(|s| s.get("last_result")) {
            let pending = last.get("pending").is_some_and(truthy);
            if last.get("id").and_then(Value::as_str) == Some(token.as_str()) && !pending {
                return Ok(last.clone());
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(Error::Adb(format!(
        "The app gave no answer to {cmd} in {:.0} s.",
        timeout.as_secs_f64()
    )))
}

/// Python's truth of a JSON value: false, null, 0, "" and empty lists and objects are false.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}
