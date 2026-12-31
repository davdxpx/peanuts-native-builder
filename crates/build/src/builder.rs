// Developed by @davdxpx
//! The Build page and the Tasks list without a window: the game read from the chosen files, its build, stop, export and the copy
//! to the phone after it, and the list that runs builds one after another. Work runs on threads; the window calls [`Builder::drain`]
//! often (1.2 did every 80 ms) and redraws on the events it returns.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use crate::build::{
    self, BuildArgs, Hint, Job, JobEvent, Log, Progress, build_command, command_line,
    explain_problem, parse_progress_line,
};
use crate::game::{
    Found, FoundUpdate, Game, Importer, Packer, Reader, Support, Title, collect_import_files,
    is_game_file, judge_added, pick_update, same_file, sort_inputs, update_candidates,
};
use crate::library::{Built, Library};
use crate::queue::{BuildResult, Entry, Options, Problem, Queue};
use crate::watched::{DeviceGames, Watched};
use crate::{local_time, new_id, path_name};

/// What the window hears from the builder.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Something it shows changed: read the fields again.
    Changed,
    /// A short note at the bottom of the window.
    Toast(String),
    /// A build made a pack (once per pack); the library has it already.
    PackBuilt(Box<Built>),
    /// The taskbar button lights up once, when the list (or a build of its own) is done.
    Finished,
    /// Add update or DLC: the window opens the picker.
    MoreWanted,
    /// A watched-folder Build is ready to start: the window asks for kits if needed, then calls `build("")`.
    BuildWanted,
    /// A watched-folder multi-game drop went on the queue: the window asks for kits if needed, then calls `start_list()`.
    StartListWanted,
}

/// How a copy to the phone goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copying {
    pub done: u64,
    pub total: u64,
    /// Speed and time left, in words ("31 MB/s · 30 s left").
    pub words: String,
}

/// A copy that finished.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copied {
    pub files: u64,
    /// What was sent, in words.
    pub sent: String,
    pub took: f64,
    pub note: String,
}

/// Why a copy did not finish.
#[derive(Clone, Debug, PartialEq)]
pub enum CopyError {
    /// Stop was pressed.
    Stopped(String),
    /// The device said why, in words a player reads ("Needs 2.1 GB more on the AYN Thor").
    Transfer(String),
    /// Anything else (the cable, adb).
    Other(String),
}

/// The devices, as devices gives them: whether one is ready, and the copy of a pack.
pub trait Phone: Send + Sync {
    fn any_ready(&self) -> bool;
    fn to_phone(
        &self,
        serial: &str,
        pack: &Path,
        game: Option<&Path>,
        progress: &dyn Fn(Copying),
        stop: &dyn Fn() -> bool,
    ) -> Result<Copied, CopyError>;
}

/// The kits a build needs (the packer kit and the game's build kit), as `app` gets them through `kits`.
pub trait KitSource: Send + Sync {
    /// On a thread, before a build: makes sure the packer kit and this game's build kit are on the PC, the kit placed where the
    /// packer reads it, and gives the packer to run. `progress(step, done, total)` for the steps of [`build::KIT_STEPS`]; `stop()` asks
    /// it to end. The error is what the Build page says: (what happened, what to do).
    fn prepare(
        &self,
        title_id: &str,
        progress: &dyn Fn(&'static str, u64, u64),
        stop: &dyn Fn() -> bool,
    ) -> Result<Packer, (String, String)>;
}

/// Add update or DLC: a check runs, the files that were refused and why, the update found by itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct More {
    pub checking: bool,
    pub refused: Vec<String>,
    pub found: Option<FoundUpdate>,
}

/// What a build makes: its entry id, game, files and options (the page may show another game meanwhile).
#[derive(Clone, Debug)]
struct Snapshot {
    id: String,
    game: Game,
    inputs: Vec<String>,
    options: Options,
}

#[allow(clippy::large_enum_variant)] // a few a second at most
enum Work {
    Read(u64, Vec<Found>),
    QueueRead(String, Vec<String>, Options, Vec<Found>),
    More(
        u64,
        Game,
        Vec<String>,
        (BTreeMap<String, Vec<Title>>, BTreeMap<String, String>),
    ),
    Search(u64, Option<FoundUpdate>),
    Support(String, Support),
    Phones(String, bool),
    Copying(Copying),
    Copied(Result<Copied, CopyError>),
    Exported(Result<PathBuf, String>),
    KitStep(&'static str, u64, u64),
    Kits(String, Result<Packer, (String, String)>),
}

#[derive(Clone, Copy, PartialEq)]
enum Running {
    Build,
    Check,
}

/// Where the builder finds what it runs and keeps.
pub struct Setup {
    pub packer: Packer,
    pub importer: Option<Arc<dyn Importer>>,
    /// The builder's tools (adb, the importer), first on the packer's PATH.
    pub tools: Option<PathBuf>,
    /// The data folder (library, queue, logs, watched folders).
    pub data: PathBuf,
    /// Where the Build page keeps the games' icons while it runs.
    pub covers: PathBuf,
    pub keys: String,
    pub output: String,
    pub jobs: String,
    /// The builder's own version, and the Peanuts Native version its packer builds for.
    pub builder_version: String,
    pub peanuts: String,
}

pub struct Builder {
    pub packer: Packer,
    pub importer: Option<Arc<dyn Importer>>,
    pub tools: Option<PathBuf>,
    pub phone: Option<Arc<dyn Phone>>,
    /// Where the packer kit and the build kits come from; None runs the packer as it is (tests, a copy run from source).
    pub kits: Option<Arc<dyn KitSource>>,
    /// The kits of the build about to start are on the PC.
    kits_ready: bool,
    /// The kits are being fetched for a build.
    preparing: bool,
    pub data: PathBuf,
    pub covers: PathBuf,
    pub keys: String,
    pub output: String,
    /// When true and `output` is set, each game builds into `<output>/<game name>/`.
    pub game_folder: bool,
    pub jobs: String,
    pub builder_version: String,
    pub peanuts: String,
    /// empty, reading, ready, building, done or failed.
    pub state: &'static str,
    pub inputs: Vec<String>,
    pub game: Game,
    pub options: Options,
    pub progress: Progress,
    pub problem: Problem,
    pub result: BuildResult,
    /// "": nothing runs; export, check.
    pub busy: &'static str,
    pub more: More,
    pub log: Log,
    /// When the tool that runs started, for the clock.
    pub started: Option<Instant>,
    pub queue: Queue,
    pub library: Library,
    pub watched: Watched,
    job: Option<Job>,
    running: Running,
    copying: bool,
    copy_only: bool,
    stopping: Arc<AtomicBool>,
    problems: Vec<String>,
    steps: Vec<&'static str>,
    importing: String,
    built: Option<Snapshot>,
    read_number: u64,
    /// Build once the read ends (a watched folder's Build).
    go: bool,
    work: (Sender<Work>, Receiver<Work>),
    events: Vec<Event>,
}

impl Builder {
    pub fn new(setup: Setup) -> Self {
        let importer = setup.importer.clone();
        let probe: Arc<crate::watched::ProbeFn> =
            Arc::new(move |paths: &[String], keys: &str| match &importer {
                Some(i) => crate::game::probe(i.as_ref(), paths, keys),
                None => BTreeMap::new(),
            });
        Self {
            queue: Queue::open(&setup.data),
            library: Library::open(&setup.data, &setup.output, &setup.packer),
            watched: Watched::open(&setup.data, probe),
            packer: setup.packer,
            importer: setup.importer,
            tools: setup.tools,
            phone: None,
            kits: None,
            kits_ready: false,
            preparing: false,
            data: setup.data,
            covers: setup.covers,
            keys: setup.keys,
            output: setup.output,
            game_folder: false,
            jobs: setup.jobs,
            builder_version: setup.builder_version,
            peanuts: setup.peanuts,
            state: "empty",
            inputs: Vec::new(),
            game: Game::default(),
            options: Options::default(),
            progress: Progress::default(),
            problem: Problem::default(),
            result: BuildResult::default(),
            busy: "",
            more: More::default(),
            log: Log::default(),
            started: None,
            job: None,
            running: Running::Build,
            copying: false,
            copy_only: false,
            stopping: Arc::new(AtomicBool::new(false)),
            problems: Vec::new(),
            steps: Vec::new(),
            importing: String::new(),
            built: None,
            read_number: 0,
            go: false,
            work: channel(),
            events: Vec::new(),
        }
    }

