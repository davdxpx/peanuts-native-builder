// Developed by @davdxpx
//! The Games page: a row per game of the kit feed with everything its details show, and the downloads one after another with their
//! progress. No Qt here; `window` runs the downloads and shows the maps.

use crate::prepare::size_words;
use build::library::day;
use kits::tested::{self, Device, KitBuild, Stage};
use kits::{Error, FeedEntry, InstalledPnk, KeptKit, KitVersion};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};

/// What the PC knows beside the feed.
#[derive(Default)]
pub struct Facts {
    pub installed: HashMap<String, InstalledPnk>,
    /// Kits the user picked over the newest (`PnkFeed::held`).
    pub held: HashSet<String>,
    pub kept: HashMap<String, Vec<KeptKit>>,
    /// The versions a game builds, in words.
    pub builds: HashMap<String, String>,
    /// {title ID: why it only builds on the device}
    pub device_only: HashMap<String, String>,
    /// The newest pack of a game in the library: its record, and the kit it was built with (version, SHA-256; "" before 1.4.8).
    pub packs: HashMap<String, (String, String, String)>,
    /// Games on a device that was here.
    pub on_devices: HashSet<String>,
    pub covers: HashSet<String>,
    /// The game versions of the packs in the library.
    pub versions: HashMap<String, String>,
    /// The devices by name with their GPU and driver, the one to go by first.
    pub devices: Vec<(String, Device)>,
}

fn needs(app: Option<&str>) -> String {
    app.map_or_else(
        || "a newer Peanuts Native".into(),
        |v| format!("Peanuts Native {}", base::shown(v)),
    )
}

fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

/// The versions a game's details list, newest first.
fn versions(
    e: Option<&FeedEntry>,
    here: Option<&InstalledPnk>,
    held: bool,
    kept: &[KeptKit],
) -> Vec<Value> {
    let listed: &[KitVersion] = e.map_or(&[], |e| &e.versions);
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let used = |sha: &str| here.is_some_and(|k| same(&k.archive_sha256, sha));
    let on_pc = |sha: &str| kept.iter().any(|k| same(&k.sha256, sha));
    let newest = e.filter(|e| e.compatible).map(|e| e.sha256.as_str());
    let line = |sha: &str, version: &str, words: String, act: &str, later: bool| json!({ "sha": sha, "name": format!("Kit {version}"), "words": words, "used": used(sha), "act": act, "later": later });
    let mut out = Vec::new();
    // the one in use, when the feed does not list it: from a file, or older than what the feed keeps
    let own = here
        .filter(|k| !listed.iter().any(|v| same(&v.sha256, &k.archive_sha256)))
        .map(|k| {
            let words = if held {
                "In use, from a file you imported"
            } else {
                "In use, no longer in the list"
            };
            line(&k.archive_sha256, &k.version, words.into(), "", false)
        });
    if held {
        out.extend(own.clone());
    }
    let mut below = here.is_none(); // the versions after the one in use are older
    for v in listed {
        let date = e
            .and_then(|e| e.changes.iter().find(|c| c.version == v.kit_version))
            .map(|c| day(&c.date))
            .unwrap_or_default();
        let size = v.size.map(size_words).unwrap_or_default();
        let is_newest = newest.is_some_and(|n| same(n, &v.sha256));
        let (words, act) = if used(&v.sha256) {
            below = true;
            (joined(&["In use, signed by peanuts-kits", &date]), "")
        } else if !v.usable {
            let waits = needs(v.min_app_version.as_deref());
            if on_pc(&v.sha256) {
                (format!("On this PC, waits for {waits}"), "")
            } else {
                (format!("Waits for {waits}"), "Get it now")
            }
        } else if is_newest {
            let state = match (here.is_some(), on_pc(&v.sha256)) {
                (_, true) => "New, on this PC",
                (true, _) => "New",
                _ => "Not on this PC",
            };
            (joined(&[state, &date, &size]), "")
        } else {
            let state = if on_pc(&v.sha256) {
                "On this PC, used before"
            } else {
                "Older"
            };
            (
                joined(&[state, &date, &size]),
                if below && here.is_some() {
                    "Go back"
                } else {
                    "Use this one"
                },
            )
        };
        out.push(line(&v.sha256, &v.kit_version, words, act, !v.usable));
    }
    if !held {
        out.extend(own);
    }
    for k in kept {
        if !listed.iter().any(|v| same(&v.sha256, &k.sha256)) && !used(&k.sha256) {
            out.push(line(
                &k.sha256,
                &k.version,
                joined(&["On this PC, used before", &size_words(k.size)]),
                "Go back",
                false,
            ));
        }
    }
    out
}

