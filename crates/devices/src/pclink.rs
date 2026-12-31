// Developed by @davdxpx
//! The PC link (docs/plan/on-the-device.md, format in docs/plan/app-additions.md and the app's peanuts-docs/development/CONTROL.md): what the PC
//! tells the app, and what the app asks of it.
//!
//! - ctl/pc.json, written whole while a device is connected and no game runs on it: at least every [`WRITE_EVERY`] s, and at once when
//!   its bar or offers change or a request was taken. It holds the bar (the running device task, a build a copy waits on, what is
//!   done or failed for a while, or that the tasks wait for the PC), the offers (library games not on the device that fit, and updates
//!   the PC has, with the progress of the one being brought) and the requests the PC took (handled). It is pushed to
//!   [`STAGE`], then copied into ctl/ by the device's shell: a push into a ctl folder adb's shell made fails its fchown. It is
//!   written while status.json is missing too (a new app process starts status.json on the first pc.json that counts), not while
//!   status.json cannot be read, and its time is the device's.
//! - status.json › pc_requests, read with cat every [`LOOK_EVERY`] s: each new request becomes tasks for that device (copy, or
//!   update: build if needed, then copy), and is listed as handled once its tasks run. Nothing is ever deleted for a request.
//!
//! Nothing is written while a game runs, while the app ignores PCs (status.json › pc_ignored), nor once the device left: the file
//! goes stale and the app stops showing it; no request is taken then either. The ctl folder is the app's own; the PC never makes it
//! (one made by adb lacks the setgid bit and locks adb out of status.json).

use crate::tasks::{self, Plan, PlanDevice};
use crate::transfers::{self, device_path};
use crate::{Adb, Error, Result, list, num, obj, s, truthy};
use adb::{control, words};
use base::Task;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub const LOOK_EVERY: f64 = 5.0;
pub const WRITE_EVERY: f64 = 30.0;
/// How long the bar says that the device's tasks are done, and how long it says what failed.
pub const DONE_FOR: f64 = 5.0;
pub const FAILED_FOR: f64 = 30.0;
pub const WANTS: [&str; 2] = ["copy", "update"];
/// A pulled cable would cut these short: the bar adds "Do not unplug".
pub const HOLD: [&str; 2] = ["copy", "saves"];
/// Where pc.json is pushed first: adb may write there on every device, and the shell copies it into ctl/.
pub const STAGE: &str = "/data/local/tmp/peanuts-builder-pc.json";

fn bar_words(kind: &str, name: &str) -> String {
    match kind {
        "copy" => format!("Copying {name}"),
        "saves" => format!("Bringing the save of {name}"),
        "clean" => "Cleaning up".into(),
        "move" => "Moving game files to the PC".into(),
        _ => "Telling the app about the new games".into(),
    }
}

fn failed_words(kind: &str, name: &str, why: &str) -> String {
    let what = match kind {
        "copy" => format!("copy {name}"),
        "saves" => format!("bring the save of {name}"),
        "clean" => "clean up".into(),
        "move" => "move game files to the PC".into(),
        _ => "tell the app about the new games".into(),
    };
    let why = why.strip_prefix("Not copied: ").unwrap_or(why).trim();
    if why.is_empty() {
        format!("Could not {what}")
    } else {
        format!("Could not {what}: {}", lower_first(why))
    }
}

/// "Needs 2 GB more" -> "needs 2 GB more"; a word in capitals stays.
fn lower_first(text: &str) -> String {
    let mut c = text.chars();
    match (c.next(), c.next()) {
        (Some(a), Some(b)) if a.is_uppercase() && b.is_lowercase() => {
            a.to_lowercase().chain(text.chars().skip(1)).collect()
        }
        _ => text.to_string(),
    }
}

// ---- The file, without a window ----

/// pc.json › bar.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Bar {
    pub text: String,
    /// 0 to 1; left out for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    pub hold: bool,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round_ties_even() / 100.0
}

fn field<'a>(t: &'a Task, key: &str) -> &'a str {
    t.extra.get(key).and_then(Value::as_str).unwrap_or("")
}