    fn changed(&mut self) {
        if self.events.last() != Some(&Event::Changed) {
            self.events.push(Event::Changed);
        }
    }

    fn toast(&mut self, text: &str) {
        self.events.push(Event::Toast(text.into()));
    }

    fn set_state(&mut self, state: &'static str) {
        self.state = state;
        self.changed();
    }

    /// A tool or a copy runs.
    pub fn has_job(&self) -> bool {
        self.job.is_some()
            || self.copying
            || self.preparing
            || self.queue.entries.iter().any(|e| e.state == "running")
    }

    /// Something of the builder's own runs: storage deletes nothing meanwhile (the list's running covers the moment between two
    /// of its builds).
    pub fn building(&self) -> bool {
        self.has_job() || self.state == "building" || !self.busy.is_empty() || self.queue.running
    }

    fn spawn(&self, f: impl FnOnce() -> Work + Send + 'static) {
        let tx = self.work.0.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }

    fn reader_parts(&self) -> (Packer, Option<Arc<dyn Importer>>, String, PathBuf) {
        (
            self.packer.clone(),
            self.importer.clone(),
            self.keys.clone(),
            self.covers.clone(),
        )
    }

    /// Takes in what finished on the threads and what the running tool printed; returns what the window should hear.
    pub fn drain(&mut self, devices: &[DeviceGames]) -> Vec<Event> {
        self.drain_with(|| devices.to_vec())
    }

    /// Like [`Self::drain`], but only calls `devices` when a watched-folder scan just completed.
    pub fn drain_with(&mut self, devices: impl FnOnce() -> Vec<DeviceGames>) -> Vec<Event> {
        let mut took = 0;
        while let Some(job) = &self.job {
            if took >= 2000 {
                break; // a burst of output never holds the window
            }
            let Ok(event) = job.events.try_recv() else {
                break;
            };
            took += 1;
            match event {
                JobEvent::Line(line) => match self.running {
                    Running::Build => self.build_line(&line),
                    Running::Check => self.check_line(&line),
                },
                JobEvent::Done(code) => {
                    self.job = None;
                    match self.running {
                        Running::Build => self.build_done(code),
                        Running::Check => self.check_done(code),
                    }
                }
            }
        }
        while let Ok(w) = self.work.1.try_recv() {
            self.take(w);
        }
        if self.watched.drain_with(devices) {
            self.changed();
            if self.watched.again() {
                self.read_watched();
            }
        }
        if self.watched.due() {
            self.read_watched();
        }
        std::mem::take(&mut self.events)
    }

    fn take(&mut self, w: Work) {
        match w {
            Work::Read(number, found) if number == self.read_number => self.read_done(found),
            Work::QueueRead(id, paths, options, found) => {
                self.queue.entries.retain(|e| e.id != id);
                let found = if found.is_empty() {
                    vec![no_files(&paths)]
                } else {
                    found
                };
                self.say_unread(&found);
                self.queue.add_found(found, &options, &self.output);
                self.pump();
                self.changed();
            }
            Work::More(number, game, new, (read, unread)) if number == self.read_number => {
                let (ok, refused) = judge_added(&read, &unread, &new, &game);
                if ok.is_empty() {
                    self.more = More {
                        checking: false,
                        refused,
                        ..self.more.clone()
                    };
                    self.changed();
                } else {
                    self.join(&ok, refused);
                }
            }
            Work::Search(number, Some(found)) if number == self.read_number => {
                self.more.found = Some(found);
                self.changed();
            }
            Work::Support(app, support) if self.game.app == app => {
                self.game.support = support;
                self.changed();
            }
            Work::Phones(id, ready) => {
                if !self.launch(&id, ready) {
                    self.pump();
                }
            }
            Work::Copying(p) => {
                if self.state == "building" {
                    self.show_step("copy", p.done, p.total, &p.words);
                }
            }
            Work::Copied(got) => self.copied(got),
            Work::KitStep(step, done, total) => {
                if self.preparing {
                    self.show_step(step, done, total, "");
                }
            }
            Work::Kits(entry, got) => self.kits_done(&entry, got),
            Work::Exported(got) => {
                self.busy = "";
                match got {
                    Ok(p) => self.result.exported = p.to_string_lossy().into_owned(),
                    Err(e) => {
                        self.log.add(&format!("[ERROR] Export failed: {e}"), "");
                        self.toast("The export did not finish. The log says why");
                    }
                }
                self.changed();
            }
            _ => {} // a read of other files, or of the game read again meanwhile
        }
    }

    // ---- choosing a game ----

