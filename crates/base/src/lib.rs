// Developed by @davdxpx
//! The data folder, versions and the files the builder keeps, read and written exactly as the 1.2 Python builder does.

pub mod desktop;
mod json;
mod records;
pub mod signature;
pub mod update;

pub use json::{read_json, set_aside, write_json};
pub use records::*;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The Linux builder (docs/plan/linux.md): its folders follow XDG, and its downloads are the AppImage and a packer kit of its own.
pub const LINUX: bool = cfg!(target_os = "linux");

/// The process's environment, as the `*_from` functions read it.
pub fn env_var(name: &str) -> Option<OsString> {
    env::var_os(name)
}

/// Where the builder keeps what it records (library, queue, logs). `PEANUTS_BUILDER_DATA` moves it; tests use that.
pub fn data_dir() -> PathBuf {
    data_dir_from(&env_var, LINUX)
}

/// [`data_dir`] from the variables `var` gives: `PEANUTS_BUILDER_DATA`, else on Linux `$XDG_DATA_HOME/PeanutsNativeBuilder`, else
/// on Windows `%LOCALAPPDATA%\PeanutsNativeBuilder\data`.
pub fn data_dir_from(var: &dyn Fn(&str) -> Option<OsString>, linux: bool) -> PathBuf {
    let moved = var("PEANUTS_BUILDER_DATA")
        .map(|v| v.to_string_lossy().trim().to_string())
        .filter(|v| !v.is_empty());
    if let Some(moved) = moved {
        return PathBuf::from(moved);
    }
    if linux {
        return xdg_dir(var, "XDG_DATA_HOME", ".local/share").join("PeanutsNativeBuilder");
    }
    var("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_from(var))
        .join("PeanutsNativeBuilder")
        .join("data")
}

/// An XDG base folder: the variable when it is an absolute path, else `fallback` in the home folder. An empty or relative value
/// is ignored, as the XDG Base Directory specification says.
pub fn xdg_dir(var: &dyn Fn(&str) -> Option<OsString>, name: &str, fallback: &str) -> PathBuf {
    var(name)
        .map(PathBuf::from)
        .filter(|p| p.has_root())
        .unwrap_or_else(|| home_from(var).join(fallback))
}

/// The user's home folder, as Python's `Path.home()` finds it.
pub fn home() -> PathBuf {
    home_from(&env_var)
}

pub(crate) fn home_from(var: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// The folder the builder runs from: the one holding the program.
pub fn app_root() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// The builder's own version (`VERSION` in `root`), not the Peanuts Native version it is based on. "" when it cannot be read.
pub fn builder_version(root: &Path) -> String {
    std::fs::read_to_string(root.join("VERSION"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// A file of the upstream repository in either layout: `new` (since the restructure day of Peanuts Native 0.2.1, e.g.
/// `scripts/peanuts_build.py`) when it is there or the old one is not, else `old` (`peanuts/scripts/peanuts_build.py`). Both are
/// relative to `repo`, with `/` between their parts.
pub fn upstream_file(repo: &Path, new: &str, old: &str) -> PathBuf {
    let at = |rel: &str| {
        rel.split('/')
            .fold(repo.to_path_buf(), |p, part| p.join(part))
    };
    let (new, old) = (at(new), at(old));
    if new.exists() || !old.exists() {
        new
    } else {
        old
    }
}

/// The games folder of the upstream repository in either layout: `games` when that folder exists (the B layout), else
/// `dm/games` (0.2.x and earlier).
pub fn upstream_games(repo: &Path) -> PathBuf {
    let new = repo.join("games");
    if new.is_dir() {
        new
    } else {
        repo.join("dm").join("games")
    }
}

/// `MAJOR.MINOR.PATCH`, or `MAJOR.MINOR.PATCH.HOTFIX` as Peanuts Native numbers its hotfixes (0.2.2.1: above 0.2.2, below
/// 0.2.3), as numbers, a missing HOTFIX 0; None for anything else (a leading zero, a fifth part, a suffix).
pub fn version_key(text: &str) -> Option<(u32, u32, u32, u32)> {
    let part = |p: &str| -> Option<u32> {
        let ok = !p.is_empty()
            && p.len() <= 6
            && p.bytes().all(|b| b.is_ascii_digit())
            && (p == "0" || !p.starts_with('0'));
        ok.then(|| p.parse().ok()).flatten()
    };
    let mut it = text.split('.');
    let key = (
        part(it.next()?)?,
        part(it.next()?)?,
        part(it.next()?)?,
        it.next().map_or(Some(0), part)?,
    );
    it.next().is_none().then_some(key)
}

/// A Peanuts Native version as the window shows it: `MAJOR.MINOR.PATCH`, without a hotfix number (logs and files keep it).
pub fn shown(version: &str) -> &str {
    version
        .match_indices('.')
        .nth(2)
        .map_or(version, |(i, _)| &version[..i])
}

/// A higher builder version. Nothing counts as newer than a version that cannot be read (a copy run from source).
pub fn newer(candidate: &str, current: &str) -> bool {
    matches!((version_key(candidate), version_key(current)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_as_numbers() {
        assert_eq!(version_key("1.2.10"), Some((1, 2, 10, 0)));
        assert_eq!(version_key("0.2.2.1"), Some((0, 2, 2, 1)));
        assert!(
            newer("0.2.2.1", "0.2.2") && newer("0.2.3", "0.2.2.1") && newer("0.2.2.2", "0.2.2.1")
        );
        assert!(!newer("0.2.2.0", "0.2.2"));
        assert_eq!(
            (shown("0.2.2.1"), shown("0.2.2"), shown("")),
            ("0.2.2", "0.2.2", "")
        );
        assert!(newer("1.2.10", "1.2.9"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0.0", "1.99.99"));
        assert!(!newer("1.2.1", "1.2.1"));
        assert!(!newer("1.2.0", "1.2.1"));
        for bad in [
            "",
            "1.2",
            "1.2.3.4.5",
            "1.2.3.",
            "1.2.3.01",
            "01.2.3",
            "1.2.3-rc1",
            "v1.2.3",
            "1.2.x",
            "1234567.0.0",
            " 1.2.3",
        ] {
            assert_eq!(version_key(bad), None, "{bad}");
            assert!(!newer(bad, "1.0.0") && !newer("9.9.9", bad), "{bad}");
        }
    }

    #[test]
    fn builder_version_reads_version() {
        let dir = env::temp_dir().join(format!("base-version-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(builder_version(&dir), "");
        std::fs::write(dir.join("VERSION"), "1.3.0\r\n").unwrap();
        assert_eq!(builder_version(&dir), "1.3.0");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn upstream_file_takes_either_layout() {
        let repo = env::temp_dir().join(format!("base-layout-{}", std::process::id()));
        let (new, old) = (
            "scripts/peanuts_build.py",
            "peanuts/scripts/peanuts_build.py",
        );
        let path = |rel: &str| repo.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        assert_eq!(
            upstream_file(&repo, new, old),
            path(new),
            "neither: the new name"
        );
        std::fs::create_dir_all(path("peanuts/scripts")).unwrap();
        std::fs::write(path(old), "").unwrap();
        assert_eq!(
            upstream_file(&repo, new, old),
            path(old),
            "the layout before the restructure day"
        );
        std::fs::create_dir_all(path("scripts")).unwrap();
        std::fs::write(path(new), "").unwrap();
        assert_eq!(
            upstream_file(&repo, new, old),
            path(new),
            "the layout after it"
        );
        std::fs::remove_dir_all(&repo).unwrap();
    }

    #[test]
    fn upstream_games_takes_either_layout() {
        let repo = env::temp_dir().join(format!("base-games-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        let old = repo.join("dm").join("games");
        let new = repo.join("games");
        assert_eq!(upstream_games(&repo), old, "neither: the 0.2.x folder");
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(upstream_games(&repo), old, "0.2.x layout");
        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(upstream_games(&repo), new, "B layout wins when present");
        std::fs::remove_dir_all(&old).unwrap();
        assert_eq!(upstream_games(&repo), new, "B layout alone");
        std::fs::remove_dir_all(&repo).unwrap();
    }
}