fn fraction(t: &Task) -> Option<f64> {
    obj(&t.extra, "progress")
        .get("fraction")
        .and_then(Value::as_f64)
}

/// The Tasks list as the link sees it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ListNow<'a> {
    pub rows: &'a [Task],
    /// The ids the list started or ended since its last Start.
    pub run: &'a [String],
    /// The build that runs now ("" for none), and its progress.
    pub building: &'a str,
    pub overall: f64,
    /// Start was pressed and the list goes on by itself.
    pub running: bool,
    /// The kit-download question waits for an answer on the PC.
    pub asking: bool,
}

impl ListNow<'_> {
    /// The device tasks of one device.
    fn mine(&self, serial: &str) -> Vec<&Task> {
        self.rows
            .iter()
            .filter(|r| {
                field(r, "serial") == serial && tasks::DEVICE_KINDS.contains(&r.kind.as_str())
            })
            .collect()
    }
}

fn active(r: &Task) -> bool {
    matches!(field(r, "state"), "waiting" | "running")
}

/// The bar while something runs for the device: its device task that runs, else the build a copy for it waits on.
pub fn bar(q: &ListNow, serial: &str) -> Option<Bar> {
    let mine = q.mine(serial);
    let Some(now) = mine.iter().find(|r| field(r, "state") == "running") else {
        let wait = mine.iter().find(|r| {
            r.kind == "copy"
                && field(r, "state") == "waiting"
                && !q.building.is_empty()
                && list(&r.extra, "after")
                    .iter()
                    .any(|a| a.as_str() == Some(q.building))
        })?;
        return Some(Bar {
            text: format!("Building {}", field(wait, "name")),
            progress: Some(round2(q.overall)),
            hold: false,
        });
    };
    let name = if field(now, "name").is_empty() {
        "the game"
    } else {
        field(now, "name")
    };
    let mut text = bar_words(&now.kind, name);
    if now.kind == "copy" {
        let copies: Vec<&&Task> = mine
            .iter()
            .filter(|r| r.kind == "copy" && (q.run.contains(&r.id) || active(r)))
            .collect();
        if copies.len() > 1 {
            let done = copies.iter().filter(|r| !active(r)).count();
            text += &format!(" ({} of {})", done + 1, copies.len());
        }
    }
    let progress = match (now.kind.as_str(), fraction(now)) {
        ("copy", f) => Some(f.unwrap_or(0.0)),
        (_, f) => f,
    };
    Some(Bar {
        text,
        progress: progress.map(round2),
        hold: HOLD.contains(&now.kind.as_str()),
    })
}

/// The bar while the device's tasks wait for the PC: the list does not run (Start was not pressed, or the kit-download question
/// waits for an answer).
pub fn waiting_bar(q: &ListNow, serial: &str) -> Option<Bar> {
    if q.running
        || !q
            .mine(serial)
            .iter()
            .any(|r| field(r, "state") == "waiting")
    {
        return None;
    }
    Some(Bar {
        text: if q.asking {
            "Waiting for an answer on the PC"
        } else {
            "Waiting for Start on the PC"
        }
        .into(),
        progress: None,
        hold: false,
    })
}

/// The bar once nothing waits or runs for the device: what failed in this run of the list (true: shown [`FAILED_FOR`] s), else how
/// many games were copied (false: shown [`DONE_FOR`] s).
pub fn after_bar(q: &ListNow, serial: &str) -> Option<(Bar, bool)> {
    let mine = q.mine(serial);
    if mine.iter().any(|r| active(r)) {
        return None;
    }
    let ended: Vec<&&Task> = mine.iter().filter(|r| q.run.contains(&r.id)).collect();
    if let Some(f) = ended
        .iter()
        .find(|r| matches!(field(r, "state"), "failed" | "skipped"))
    {
        let name = if field(f, "name").is_empty() {
            "the game"
        } else {
            field(f, "name")
        };
        let text = failed_words(&f.kind, name, field(f, "reason"));
        return Some((
            Bar {
                text,
                progress: None,
                hold: false,
            },
            true,
        ));
    }
    let copied = ended
        .iter()
        .filter(|r| r.kind == "copy" && field(r, "state") == "copied")
        .count();
    (copied > 0).then(|| {
        (
            Bar {
                text: if copied == 1 {
                    "1 game updated".into()
                } else {
                    format!("{copied} games updated")
                },
                progress: None,
                hold: false,
            },
            false,
        )
    })
}

