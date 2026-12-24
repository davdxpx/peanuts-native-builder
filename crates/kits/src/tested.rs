// Developed by @davdxpx
//! How far a build kit was tried (peanuts-kits' tests.toml, which the feed brings as `builds`), in the app's own words: KitStage,
//! KitRun and KitTestReport of Peanuts Native. On the PC the phone is a device the builder knows.

use pnk::{driver_kind, gpu_name};
use pnk_format::BuildStatus;

pub use pnk::feed::{KitBuild, KitGpu};

/// peanuts-kits' form for a test report; the report goes into its field `report`.
pub const REPORT_FORM: &str =
    "https://github.com/davdxpx/peanuts-kits/issues/new?template=8_test_report.yml";
/// The answers to "How does it run?" and the status each gives a report.
pub const ANSWERS: [(&str, &str); 4] = [
    ("I can play it", "playable"),
    ("I can play it, but something is wrong", "ingame"),
    ("Only the menus or the opening", "menus"),
    ("It does not start, or it closes", "broken"),
];

/// How far a kit was tried with one version of its game, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Verified,
    Supported,
    Experimental,
    Untested,
    Broken,
}

impl Stage {
    pub fn of(status: BuildStatus) -> Self {
        match status {
            BuildStatus::Verified => Self::Verified,
            BuildStatus::Supported => Self::Supported,
            BuildStatus::Experimental => Self::Experimental,
            BuildStatus::Broken => Self::Broken,
            _ => Self::Untested,
        }
    }
    /// The word a player reads.
    pub fn word(self) -> &'static str {
        match self {
            Self::Verified => "Tested",
            Self::Supported => "Played",
            Self::Experimental => "Experimental",
            Self::Untested => "Untested",
            Self::Broken => "Does not run",
        }
    }
    /// What the word means.
    pub fn words(self) -> &'static str {
        match self {
            Self::Verified => "The game was built from this kit and played on Android.",
            Self::Supported => {
                "The game was played on Android, but only for a short time or before it had this kit."
            }
            Self::Experimental => {
                "The game starts on Android. Nobody has played further than that yet."
            }
            Self::Untested => "Nobody has told us of a run on Android yet.",
            Self::Broken => "The game was tried on Android and does not run yet.",
        }
    }
    /// Too little was tried to build it without a word.
    pub fn asks(self) -> bool {
        self >= Self::Experimental
    }
    /// The window's colour for it: good, warn, bad or "" (quiet).
    pub fn tone(self) -> &'static str {
        match self {
            Self::Verified => "good",
            Self::Supported => "",
            Self::Experimental | Self::Untested => "warn",
            Self::Broken => "bad",
        }
    }
}

const GROUPS: [(&str, &str); 6] = [
    ("adreno-8xx", "Adreno 8xx"),
    ("adreno-7xx", "Adreno 7xx"),
    ("adreno-6xx", "Adreno 6xx"),
    ("mali", "Mali"),
    ("xclipse", "Xclipse"),
    ("powervr", "PowerVR"),
];

fn place(group: &str) -> usize {
    GROUPS
        .iter()
        .position(|(g, _)| *g == group)
        .unwrap_or(GROUPS.len())
}

/// The family as a player reads it; a GPU of none goes by its own name.
pub fn family(run: &KitGpu) -> &str {
    GROUPS.get(place(&run.group)).map_or(&run.gpu, |(_, n)| n)
}

/// The driver as a player reads it, "" for one of no known kind.
pub fn driver_word(kind: &str) -> &'static str {
    match kind {
        "turnip" => "Turnip",
        "qualcomm" => "Qualcomm's driver",
        "panvk" => "PanVK",
        "arm" => "Arm's driver",
        "samsung" => "Samsung's driver",
        "radv" => "RADV",
        "imagination" => "Imagination's driver",
        _ => "",
    }
}

/// "Adreno 740 with Turnip".
pub fn place_words(run: &KitGpu) -> String {
    match driver_word(&run.driver) {
        "" => run.gpu.clone(),
        d => format!("{} with {d}", run.gpu),
    }
}

pub fn stage(run: &KitGpu) -> Stage {
    Stage::of(run.status)
}

