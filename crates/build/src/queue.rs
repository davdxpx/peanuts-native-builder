// Developed by @davdxpx
//! The Tasks list (docs/specs/build-queue.md, docs/specs/tasks.md): builds one after another, their order, queue.json and the
//! build logs. Device tasks share the list; devices runs them through [`DeviceTasks`].

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::game::{Found, Game};
use crate::{new_id, path_name};

/// States a task ends in.
pub const FINISHED: [&str; 6] = ["ready", "copied", "done", "failed", "stopped", "skipped"];
/// Build logs kept in logs/.
pub const KEEP_LOGS: usize = 50;

fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

/// A build's options, as the Build page sets them.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// The update to build ("" = the newest in the files).
    #[serde(default, deserialize_with = "lenient_string")]
    pub update: String,
    #[serde(default)]
    pub any_version: bool,
    #[serde(default)]
    pub force_nup: bool,
    #[serde(default)]
    pub no_shaders: bool,
    #[serde(default)]
    pub dry_run: bool,
    /// Copy to the phone after the build.
    #[serde(default)]
    pub push: bool,
    #[serde(default, deserialize_with = "lenient_string")]
    pub serial: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// How a build ended, for its result card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuildResult {
    /// The game's pack; a collection's first.
    pub pack: String,
    /// Every pack with the title ID it is of ("" for the game's own).
    pub packs: Vec<(String, String)>,
    pub game: String,
    pub took: String,
    pub dry_run: bool,
    pub pushed: bool,
    pub ready: bool,
    pub exported: String,
}

/// Why a build or a read stopped, in words: what happened, what to do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problem {
    pub title: String,
    pub advice: String,
    /// The problem goes away with (other) prod.keys.
    pub keys: bool,
    pub stopped: bool,
}

/// One row of the list: a build (inputs, options, game) or a device task (its fields in `extra`: serial, package, ...).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    /// 1.0 wrote builds without a kind: they read as "build".
    #[serde(default = "build_kind")]
    pub kind: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub picture: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Options>,
    /// None for a build whose files could not be read (1.2's `{}`), and for a device task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<Game>,
    /// waiting, reading, building, running, or one of [`FINISHED`].
    #[serde(default = "waiting")]
    pub state: String,
    #[serde(skip)]
    pub result: BuildResult,
    #[serde(skip)]
    pub problem: Problem,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn build_kind() -> String {
    "build".into()
}
fn waiting() -> String {
    "waiting".into()
}

impl Entry {
    pub fn build(
        name: &str,
        inputs: Vec<String>,
        options: Options,
        game: Option<Game>,
        state: &str,
        reason: &str,
    ) -> Self {
        Self {
            id: new_id(),
            kind: build_kind(),
            reason: reason.into(),
            note: String::new(),
            picture: String::new(),
            name: name.into(),
            version: String::new(),
            inputs: Some(inputs),
            options: Some(options),
            game,
            state: state.into(),
            result: BuildResult::default(),
            problem: Problem::default(),
            extra: Map::new(),
        }
    }

    pub fn is_build(&self) -> bool {
        self.kind == "build"
    }

    pub fn finished(&self) -> bool {
        FINISHED.contains(&self.state.as_str())
    }

    /// The form queue.json keeps: what is only shown (progress, the next try's time) is left out.
    fn saved(&self) -> Option<base::Task> {
        let mut v = serde_json::to_value(self).ok()?;
        if let Some(map) = v.as_object_mut() {
            for k in ["cover", "result", "problem", "progress", "retry"] {
                map.remove(k);
            }
        }
        serde_json::from_value(v).ok()
    }
}

/// Why a game cannot be built here, in the list's words ("" = it can).
pub fn skip_reason(game: &Game, options: &Options) -> &'static str {
    match game.support.support.as_str() {
        "profile" => "No profile for this game yet",
        "newer" => "Its build kit needs a newer Peanuts Native",
        "phone" => "Has to be built on the device",
        "version" if !options.any_version => "This version is not supported yet",
        _ if game.tight == Some(true) => "Not enough space",
        _ => "",
    }
}

/// 4 ready, 1 failed.
pub fn summary_words(states: &[&str], word: &str) -> String {
    let n = |s: &[&str]| states.iter().filter(|x| s.contains(x)).count();
    let counts = [
        (n(&["ready", "copied", "done"]), word),
        (n(&["failed"]), "failed"),
        (n(&["stopped"]), "stopped"),
        (n(&["skipped"]), "skipped"),
    ];
    let words: Vec<String> = counts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| format!("{n} {w}"))
        .collect();
    if words.is_empty() {
        "Nothing was built".into()
    } else {
        words.join(", ")
    }
}

/// The card a finished run leaves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub words: String,
    pub bad: bool,
    /// The builds of the run: id, name, state.
    pub games: Vec<(String, String, String)>,
}

