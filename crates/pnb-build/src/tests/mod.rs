// Developed by @davdxpx
//! The Python builder's tests of these modules, ported: stand-in probe output and a stand-in packer, never real game files.

mod builder;
mod files;
mod game;
mod watched;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::game::{Importer, Title};
pub(crate) use crate::path_name;

/// A folder of its own for one test, removed when it is dropped.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pnb-build-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dunce(dir))
    }
}

/// Windows' long form of the temporary folder, so paths compare as written.
fn dunce(p: PathBuf) -> PathBuf {
    std::fs::canonicalize(&p)
        .map(|c| {
            let s = c.to_string_lossy().into_owned();
            PathBuf::from(s.strip_prefix(r"\?\").unwrap_or(&s))
        })
        .unwrap_or(p)
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes a file, with its folders.
pub fn put(path: &Path, bytes: &[u8]) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    path.to_path_buf()
}

pub fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// A Python 3 to run the stand-in packer with.
pub fn python() -> PathBuf {
    static FOUND: OnceLock<PathBuf> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            for name in ["python3", "python"] {
                let ok = Command::new(name)
                    .args(["-c", "import sys; print(sys.version_info[0])"])
                    .output();
                if ok.is_ok_and(|o| o.status.success() && o.stdout.starts_with(b"3")) {
                    return name.into();
                }
            }
            panic!("the tests need Python 3 on PATH");
        })
        .clone()
}

pub type Answer = dyn Fn(&str) -> Vec<Title> + Send + Sync;

/// The importer, answered by a function of the file names; it records what it probed. No icons.
pub struct FakeImporter {
    pub answer: Box<Answer>,
    pub probed: Mutex<Vec<Vec<String>>>,
}

impl FakeImporter {
    pub fn new(answer: impl Fn(&str) -> Vec<Title> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            answer: Box::new(answer),
            probed: Mutex::new(Vec::new()),
        })
    }

    pub fn probed(&self) -> Vec<Vec<String>> {
        self.probed.lock().unwrap().clone()
    }
}

/// The probe's text for these titles, as nximport_cli prints it.
pub fn probe_text(titles: &[Title]) -> String {
    let mut by: BTreeMap<&str, Vec<&Title>> = BTreeMap::new();
    let mut order = Vec::new();
    for t in titles {
        if !by.contains_key(t.file.as_str()) {
            order.push(t.file.as_str());
        }
        by.entry(&t.file).or_default().push(t);
    }
    let mut out = String::new();
    for f in order {
        let own = &by[f];
        out += &format!(
            "{f}  ({} title{}, 0.01s)\n",
            own.len(),
            if own.len() == 1 { "" } else { "s" }
        );
        for t in own {
            out += &format!(
                "  title {}  app {}  kind {}  version {}  name \"{}\"  publisher \"{}\"\n",
                t.title, t.app, t.kind, t.version, t.name, t.publisher
            );
        }
    }
    out
}

impl Importer for FakeImporter {
    fn probe(&self, _keys: &str, files: &[String]) -> String {
        self.probed.lock().unwrap().push(files.to_vec());
        probe_text(
            &files
                .iter()
                .flat_map(|f| (self.answer)(f))
                .collect::<Vec<_>>(),
        )
    }

    fn icon(&self, _keys: &str, _file: &str, _app: &str, _out: &Path) -> bool {
        false
    }
}

pub fn title(file: &str, app: &str, title: &str, kind: &str, version: u64, name: &str) -> Title {
    Title {
        file: file.into(),
        title: title.into(),
        app: app.into(),
        kind: kind.into(),
        version,
        name: name.into(),
        publisher: "Maker".into(),
        size: 0,
        unpack: 0,
    }
}