/// What is new: the changes after the version in use while a newer one is there, else those of the version in use.
fn news(e: &FeedEntry, here: Option<&str>, update: bool) -> Vec<Value> {
    // the kinds of peanuts-kits' NOTES.tsv (the app's KitNotes); one of a later catalog is just its text
    let kind = |k: &str| match k {
        "new" => "New: ",
        "game" => "Game versions: ",
        "fixed" => "Fixed: ",
        "changed" => "Changed: ",
        "shaders" => "Shaders: ",
        "not" => "No longer in it: ",
        "known" => "Known issue: ",
        _ => "",
    };
    let shown = here.unwrap_or(&e.kit_version);
    e.changes
        .iter()
        .take_while(|c| !update || c.version != shown)
        .filter(|c| update || c.version == shown)
        .flat_map(|c| {
            c.lines.iter().map(move |l| {
                let by = if l.authors.is_empty() {
                    String::new()
                } else {
                    format!(" by {}", l.authors.join(", "))
                };
                json!({ "text": format!("{}{}", kind(&l.kind), l.text), "by": format!("Kit {}{by}", c.version) })
            })
        })
        .collect()
}

/// How far a kit was tried, for a game's details: what it says to each device, and every test by game version and GPU family (the
/// app's KitVersions and KitTests). `{}` when the feed does not say.
pub fn tests(
    builds: &[KitBuild],
    version: &str,
    devices: &[(String, Device)],
) -> Map<String, Value> {
    let Some(build) = tested::build_of(builds, version) else {
        return Map::new();
    };
    let me = devices.first().map(|(_, d)| d);
    let says = tested::says(build, me);
    let own = devices
        .first()
        .map_or("your GPU".into(), |(n, _)| format!("the {n}"));
    let (word, place) = says.parts(&own);
    let here: Vec<Value> = devices
        .iter()
        .map(|(name, d)| {
            let says = tested::says(build, Some(d));
            let gpu = match tested::driver_word(&d.driver) {
                "" => d.gpu.clone(),
                driver => format!("{} with {driver}", d.gpu),
            };
            json!({ "name": name, "gpu": gpu, "words": says.words("this GPU"), "tone": says.tone() })
        })
        .collect();
    let mut games: Vec<&KitBuild> = builds.iter().collect();
    // the player's version first, then the newest
    games.sort_by_key(|b| {
        (
            b.version != version,
            std::cmp::Reverse(base::version_key(&b.version)),
        )
    });
    let count: usize = builds.iter().map(|b| b.gpus.len()).sum();
    let games: Vec<Value> = games
        .into_iter()
        .map(|b| {
            let stage = Stage::of(b.status);
            let few = b.gpus.len() <= 4;
            let families: Vec<Value> = tested::families(&b.gpus, me)
                .into_iter()
                .map(|f| {
                    let best = tested::stage(f[0]);
                    let runs: Vec<Value> = f
                        .iter()
                        .map(|r| {
                            let app = r.app_version.as_deref().map(|a| format!("app {a}"));
                            let when: Vec<String> =
                                r.tested_on.as_deref().map(day).into_iter().chain(app).collect();
                            let stage = tested::stage(r);
                            json!({ "where": tested::place_words(r), "word": stage.word(), "tone": stage.tone(), "when": when.join(", ") })
                        })
                        .collect();
                    json!({
                        "name": tested::family(f[0]), "tests": if f.len() == 1 { "1 test".into() } else { format!("{} tests", f.len()) },
                        "word": best.word(), "tone": best.tone(), "open": few || me.is_some_and(|m| m.group == f[0].group), "runs": runs,
                    })
                })
                .collect();
            let note = if !b.gpus.is_empty() {
                match tested::missing(&b.gpus).as_slice() {
                    [] => String::new(),
                    some => format!("Not tried yet: {}", some.join(", ")),
                }
            } else if stage == Stage::Untested {
                stage.words().into()
            } else {
                "Nobody wrote down on which GPU.".into()
            };
            json!({ "version": b.version, "mine": b.version == version, "word": stage.word(), "tone": stage.tone(), "families": families, "note": note })
        })
        .collect();
    let mut m = Map::new();
    for (k, v) in [
        ("words", json!(says.words(&own))),
        ("word", json!(word)),
        ("place", json!(place)),
        ("means", json!(says.stage.words())),
        ("tone", json!(says.tone())),
        ("asks", json!(says.asks())),
        ("version", json!(build.version)),
        ("devices", json!(here)),
        ("games", json!(games)),
        ("count", json!(count)),
    ] {
        m.insert(k.into(), v);
    }
    m
}