    /// Files dropped or picked. prod.keys among them is chosen; while a build or the list runs they go on the list.
    pub fn add_files(&mut self, paths: Vec<String>) {
        let (keys, paths): (Vec<String>, Vec<String>) = paths
            .into_iter()
            .partition(|p| p.to_lowercase().ends_with(".keys"));
        if let Some(k) = keys.first() {
            self.set_keys(k);
            self.toast("prod.keys chosen");
        }
        if !paths.is_empty() && (matches!(self.state, "building" | "reading") || self.queue.running)
        {
            self.queue_read(paths); // on the list: the build that runs goes on
            return;
        }
        if paths.is_empty() || !self.busy.is_empty() {
            return;
        }
        // more files for the game that is shown (its update, its DLC) join it, unless it is finished
        let add = self.state == "ready"
            && self.game.kind == "files"
            && paths
                .iter()
                .all(|p| !collect_import_files(std::slice::from_ref(p)).is_empty());
        if add {
            self.join(&paths, Vec::new());
        } else {
            self.inputs = paths;
            self.read_inputs();
        }
    }

    pub fn set_keys(&mut self, keys: &str) {
        self.keys = keys.into();
        self.changed();
        if !self.inputs.is_empty() && matches!(self.state, "empty" | "failed") {
            self.read_inputs();
        }
    }

    pub fn set_output(&mut self, output: &str) {
        self.output = output.into();
        self.refresh_space();
    }

    pub fn set_game_folder(&mut self, on: bool) {
        self.game_folder = on;
    }

    /// New options from the page; a picked update is checked against the profile.
    pub fn set_options(&mut self, options: Options) {
        let update = options.update != self.options.update;
        self.options = options;
        self.changed();
        if update {
            self.refresh_support();
        }
    }

    /// Files join the game that is shown, which is read again with them on its card.
    fn join(&mut self, paths: &[String], refused: Vec<String>) {
        let have: Vec<String> = self.inputs.iter().map(|p| same_file(p)).collect();
        self.inputs.extend(
            paths
                .iter()
                .filter(|p| !have.contains(&same_file(p)))
                .cloned(),
        );
        self.read(true);
        self.more.refused = refused;
    }

    /// Files can join the game that is shown: a game read from its files, and nothing runs or reads.
    fn adding(&self) -> bool {
        self.state == "ready"
            && self.game.kind == "files"
            && self.busy.is_empty()
            && !self.has_job()
            && !self.more.checking
    }

    /// Add update or DLC: the picked files are read, and those that are an update or DLC of this game join it.
    pub fn add_more(&mut self, paths: Vec<String>) {
        let paths: Vec<String> = paths
            .into_iter()
            .filter(|p| is_game_file(Path::new(p)))
            .collect();
        if paths.is_empty() || !self.adding() {
            return;
        }
        let have: Vec<String> = sort_inputs(&self.inputs)
            .2
            .iter()
            .map(|p| same_file(p))
            .collect();
        let new: Vec<String> = paths
            .into_iter()
            .filter(|p| !have.contains(&same_file(p)))
            .collect();
        if new.is_empty() {
            self.more.refused = vec!["These files are in this game already.".into()];
            self.changed();
            return;
        }
        let (number, game, (_, importer, keys, _)) =
            (self.read_number, self.game.clone(), self.reader_parts());
        self.more.checking = true;
        self.more.refused.clear();
        self.changed();
        self.spawn(move || {
            let read = importer
                .map(|i| crate::game::probe_told(i.as_ref(), &new, &keys))
                .unwrap_or_default();
            Work::More(number, game, new, read)
        });
    }

    /// Add it: the update the search found joins the game.
    pub fn add_found(&mut self) {
        if let Some(found) = self.more.found.clone().filter(|_| self.adding()) {
            self.join(&[found.file], Vec::new());
        }
    }

    /// A file leaves the game, which is read again without it. The last file stays: Another game is for that.
    pub fn remove_file(&mut self, path: &str) {
        if !self.adding() {
            return;
        }
        let files = sort_inputs(&self.inputs).2;
        let left: Vec<String> = files
            .iter()
            .filter(|p| same_file(p) != same_file(path))
            .cloned()
            .collect();
        if left.len() == files.len() || left.is_empty() {
            return;
        }
        self.inputs = left;
        self.read(true);
    }

    /// A game read without an update its profile supports: the update is looked for next to the base file, in the watched
    /// folders and in the library. Only the files whose name or record fits are read; nothing joins without Add it.
    fn look_for_update(&mut self) {
        let game = self.game.clone();
        if game.kind != "files"
            || game.support.support != "version"
            || game.support.wanted.version.is_none()
        {
            return;
        }
        let (number, inputs) = (self.read_number, sort_inputs(&self.inputs).2);
        let (watched, records) = (self.watched.files.clone(), self.library.records.clone());
        let (packer, importer, keys, _) = self.reader_parts();
        self.spawn(move || {
            let candidates = update_candidates(&game, &inputs, &watched, &records);
            if candidates.is_empty() {
                return Work::Search(number, None);
            }
            let paths: Vec<String> = candidates.iter().map(|(p, _)| p.clone()).collect();
            let read = importer
                .map(|i| crate::game::probe(i.as_ref(), &paths, &keys))
                .unwrap_or_default();
            Work::Search(
                number,
                pick_update(&read, &candidates, &game, &packer.builds(&game.app)),
            )
        });
    }

    /// Another game: the page is empty again.
    pub fn clear_game(&mut self) {
        self.read_number += 1;
        self.inputs.clear();
        self.more = More::default();
        self.game = Game::default();
        self.problem = Problem::default();
        self.result = BuildResult::default();
        self.progress = Progress::default();
        self.options = Options {
            push: self.options.push,
            serial: self.options.serial.clone(),
            ..Options::default()
        };
        self.set_state("empty");
    }

    fn read_inputs(&mut self) {
        self.read(false);
    }

    /// Reads the files. In place, the game that is shown stays on its card while they are read (`more.checking`) and the card
    /// changes once the read is done; otherwise the page shows the read.
    fn read(&mut self, in_place: bool) {
        self.read_number += 1;
        let (number, inputs) = (self.read_number, self.inputs.clone());
        self.problem = Problem::default();
        self.more = More::default();
        self.options.update.clear();
        if in_place && self.state == "ready" {
            self.more.checking = true;
            self.changed();
        } else {
            self.set_state("reading");
        }
        let (packer, importer, keys, covers) = self.reader_parts();
        self.spawn(move || {
            let reader = Reader {
                packer: &packer,
                importer: importer.as_deref(),
                keys: &keys,
                covers: &covers,
            };
            Work::Read(number, reader.inspect(&inputs))
        });
    }

    /// Files that went on the list with their games and could not be read.
    fn say_unread(&mut self, found: &[Found]) {
        let unread: Vec<String> = found.iter().flat_map(|f| f.unread.clone()).collect();
        if !unread.is_empty() {
            self.toast(&unread.join("\n"));
        }
    }

