// Developed by @davdxpx
//! The data folder, versions and the files the builder keeps, read and written exactly as the 1.2 Python builder does.

mod json;
mod records;
pub mod signature;
pub mod update;

pub use json::{read_json, set_aside, write_json};
pub use records::*;

use std::env;
use std::path::{Path, PathBuf};

/// Where the builder keeps what it records (library, queue, logs). `PEANUTS_BUILDER_DATA` moves it; tests use that.
pub fn data_dir() -> PathBuf {
    match env::var("PEANUTS_BUILDER_DATA") {
        Ok(raw) if !raw.trim().is_empty() => PathBuf::from(raw.trim()),
        _ => env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(home)
            .join("PeanutsNativeBuilder")
            .join("data"),
    }
}

/// The user's home folder, as Python's `Path.home()` finds it.
pub fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(var)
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

/// `MAJOR.MINOR.PATCH` as numbers; None for anything else (a leading zero, a fourth part, a suffix).
pub fn version_key(text: &str) -> Option<(u32, u32, u32)> {
    let part = |p: &str| -> Option<u32> {
        let ok = !p.is_empty()
            && p.len() <= 6
            && p.bytes().all(|b| b.is_ascii_digit())
            && (p == "0" || !p.starts_with('0'));
        ok.then(|| p.parse().ok()).flatten()
    };
    let mut it = text.split('.');
    let key = (part(it.next()?)?, part(it.next()?)?, part(it.next()?)?);
    it.next().is_none().then_some(key)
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
        assert_eq!(version_key("1.2.10"), Some((1, 2, 10)));
        assert!(newer("1.2.10", "1.2.9"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0.0", "1.99.99"));
        assert!(!newer("1.2.1", "1.2.1"));
        assert!(!newer("1.2.0", "1.2.1"));
        for bad in [
            "",
            "1.2",
            "1.2.3.4",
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
}