/// The rows, by name: the feed's games, and those of kits on this PC the feed does not have.
pub fn rows(entries: &[FeedEntry], facts: &Facts) -> Vec<Value> {
    let mut rows: Vec<(String, Value)> = Vec::new();
    let listed: HashSet<&str> = entries.iter().map(|e| e.title_id.as_str()).collect();
    let own = facts
        .installed
        .values()
        .filter(|k| !listed.contains(k.title_id.as_str()))
        .map(|k| (k.title_id.as_str(), None));
    for (id, e) in entries
        .iter()
        .map(|e| (e.title_id.as_str(), Some(e)))
        .chain(own)
    {
        if id.eq_ignore_ascii_case("fixes") {
            continue;
        }
        let here = facts.installed.get(id);
        let held = facts.held.contains(id);
        let update = e.is_some_and(|e| {
            e.compatible
                && (e.has_update
                    || held
                        && here.is_some_and(|k| {
                            !e.versions
                                .iter()
                                .any(|v| v.sha256.eq_ignore_ascii_case(&k.archive_sha256))
                        }))
        });
        // the newest version waits for a newer app
        let waits = e
            .and_then(|e| e.versions.first())
            .filter(|v| !v.usable)
            .map(|v| (v.kit_version.clone(), v.min_app_version.clone()))
            .or_else(|| {
                e.filter(|e| !e.compatible)
                    .map(|e| (e.kit_version.clone(), e.min_app_version.clone()))
            });
        let device = facts.device_only.get(id).cloned().unwrap_or_default();
        let state = if !device.is_empty() {
            "device"
        } else if update {
            "update"
        } else if here.is_none() && e.is_some_and(|e| e.compatible) {
            "get"
        } else if waits.is_some() {
            "needs"
        } else {
            "here"
        };
        let needs_words = waits
            .as_ref()
            .and_then(|(_, app)| app.as_deref())
            .map_or_else(
                || "Needs newer app".into(),
                |v| format!("Needs {}", base::shown(v)),
            );
        let chip = match state {
            "device" => "Only on the device".to_string(),
            "update" => "Update ready".into(),
            "get" => "Not on this PC".into(),
            "needs" => needs_words.clone(),
            _ if held => "Your pick".into(),
            _ => "Up to date".into(),
        };
        let pack = facts.packs.get(id);
        let old_pack = here.zip(pack).filter(|(k, (_, _, sha))| {
            !update && !sha.is_empty() && !k.archive_sha256.eq_ignore_ascii_case(sha)
        });
        let (note, advice) = if !device.is_empty() {
            (
                "This game has to be built on the device".to_string(),
                format!("{device} The builder copies its files there."),
            )
        } else if let Some((k, (_, version, _))) = old_pack {
            (
                format!("Your pack was built with kit {version}"),
                format!(
                    "Build it again to use kit {}. The game runs as it is.",
                    k.version
                ),
            )
        } else if let (None, Some((version, app))) = (here, &waits)
            && state == "needs"
        {
            (
                format!("Kit {version} waits for {}", needs(app.as_deref())),
                "The builder takes it as soon as its packer is of that version.".into(),
            )
        } else {
            (String::new(), String::new())
        };
        let none = Vec::new();
        let name = e
            .map(|e| e.name.as_str())
            .or(here.map(|k| k.name.as_str()))
            .filter(|n| !n.is_empty())
            .unwrap_or(id);
        // the tests of the version in use, else of the one a build takes
        let tried = e.and_then(|e| {
            let of = |sha: &str| {
                let v = e
                    .versions
                    .iter()
                    .find(|v| v.sha256.eq_ignore_ascii_case(sha))?;
                v.builds.as_deref()
            };
            here.filter(|_| !update)
                .and_then(|k| of(&k.archive_sha256))
                .or_else(|| of(&e.sha256))
        });
        let builds = facts
            .builds
            .get(id)
            .filter(|b| !b.is_empty())
            .cloned()
            .or_else(|| {
                let all: Vec<&str> = tried?.iter().map(|b| b.version.as_str()).collect();
                Some(all.join(", "))
            })
            .unwrap_or_default();
        let version = facts.versions.get(id).map_or("", String::as_str);
        rows.push((
            name.to_lowercase(),
            json!({
                "app": id,
                "name": name,
                "versions": builds,
                "size": size_words(e.map(|e| e.size).filter(|n| *n > 0).or(here.map(|k| k.size)).unwrap_or(0)),
                "bytes": e.map_or(0, |e| e.size),
                "state": state,
                "needs": needs_words,
                "chip": chip,
                "note": note,
                "advice": advice,
                "here": here.is_some(),
                "update": update,
                "held": held,
                "mine": here.is_some() || pack.is_some() || facts.on_devices.contains(id),
                "pack": pack.map_or("", |p| p.0.as_str()),
                "again": old_pack.is_some(),
                "cover": if facts.covers.contains(id) { format!("image://shelf/{id}/0") } else { String::new() },
                "kits": versions(e, here, held, facts.kept.get(id).unwrap_or(&none)),
                "tests": tests(tried.unwrap_or_default(), version, &facts.devices),
                "news": e.map(|e| news(e, here.map(|k| k.version.as_str()), update)).unwrap_or_default(),
            }),
        ));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().map(|(_, v)| v).collect()
}

/// What a download brings.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Newest,
    /// A version picked in the game's details, by SHA-256.
    Version(String),
    /// A version for a newer Peanuts Native, kept until its packer is here.
    Later(String),
    Packer,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// The title ID, or "packer".
    pub app: String,
    pub name: String,
    pub size: u64,
    pub want: Want,
}

