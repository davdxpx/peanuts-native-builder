// Developed by @davdxpx
//! The kits a build needs, from `kits` (docs/plan/rust.md): the packer kit (the newest of this system's packers listing it drives,
//! else the floor its release.json names) and the game's build kit, placed under the packer's `games/<title ID>/` (or `dm/games/<title ID>/` before the B layout). Nothing is
//! fetched without the user's yes; with what is on the PC, a build needs no network.

use build::builder::KitSource;
use build::game::Packer;
use kits::{Error, PackerKit, PnkFeed, Stage};
use std::path::Path;

/// Where the kits come from: the builder release's floor and the folders `kits` keeps them in.
pub struct KitsPrep {
    /// release.json › packer, None for a copy run from source (it runs the packer of its own folder, without kits).
    pub floor: Option<PackerKit>,
    pub floor_url: String,
    /// release.json › peanuts: the Peanuts Native version of the floor.
    pub peanuts: String,
    pub packers: kits::Packer,
    /// The `.pnk` kit feed for a Peanuts Native version.
    pub feed: Box<dyn Fn(&str) -> PnkFeed + Send + Sync>,
    /// The packer of the program's folder, for a copy run from source.
    pub fallback: Packer,
}

/// The packer of an unpacked packer kit (or of a 1.2 bundle): its Python and its upstream folder.
pub fn packer_in(root: &Path) -> Packer {
    let python = if cfg!(windows) {
        root.join("env").join("python.exe")
    } else {
        root.join("env").join("bin").join("python3")
    };
    Packer {
        python,
        repo: root.join("upstream"),
        ..Packer::default()
    }
}

/// What the Build page says when the kits are not there: (what happened, what to do).
pub fn kit_words(e: &Error) -> (String, String) {
    let missing = "The packer kit and this game's build kit are not on this PC".to_string();
    match e {
        Error::NotAllowed => (
            missing,
            "Allow kit downloads to fetch them: build again and answer Allow.".into(),
        ),
        Error::Network(_) => (
            missing,
            "Connect to the internet once, or import kits in Settings › Kits".into(),
        ),
        Error::Io(e) => (
            "The kits could not be saved".into(),
            format!(
                "{e}. Check the free space on the drive with the builder's data, then build again."
            ),
        ),
        Error::Refused(why) if why.contains("requires") => (
            "The build kit needs a newer Peanuts Native".into(),
            format!(
                "{why}. The builder takes it as soon as its packer is of that version. Nothing was built."
            ),
        ),
        Error::Refused(why) => (
            "The kits were refused".into(),
            format!("{why}. Nothing was built."),
        ),
    }
}

impl KitsPrep {
    /// The packer kit to build with (no network without the user's yes).
    pub fn packer_kit(&self) -> Option<kits::Follow> {
        let floor = self.floor.clone()?;
        Some(self.packers.follow(floor, &self.floor_url, &|app: &str| {
            (self.feed)(app).sync().is_ok()
        }))
    }

    /// What is missing on this PC before a build of these games, with its size, for the question: (packer bytes, build kits'
    /// bytes, how many build kits). Asks no network.
    pub fn missing(&self, title_ids: &[String]) -> Option<(Option<u64>, u64, usize)> {
        let follow = self.packer_kit()?;
        let packer = self
            .packers
            .path(&follow.kit)
            .is_none()
            .then_some(follow.kit.size);
        let app = if follow.kit.peanuts.is_empty() {
            self.peanuts.clone()
        } else {
            follow.kit.peanuts.clone()
        };
        let feed = (self.feed)(&app);
        let snap = feed.cached_snapshot();
        let mut size = 0;
        let mut count = 0;
        let ids = title_ids
            .iter()
            .flat_map(|id| members(&feed, snap.as_ref(), id));
        for upper in ids {
            let entry = snap
                .as_ref()
                .and_then(|s| s.entries.iter().find(|e| e.title_id == upper));
            let inst = feed.installed(&upper);
            let there = match (inst, entry) {
                (Some(i), Some(e)) => i.archive_sha256.eq_ignore_ascii_case(&e.sha256),
                (Some(_), None) => true,
                (None, _) => false,
            };
            if !there {
                count += 1;
                size += entry.map(|e| e.size).unwrap_or(0);
            }
        }
        (packer.is_some() || count > 0).then_some((packer, size, count))
    }
}

