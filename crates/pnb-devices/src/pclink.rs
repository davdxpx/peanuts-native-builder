// Developed by @davdxpx
//! The PC link (docs/plan/on-the-device.md, format in docs/plan/app-additions.md): what the PC tells the app, and what the app asks of
//! it.
//!
//! - ctl/pc.json, written whole (pc.json.tmp, then renamed) while a device is connected and no game runs on it: at least every
//!   [`WRITE_EVERY`] s, and at once when that device's running tasks change. It holds the bar (from the running device tasks), the
//!   offers (library games not on the device that fit, and updates the PC has) and the requests the PC took (handled).
//! - status.json › pc_requests, read with cat every [`LOOK_EVERY`] s: each new request becomes tasks for that device (copy, or
//!   update: build if needed, then copy). Nothing is ever deleted for a request.
//!
//! Nothing is written while a game runs, nor once the device left: the file goes stale and the app stops showing it. The ctl folder
//! is the app's own; the PC never makes it (one made by adb lacks the setgid bit and locks adb out of status.json).

use crate::tasks::{self, Plan, PlanDevice};
use crate::transfers::{self, device_path};
use crate::{Adb, Error, Result, list, num, obj, s, truthy};
use pnb_adb::{control, words};
use pnb_core::Task;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub const LOOK_EVERY: f64 = 5.0;
pub const WRITE_EVERY: f64 = 30.0;
pub const WANTS: [&str; 2] = ["copy", "update"];
/// A pulled cable would cut these short: the bar adds "Do not unplug".
pub const HOLD: [&str; 2] = ["copy", "saves"];

fn bar_words(kind: &str, name: &str) -> String {
    match kind {
        "copy" => format!("Copying {name}"),
        "saves" => format!("Bringing the save of {name}"),
        "clean" => "Cleaning up".into(),
        "move" => "Moving game files to the PC".into(),
        _ => "Telling the app about the new games".into(),
    }
}

// ---- The file, without a window ----

/// pc.json › bar.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Bar {
    pub text: String,
    pub progress: f64,
    pub hold: bool,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round_ties_even() / 100.0
}

fn field<'a>(t: &'a Task, key: &str) -> &'a str {
    t.extra.get(key).and_then(Value::as_str).unwrap_or("")
}

/// pc.json › bar for one device from the Tasks list's rows: the device task that runs, else the build a copy for it waits on, else
/// None. `run`: the ids the list ran in this round; `building`: the build that runs now, `overall` its progress.
pub fn bar(
    rows: &[Task],
    serial: &str,
    run: &[String],
    building: &str,
    overall: f64,
) -> Option<Bar> {
    let mine: Vec<&Task> = rows
        .iter()
        .filter(|r| field(r, "serial") == serial && tasks::DEVICE_KINDS.contains(&r.kind.as_str()))
        .collect();
    let Some(now) = mine.iter().find(|r| field(r, "state") == "running") else {
        let wait = mine.iter().find(|r| {
            r.kind == "copy"
                && field(r, "state") == "waiting"
                && !building.is_empty()
                && list(&r.extra, "after")
                    .iter()
                    .any(|a| a.as_str() == Some(building))
        })?;
        return Some(Bar {
            text: format!("Building {}", field(wait, "name")),
            progress: round2(overall),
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
        let active = |r: &Task| matches!(field(r, "state"), "waiting" | "running");
        let copies: Vec<&&Task> = mine
            .iter()
            .filter(|r| r.kind == "copy" && (run.contains(&r.id) || active(r)))
            .collect();
        if copies.len() > 1 {
            let done = copies.iter().filter(|r| !active(r)).count();
            text += &format!(" ({} of {})", done + 1, copies.len());
        }
    }
    Some(Bar {
        text,
        progress: round2(num(obj(&now.extra, "progress"), "fraction")),
        hold: HOLD.contains(&now.kind.as_str()),
    })
}

/// pc.json › offers: one game.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Offer {
    pub title_id: String,
    pub name: String,
    pub version: String,
    pub bytes: u64,
    /// new or update.
    pub kind: String,
}

/// pc.json › offers. `records`: the library as the Tasks list judged it (state, inputsOk, copySize); `games`: the device's, as the
/// inventory's findings list them. new: a game the device lacks whose pack is on the PC and fits; update: a game the inventory says
/// the PC has newer.
pub fn offers(records: &[Map<String, Value>], games: &[Value], free: u64) -> Vec<Offer> {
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
        let Some(r) = tasks::best(
            records,
            &tid,
            g.and_then(|g| g.get("version")).and_then(Value::as_u64),
        ) else {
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
            version: s(r, "version").into(),
            bytes,
            kind: (if g.is_some() { "update" } else { "new" }).into(),
            title_id: tid,
        });
    }
    out
}