/// The downloads, one after another.
#[derive(Default)]
pub struct Jobs {
    list: VecDeque<Job>,
    running: bool,
    unpacking: bool,
    at: (u64, u64),
    /// Of this run: how many are done, how many there were, and their bytes.
    done: usize,
    total: usize,
    bytes: (u64, u64),
    /// What did not work, with why.
    pub failed: Vec<(Job, String)>,
}

impl Jobs {
    pub fn add(&mut self, job: Job) {
        if self.list.iter().any(|j| j.app == job.app) {
            return;
        }
        self.failed.retain(|(j, _)| j.app != job.app);
        self.total += 1;
        self.bytes.1 += job.size;
        self.list.push_back(job);
    }

    /// The next one to run, when none runs.
    pub fn next(&mut self) -> Option<Job> {
        if self.running {
            return None;
        }
        let job = self.list.front()?.clone();
        self.running = true;
        self.unpacking = false;
        self.at = (0, job.size);
        Some(job)
    }

    pub fn progress(&mut self, unpacking: bool, done: u64, total: u64) {
        self.unpacking = unpacking;
        self.at = (done, total);
    }

    /// The one that ran ended; `why` it did not work, None when it did or was stopped.
    pub fn ended(&mut self, why: Option<String>) {
        self.running = false;
        if let Some(job) = self.list.pop_front() {
            self.done += 1;
            self.bytes.0 += job.size;
            if let Some(why) = why {
                self.failed.push((job, why));
            }
        }
        if self.list.is_empty() {
            (self.done, self.total, self.bytes) = Default::default();
        }
    }

    /// Takes one off the list; true when it is the one that runs, which has to be stopped (`ended` then takes it off).
    pub fn drop(&mut self, app: &str) -> bool {
        if self.running && self.list.front().is_some_and(|j| j.app == app) {
            return true;
        }
        self.list.retain(|j| {
            let stays = j.app != app;
            if !stays {
                self.total -= 1;
                self.bytes.1 -= j.size;
            }
            stays
        });
        false
    }