    fn read_done(&mut self, mut found: Vec<Found>) {
        self.more.checking = false;
        if found.len() > 1 {
            // files of several games: one entry each
            let options = self.options.clone();
            self.say_unread(&found);
            self.queue.add_found(found, &options, &self.output);
            self.clear_game();
            if std::mem::take(&mut self.go) && self.queue.waiting() > 0 {
                self.events.push(Event::StartListWanted); // several games: they went on the list
            }
            return;
        }
        let f = found.pop().unwrap_or_else(|| no_files(&self.inputs));
        if let Some((title, advice)) = f.problem {
            self.go = false; // the page says why it cannot be built
            self.problem = Problem {
                title,
                advice,
                keys: f.need_keys,
                stopped: false,
            };
            self.set_state("empty");
            return;
        }
        self.game = f.game;
        if !f.unread.is_empty() {
            self.go = false; // a file picked with the game is not in it: the player sees that before a build
            self.more.refused = f.unread;
        }
        self.refresh_space();
        self.set_state("ready");
        self.look_for_update();
        let s = &self.game.support.support;
        let buildable = (s == "ready" || s == "version" && self.options.any_version)
            && self.game.tight != Some(true);
        if std::mem::take(&mut self.go) && buildable {
            self.events.push(Event::BuildWanted); // otherwise the page says why it cannot be built
        }
    }

    /// New game tables (a kit index fetched or refreshed): the game that is shown is read again on its card, so its versions and
    /// whether it builds follow them.
    pub fn set_tables(&mut self, tables: crate::game::Tables) {
        if self.packer.tables == tables {
            return;
        }
        self.packer.tables = tables;
        if self.state == "ready"
            && !self.inputs.is_empty()
            && self.busy.is_empty()
            && !self.has_job()
        {
            self.read(true);
        }
    }

    /// The game's support again, for the update picked (or the game tables changed).
    pub fn refresh_support(&mut self) {
        let app = self.game.app.clone();
        if app.is_empty() {
            return;
        }
        let picked = if !self.options.update.is_empty() {
            self.options.update.parse().ok()
        } else {
            Some(self.game.updates.first().map(|u| u.version).unwrap_or(0))
        };
        let version = match self.game.kind.as_str() {
            "nup" => self.game.number,
            "files" => picked,
            _ if self.game.updates.is_empty() => None,
            _ => picked,
        };
        let packer = self.packer.clone();
        self.spawn(move || Work::Support(app.clone(), packer.support(&app, version)));
    }

    /// What the import writes against what is free where it writes (only a game from its files is imported).
    fn refresh_space(&mut self) {
        if self.game.kind == "files" {
            self.game = std::mem::take(&mut self.game).with_space(&self.output);
            self.changed();
        }
    }

    // ---- building ----

    /// Builds the game on the page; entry: the list's entry it is (the list calls it so). False when it did not start.
    pub fn build(&mut self, entry: &str) -> bool {
        if self.inputs.is_empty()
            || self.has_job()
            || self.more.checking
            || matches!(self.state, "building" | "reading")
        {
            return false;
        }
        if self.game.support.members.is_empty()
            && let Ok(id) = u64::from_str_radix(&self.game.app, 16)
        {
            let base_app = format!("{:016X}", id & !0xF);
            let members = self.packer.members(&base_app);
            if members.iter().any(|m| m.app == self.game.app) {
                self.game.app = base_app;
                self.game.support.members = members;
            }
        }
        if let Some(kits) = self.kits.clone()
            && !self.kits_ready
        {
            self.prepare(kits, entry);
            return true;
        }
        let continuing = self.kits_ready;
        let kept_started = continuing.then_some(self.started).flatten();
        self.kits_ready = false;
        let o = self.options.clone();
        let out_dir = game_output_dir(&self.output, self.game_folder, &self.game);
        let args = BuildArgs {
            inputs: self.inputs.clone(),
            keys: self.keys.clone(),
            output: out_dir.clone(),
            importer: self
                .importer
                .as_ref()
                .and_then(|i| i.path().map(Path::to_path_buf)),
            update: o.update.clone(),
            jobs: self.jobs.clone(),
            no_shaders: o.no_shaders,
            any_version: o.any_version,
            force_nup: o.force_nup,
            dry_run: o.dry_run,
            own_profile: self.packer.own_profile(&self.game.app),
            collection: !self.game.support.members.is_empty(),
            made_by: format!("Peanuts Native Builder {}", self.builder_version)
                .trim()
                .into(),
            ..BuildArgs::default() // Copy to the phone runs after the build, through devices
        };
        let cmd = match build_command(&self.packer, &args) {
            Ok(cmd) => cmd,
            Err(e) => {
                self.toast(&e);
                return false;
            }
        };
        if !out_dir.is_empty() && std::fs::create_dir_all(&out_dir).is_err() {
            self.toast("The folder to save to cannot be made. Choose another one in Files");
            return false;
        }
        let id = if entry.is_empty() {
            new_id()
        } else {
            entry.into()
        };
        self.built = Some(Snapshot {
            id: id.clone(),
            game: self.game.clone(),
            inputs: self.inputs.clone(),
            options: o.clone(),
        });
        self.queue.open_log(&id, &command_line(&cmd));
        self.steps = build::build_steps(self.game.kind == "files", o.no_shaders, o.push);
        if self.kits.is_some() {
            // the kits' steps stay on the list, done
            self.steps.splice(0..0, build::KIT_STEPS);
        }
        self.importing.clear();
        self.log.clear();
        self.problems.clear();
        self.result = BuildResult::default();
        self.problem = Problem::default();
        let first = self.steps[if self.kits.is_some() {
            build::KIT_STEPS.len()
        } else {
            0
        }];
        if continuing {
            if let Some(p) = self
                .progress
                .step(&self.steps, true, first, 0, 0, "", Instant::now())
            {
                self.progress = p;
                self.changed();
            }
        } else {
            self.show_step(first, 0, 0, "");
        }
        self.set_state("building");
        let repo = self.packer.repo.clone();
        self.start(&cmd, &repo, Running::Build);
        if let Some(started) = kept_started {
            self.started = Some(started);
        }
        true
    }

    /// The kits a build needs, fetched on a thread as its first steps; the build goes on once they are on the PC.
    fn prepare(&mut self, kits: Arc<dyn KitSource>, entry: &str) {
        let o = &self.options;
        self.steps = build::build_steps(self.game.kind == "files", o.no_shaders, o.push);
        self.steps.splice(0..0, build::KIT_STEPS);
        self.log.clear();
        self.problems.clear();
        self.result = BuildResult::default();
        self.problem = Problem::default();
        self.preparing = true;
        self.stopping.store(false, Ordering::SeqCst);
        self.started = Some(Instant::now());
        self.show_step("packer", 0, 0, "");
        self.set_state("building");
        let (tx, app, stopping, entry) = (
            self.work.0.clone(),
            self.game.app.clone(),
            self.stopping.clone(),
            entry.to_string(),
        );
        std::thread::spawn(move || {
            let shown = tx.clone();
            let progress = move |step: &'static str, done: u64, total: u64| {
                let _ = shown.send(Work::KitStep(step, done, total));
            };
            let got = kits.prepare(&app, &progress, &|| stopping.load(Ordering::SeqCst));
            let _ = tx.send(Work::Kits(entry, got));
        });
    }