/// pc.json › offers: one game.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Offer {
    pub title_id: String,
    pub name: String,
    /// As players know it (1.2.0); null when the PC does not know it.
    pub version: Option<String>,
    pub bytes: u64,
    /// new or update.
    pub kind: String,
    /// 0 to 1 while the PC builds or copies this game for the device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
}

/// v4026531840, as the library names a version it has no words for.
fn raw_version(label: &str) -> bool {
    label
        .strip_prefix('v')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A record's version as players know it (1.2.0): its label, else the game tables' words for its number; None when neither has
/// them.
pub fn players_version(
    record: &Map<String, Value>,
    builds: impl FnOnce() -> BTreeMap<u64, String>,
) -> Option<String> {
    let label = s(record, "version");
    if !label.is_empty() && !raw_version(label) {
        return Some(label.into());
    }
    let number = record
        .get("number")
        .and_then(Value::as_u64)
        .or_else(|| label.strip_prefix('v')?.parse().ok())?;
    builds()
        .get(&number)
        .filter(|l| !l.is_empty() && !raw_version(l))
        .cloned()
}

/// pc.json › offers. `records`: the library as the Tasks list judged it (state, inputsOk, copySize, number); `games`: the device's,
/// as the inventory's findings list them; `repo`: the packer's, for the words of a version. new: a game the device lacks whose pack
/// is on the PC and fits; update: a game the inventory says the PC has newer.
pub fn offers(
    records: &[Map<String, Value>],
    games: &[Value],
    free: u64,
    repo: &Path,
) -> Vec<Offer> {
    let on: HashMap<String, &Map<String, Value>> = games
        .iter()
        .filter_map(Value::as_object)
        .map(|g| (s(g, "title_id").to_uppercase(), g))
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tid in records.iter().map(|r| s(r, "app").to_uppercase()) {
        if !seen.insert(tid.clone()) {
            continue;
        }
        let g = on.get(&tid);
        if tid.is_empty() || g.is_some_and(|g| s(g, "state") != "update_pc") {
            continue;
        }
        // an update is newer than the device's version
        let newer = g
            .and_then(|g| g.get("version"))
            .and_then(Value::as_u64)
            .map(|v| v + 1);
        let Some(r) = tasks::best(records, &tid, newer) else {
            continue;
        };
        let bytes = num(r, "copySize") as u64;
        if bytes == 0 || (s(r, "state") != "ready" && !truthy(r, "inputsOk")) {
            continue;
        }
        if g.is_none() && bytes as f64 * transfers::ROOM > free as f64 {
            continue;
        }
        out.push(Offer {
            name: if s(r, "name").is_empty() {
                tid.clone()
            } else {
                s(r, "name").into()
            },
            version: players_version(r, || crate::inventory::profile_builds(repo, &tid)),
            bytes,
            kind: (if g.is_some() { "update" } else { "new" }).into(),
            progress: None,
            title_id: tid,
        });
    }
    out
}

/// The offers as the list stands: a game copied to the device in this run is offered no more (the inventory catches up after its
/// Tell the app), and the one being built or copied for it carries its progress.
pub fn offers_now(base: &[Offer], q: &ListNow, serial: &str) -> Vec<Offer> {
    let copies: Vec<&Task> = q
        .mine(serial)
        .into_iter()
        .filter(|r| r.kind == "copy")
        .collect();
    base.iter()
        .filter_map(|o| {
            let its: Vec<&&Task> = copies
                .iter()
                .filter(|r| field(r, "title_id").eq_ignore_ascii_case(&o.title_id))
                .collect();
            if its
                .iter()
                .any(|r| field(r, "state") == "copied" && q.run.contains(&r.id))
            {
                return None;
            }
            let progress = its.iter().find_map(|r| match field(r, "state") {
                "running" => Some(fraction(r).unwrap_or(0.0)),
                "waiting"
                    if !q.building.is_empty()
                        && list(&r.extra, "after")
                            .iter()
                            .any(|a| a.as_str() == Some(q.building)) =>
                {
                    Some(q.overall)
                }
                _ => None,
            });
            Some(Offer {
                progress: progress.map(round2),
                ..o.clone()
            })
        })
        .collect()
}

/// pc.json.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Document {
    pub schema: u32,
    /// Milliseconds since 1970, by the device's clock.
    pub written: u64,
    pub pc: String,
    pub bar: Option<Bar>,
    pub offers: Vec<Offer>,
    pub handled: Vec<String>,
}