    /// Takes off all that wait; true when one runs and has to be stopped.
    pub fn clear(&mut self) -> bool {
        let waiting: Vec<String> = self
            .list
            .iter()
            .skip(usize::from(self.running))
            .map(|j| j.app.clone())
            .collect();
        for app in waiting {
            self.drop(&app);
        }
        self.running
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    fn words(&self) -> String {
        let (done, total) = self.at;
        if self.unpacking {
            "Unpacking".into()
        } else if done == 0 {
            "Connecting".into()
        } else {
            of_words(done, total)
        }
    }

    /// `kits.work`: {busy, title, words, fraction, items: {title ID: {fraction, words}}, problem, advice}.
    pub fn show(&self) -> Map<String, Value> {
        let part = |done: u64, total: u64| {
            if total == 0 {
                0.0
            } else {
                (done as f64 / total as f64).min(1.0)
            }
        };
        let mut items = Map::new();
        for (i, j) in self.list.iter().enumerate() {
            let now = i == 0 && self.running;
            items.insert(j.app.clone(), json!({ "now": now, "fraction": if now { part(self.at.0, self.at.1) } else { 0.0 }, "words": if now { self.words() } else { "Waiting".into() } }));
        }
        let first = self.list.front();
        let title = match first {
            Some(j) if j.want == Want::Packer => format!("Downloading the {}", j.name),
            Some(_) if self.total == 1 => "Downloading 1 build kit".to_string(),
            Some(_) => format!("Downloading build kit {} of {}", self.done + 1, self.total),
            None => String::new(),
        };
        let (problem, advice) = match self.failed.as_slice() {
            [] => (String::new(), String::new()),
            [(j, why)] if j.want == Want::Packer => {
                (format!("The {} was not fetched", j.name), why.clone())
            }
            [(j, why)] => (
                format!("The kit of {} was not fetched", j.name),
                why.clone(),
            ),
            some => {
                let names: Vec<&str> = some.iter().map(|(j, _)| j.name.as_str()).collect();
                (
                    format!("{} kits were not fetched", some.len()),
                    format!("{}. {}", names.join(", "), some[some.len() - 1].1),
                )
            }
        };
        let now = part(self.at.0, self.at.1) * first.map_or(0, |j| j.size) as f64;
        let mut m = Map::new();
        m.insert("busy".into(), json!(first.is_some()));
        m.insert("title".into(), json!(title));
        m.insert(
            "words".into(),
            json!(first.map_or(String::new(), |j| if j.want == Want::Packer {
                self.words()
            } else {
                format!("{}, {}", j.name, self.words())
            })),
        );
        m.insert(
            "fraction".into(),
            json!(if self.bytes.1 == 0 {
                0.0
            } else {
                ((self.bytes.0 as f64 + now) / self.bytes.1 as f64).min(1.0)
            }),
        );
        m.insert("items".into(), Value::Object(items));
        m.insert("problem".into(), json!(problem));
        m.insert("advice".into(), json!(advice));
        m
    }
}

/// "930 KB of 1.5 MB".
pub fn of_words(done: u64, total: u64) -> String {
    let one = |n: u64| {
        if n >= 10 << 20 {
            format!("{:.0} MB", n as f64 / (1u64 << 20) as f64)
        } else if n >= 1 << 20 {
            format!("{:.1} MB", n as f64 / (1u64 << 20) as f64)
        } else {
            format!("{} KB", n.div_ceil(1024))
        }
    };
    format!("{} of {}", one(done), one(total))
}

/// The toast after one came.
pub fn done_words(job: &Job) -> String {
    match job.want {
        Want::Newest => format!("The kit of {} is on this PC", job.name),
        Want::Version(_) => format!("Builds of {} use this kit now", job.name),
        Want::Later(_) => format!("The kit of {} waits for its packer", job.name),
        Want::Packer => "The packer is on this PC".into(),
    }
}

/// Why a kit did not come, and what to do.
pub fn why(e: &Error) -> String {
    match e {
        Error::NotAllowed => "Kit downloads are not allowed. Turn them on in Settings › Kits.".into(),
        Error::Network(_) => "GitHub did not answer. The kits on this PC still build. Check the internet connection, then try again.".into(),
        Error::Io(e) => format!("It could not be saved ({e}). Check the free space on the drive with the builder's data, then try again."),
        Error::Refused(why) => {
            let mut c = why.chars();
            let first = c.next().map(|f| f.to_uppercase().collect::<String>()).unwrap_or_default();
            format!("{first}{}. Nothing was changed.", c.as_str().trim_end_matches('.'))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kits::{FeedActionKind, KitChanges, UpdateImpact};

    const ID: &str = "0100AA0000010000";

    fn version(v: &str, app: &str, usable: bool) -> KitVersion {
        serde_json::from_value(json!({ "kit_version": v, "engine_baseline": 0, "sha256": format!("sha{v}"), "download_url": "https://x/y.pnk", "size": 1 << 20, "min_app_version": app, "usable": usable })).unwrap()
    }

    fn entry(versions: Vec<KitVersion>, has_update: bool) -> FeedEntry {
        let fit = versions.iter().find(|v| v.usable);
        let e = fit.or(versions.first()).unwrap().clone();
        FeedEntry {
            title_id: ID.into(),
            name: "Moss Knight".into(),
            kit_version: e.kit_version,
            tier: "official".into(),
            tier_level: 0,
            engine_baseline: 0,
            core_api: 2,
            sha256: e.sha256,
            download_url: e.download_url,
            min_app_version: e.min_app_version,
            size: 1 << 20,
            notes: None,
            installed: has_update,
            installed_version: None,
            has_update,
            compatible: fit.is_some(),
            impact: UpdateImpact::None,
            action: FeedActionKind::Install,
            reason: None,
            versions,
            changes: vec![serde_json::from_value::<KitChanges>(json!({ "version": "1.2.4", "date": "2026-12-22", "lines": [{ "kind": "fixed", "text": "A picture", "authors": ["someone"] }] })).unwrap()],
        }
    }

    fn have(v: &str) -> Facts {
        let k = serde_json::from_value::<InstalledPnk>(json!({ "title_id": ID, "id": "x", "name": "Moss Knight", "version": v, "tier": "official", "tier_level": 0, "engine_baseline": 0, "core_api": 2, "archive_sha256": format!("sha{v}"), "size": 9, "installed_at_ms": 1 })).unwrap();
        Facts {
            installed: [(ID.to_string(), k)].into(),
            ..Facts::default()
        }
    }

    fn acts(row: &Value) -> Vec<(&str, &str)> {
        row["kits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| (k["name"].as_str().unwrap(), k["act"].as_str().unwrap()))
            .collect()
    }

    #[test]
    fn a_row_says_what_can_be_done_with_the_kit() {
        let all = || {
            vec![
                version("1.2.4", "0.2.3", true),
                version("1.2.3", "0.2.3", true),
                version("1.2.2", "0.2.3", true),
            ]
        };
        let row = rows(&[entry(all(), false)], &Facts::default()).remove(0);
        assert_eq!(
            (row["state"].as_str(), row["mine"].as_bool()),
            (Some("get"), Some(false))
        );
        assert_eq!(
            acts(&row),
            [
                ("Kit 1.2.4", ""),
                ("Kit 1.2.3", "Use this one"),
                ("Kit 1.2.2", "Use this one")
            ]
        );

        let row = rows(&[entry(all(), true)], &have("1.2.3")).remove(0);
        assert_eq!(
            (row["state"].as_str(), row["chip"].as_str()),
            (Some("update"), Some("Update ready"))
        );
        assert_eq!(
            acts(&row),
            [
                ("Kit 1.2.4", ""),
                ("Kit 1.2.3", ""),
                ("Kit 1.2.2", "Go back")
            ]
        );
        assert_eq!(row["kits"][0]["words"], "New, 22 Dec 2026, 1 MB");
        assert_eq!(row["news"][0]["text"], "Fixed: A picture");
        assert_eq!(row["news"][0]["by"], "Kit 1.2.4 by someone");

        // the pack was built with the kit before
        let mut facts = have("1.2.4");
        facts
            .packs
            .insert(ID.into(), ("p1".into(), "1.2.3".into(), "sha1.2.3".into()));
        let row = rows(&[entry(all(), false)], &facts).remove(0);
        assert_eq!(
            (row["state"].as_str(), row["again"].as_bool()),
            (Some("here"), Some(true))
        );
        assert_eq!(row["note"], "Your pack was built with kit 1.2.3");
    }

    #[test]
    fn a_version_for_a_newer_app_waits_and_a_file_can_be_switched() {
        let feed = [entry(
            vec![
                version("1.3.0", "0.2.4", false),
                version("1.2.4", "0.2.3", true),
            ],
            false,
        )];
        let row = rows(&feed, &have("1.2.4")).remove(0);
        assert_eq!(
            (row["state"].as_str(), row["chip"].as_str()),
            (Some("needs"), Some("Needs 0.2.4"))
        );
        assert_eq!(acts(&row)[0], ("Kit 1.3.0", "Get it now"));
        assert_eq!(row["kits"][0]["later"], true);

        let mut own = have("0.9.0");
        own.held.insert(ID.into());
        let row = rows(&feed, &own).remove(0);
        assert_eq!(row["state"], "update", "the published kit can replace it");
        assert_eq!(row["kits"][0]["words"], "In use, from a file you imported");

        // a kit of a game the feed does not have still has its row
        assert_eq!(rows(&[], &own)[0]["state"], "here");
    }

    #[test]
    fn a_game_says_how_far_it_was_tried_on_the_devices_here() {
        let mut v = version("1.2.4", "0.2.3", true);
        v.builds = serde_json::from_value(json!([
            { "version": "1.4.1", "status": "verified", "gpus": [
                { "gpu": "Adreno 740", "group": "adreno-7xx", "driver": "turnip", "status": "verified", "tested_on": "2026-12-24", "app_version": "0.2.3" },
                { "gpu": "Mali-G57", "group": "mali", "driver": "panvk", "status": "broken" }] },
            { "version": "1.3.0", "status": "untested" },
        ]))
        .unwrap();
        let mut facts = have("1.2.4");
        facts.versions.insert(ID.into(), "1.4.1".into());
        facts.devices = vec![
            (
                "AYN Thor".into(),
                Device::new("Adreno (TM) 740", "Turnip").unwrap(),
            ),
            ("RG406V".into(), Device::new("Mali-G57", "PanVK").unwrap()),
        ];
        let row = rows(&[entry(vec![v], false)], &facts).remove(0);
        assert_eq!(row["versions"], "1.4.1, 1.3.0");
        let t = &row["tests"];
        assert_eq!(
            (&t["words"], &t["tone"], &t["count"]),
            (&json!("Tested on the AYN Thor"), &json!("good"), &json!(2))
        );
        assert_eq!(t["devices"][1]["words"], "Does not run on this GPU");
        assert_eq!(
            (&t["word"], &t["place"]),
            (&json!("Tested"), &json!("on the AYN Thor"))
        );
        assert_eq!(
            t["games"][0]["families"][0]["runs"][0]["when"],
            "24 Dec 2026, app 0.2.3"
        );
        assert_eq!(
            t["games"][1]["note"],
            "Nobody has told us of a run on Android yet."
        );
        // a feed from before the tests says nothing
        let old = rows(
            &[entry(vec![version("1.2.4", "0.2.3", true)], false)],
            &facts,
        )
        .remove(0);
        assert_eq!(old["tests"], json!({}));
    }

    fn job(app: &str, size: u64) -> Job {
        Job {
            app: app.into(),
            name: app.into(),
            size,
            want: Want::Newest,
        }
    }

    #[test]
    fn downloads_run_one_after_another_and_say_how_far_they_are() {
        let mut j = Jobs::default();
        for (app, size) in [
            ("A", 1 << 20),
            ("B", 3 << 20),
            ("B", 3 << 20),
            ("C", 4 << 20),
        ] {
            j.add(job(app, size));
        }
        assert_eq!(j.next().unwrap().app, "A");
        assert!(j.next().is_none(), "one at a time");
        j.ended(None);
        j.next();
        j.progress(false, 3 << 19, 3 << 20);
        let s = j.show();
        assert_eq!(s["title"], "Downloading build kit 2 of 3");
        assert_eq!(s["words"], "B, 1.5 MB of 3.0 MB");
        assert_eq!(s["items"]["B"]["fraction"], 0.5);
        assert_eq!(s["items"]["C"]["words"], "Waiting");
        assert_eq!(s["fraction"], 2.5 / 8.0);

        assert!(!j.drop("C"), "a waiting one just goes");
        assert!(j.drop("B"), "the running one is stopped first");
        j.ended(Some("GitHub did not answer.".into()));
        let s = j.show();
        assert_eq!((s["busy"].as_bool(), j.is_empty()), (Some(false), true));
        assert_eq!(s["problem"], "The kit of B was not fetched");
        j.add(job("B", 1));
        assert_eq!(j.show()["problem"], "", "tried again");
        assert!(!j.clear() && j.is_empty());
    }
}