/// pc.json.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Document {
    pub schema: u32,
    /// Milliseconds since 1970.
    pub written: u64,
    pub pc: String,
    pub bar: Option<Bar>,
    pub offers: Vec<Offer>,
    pub handled: Vec<String>,
}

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

/// The plan for one request: copy brings the library's pack (built first when it is out of date), update the newer one the PC has.
/// `version`: the device's own of that game, for an update.
pub fn request_plan(
    device: &PlanDevice,
    request: &Request,
    records: &[Map<String, Value>],
    version: Option<u64>,
) -> Plan {
    let update = request.want == "update";
    let game = json!({"title_id": request.title_id, "name": request.title_id, "version": if update { version } else { None },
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
    /// A game runs.
    pub game: bool,
    pub requests: Vec<Request>,
    /// On the first look: the handled ids of the pc.json there, so a restarted builder does not take a request twice.
    pub handled: Option<Vec<String>>,
}

/// On a thread, one look. Only cat, pidof and dumpsys: nothing is sent to the app.
pub fn read(adb: &Adb, transport: &str, package: &str, first: bool) -> Result<Seen> {
    let Some(status) = control::read_status(adb, transport, package)? else {
        return Ok(Seen::default());
    };
    let game = truthy(obj(&status, "game"), "running")
        || control::game_running(adb, transport, package)?
        || control::game_in_front(adb, transport)?;
    let mut out = Seen {
        status: true,
        game,
        requests: requests(Some(&status)),
        handled: None,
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
    }
    Ok(out)
}

/// pc.json whole: pushed as pc.json.tmp, then renamed in place, so the app never reads half a file. `local`: the PC's copy.
pub fn write(
    adb: &Adb,
    transport: &str,
    package: &str,
    doc: &Document,
    local: &Path,
) -> Result<()> {
    let fin = device_path(&format!("{}/pc.json", ctl_dir(package)), 3)?;
    let tmp = format!("{fin}.tmp");
    let text = serde_json::to_string(doc).map_err(|e| Error::Transfer(e.to_string()))?;
    if let Some(dir) = local.parent() {
        std::fs::create_dir_all(dir).map_err(|e| Error::Transfer(e.to_string()))?;
    }
    std::fs::write(local, text).map_err(|e| Error::Transfer(e.to_string()))?;
    adb.push(transport, local, &tmp, 0o644, None)?;
    // readable for all before the rename: a file left 0660 by the device's FUSE is one the app cannot read
    for line in [
        format!("chmod 644 {}", words::quote(&tmp)),
        format!("mv -f {} {}", words::quote(&tmp), words::quote(&fin)),
    ] {
        let r = adb.shell(transport, &line, crate::SHELL)?;
        if !r.ok() {
            let said = format!("{}{}", r.out, r.err).trim().to_string();
            return Err(Error::adb(if said.is_empty() {
                format!(
                    "{} ended with {}",
                    line.split(' ').next().unwrap_or(""),
                    r.code.map_or("None".into(), |c| c.to_string())
                )
            } else {
                said
            }));
        }
    }
    Ok(())
}

// ---- The window's side ----

/// What one connection of a device needs: kept only while it is connected.
#[derive(Clone, Debug)]
pub struct Link {
    pub transport: String,
    /// The requests taken, written back as handled.
    pub handled: Vec<String>,
    taking: HashSet<String>,
    pub offers: Vec<Offer>,
    /// The bar last written.
    pub bar: Option<Bar>,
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
            offers: vec![],
            bar: None,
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
}

/// On a thread: the look, and pc.json written when it is due and no game runs. Returns what was seen and the handled ids kept (None:
/// nothing was written or looked at further).
pub fn cycle(adb: &Adb, data: &Path, pc: &str, job: &Cycle) -> Result<(Seen, Option<Vec<String>>)> {
    let seen = read(adb, &job.transport, &job.package, job.first)?;
    if !seen.status || seen.game {
        return Ok((seen, None));
    }
    let listed: HashSet<&str> = seen.requests.iter().map(|r| r.id.as_str()).collect();
    let mut kept = Vec::new();
    for h in seen.handled.iter().flatten().chain(&job.handled) {
        if listed.contains(h.as_str()) && !kept.contains(h) {
            kept.push(h.clone()); // the app dropped the others already
        }
    }
    if job.due {
        let doc = document(pc, job.bar.clone(), job.offers.clone(), &kept, None);
        write(
            adb,
            &job.transport,
            &job.package,
            &doc,
            &crate::device_dir(data, &job.serial).join("pc.json"),
        )?;
    }
    Ok((seen, Some(kept)))
}

/// Looks at each connected device every [`LOOK_EVERY`] s and keeps its pc.json fresh. Only the window's thread changes it; the adb
/// work runs on threads, one at a time per device.
#[derive(Default)]
pub struct PcLink {
    pub links: HashMap<String, Link>,
}

impl PcLink {
    /// The connected devices (serial, transport): a device that left is dropped, a new connection starts afresh. Returns the
    /// serials whose offers are to be made again ([`offers`], then [`PcLink::set_offers`]).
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
        if let Some(link) = self.links.get_mut(serial)
            && link.offers != offers
        {
            link.offers = offers;
            link.dirty = true;
        }
    }

    /// pc.json is written at the next look, whatever changed.
    pub fn write_soon(&mut self, serial: &str) {
        if let Some(link) = self.links.get_mut(serial) {
            link.dirty = true;
        }
    }

    /// One look at the device; pc.json is written when it is due, the bar changed or a request was taken. `look: false`: only when a
    /// write is due (a task started or ended). `package`: the device's app ("" for none: nothing happens).
    pub fn cycle(
        &mut self,
        serial: &str,
        package: &str,
        bar_now: Option<Bar>,
        look: bool,
    ) -> Option<Cycle> {
        let link = self.links.get_mut(serial)?;
        if package.is_empty() {
            return None;
        }
        let due = link.dirty
            || bar_now != link.bar
            || link
                .written
                .is_none_or(|w| w.elapsed() >= Duration::from_secs_f64(WRITE_EVERY));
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
            offers: link.offers.clone(),
            handled: link.handled.clone(),
        })
    }

    /// The look's answer. Returns the new requests to take ([`PcLink::take`]) and whether to look again at once.
    pub fn cycled(
        &mut self,
        job: &Cycle,
        got: Result<(Seen, Option<Vec<String>>)>,
    ) -> (Vec<Request>, bool) {
        let Some(link) = self
            .links
            .get_mut(&job.serial)
            .filter(|l| l.transport == job.transport)
        else {
            return (vec![], false); // it left meanwhile
        };
        link.busy = false;
        let mut take = Vec::new();
        // an error: the cable was pulled or adb hiccuped, the next look tries again
        if let Ok((seen, Some(kept))) = got {
            let listed: HashSet<&str> = seen.requests.iter().map(|r| r.id.as_str()).collect();
            let mut handled = Vec::new();
            for h in kept.iter().chain(&link.handled) {
                if listed.contains(h.as_str()) && !handled.contains(h) {
                    handled.push(h.clone()); // with any taken meanwhile
                }
            }
            link.first = false;
            if job.due {
                link.dirty = handled != kept;
                link.bar = job.bar.clone();
                link.written = Some(Instant::now());
            }
            link.handled = handled;
            take = seen
                .requests
                .into_iter()
                .filter(|r| !link.handled.contains(&r.id) && !link.taking.contains(&r.id))
                .collect();
            for r in &take {
                link.taking.insert(r.id.clone());
            }
        }
        (take, std::mem::take(&mut link.again))
    }

    /// A request taken (whatever came of it): its id goes into handled, so the app drops it, and pc.json is written again.
    pub fn taken(&mut self, serial: &str, request: &Request) {
        if let Some(link) = self.links.get_mut(serial) {
            link.taking.remove(&request.id);
            link.handled.push(request.id.clone());
            link.dirty = true;
        }
    }
}

/// What to do with a request's plan: run its ticked lines, or a line for the log saying why it cannot be brought. None when a copy
/// of that game for that device is on the list already.
pub fn take_plan(
    rows: &[Task],
    serial: &str,
    device: &str,
    request: &Request,
    p: &Plan,
) -> Option<std::result::Result<(), String>> {
    let listed = rows.iter().any(|r| {
        field(r, "serial") == serial
            && field(r, "title_id") == request.title_id
            && r.kind == "copy"
            && matches!(field(r, "state"), "waiting" | "running")
    });
    if listed {
        return None;
    }
    if p.lines.iter().any(|l| l.ticked && l.can) {
        return Some(Ok(()));
    }
    let why = p
        .lines
        .first()
        .map(|l| l.why.clone())
        .filter(|w| !w.is_empty());
    Some(Err(format!(
        "[WARN] The {device} asked for {}, which the PC cannot bring: {}",
        request.title_id,
        why.unwrap_or_else(|| "the PC has no files of this game".into())
    )))
}