/// `now`: seconds since 1970 by the device's clock (None: the PC's).
pub fn document(
    pc: &str,
    bar: Option<Bar>,
    offers: Vec<Offer>,
    handled: &[String],
    now: Option<f64>,
) -> Document {
    Document {
        schema: 1,
        written: (now.unwrap_or_else(crate::now) * 1000.0) as u64,
        pc: pc.into(),
        bar,
        offers,
        handled: handled.to_vec(),
    }
}

/// One of the app's requests.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub title_id: String,
    /// copy or update.
    pub want: String,
}

/// The well-formed entries of status.json › pc_requests; anything else is passed over.
pub fn requests(status: Option<&Map<String, Value>>) -> Vec<Request> {
    static TID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9A-Fa-f]{16}$").unwrap());
    let Some(status) = status else { return vec![] };
    list(status, "pc_requests")
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|r| {
            let id = r.get("id")?.as_str()?;
            let want = r.get("want")?.as_str()?;
            let tid = r.get("title_id")?.as_str()?;
            (!id.is_empty()
                && id.chars().count() <= 64
                && WANTS.contains(&want)
                && TID.is_match(tid))
            .then(|| Request {
                id: id.into(),
                title_id: tid.to_uppercase(),
                want: want.into(),
            })
        })
        .collect()
}

/// The plan for one request: copy brings the library's pack (built first when it is out of date), update a newer one than the
/// device's. `version`: the device's own of that game, for an update.
pub fn request_plan(
    device: &PlanDevice,
    request: &Request,
    records: &[Map<String, Value>],
    version: Option<u64>,
) -> Plan {
    let update = request.want == "update";
    // an update brings a newer version than the device's, never the same one
    let newer = version.map(|v| v + 1).filter(|_| update);
    let game = json!({"title_id": request.title_id, "name": request.title_id, "version": newer,
                      "state": if update { "update_pc" } else { "build" }});
    let mut p = tasks::plan(
        &[PlanDevice {
            games: vec![game],
            leftovers: vec![],
            ..device.clone()
        }],
        records,
    );
    let named = tasks::best(records, &request.title_id, None)
        .map(|r| s(r, "name").to_string())
        .unwrap_or_default();
    for line in &mut p.lines {
        if !named.is_empty() {
            line.name = named.clone();
        }
    }
    p
}

pub fn ctl_dir(package: &str) -> String {
    format!("{}/ctl", control::app_dir(package))
}

/// One look at a device.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Seen {
    /// status.json could be read.
    pub status: bool,
    /// status.json is not there yet: the app process has had no command and no pc.json that counts.
    pub missing: bool,
    /// A game runs.
    pub game: bool,
    /// Settings › Library › Ignore PCs is on (status.json › pc_ignored): no pc.json, no request taken.
    pub ignored: bool,
    pub requests: Vec<Request>,
    /// On the first look: the handled ids of the pc.json there, so a restarted builder does not take a request twice.
    pub handled: Option<Vec<String>>,
    /// On the first look: how many seconds the device's clock is ahead of the PC's.
    pub skew: Option<f64>,
}