/// The runs family by family, each best first; the device's own family comes first.
pub fn families<'a>(runs: &'a [KitGpu], me: Option<&Device>) -> Vec<Vec<&'a KitGpu>> {
    let mut sorted: Vec<&KitGpu> = runs.iter().filter(|r| !r.gpu.is_empty()).collect();
    sorted.sort_by(|a, b| {
        let key = |r: &&KitGpu| {
            (
                me.is_none_or(|m| m.group != r.group),
                place(&r.group),
                stage(r),
            )
        };
        key(a).cmp(&key(b)).then_with(|| a.gpu.cmp(&b.gpu))
    });
    let mut out: Vec<Vec<&KitGpu>> = Vec::new();
    for r in sorted {
        match out.iter_mut().find(|f| family(f[0]) == family(r)) {
            Some(f) => f.push(r),
            None => out.push(vec![r]),
        }
    }
    out
}

/// The families nobody tried the game on.
pub fn missing(runs: &[KitGpu]) -> Vec<&'static str> {
    GROUPS
        .iter()
        .filter(|(g, _)| !runs.iter().any(|r| r.group == *g))
        .map(|(_, n)| *n)
        .collect()
}

/// A device: its GPU, and the kind of driver its games start with ("" while no session says it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub gpu: String,
    pub group: String,
    pub driver: String,
}

impl Device {
    /// From the names Android and a session report give; None without a GPU.
    pub fn new(gpu: &str, driver: &str) -> Option<Self> {
        let name = Some(gpu.trim()).filter(|g| !g.is_empty()).map(gpu_name)?;
        let kind = if driver.trim().is_empty() {
            ""
        } else {
            driver_kind(driver)
        };
        Some(Self {
            gpu: name.model,
            group: name.group.into(),
            driver: kind.into(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Same,
    Family,
    OtherDriver,
    OtherGpu,
    Nowhere,
}

/// What the runs of a game version say to one device.
#[derive(Clone, Debug, PartialEq)]
pub struct Says {
    pub stage: Stage,
    pub scope: Scope,
    /// The run it rests on.
    pub run: Option<KitGpu>,
    /// It does not run here, but with this other driver it does.
    pub instead: Option<KitGpu>,
    /// How far the kit was tried anywhere.
    pub all: Stage,
}

impl Says {
    /// It is about a device like this one, so it can be relied on.
    pub fn here(&self) -> bool {
        matches!(self.scope, Scope::Same | Scope::Family)
    }
    /// Reason enough to say something before a build. That nobody tried this very GPU is none.
    pub fn asks(&self) -> bool {
        if self.here() {
            self.stage.asks()
        } else {
            self.all.asks()
        }
    }
    /// The word and where it holds: ("Tested", "on your GPU"), ("Played", "on Adreno 7xx"), ("Needs Turnip", ""). `gpu` is what a
    /// player calls their own: the app says "your GPU".
    pub fn parts(&self, gpu: &str) -> (String, String) {
        if let Some(i) = &self.instead {
            return (format!("Needs {}", driver_word(&i.driver)), String::new());
        }
        let run = self.run.as_ref();
        let place = match self.scope {
            Scope::Same => format!("on {gpu}"),
            Scope::Family | Scope::OtherGpu => {
                format!("on {}", run.map_or("other GPUs", |r| family(r)))
            }
            Scope::OtherDriver => match run.map_or("", |r| driver_word(&r.driver)) {
                "" => "with another driver".into(),
                d => format!("with {d}"),
            },
            Scope::Nowhere => String::new(),
        };
        (self.stage.word().into(), place)
    }
    /// The same as one line.
    pub fn words(&self, gpu: &str) -> String {
        let (word, place) = self.parts(gpu);
        format!("{word} {place}").trim_end().into()
    }
    /// The colour of the words: green only for a device like this one.
    pub fn tone(&self) -> &'static str {
        if !self.here() && !self.asks() && self.scope != Scope::Nowhere {
            ""
        } else {
            self.stage.tone()
        }
    }
}

fn scope(r: &KitGpu, me: Option<&Device>) -> Scope {
    let Some(me) = me.filter(|m| m.group == r.group && (r.group != "other" || r.gpu == m.gpu))
    else {
        return Scope::OtherGpu;
    };
    if me.driver != r.driver {
        Scope::OtherDriver
    } else if me.gpu == r.gpu {
        Scope::Same
    } else {
        Scope::Family
    }
}

/// What a game version's runs say to this device, as the app reckons it.
pub fn says(build: &KitBuild, me: Option<&Device>) -> Says {
    // a device whose driver no session told yet: any driver of its own GPU says as much as the PC can know
    let known = me.map(|m| {
        let mut m = m.clone();
        if m.driver.is_empty() {
            let own = build.gpus.iter().filter(|r| r.group == m.group);
            let best = own.min_by_key(|r| (r.gpu != m.gpu, stage(r)));
            m.driver = best.map(|r| r.driver.clone()).unwrap_or_default();
        }
        m
    });
    let me = known.as_ref();
    let all = Stage::of(build.status);
    let best = |s: Scope| {
        build
            .gpus
            .iter()
            .filter(|r| !r.gpu.is_empty() && scope(r, me) == s)
            .min_by_key(|r| stage(r))
    };
    for s in [
        Scope::Same,
        Scope::Family,
        Scope::OtherDriver,
        Scope::OtherGpu,
    ] {
        let Some(run) = best(s) else { continue };
        let broken = stage(run) == Stage::Broken;
        if broken && !matches!(s, Scope::Same | Scope::Family) {
            continue; // a game that fails elsewhere says nothing about this device
        }
        let instead = best(Scope::OtherDriver)
            .filter(|o| broken && !stage(o).asks() && !driver_word(&o.driver).is_empty())
            .cloned();
        return Says {
            stage: stage(run),
            scope: s,
            run: Some(run.clone()),
            instead,
            all,
        };
    }
    Says {
        stage: all,
        scope: Scope::Nowhere,
        run: None,
        instead: None,
        all,
    }
}

/// The game versions of a kit, oldest first; the one of `version`, else the newest.
pub fn build_of<'a>(builds: &'a [KitBuild], version: &str) -> Option<&'a KitBuild> {
    builds
        .iter()
        .find(|b| b.version == version)
        .or_else(|| builds.iter().max_by_key(|b| base::version_key(&b.version)))
}

/// A test report as peanuts-kits keeps them, from what the PC knows; what is not known is left out, never guessed.
#[derive(Clone, Debug, Default)]
pub struct Report<'a> {
    pub name: &'a str,
    pub title_id: &'a str,
    pub device: &'a str,
    pub gpu: &'a str,
    pub driver: &'a str,
    pub game_version: &'a str,
    pub kit_version: &'a str,
    pub app_version: &'a str,
    pub status: &'a str,
    pub minutes: u64,
    /// `YYYY-MM-DD`.
    pub day: &'a str,
}

