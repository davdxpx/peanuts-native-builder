// Developed by @davdxpx
//! Reading game files with the importer, builds through the packer kit, the task list, the library, storage and watched folders,
//! as the 1.2 Python builder does them. No window here: the window crate reads these types and drains their events.

macro_rules! re {
    ($pattern:expr $(,)?) => {
        std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("a valid pattern"))
    };
}

pub mod build;
pub mod builder;
pub mod game;
pub mod library;
pub mod queue;
pub mod storage;
pub mod watched;

use std::path::Path;
use std::process::Command;

/// A path's last part, as Python's `Path.name`.
pub(crate) fn path_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A path's last part without its extension, as Python's `Path.stem`.
pub(crate) fn path_stem(path: &Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A tool the builder runs never opens a console window of its own.
pub(crate) fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// The local time in Python's `time.strftime` form.
pub(crate) fn local_time(format: &str) -> String {
    chrono::Local::now().format(format).to_string()
}

/// A new entry id: the time and six random hex digits.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    h.write_u128(now.map(|d| d.as_nanos()).unwrap_or(0));
    format!(
        "{}{:06x}",
        local_time("%Y%m%d-%H%M%S-"),
        h.finish() & 0xff_ffff
    )
}

#[cfg(test)]
mod tests;