    fn kits_done(&mut self, entry: &str, got: Result<Packer, (String, String)>) {
        self.preparing = false;
        let stopped = self.stopping.load(Ordering::SeqCst);
        match got {
            Ok(packer) if !stopped => {
                if !packer.peanuts.is_empty() {
                    self.peanuts = packer.peanuts.clone(); // what the pack is recorded as built for
                }
                // the game tables stay where they came from (the kit index)
                self.packer = Packer {
                    tables: std::mem::take(&mut self.packer.tables),
                    ..packer
                };
                self.kits_ready = true;
                self.state = "ready";
                if !self.build(entry) {
                    // it said why; the list goes on with the next game
                    self.kits_ready = false;
                    self.started = None;
                    self.set_state("ready");
                    if !entry.is_empty() {
                        self.problem = Problem {
                            title: "The build did not start".into(),
                            advice:
                                "Look at Save to: the folder has to be there and allow writing."
                                    .into(),
                            ..Problem::default()
                        };
                        if !self.after_build(entry, Some(1)) {
                            self.events.push(Event::Finished);
                        }
                    }
                }
            }
            got => {
                let (title, advice) = match got {
                    Err(words) if !stopped => words,
                    _ => build::explain_problem(&["stopped".into()]),
                };
                self.log.add(&format!("[ERROR] {title}. {advice}"), "");
                self.started = None;
                self.problem = Problem {
                    title,
                    advice,
                    keys: false,
                    stopped,
                };
                self.set_state("failed");
                if !entry.is_empty()
                    && self.queue.get(entry).is_some()
                    && !self.after_build(entry, Some(1))
                {
                    self.events.push(Event::Finished);
                }
            }
        }
    }

    fn show_step(&mut self, step: &str, done: u64, total: u64, count: &str) {
        if let Some(p) = self.progress.step(
            &self.steps,
            self.state == "building",
            step,
            done,
            total,
            count,
            Instant::now(),
        ) {
            self.progress = p;
            self.changed();
        }
    }

    fn build_line(&mut self, line: &str) {
        let hint = parse_progress_line(line);
        self.queue.log_line(line);
        let counting = match &hint {
            Some(Hint::Progress { step, .. }) => *step,
            _ => "",
        };
        self.log.add(line, counting);
        match hint {
            Some(Hint::Progress { step, done, total }) => self.show_step(step, done, total, ""),
            Some(Hint::Step(step)) if step != self.progress.step => self.show_step(step, 0, 0, ""),
            Some(Hint::Problem(text)) => self.problems.push(text),
            Some(Hint::PackOut(path, of)) => {
                if self.result.pack.is_empty() {
                    self.result.pack = path.clone();
                }
                self.result.packs.push((of, path));
            }
            Some(Hint::GameOut(path)) => self.result.game = path,
            _ => {
                if let Some(nup) = line.strip_prefix("importing into ") {
                    self.importing = nup.trim().into();
                }
            }
        }
        self.changed();
    }

    fn build_done(&mut self, code: i32) {
        let o = self
            .built
            .as_ref()
            .map(|b| b.options.clone())
            .unwrap_or_default();
        let pack = self.result.pack.clone();
        if code == 0 && !o.dry_run {
            self.record_kits();
        }
        if code == 0
            && o.push
            && !o.dry_run
            && !pack.is_empty()
            && Path::new(&pack).is_dir()
            && self.phone.is_some()
        {
            self.copy_built(self.result.game.clone(), o.serial);
        } else {
            self.build_end(Some(code), None);
        }
    }

    /// Each finished pack names the kit it was built with, before it is copied anywhere.
    fn record_kits(&mut self) {
        let Some(built) = &self.built else { return };
        for (of, pack) in &self.result.packs {
            let kit = self.packer.kit_of(of, &built.game.app);
            let identity = kit.map_or("", |k| &k.identity);
            if Path::new(pack).is_dir()
                && let Err(e) = crate::library::record_kit(Path::new(pack), identity)
            {
                self.log.add(&format!("[ERROR] {pack}: {e}"), "");
            }
        }
    }

    /// Copies the finished pack to the connected device without running the build again.
    pub fn copy_to_phone(&mut self) {
        if self.state != "done"
            || self.copying
            || self.result.dry_run
            || !self.result.ready
            || self.phone.is_none()
        {
            return;
        }
        let pack = self.result.pack.clone();
        if pack.is_empty() || !Path::new(&pack).is_dir() {
            return;
        }
        self.copy_only = true;
        self.stopping.store(false, Ordering::SeqCst);
        self.started = Some(Instant::now());
        self.steps = vec!["copy"];
        self.progress = Progress::default();
        self.set_state("building");
        self.copy_built(self.result.game.clone(), self.options.serial.clone());
        self.changed();
    }

    /// Copy to the phone after the build: only what changed, never half a pack on the phone.
    fn copy_built(&mut self, game: String, serial: String) {
        self.copying = true; // Stop works while it copies
        self.show_step("copy", 0, 0, "");
        let packs: Vec<PathBuf> = self.result.packs.iter().map(|(_, p)| p.into()).collect();
        for pack in &packs {
            self.log
                .add(&format!("Copying to the phone: {}", pack.display()), "");
        }
        let (phone, stopping, tx) = (
            self.phone.clone().expect("a phone"),
            self.stopping.clone(),
            self.work.0.clone(),
        );
        self.spawn(move || {
            let shown = |p: Copying| {
                let _ = tx.send(Work::Copying(p));
            };
            let mut game = (!game.is_empty()).then(|| PathBuf::from(&game));
            let mut all: Option<Copied> = None;
            for pack in &packs {
                // the game goes once, with the first pack; a collection's other packs beside it
                let got = phone.to_phone(&serial, pack, game.take().as_deref(), &shown, &|| {
                    stopping.load(Ordering::SeqCst)
                });
                match got {
                    Ok(c) => {
                        all = Some(match all {
                            None => c,
                            Some(a) => Copied {
                                files: a.files + c.files,
                                sent: format!("{} and {}", a.sent, c.sent),
                                took: a.took + c.took,
                                note: if a.note.is_empty() { c.note } else { a.note },
                            },
                        });
                    }
                    Err(e) => return Work::Copied(Err(e)),
                }
            }
            Work::Copied(all.ok_or(CopyError::Other("no pack".into())))
        });
    }