impl Report<'_> {
    pub fn text(&self) -> String {
        let line = |v: &str| {
            v.split(char::is_control)
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut b = format!(
            "# {}, {}\n[[device_reports]]\n",
            line(self.name),
            self.title_id
        );
        let mut put = |key: &str, v: &str| {
            if !v.trim().is_empty() {
                let v = line(v.trim()).replace('\\', "\\\\").replace('"', "\\\"");
                b.push_str(&format!("{key} = \"{v}\"\n"));
            }
        };
        let gpu = if self.gpu.trim().is_empty() {
            String::new()
        } else {
            gpu_name(self.gpu).model
        };
        put("device", self.device);
        put("gpu", &gpu);
        put("driver", &report_driver(self.driver));
        put("game_version", self.game_version);
        put("kit_version", self.kit_version);
        put("app_version", self.app_version);
        put("status", self.status);
        if self.minutes > 0 {
            b.push_str(&format!("minutes = {}\n", self.minutes));
        }
        if !self.day.is_empty() {
            b.push_str(&format!("tested_on = \"{}\"\n", self.day));
        }
        b.push_str("log = \"\"\nnotes = \"\"\n");
        b
    }
}

/// A report's driver starts with its kind, also when the driver goes by a name of its own.
fn report_driver(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let word = match driver_kind(text) {
        "turnip" => "Turnip",
        "qualcomm" => "Qualcomm",
        "panvk" => "PanVK",
        "arm" => "Mali",
        "samsung" => "Samsung",
        "radv" => "RADV",
        "imagination" => "PowerVR",
        _ => "",
    };
    if word.is_empty() || text.to_lowercase().starts_with(&word.to_lowercase()) {
        text.into()
    } else {
        format!("{word} {text}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(gpus: &[(&str, &str, &str)], status: &str) -> KitBuild {
        let gpus: Vec<_> = gpus
            .iter()
            .map(|(gpu, driver, status)| {
                serde_json::json!({ "gpu": gpu, "group": gpu_name(gpu).group, "driver": driver, "status": status })
            })
            .collect();
        serde_json::from_value(
            serde_json::json!({ "version": "1.4.1", "status": status, "gpus": gpus }),
        )
        .unwrap()
    }

    fn thor() -> Option<Device> {
        Device::new("Adreno (TM) 740", "Turnip 27.0.0-R2")
    }

    #[test]
    fn what_the_runs_say_to_a_device_reads_as_in_the_app() {
        let words = |b: &KitBuild, d: Option<Device>| {
            let s = says(b, d.as_ref());
            (s.words("your GPU"), s.tone(), s.asks())
        };
        let b = build(
            &[
                ("Adreno 740", "turnip", "verified"),
                ("Mali-G57", "panvk", "broken"),
            ],
            "verified",
        );
        assert_eq!(
            words(&b, thor()),
            ("Tested on your GPU".into(), "good", false)
        );
        assert_eq!(
            words(&b, Device::new("Adreno (TM) 730", "turnip")),
            ("Tested on Adreno 7xx".into(), "good", false)
        );
        assert_eq!(
            words(&b, Device::new("Adreno 740", "Qualcomm 512")),
            ("Tested with Turnip".into(), "", false)
        );
        // elsewhere only, and never red for what fails on another GPU
        assert_eq!(
            words(&b, Device::new("Xclipse 940", "Samsung")),
            ("Tested on Adreno 7xx".into(), "", false)
        );
        assert_eq!(
            words(&b, Device::new("Mali-G57 MC4", "PanVK")),
            ("Does not run on your GPU".into(), "bad", true)
        );
        // no device known: how far it was tried anywhere
        assert_eq!(words(&b, None).0, "Tested on Adreno 7xx");
        assert_eq!(
            words(&build(&[], "untested"), thor()),
            ("Untested".into(), "warn", true)
        );
        // its own driver fails, another one runs it
        let b = build(
            &[
                ("Adreno 740", "qualcomm", "broken"),
                ("Adreno 740", "turnip", "supported"),
            ],
            "supported",
        );
        assert_eq!(
            words(&b, Device::new("Adreno 740", "Qualcomm 512")),
            ("Needs Turnip".into(), "bad", true)
        );
        // no session told the driver yet
        assert_eq!(
            words(&b, Device::new("Adreno 740", "")),
            ("Played on your GPU".into(), "", false)
        );
    }

    #[test]
    fn families_are_sorted_with_the_devices_own_first() {
        let b = build(
            &[
                ("Adreno 830", "turnip", "supported"),
                ("Adreno 740", "qualcomm", "experimental"),
                ("Adreno 740", "turnip", "verified"),
                ("Mali-G57", "panvk", "supported"),
            ],
            "verified",
        );
        let f = families(&b.gpus, Device::new("Mali-G57", "").as_ref());
        let names: Vec<&str> = f.iter().map(|f| family(f[0])).collect();
        assert_eq!(names, ["Mali", "Adreno 8xx", "Adreno 7xx"]);
        assert_eq!(place_words(f[2][0]), "Adreno 740 with Turnip");
        assert_eq!(missing(&b.gpus), ["Adreno 6xx", "Xclipse", "PowerVR"]);
    }

    #[test]
    fn a_report_leaves_out_what_is_not_known() {
        let r = Report {
            name: "Moss Knight",
            title_id: "0100AA0000010000",
            device: "AYN Thor",
            gpu: "Adreno (TM) 740",
            driver: "PurpleVK T30",
            game_version: "1.4.1",
            app_version: "0.2.3",
            status: "playable",
            minutes: 42,
            day: "2026-12-24",
            ..Report::default()
        };
        assert_eq!(
            r.text(),
            "# Moss Knight, 0100AA0000010000\n[[device_reports]]\ndevice = \"AYN Thor\"\ngpu = \"Adreno 740\"\ndriver = \"Turnip PurpleVK T30\"\ngame_version = \"1.4.1\"\napp_version = \"0.2.3\"\nstatus = \"playable\"\nminutes = 42\ntested_on = \"2026-12-24\"\nlog = \"\"\nnotes = \"\"\n"
        );
    }
}
