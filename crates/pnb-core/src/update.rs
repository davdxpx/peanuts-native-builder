// Developed by @davdxpx
//! What is left after an update, removed at the start of the new builder (docs/specs/self-update.md).

use std::fs;
use std::path::{Path, PathBuf};

/// The 1.2 builder's own folders in its program folder, each with a file only that builder has there.
const PYTHON_PARTS: [(&str, &str); 3] = [
    ("env", "python.exe"),
    ("gui", "peanuts_gui_win.py"),
    ("upstream", ".builder_upstream.json"),
];

/// Removes, after an update: the 1.2 builder's Python folders in `root`, the old portable folder `<root>.old` that the swap
/// left, and the downloads in `update` (data folder's `update/`) of versions not newer than `current`. Never anything else of
/// the data folder `data`, which can sit inside `root`. The paths it removed.
pub fn tidy(root: &Path, data: &Path, current: &str) -> Vec<PathBuf> {
    let mut gone = Vec::new();
    let mut remove = |p: PathBuf| {
        if !data.starts_with(&p) && fs::remove_dir_all(&p).is_ok() {
            gone.push(p);
        }
    };
    if root.join("VERSION").is_file() {
        for (dir, mark) in PYTHON_PARTS {
            if root.join(dir).join(mark).is_file() {
                remove(root.join(dir));
            }
        }
    }
    if let Some(name) = root.file_name() {
        let old = root.with_file_name(format!("{}.old", name.to_string_lossy()));
        if old.join("PeanutsBuilder.exe").is_file() {
            remove(old);
        }
    }
    for f in fs::read_dir(data.join("update"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = f.file_name().to_string_lossy().into_owned();
        if let Some((version, _)) = name.split_once("-PeanutsBuilder-")
            && !crate::newer(version, current)
            && fs::remove_file(f.path()).is_ok()
        {
            gone.push(f.path());
        }
    }
    gone
}