    fn copied(&mut self, got: Result<Copied, CopyError>) {
        self.copying = false;
        if std::mem::take(&mut self.copy_only) {
            self.started = None;
            match got {
                Ok(c) => {
                    self.log.add(
                        &format!(
                            "Copied {} changed files ({}) in {:.0} s.",
                            c.files, c.sent, c.took
                        ),
                        "",
                    );
                    if !c.note.is_empty() {
                        self.log.add(&format!("[YELLOW] {}.", c.note), "");
                        self.toast(&c.note.clone());
                    } else {
                        self.toast("Copied to the phone");
                    }
                    self.result.pushed = true;
                }
                Err(CopyError::Stopped(_)) => {
                    self.log.add("Stopped copying to the phone.", "");
                    self.toast("Stopped copying to the phone");
                }
                Err(CopyError::Transfer(t)) => {
                    self.log.add(&format!("[ERROR] {t}"), "");
                    self.toast(&format!("The pack was not copied. {t}"));
                }
                Err(CopyError::Other(t)) => {
                    self.log.add(&format!("[ERROR] {t}"), "");
                    self.toast(
                        "The pack was not copied. Check the cable and that USB debugging is allowed",
                    );
                }
            }
            self.set_state("done");
            self.changed();
            return;
        }
        match got {
            Ok(c) => {
                self.log.add(
                    &format!(
                        "Copied {} changed files ({}) in {:.0} s.",
                        c.files, c.sent, c.took
                    ),
                    "",
                );
                if !c.note.is_empty() {
                    self.log.add(&format!("[YELLOW] {}.", c.note), "");
                    self.toast(&c.note.clone());
                }
                self.build_end(Some(0), None);
            }
            Err(e) => {
                let (text, stopped) = match &e {
                    CopyError::Stopped(t) => (t, true),
                    CopyError::Transfer(t) | CopyError::Other(t) => (t, false),
                };
                self.log.add(&format!("[ERROR] {text}"), "");
                let advice = match &e {
                    CopyError::Stopped(_) => "Copy it again from the Library.".to_string(),
                    CopyError::Transfer(t) => format!("{t}."),
                    CopyError::Other(_) => "Check the cable and that USB debugging is allowed, then copy it again from the Library.".into(),
                };
                let title = if stopped {
                    "The copy was stopped"
                } else {
                    "The pack was not copied to the phone"
                };
                let problem = Problem {
                    title: title.into(),
                    advice: format!("The pack itself is finished. {advice}"),
                    keys: false,
                    stopped,
                };
                self.build_end(Some(0), Some(problem));
            }
        }
    }

    fn build_end(&mut self, code: Option<i32>, copy_problem: Option<Problem>) {
        let took = self
            .started
            .take()
            .map(|s| s.elapsed().as_secs())
            .unwrap_or(0);
        let Some(built) = self.built.clone() else {
            return;
        };
        let o = &built.options;
        if code == Some(0) {
            self.result.took = if took >= 60 {
                format!("{} min {} s", took / 60, took % 60)
            } else {
                format!("{took} s")
            };
            self.result.dry_run = o.dry_run;
            self.result.pushed =
                o.push && !o.dry_run && copy_problem.is_none() && self.phone.is_some();
            self.result.ready =
                !self.result.pack.is_empty() && Path::new(&self.result.pack).is_dir();
            let failed = copy_problem.is_some();
            if let Some(p) = copy_problem {
                self.problem = p;
            }
            self.set_state(if failed { "failed" } else { "done" });
            if self.result.ready && !o.dry_run {
                let g = &built.game;
                for (of, pack) in self.result.packs.clone() {
                    let member = g.support.members.iter().find(|m| m.app == of);
                    let app = member.map_or(&g.app, |m| &m.app);
                    let made = Built {
                        app: app.clone(),
                        name: member.map_or(&g.name, |m| &m.name).clone(),
                        version: g.version.clone(),
                        kind: g.kind.clone(),
                        dlc: g.dlc,
                        inputs: built.inputs.clone(),
                        pack,
                        game: self.result.game.clone(),
                        options: serde_json::to_value(o).unwrap_or_default(),
                        took,
                        finished: local_time("%Y-%m-%dT%H:%M:%S"),
                        builder: self.builder_version.clone(),
                        peanuts: self.peanuts.clone(),
                        kit: self.packer.kit_of(&of, &g.app).cloned(),
                    };
                    let cover = self.covers.join(format!("{}.png", g.app));
                    if let Err(e) = self.library.add(&made, &self.packer.repo, Some(cover)) {
                        self.log.add(&format!("[ERROR] {e}"), "");
                    }
                    self.events.push(Event::PackBuilt(Box::new(made)));
                }
            }
        } else {
            let stopping = self.stopping.load(Ordering::SeqCst);
            if stopping && !self.importing.is_empty() {
                let nup = PathBuf::from(&self.importing);
                std::thread::spawn(move || build::drop_unfinished_import(&nup));
            }
            // the [RED] lines, and the last lines before them for what a tool said when it fell over
            let (title, advice) = if stopping {
                explain_problem(&["stopped".into()])
            } else {
                let mut lines = self.log.lines[self.log.lines.len().saturating_sub(40)..].to_vec();
                lines.extend(self.problems.iter().cloned());
                explain_problem(&lines)
            };
            let end = if stopping {
                "Stopped.".to_string()
            } else {
                format!("Exited with code {}.", code.unwrap_or(-1))
            };
            self.log.add(&end, "");
            self.problem = Problem {
                title,
                advice,
                keys: false,
                stopped: stopping,
            };
            self.set_state("failed");
        }
        let code = if code == Some(0) && self.state == "failed" {
            Some(1)
        } else {
            code
        }; // the copy failed
        if !self.after_build(&built.id, code) {
            self.events.push(Event::Finished);
        }
    }

    /// Runs a tool in `cwd`; its lines and its end come back through `drain`, in order.
    fn start(&mut self, cmd: &[String], cwd: &Path, running: Running) {
        self.stopping.store(false, Ordering::SeqCst);
        self.started = Some(Instant::now());
        self.running = running;
        self.log.add(&format!("$ {}", command_line(cmd)), "");
        let base: Vec<(String, String)> = std::env::vars().collect();
        let env = build::tool_env(&self.packer, self.tools.as_deref(), base);
        self.job = Some(Job::start(cmd, cwd, &env));
    }

    /// Stop: the tool and everything it started end, or the copy stops at its next block.
    pub fn stop(&mut self) {
        if !self.has_job() || self.stopping.load(Ordering::SeqCst) {
            return;
        }
        self.stopping.store(true, Ordering::SeqCst);
        self.progress.stopping = true;
        self.changed();
        if let Some(job) = &self.job {
            job.stop();
        }
    }