/// The build kits a game needs: its own, or for a collection without one those of the games in it.
fn members(feed: &PnkFeed, snap: Option<&kits::FeedSnapshot>, id: &str) -> Vec<String> {
    let id = id.to_uppercase();
    let has = |id: &str| {
        feed.installed(id).is_some()
            || snap.is_some_and(|s| s.entries.iter().any(|e| e.title_id == id))
    };
    let inside: Vec<String> = if has(&id) {
        Vec::new()
    } else {
        build::game::programs(&id).filter(|p| has(p)).collect()
    };
    if inside.is_empty() { vec![id] } else { inside }
}

/// The kit-download question with the real sizes.
pub fn question(packer: Option<u64>, kits_size: u64, kits: usize) -> String {
    let sized = |n: u64| {
        if n == 0 {
            String::new()
        } else {
            format!(" ({})", size_words(n))
        }
    };
    let kit = match kits {
        0 => String::new(),
        1 => format!("this game's build kit{}", sized(kits_size)),
        n => format!("the build kits of {n} games{}", sized(kits_size)),
    };
    let what = match (packer, kit.is_empty()) {
        (Some(p), false) => format!("The packer{} and {kit} are", sized(p)),
        (Some(p), true) => format!("The packer{} is", sized(p)),
        (None, _) => format!(
            "{}{} {}",
            kit[..1].to_uppercase(),
            &kit[1..],
            if kits == 1 { "is" } else { "are" }
        ),
    };
    format!("{what} fetched from GitHub. Nothing is fetched before you allow it.")
}

/// A size as the question says it: KB below a megabyte, then MB.
pub fn size_words(n: u64) -> String {
    const MB: u64 = 1 << 20;
    if n >= MB {
        format!("{} MB", (n as f64 / MB as f64).round())
    } else {
        format!("{} KB", ((n as f64) / 1024.0).round().max(1.0))
    }
}