/// Device tasks on the list (copy, clean, move, scan, saves), run by devices.
pub trait DeviceTasks: Send {
    /// Starts the device tasks that may start now and records the ones that ended; `run` gets the ids it started or ended this
    /// run. True when a row changed.
    fn step(&mut self, entries: &mut [Entry], run: &mut Vec<String>) -> bool;
    /// Stop all: the device tasks that run stop at their next block.
    fn stop_all(&mut self) {}
    /// The window closes: the device tasks that run wait again for the next start.
    fn closing(&mut self, _entries: &mut [Entry]) {}
}

/// The list. Builds are started by [`crate::builder::Builder`], which owns it.
pub struct Queue {
    pub entries: Vec<Entry>,
    /// Start was pressed and the list goes on by itself.
    pub running: bool,
    /// The entry that builds now.
    pub current: String,
    /// Tasks still waiting from the last time, until Start or Clear.
    pub restored: usize,
    pub summary: Option<Summary>,
    /// The entries this run started.
    pub run: Vec<String>,
    pub devices: Option<Box<dyn DeviceTasks>>,
    path: PathBuf,
    logs: PathBuf,
    log: Option<File>,
}

impl Queue {
    /// The list as the last start left it: the waiting tasks of queue.json (one that cannot be read is set aside).
    pub fn open(data: &Path) -> Self {
        let path = data.join("queue.json");
        let entries: Vec<Entry> = base::Task::load_all(&path)
            .into_iter()
            .filter_map(|t| {
                serde_json::to_value(t)
                    .ok()
                    .and_then(|v| serde_json::from_value::<Entry>(v).ok())
            })
            .map(|e| Entry {
                state: waiting(),
                reason: String::new(),
                ..e
            })
            .collect();
        Self {
            restored: entries.len(),
            entries,
            running: false,
            current: String::new(),
            summary: None,
            run: Vec::new(),
            devices: None,
            path,
            logs: data.join("logs"),
            log: None,
        }
    }