/// On a thread, one look. Only cat, date, pidof and dumpsys: nothing is sent to the app.
pub fn read(adb: &Adb, transport: &str, package: &str, first: bool) -> Result<Seen> {
    let r = adb.shell(
        transport,
        &format!("cat {}", control::status_path(package)),
        crate::SHELL,
    )?;
    let status = if r.ok() {
        match serde_json::from_str::<Value>(&r.out) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        }
    } else {
        None
    };
    let missing = !r.ok() && (r.err.contains("No such file") || r.out.contains("No such file"));
    if status.is_none() && !missing {
        return Ok(Seen::default()); // it cannot be read: requests would never reach the PC
    }
    let game = status
        .as_ref()
        .is_some_and(|st| truthy(obj(st, "game"), "running"))
        || control::game_running(adb, transport, package)?
        || control::game_in_front(adb, transport)?;
    let mut out = Seen {
        status: status.is_some(),
        missing,
        game,
        ignored: status
            .as_ref()
            .and_then(|st| st.get("pc_ignored"))
            .and_then(Value::as_bool)
            == Some(true),
        requests: requests(status.as_ref()),
        handled: None,
        skew: None,
    };
    if first {
        let r = adb.shell(
            transport,
            &format!(
                "cat {}",
                words::quote(&format!("{}/pc.json", ctl_dir(package)))
            ),
            crate::SHELL,
        )?;
        let was: Value = if r.ok() {
            serde_json::from_str(&r.out).unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        out.handled = Some(
            was.get("handled")
                .and_then(Value::as_array)
                .map(|h| {
                    h.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        );
        let pc = crate::now();
        let r = adb.shell(transport, "date +%s", crate::SHELL)?;
        if r.ok() {
            out.skew = r.out.trim().parse::<f64>().ok().map(|device| device - pc);
        }
    }
    Ok(out)
}

/// pc.json whole: pushed to [`STAGE`], copied into ctl/ as pc.json.tmp, made readable for all and renamed in place, so the app never
/// reads half a file. `local`: the PC's copy. False when the app has not made its ctl folder yet (it makes it when its library first
/// shows): nothing is written then.
pub fn write(
    adb: &Adb,
    transport: &str,
    package: &str,
    doc: &Document,
    local: &Path,
) -> Result<bool> {
    let fin = device_path(&format!("{}/pc.json", ctl_dir(package)), 3)?;
    let tmp = format!("{fin}.tmp");
    let text = serde_json::to_string(doc).map_err(|e| Error::Transfer(e.to_string()))?;
    if let Some(dir) = local.parent() {
        std::fs::create_dir_all(dir).map_err(|e| Error::Transfer(e.to_string()))?;
    }
    std::fs::write(local, text).map_err(|e| Error::Transfer(e.to_string()))?;
    adb.push(transport, local, STAGE, 0o644, None)?;
    // cp, not a push into ctl/: in a folder adb's shell made, a push fails its fchown. Readable for all before the rename: a file
    // left 0660 by the device's FUSE is one the app cannot read.
    let (stage, tmp_q, fin_q) = (words::quote(STAGE), words::quote(&tmp), words::quote(&fin));
    let line = format!(
        "cp {stage} {tmp_q} && chmod 644 {tmp_q} && mv -f {tmp_q} {fin_q} && rm -f {stage}"
    );
    let r = adb.shell(transport, &line, crate::SHELL)?;
    if r.ok() {
        return Ok(true);
    }
    let _ = adb.shell(transport, &format!("rm -f {tmp_q} {stage}"), crate::SHELL);
    let folder = adb.shell(
        transport,
        &format!("test -d {}", words::quote(&ctl_dir(package))),
        crate::SHELL,
    )?;
    if !folder.ok() {
        return Ok(false);
    }
    let said = format!("{}{}", r.out, r.err).trim().to_string();
    Err(Error::adb(if said.is_empty() {
        format!(
            "the copy into ctl ended with {}",
            r.code.map_or("None".into(), |c| c.to_string())
        )
    } else {
        said
    }))
}

// ---- The window's side ----

/// What one connection of a device needs: kept only while it is connected.
#[derive(Clone, Debug)]
pub struct Link {
    pub transport: String,
    /// The requests taken, written back as handled.
    pub handled: Vec<String>,
    taking: HashSet<String>,
    /// Requests whose tasks are on the list but do not run yet: {request id: its task ids}. Handled once they run.
    pending: HashMap<String, Vec<String>>,
    /// The offers from the library and the inventory, before the list's progress.
    pub offers: Vec<Offer>,
    /// The bar and the offers last written.
    pub bar: Option<Bar>,
    pub sent: Vec<Offer>,
    /// What the bar says for a while (done, or what failed), from when, for how many seconds.
    notice: Option<(Bar, Instant, f64)>,
    /// The end of the list's run last seen for this device, so the same end is not shown again.
    after: Option<Bar>,
    /// How many seconds the device's clock is ahead of the PC's.
    pub skew: f64,
    /// The last write that failed, told once.
    trouble: Option<String>,
    written: Option<Instant>,
    first: bool,
    busy: bool,
    again: bool,
    dirty: bool,
}

impl Link {
    fn new(transport: &str) -> Self {
        Self {
            transport: transport.into(),
            handled: vec![],
            taking: HashSet::new(),
            pending: HashMap::new(),
            offers: vec![],
            bar: None,
            sent: vec![],
            notice: None,
            after: None,
            skew: 0.0,
            trouble: None,
            written: None,
            first: true,
            busy: false,
            again: false,
            dirty: false,
        }
    }
}

/// One look at a device (and pc.json written when it is due), to run on a thread with [`cycle`].
#[derive(Clone, Debug)]
pub struct Cycle {
    pub serial: String,
    pub transport: String,
    pub package: String,
    pub first: bool,
    /// pc.json is written.
    pub due: bool,
    pub bar: Option<Bar>,
    pub offers: Vec<Offer>,
    pub handled: Vec<String>,
    pub skew: f64,
}

/// What a look on its thread got.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Looked {
    pub seen: Seen,
    /// The handled ids kept (None: nothing was written or looked at further).
    pub kept: Option<Vec<String>>,
    /// pc.json was written.
    pub wrote: bool,
}

/// On a thread: the look, and pc.json written when it is due, no game runs and the app does not ignore PCs.
pub fn cycle(adb: &Adb, data: &Path, pc: &str, job: &Cycle) -> Result<Looked> {
    let seen = read(adb, &job.transport, &job.package, job.first)?;
    if !(seen.status || seen.missing) || seen.game || seen.ignored {
        return Ok(Looked {
            seen,
            kept: None,
            wrote: false,
        });
    }
    let listed: HashSet<&str> = seen.requests.iter().map(|r| r.id.as_str()).collect();
    let mut kept = Vec::new();
    for h in seen.handled.iter().flatten().chain(&job.handled) {
        if listed.contains(h.as_str()) && !kept.contains(h) {
            kept.push(h.clone()); // the app dropped the others already
        }
    }
    let mut wrote = false;
    if job.due {
        let skew = seen.skew.unwrap_or(job.skew);
        let doc = document(
            pc,
            job.bar.clone(),
            job.offers.clone(),
            &kept,
            Some(crate::now() + skew),
        );
        wrote = write(
            adb,
            &job.transport,
            &job.package,
            &doc,
            &crate::device_dir(data, &job.serial).join("pc.json"),
        )?;
    }
    Ok(Looked {
        seen,
        kept: Some(kept),
        wrote,
    })
}

/// What [`PcLink::cycled`] found.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cycled {
    /// The new requests to take ([`take_plan`], then [`PcLink::started`], [`PcLink::refused`] or [`PcLink::taken`]).
    pub take: Vec<Request>,
    /// Look again at once.
    pub again: bool,
    /// A line for the log: pc.json could not be written (said once a connection).
    pub trouble: Option<String>,
}