    /// The window closes over a running build.
    pub fn stop_now(&mut self) {
        self.queue.closing();
        self.stopping.store(true, Ordering::SeqCst);
        if let Some(job) = self.job.take() {
            job.stop();
            let _ = job.events.iter().find(|e| matches!(e, JobEvent::Done(_))); // it ends at once
        }
        if !self.importing.is_empty() {
            build::drop_unfinished_import(Path::new(&self.importing)); // before a build end could clean up
        }
        self.watched.close();
    }

    /// Check the files: the importer reads every file of the game through.
    pub fn check_files(&mut self) {
        let files = collect_import_files(&self.inputs);
        let importer = self
            .importer
            .as_ref()
            .and_then(|i| i.path().map(Path::to_path_buf));
        let (Some(importer), false, "ready", false) =
            (importer, self.has_job(), self.state, files.is_empty())
        else {
            return;
        };
        let Ok(cmd) = crate::game::build_check_command(&importer, &self.keys, &files) else {
            return;
        };
        self.log.clear();
        self.progress = Progress {
            label: "Checking the files".into(),
            ..Progress::default()
        };
        self.busy = "check";
        self.changed();
        // the check needs only the importer: it runs in the data folder, which is there before the packer is
        let _ = std::fs::create_dir_all(&self.data);
        let data = self.data.clone();
        self.start(&cmd, &data, Running::Check);
    }

    fn check_line(&mut self, line: &str) {
        let hint = parse_progress_line(line);
        let counted = matches!(hint, Some(Hint::Progress { .. }));
        self.log.add(line, if counted { "check" } else { "" });
        if let Some(Hint::Progress { done, total, .. }) = hint
            && total > 0
        {
            self.progress.fraction = done as f64 / total as f64;
            self.progress.counted = true;
        }
        self.changed();
    }

    fn check_done(&mut self, code: i32) {
        self.started = None;
        self.busy = "";
        if code == -1 && !self.stopping.load(Ordering::SeqCst) {
            // the importer never ran: nothing is known about the files
            self.toast("The file check could not start. The log says why");
            self.changed();
            return;
        }
        self.game.checked = Some(if self.stopping.load(Ordering::SeqCst) {
            String::new()
        } else if code != 0 || self.log.lines.iter().any(|l| l.contains("DAMAGED")) {
            "bad".into()
        } else {
            "good".into()
        });
        self.changed();
    }

    /// Export the built pack, with its game file, into a folder of the user's.
    pub fn export_to(&mut self, target: &str) {
        let (packs, game) = (self.result.packs.clone(), self.result.game.clone());
        if target.is_empty() || packs.is_empty() || !self.busy.is_empty() {
            return;
        }
        self.busy = "export";
        self.changed();
        let target = PathBuf::from(target);
        self.spawn(move || {
            Work::Exported(
                packs
                    .iter()
                    .map(|(_, pack)| build::export_for_phone(&game, Path::new(pack), &target))
                    .collect::<std::io::Result<Vec<PathBuf>>>()
                    .map(|made| made.into_iter().next().unwrap_or_default())
                    .map_err(|e| e.to_string()),
            )
        });
    }

    /// The folder to show after a build: the export, or the pack's work folder.
    pub fn output_folder(&self) -> Option<PathBuf> {
        let folder = if !self.result.exported.is_empty() {
            PathBuf::from(&self.result.exported)
        } else {
            Path::new(&self.result.pack).parent()?.to_path_buf()
        };
        folder.is_dir().then_some(folder)
    }

    // ---- the list ----

    /// A drop while a build runs: read on a thread, a Reading row meanwhile. It never touches the running build.
    fn queue_read(&mut self, paths: Vec<String>) {
        let name = path_name(Path::new(&paths[0]));
        let id = self.queue.push(Entry::build(
            &name,
            paths.clone(),
            Options::default(),
            None,
            "reading",
            "",
        ));
        self.queue.save();
        self.changed();
        let options = Options {
            update: String::new(),
            ..self.options.clone()
        };
        let (packer, importer, keys, covers) = self.reader_parts();
        self.spawn(move || {
            let reader = Reader {
                packer: &packer,
                importer: importer.as_deref(),
                keys: &keys,
                covers: &covers,
            };
            let found = reader.inspect(&paths);
            Work::QueueRead(id, paths, options, found)
        });
    }

    /// Add to queue: the game on the page goes on the list without starting.
    pub fn add_current(&mut self) {
        if self.state != "ready"
            || self.more.checking
            || self.game.app.is_empty() && self.game.name.is_empty()
        {
            return;
        }
        self.queue.add(
            self.game.clone(),
            self.inputs.clone(),
            self.options.clone(),
            &self.output,
        );
        self.clear_game();
    }

    /// A finished row on the page: the result card of a ready game, the problem card of a failed one, with its log.
    pub fn open_entry(&mut self, id: &str) {
        let Some(entry) = self.queue.get(id).cloned() else {
            return;
        };
        if !entry.is_build() || !entry.finished() || self.queue.running || self.has_job() {
            return;
        }
        self.inputs = entry.inputs.clone().unwrap_or_default();
        if let Some(o) = &entry.options {
            self.options = o.clone();
        }
        self.read_number += 1; // a read of the page that still runs is not shown over it
        self.more = More::default();
        self.game = entry.game.clone().unwrap_or_default();
        self.result = entry.result.clone();
        self.problem = entry.problem.clone();
        self.progress = Progress::default();
        if entry.state == "skipped" && entry.game.is_none() {
            self.problem = Problem {
                title: entry.reason.clone(),
                advice: "Your files are unchanged. Drop them again once that is fixed.".into(),
                ..Problem::default()
            };
        }
        self.log.clear();
        for line in self.queue.read_log(id) {
            self.log.add(&line, "");
        }
        let state = match entry.state.as_str() {
            "ready" | "copied" => "done",
            "skipped" if entry.game.is_some() => "ready",
            "skipped" => "empty",
            _ => "failed",
        };
        self.set_state(state);
    }

    /// Add update or DLC on a game the list skipped for its version: the game goes back to the page and the picker opens.
    pub fn add_to(&mut self, id: &str) {
        let ok = self.queue.get(id).is_some_and(|e| {
            e.state == "skipped" && e.game.as_ref().is_some_and(|g| g.kind == "files")
        });
        if !ok {
            return;
        }
        self.open_entry(id);
        if self.state == "ready" {
            self.queue.remove(id);
            self.events.push(Event::MoreWanted);
        }
    }

    /// Start: the list runs, builds one after another. A game on the page joins it at the end.
    pub fn start_list(&mut self) {
        if self.queue.running || self.has_job() || !self.busy.is_empty() {
            return;
        }
        if self.state == "ready" && !self.game.app.is_empty() {
            self.add_current();
        }
        self.go();
    }