impl KitSource for KitsPrep {
    fn prepare(
        &self,
        title_id: &str,
        progress: &dyn Fn(&'static str, u64, u64),
        stop: &dyn Fn() -> bool,
    ) -> Result<Packer, (String, String)> {
        let Some(follow) = self.packer_kit() else {
            return Ok(self.fallback.clone());
        };
        if title_id.is_empty() {
            return Err((
                "The game has no title ID".into(),
                "Its build kit is found by that number. Put it in the name of the .nup or the dump folder, as in Game [0100000000010000]."
                    .into(),
            ));
        }
        let root = self
            .packers
            .ensure(&follow.kit, &follow.url, &mut |stage, done, total| {
                let step = match stage {
                    Stage::Download => "packer",
                    Stage::Unpack => "unpack",
                };
                progress(step, done, total);
                !stop()
            })
            .map_err(|e| kit_words(&e))?;
        progress("unpack", 1, 1);
        let app = if follow.kit.peanuts.is_empty() {
            self.peanuts.clone()
        } else {
            follow.kit.peanuts.clone()
        };
        let feed = (self.feed)(&app);
        let root = packer_in(&root);
        let mut placed = std::collections::BTreeMap::new();
        for id in members(&feed, feed.cached_snapshot().as_ref(), title_id) {
            let kit = feed
                .get(&id, &mut |done, total| {
                    progress("kit", done, total);
                    !stop()
                })
                .map_err(|e| kit_words(&e))?;
            feed.place_for_pack(&kit.title_id, &root.repo, None)
                .map_err(|e| kit_words(&e))?;
            // only for the pack's own record: without it the pack is as good, so a build never stops here
            let identity = feed.identity(&kit.title_id).unwrap_or_default();
            placed.insert(
                kit.title_id,
                build::game::Kit {
                    version: kit.version,
                    sha256: kit.archive_sha256,
                    identity,
                },
            );
        }
        let packer = Packer {
            peanuts: app,
            kits: placed,
            ..root
        };
        progress("kit", 1, 1);
        Ok(packer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(name: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("pnb-app-prepare-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }

    /// This system's packer kit (docs/plan/linux.md).
    fn floor_name() -> String {
        format!("packer-abcdef0123{}", kits::packer_suffix())
    }

    /// No server answers here: every fetch is offline.
    const NOWHERE: &str = "http://127.0.0.1:9/";

    fn prep(t: &Tmp, allowed: Option<bool>) -> KitsPrep {
        let settings = t.0.join("settings.json");
        if let Some(on) = allowed {
            kits::set_allowed(&settings, on).unwrap();
        }
        let (pnk_dir, feed_dir, trust_dir, s2) = (
            t.0.join("pnk"),
            t.0.join("pnk-feed"),
            t.0.join("pnk-trust"),
            settings.clone(),
        );
        KitsPrep {
            floor: Some(PackerKit {
                name: floor_name(),
                sha256: "0".repeat(64),
                size: 108 << 20,
                format: 1,
                peanuts: "0.2.3".into(),
                upstream: String::new(),
            }),
            floor_url: format!("{NOWHERE}{}", floor_name()),
            peanuts: "0.2.3".into(),
            packers: kits::Packer {
                dir: t.0.join("packer"),
                settings: settings.clone(),
                base: NOWHERE.into(),
                keys: base::signature::update_keys(),
            },
            feed: Box::new(move |app| {
                PnkFeed::with(
                    pnk_dir.clone(),
                    feed_dir.clone(),
                    trust_dir.clone(),
                    s2.clone(),
                    NOWHERE,
                    Some(app),
                    kits::ROOT_KEYS_TOML.as_bytes(),
                    true,
                )
            }),
            fallback: packer_in(&t.0.join("app")),
        }
    }

    fn quiet(_: &'static str, _: u64, _: u64) {}

    #[test]
    fn without_the_yes_nothing_is_fetched_and_the_page_says_so() {
        let t = tmp("consent-off");
        let p = prep(&t, None);
        let err = p
            .prepare("0100000000010000", &quiet, &|| false)
            .unwrap_err();
        assert_eq!(
            err.1,
            "Allow kit downloads to fetch them: build again and answer Allow."
        );
        assert!(!t.0.join("packer").join("abcdef0123").exists());
    }

    #[test]
    fn with_the_yes_but_offline_a_missing_kit_says_to_connect_once() {
        let t = tmp("offline");
        let p = prep(&t, Some(true));
        let err = p
            .prepare("0100000000010000", &quiet, &|| false)
            .unwrap_err();
        assert_eq!(
            err.1,
            "Connect to the internet once, or import kits in Settings › Kits"
        );
    }

    #[test]
    fn the_floor_is_the_packer_while_nothing_newer_was_followed_and_one_on_the_pc_needs_no_network()
    {
        let t = tmp("floor");
        let p = prep(&t, Some(true));
        let follow = p.packer_kit().unwrap();
        assert_eq!(
            follow.kit.name,
            floor_name(),
            "offline: the release's floor"
        );
        // the packer kit unpacked on this PC: ensure takes it without asking anyone
        std::fs::create_dir_all(t.0.join("packer").join("abcdef0123")).unwrap();
        let root = p
            .packers
            .ensure(&follow.kit, &follow.url, &mut |_, _, _| true)
            .unwrap();
        assert_eq!(root, t.0.join("packer").join("abcdef0123"));
        let (packer, _, _) = p.missing(&["0100000000010000".into()]).unwrap();
        assert_eq!(packer, None, "the packer is not asked for again");
    }

    #[test]
    fn a_copy_run_from_source_runs_its_own_packer() {
        let t = tmp("source");
        let mut p = prep(&t, None);
        p.floor = None;
        let packer = p.prepare("0100000000010000", &quiet, &|| false).unwrap();
        assert_eq!(packer.repo, t.0.join("app").join("upstream"));
        assert_eq!(
            p.missing(&["0100000000010000".into()]),
            None,
            "nothing to ask"
        );
    }

    #[test]
    fn the_question_says_what_is_fetched_and_how_much() {
        assert_eq!(
            question(Some(108 << 20), 300 << 10, 1),
            "The packer (108 MB) and this game's build kit (300 KB) are fetched from GitHub. Nothing is fetched before you allow it."
        );
        assert_eq!(
            question(None, 300 << 10, 1),
            "This game's build kit (300 KB) is fetched from GitHub. Nothing is fetched before you allow it."
        );
        assert_eq!(
            question(None, 900 << 10, 3),
            "The build kits of 3 games (900 KB) are fetched from GitHub. Nothing is fetched before you allow it."
        );
        assert_eq!(
            question(Some(108 << 20), 0, 0),
            "The packer (108 MB) is fetched from GitHub. Nothing is fetched before you allow it."
        );
        assert_eq!(
            question(None, 0, 1),
            "This game's build kit is fetched from GitHub. Nothing is fetched before you allow it."
        );
    }
}