/// Looks at each connected device every [`LOOK_EVERY`] s and keeps its pc.json fresh. Only the window's thread changes it; the adb
/// work runs on threads, one at a time per device.
pub struct PcLink {
    pub links: HashMap<String, Link>,
    /// Seconds: pc.json at least this often, the done bar and the failed bar this long.
    pub write_every: f64,
    pub done_for: f64,
    pub failed_for: f64,
}

impl Default for PcLink {
    fn default() -> Self {
        Self {
            links: HashMap::new(),
            write_every: WRITE_EVERY,
            done_for: DONE_FOR,
            failed_for: FAILED_FOR,
        }
    }
}

impl PcLink {
    /// The connected devices (serial, transport): a device that left is dropped, a new connection starts afresh. Returns the
    /// serials whose offers are to be made ([`offers`], then [`PcLink::set_offers`]).
    pub fn connected(&mut self, connected: &[(String, String)]) -> Vec<String> {
        self.links
            .retain(|serial, _| connected.iter().any(|(s, _)| s == serial)); // it left: nothing more is written for it
        let mut fresh = Vec::new();
        for (serial, transport) in connected {
            if self
                .links
                .get(serial)
                .is_none_or(|l| &l.transport != transport)
            {
                self.links.insert(serial.clone(), Link::new(transport));
                fresh.push(serial.clone());
            }
        }
        fresh
    }