    /// Runs tasks added by a plan, rebuild, or PC link without touching the Build page's game.
    /// If a standalone build is running, marks the queue running so `after_build` pumps when it ends.
    pub fn run_queued(&mut self) {
        self.queue.running = true;
        self.queue.restored = 0;
        self.queue.summary = None;
        self.queue.run.clear();
        self.queue.save();
        self.pump();
        self.changed();
    }

    fn go(&mut self) {
        self.queue.running = true;
        self.queue.restored = 0;
        self.queue.summary = None;
        self.queue.run.clear();
        self.pump();
    }

    /// Stop what runs and the rest of the list: the tasks that wait stay on it.
    pub fn stop_all(&mut self) {
        self.queue.running = false;
        if let Some(d) = self.queue.devices.as_mut() {
            d.stop_all();
        }
        self.changed();
        self.stop();
    }

    /// Starts what may start now: the next build when none runs, and device tasks. Ends the run when nothing is left. The window
    /// calls it when a device comes and every 10 s while the list runs.
    pub fn pump(&mut self) {
        if !self.queue.running {
            return;
        }
        if self.queue.current.is_empty()
            && !self.has_job()
            && !matches!(self.state, "building" | "reading")
        {
            while self.queue.running && self.queue.current.is_empty() {
                match self.queue.next_build() {
                    Some(id) if !self.start_build(&id) => continue,
                    _ => break,
                }
            }
        }
        if self.queue.device_steps() {
            self.changed();
        }
        if self.queue.running && self.queue.idle() {
            self.queue.finish();
            self.changed();
        }
    }

    /// True when it runs (or looks for a phone first); false when it could not start and the next one may.
    fn start_build(&mut self, id: &str) -> bool {
        self.queue.run.push(id.into());
        self.queue.current = id.into();
        let Some(e) = self.queue.get_mut(id) else {
            return false;
        };
        e.state = "building".into();
        let o = e.options.clone().unwrap_or_default();
        self.queue.save();
        self.changed();
        if o.push && !o.dry_run {
            let phone = self.phone.clone();
            let id = id.to_string();
            self.spawn(move || Work::Phones(id, phone.is_some_and(|p| p.any_ready())));
            return true;
        }
        self.launch(id, true)
    }

    fn launch(&mut self, id: &str, phone: bool) -> bool {
        if self.queue.current != id {
            return false; // the window closes meanwhile
        }
        if !self.queue.running {
            self.queue.current.clear();
            if let Some(e) = self.queue.get_mut(id) {
                e.state = "waiting".into();
            }
            self.queue.save();
            self.changed();
            return false;
        }
        let Some(entry) = self.queue.get(id).cloned() else {
            return false;
        };
        let mut options = entry.options.clone().unwrap_or_default();
        if options.push && !phone && !options.dry_run {
            options.push = false; // the pack is kept; the row says it was not copied
            if let Some(e) = self.queue.get_mut(id) {
                e.note = "Built, not copied: no phone found".into();
            }
        }
        self.inputs = entry.inputs.clone().unwrap_or_default();
        self.options = options;
        self.read_number += 1;
        self.game = entry.game.clone().unwrap_or_default();
        self.problem = Problem::default();
        self.result = BuildResult::default();
        self.state = "ready";
        if self.build(id) {
            return true;
        }
        self.queue.current.clear();
        if let Some(e) = self.queue.get_mut(id) {
            e.state = "failed".into();
            e.reason = "The build could not start".into(); // build() said why in a toast
        }
        self.queue.save();
        self.changed();
        false
    }

    /// A build ended (one of the list's or the page's own). True when the list goes on.
    fn after_build(&mut self, id: &str, code: Option<i32>) -> bool {
        self.queue.close_log();
        let (result, problem) = (self.result.clone(), self.problem.clone());
        self.queue.record_build(id, code, &result, &problem);
        self.changed();
        if !self.queue.running {
            return false;
        }
        self.pump();
        self.queue.running
    }

    /// The list's progress on the taskbar.
    pub fn fraction(&self) -> Option<f64> {
        self.queue.fraction(if self.state == "building" {
            self.progress.overall
        } else {
            0.0
        })
    }

    // ---- watched folders ----

    /// The builder's own folders: where it saves imports, work and packs, and its data folder.
    pub fn own_folders(&self) -> Vec<String> {
        [
            self.output.clone(),
            self.data.to_string_lossy().into_owned(),
        ]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect()
    }

    /// Reads the watched folders now (on a thread).
    pub fn read_watched(&mut self) {
        let (skip, records, packer, keys) = (
            self.own_folders(),
            self.library.records.clone(),
            self.packer.clone(),
            self.keys.clone(),
        );
        self.watched.read(skip, records, packer, keys);
    }

    /// Build: the watched folders' new games go on the page or, while a build runs, on the list.
    pub fn build_watched(&mut self, devices: &[DeviceGames]) {
        if !self.busy.is_empty() {
            self.toast("Wait until the export or the check is done"); // the page takes nothing meanwhile
            return;
        }
        let found = self.watched.take(devices);
        if found.is_empty() {
            return;
        }
        let idle = !matches!(self.state, "building" | "reading") && !self.queue.running;
        if idle {
            self.clear_game();
        }
        self.go = idle;
        self.add_files(found.into_iter().flat_map(|g| g.inputs).collect());
    }
}

fn no_files(inputs: &[String]) -> Found {
    Found {
        game: Game {
            name: inputs
                .first()
                .map(|p| path_name(Path::new(p)))
                .unwrap_or_default(),
            ..Game::default()
        },
        inputs: inputs.to_vec(),
        problem: Some(("The game files could not be read".into(), String::new())),
        ..Found::default()
    }
}

/// Sanitizes a game name into a safe single folder name on both Windows and Linux.
pub fn safe_game_folder(name: &str, fallback_app: &str) -> String {
    let raw = if name.trim().is_empty() {
        fallback_app
    } else {
        name.trim()
    };
    let mut out: String = raw
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = out.trim_end_matches(['.', ' ']);
    out = trimmed.to_string();
    if out.is_empty() || out == "." || out == ".." {
        let fb = fallback_app.trim();
        out = if fb.is_empty() {
            "game".into()
        } else {
            fb.into()
        };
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

/// Effective output folder for a build: `<output>/<game name>` when per-game subfolders are enabled and `output` is set.
pub fn game_output_dir(output: &str, game_folder: bool, game: &Game) -> String {
    let trimmed = output.trim();
    if !game_folder || trimmed.is_empty() {
        return trimmed.to_string();
    }
    Path::new(trimmed)
        .join(safe_game_folder(&game.name, &game.app))
        .to_string_lossy()
        .into_owned()
}