    pub fn logs(&self) -> &Path {
        &self.logs
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    pub fn count(&self, states: &[&str]) -> usize {
        self.entries
            .iter()
            .filter(|e| states.contains(&e.state.as_str()))
            .count()
    }

    pub fn waiting(&self) -> usize {
        self.count(&["waiting"])
    }

    /// Writes the waiting tasks to queue.json. The list still works when it cannot: it is only not kept for the next start.
    pub fn save(&self) {
        let tasks: Vec<base::Task> = self
            .entries
            .iter()
            .filter(|e| e.state == "waiting")
            .filter_map(Entry::saved)
            .collect();
        let _ = base::Task::save_all(&self.path, &tasks);
    }

    pub fn push(&mut self, entry: Entry) -> String {
        let id = entry.id.clone();
        self.entries.push(entry);
        id
    }

    /// A game on the list with the options it was added with; one that cannot be built here is marked and skipped.
    pub fn add(
        &mut self,
        game: Game,
        inputs: Vec<String>,
        options: Options,
        output: &str,
    ) -> String {
        let game = if game.kind == "files" && game.need.is_none() {
            game.with_space(output)
        } else {
            game
        };
        let reason = skip_reason(&game, &options);
        let name = if game.name.is_empty() {
            inputs
                .first()
                .map(|p| path_name(Path::new(p)))
                .unwrap_or_default()
        } else {
            game.name.clone()
        };
        let mut entry = Entry::build(
            &name,
            inputs,
            options,
            None,
            if reason.is_empty() {
                "waiting"
            } else {
                "skipped"
            },
            reason,
        );
        entry.version = game.version.clone();
        entry.picture = game.picture_file.clone().unwrap_or_default();
        entry.game = Some(Game {
            checked: None,
            ..game
        });
        let id = self.push(entry);
        self.save();
        id
    }

    /// What a read found: one entry per game, a game that could not be read marked with why.
    pub fn add_found(&mut self, found: Vec<Found>, options: &Options, output: &str) {
        for f in found {
            match f.problem {
                Some((title, _)) => {
                    let entry = Entry::build(
                        &f.game.name,
                        f.inputs,
                        options.clone(),
                        None,
                        "skipped",
                        &title,
                    );
                    self.push(entry);
                    self.save();
                }
                None => {
                    self.add(f.game, f.inputs, options.clone(), output);
                }
            }
        }
    }

    /// A waiting task one place up (-1) or down (1), past another waiting task only.
    pub fn move_by(&mut self, id: &str, by: isize) -> bool {
        let Some(i) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let j = i as isize + by;
        if j < 0
            || j as usize >= self.entries.len()
            || self.entries[i].state != "waiting"
            || self.entries[j as usize].state != "waiting"
        {
            return false;
        }
        let e = self.entries.remove(i);
        self.entries.insert(j as usize, e);
        self.save();
        true
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let Some(i) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        if matches!(
            self.entries[i].state.as_str(),
            "building" | "reading" | "running"
        ) {
            return false;
        }
        self.entries.remove(i);
        self.restored = self.restored.min(self.waiting());
        self.save();
        true
    }

    pub fn clear_finished(&mut self) {
        self.entries.retain(|e| !e.finished());
        self.summary = None;
        self.save();
    }

    pub fn clear_waiting(&mut self) {
        self.entries.retain(|e| e.state != "waiting");
        self.restored = 0;
        self.save();
    }

    /// The next build to start: the first waiting one.
    pub fn next_build(&self) -> Option<String> {
        self.entries
            .iter()
            .find(|e| e.state == "waiting" && e.is_build())
            .map(|e| e.id.clone())
    }

    /// Device tasks start or end; true when a row changed.
    pub fn device_steps(&mut self) -> bool {
        let Some(mut devices) = self.devices.take() else {
            return false;
        };
        let waiting = self
            .entries
            .iter()
            .any(|e| !e.is_build() && e.state == "waiting");
        let changed = waiting && devices.step(&mut self.entries, &mut self.run);
        self.devices = Some(devices);
        if changed {
            self.save();
        }
        changed
    }

    /// Nothing waits or runs any more.
    pub fn idle(&self) -> bool {
        !self.entries.iter().any(|e| {
            matches!(
                e.state.as_str(),
                "waiting" | "reading" | "building" | "running"
            )
        })
    }

    /// The run is over: its summary card.
    pub fn finish(&mut self) {
        let was = self.running;
        self.running = false;
        self.current.clear();
        if was && !self.run.is_empty() {
            let done: Vec<&Entry> = self
                .entries
                .iter()
                .filter(|e| self.run.contains(&e.id))
                .collect();
            let word = if done.iter().any(|e| !e.is_build()) {
                "done"
            } else {
                "ready"
            };
            let states: Vec<&str> = done.iter().map(|e| e.state.as_str()).collect();
            self.summary = Some(Summary {
                words: summary_words(&states, word),
                bad: states.contains(&"failed"),
                games: done
                    .iter()
                    .filter(|e| e.is_build())
                    .map(|e| (e.id.clone(), e.name.clone(), e.state.clone()))
                    .collect(),
            });
        }
        self.save();
    }

    /// A build of this list ended: its row's state, reason, result and problem.
    pub fn record_build(
        &mut self,
        id: &str,
        code: Option<i32>,
        result: &BuildResult,
        problem: &Problem,
    ) {
        if let Some(e) = self.get_mut(id) {
            let (state, reason) = if code == Some(0) {
                (
                    if result.pushed && result.ready {
                        "copied"
                    } else {
                        "ready"
                    },
                    String::new(),
                )
            } else if problem.stopped {
                ("stopped", String::new())
            } else {
                ("failed", problem.title.clone())
            };
            e.state = state.into();
            e.reason = reason;
            e.result = result.clone();
            e.problem = problem.clone();
        }
        if id == self.current {
            self.current.clear();
        }
        self.save();
    }

    /// The window closes over the list: the build and the device tasks that run wait again for the next start.
    pub fn closing(&mut self) {
        self.running = false;
        if let Some(mut d) = self.devices.take() {
            d.closing(&mut self.entries);
            self.devices = Some(d);
        }
        let current = std::mem::take(&mut self.current);
        if let Some(e) = self.get_mut(&current) {
            e.state = waiting();
        }
        self.save();
        self.close_log();
    }

    /// How far the whole list is, for the taskbar: tasks done plus the share of the ones running. None when it does not run.
    pub fn fraction(&self, building_overall: f64) -> Option<f64> {
        if !self.running {
            return None;
        }
        let run: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| self.run.contains(&e.id))
            .collect();
        let total = run.len() + self.waiting();
        let share = if self.current.is_empty() {
            0.0
        } else {
            building_overall
        };
        let running: f64 = run
            .iter()
            .filter(|e| e.state == "running")
            .map(|e| {
                e.extra
                    .get("progress")
                    .and_then(|p| p.get("fraction"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
            })
            .sum();
        let done = run.iter().filter(|e| e.finished()).count() as f64 + share + running;
        (total > 0).then_some(done / total as f64)
    }

    // -- logs --

    /// Each build's whole log in logs/<entry id>.log; only the newest KEEP_LOGS are kept.
    pub fn open_log(&mut self, id: &str, cmd: &str) {
        self.close_log();
        let opened = (|| -> std::io::Result<File> {
            std::fs::create_dir_all(&self.logs)?;
            let mut old: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&self.logs)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "log"))
                .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
                .collect();
            old.sort();
            let drop = old.len().saturating_sub(KEEP_LOGS - 1);
            for (_, p) in &old[..drop] {
                let _ = std::fs::remove_file(p);
            }
            let mut f = File::create(self.logs.join(format!("{id}.log")))?;
            writeln!(f, "$ {cmd}")?;
            Ok(f)
        })();
        self.log = opened.ok(); // the build runs without its file when it cannot be made
    }

    pub fn log_line(&mut self, line: &str) {
        if let Some(f) = &mut self.log
            && writeln!(f, "{line}").is_err()
        {
            self.close_log();
        }
    }

    pub fn close_log(&mut self) {
        self.log = None;
    }

    /// The newest 2000 lines of an entry's log.
    pub fn read_log(&self, id: &str) -> Vec<String> {
        let text = std::fs::read(self.logs.join(format!("{id}.log")))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let lines: Vec<String> = text.lines().map(String::from).collect();
        lines[lines.len().saturating_sub(2000)..].to_vec()
    }
}