    pub fn set_offers(&mut self, serial: &str, offers: Vec<Offer>) {
        if let Some(link) = self.links.get_mut(serial) {
            link.offers = offers;
        }
    }

    /// pc.json is written at the next look, whatever changed.
    pub fn write_soon(&mut self, serial: &str) {
        if let Some(link) = self.links.get_mut(serial) {
            link.dirty = true;
        }
    }

    /// One look at the device; pc.json is written when it is due: its bar or offers changed, a request was taken or handled, or
    /// [`PcLink::write_every`] s went by. `look: false`: only when a write is due (a task started or ended). `package`: the device's
    /// app ("" for none: nothing happens).
    pub fn cycle(&mut self, serial: &str, package: &str, q: &ListNow, look: bool) -> Option<Cycle> {
        let (done_for, failed_for, write_every) =
            (self.done_for, self.failed_for, self.write_every);
        let link = self.links.get_mut(serial)?;
        if package.is_empty() {
            return None;
        }
        // a request is handled once its tasks run: the list goes on by itself, or none of them waits any more
        let ran: Vec<String> = link
            .pending
            .iter()
            .filter(|(_, ids)| {
                q.running
                    || !q
                        .rows
                        .iter()
                        .any(|r| ids.contains(&r.id) && field(r, "state") == "waiting")
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in ran {
            link.pending.remove(&id);
            link.handled.push(id);
            link.dirty = true;
        }
        let now = Instant::now();
        let end = after_bar(q, serial);
        if end.as_ref().map(|(b, _)| b) != link.after.as_ref() {
            link.after = end.as_ref().map(|(b, _)| b.clone());
            // a new connection does not show what ended before it
            if let Some((b, failed)) = end.filter(|_| !link.first) {
                link.notice = Some((b, now, if failed { failed_for } else { done_for }));
            }
        }
        if link
            .notice
            .as_ref()
            .is_some_and(|(_, at, secs)| now.duration_since(*at).as_secs_f64() >= *secs)
        {
            link.notice = None;
        }
        let bar_now = bar(q, serial)
            .or_else(|| link.notice.as_ref().map(|(b, ..)| b.clone()))
            .or_else(|| waiting_bar(q, serial));
        let offers = offers_now(&link.offers, q, serial);
        let due = link.dirty
            || bar_now != link.bar
            || offers != link.sent
            || link
                .written
                .is_none_or(|w| w.elapsed() >= Duration::from_secs_f64(write_every));
        if !look && !due {
            return None;
        }
        if link.busy {
            link.again = true;
            return None;
        }
        link.busy = true;
        Some(Cycle {
            serial: serial.into(),
            transport: link.transport.clone(),
            package: package.into(),
            first: link.first,
            due,
            bar: bar_now,
            offers,
            handled: link.handled.clone(),
            skew: link.skew,
        })
    }

    /// The look's answer: the new requests to take, whether to look again at once, and a write that failed.
    pub fn cycled(&mut self, job: &Cycle, got: Result<Looked>) -> Cycled {
        let Some(link) = self
            .links
            .get_mut(&job.serial)
            .filter(|l| l.transport == job.transport)
        else {
            return Cycled::default(); // it left meanwhile
        };
        link.busy = false;
        let mut out = Cycled::default();
        match got {
            Ok(Looked {
                seen,
                kept: Some(kept),
                wrote,
            }) => {
                let listed: HashSet<&str> = seen.requests.iter().map(|r| r.id.as_str()).collect();
                let mut handled = Vec::new();
                for h in kept.iter().chain(&link.handled) {
                    if listed.contains(h.as_str()) && !handled.contains(h) {
                        handled.push(h.clone()); // with any taken meanwhile
                    }
                }
                if let Some(skew) = seen.skew {
                    link.skew = skew;
                }
                link.first = false;
                if wrote {
                    link.dirty = handled != kept;
                    link.bar = job.bar.clone();
                    link.sent = job.offers.clone();
                    link.written = Some(Instant::now());
                    link.trouble = None;
                }
                link.handled = handled;
                out.take = seen
                    .requests
                    .into_iter()
                    .filter(|r| {
                        !link.handled.contains(&r.id)
                            && !link.taking.contains(&r.id)
                            && !link.pending.contains_key(&r.id)
                    })
                    .collect();
                for r in &out.take {
                    link.taking.insert(r.id.clone());
                }
            }
            Ok(_) => {}
            // the cable was pulled or adb hiccuped: the next look tries again; a write that fails is told once
            Err(e) => {
                let words = e.to_string();
                if job.due && link.trouble.as_deref() != Some(words.as_str()) {
                    out.trouble = Some(format!(
                        "[WARN] The PC's note for the device (ctl/pc.json) could not be written: {words}"
                    ));
                    link.trouble = Some(words);
                }
            }
        }
        out.again = std::mem::take(&mut link.again);
        out
    }

    /// A request taken whose tasks are on the list: handled once they run, so the app goes on saying that the PC is getting it
    /// ready while the list waits.
    pub fn started(&mut self, serial: &str, request: &Request, ids: Vec<String>) {
        if let Some(link) = self.links.get_mut(serial) {
            link.taking.remove(&request.id);
            if ids.is_empty() {
                link.handled.push(request.id.clone());
            } else {
                link.pending.insert(request.id.clone(), ids);
            }
            link.dirty = true;
        }
    }

    /// A request the PC cannot bring: handled, and the bar says why for [`PcLink::failed_for`] s.
    pub fn refused(&mut self, serial: &str, request: &Request, words: &str) {
        let secs = self.failed_for;
        if let Some(link) = self.links.get_mut(serial) {
            link.notice = Some((
                Bar {
                    text: words.into(),
                    progress: None,
                    hold: false,
                },
                Instant::now(),
                secs,
            ));
        }
        self.taken(serial, request);
    }

    /// A request taken, whatever came of it: its id goes into handled, so the app drops it, and pc.json is written again.
    pub fn taken(&mut self, serial: &str, request: &Request) {
        if let Some(link) = self.links.get_mut(serial) {
            link.taking.remove(&request.id);
            link.pending.remove(&request.id);
            link.handled.push(request.id.clone());
            link.dirty = true;
        }
    }
}

/// What to do with a request's plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Take {
    /// Its ticked lines become tasks.
    Run,
    /// A copy of that game for that device is on the list already: these.
    Listed(Vec<String>),
    /// The PC cannot bring it: a line for the log, and the bar's words.
    Cannot { log: String, bar: String },
}

/// What to do with a request's plan: run its ticked lines, wait for the copy listed already, or say why it cannot be brought.
pub fn take_plan(rows: &[Task], serial: &str, device: &str, request: &Request, p: &Plan) -> Take {
    let listed: Vec<String> = rows
        .iter()
        .filter(|r| {
            field(r, "serial") == serial
                && field(r, "title_id") == request.title_id
                && r.kind == "copy"
                && active(r)
        })
        .map(|r| r.id.clone())
        .collect();
    if !listed.is_empty() {
        return Take::Listed(listed);
    }
    if p.lines.iter().any(|l| l.ticked && l.can) {
        return Take::Run;
    }
    let line = p.lines.first();
    let why = line
        .map(|l| l.why.clone())
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| "the PC has no files of this game".into());
    let name = line
        .map(|l| l.name.clone())
        .filter(|n| !n.is_empty() && n != &request.title_id)
        .unwrap_or_else(|| "the game".into());
    let what = if request.want == "update" {
        format!("the update of {name}")
    } else {
        name
    };
    Take::Cannot {
        log: format!(
            "[WARN] The {device} asked for {}, which the PC cannot bring: {why}",
            request.title_id
        ),
        bar: format!("Could not bring {what}: {}", lower_first(&why)),
    }
}
