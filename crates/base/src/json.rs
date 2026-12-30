// Developed by @davdxpx
//! Reading and writing the JSON files as Python's `json` does.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io;
use std::path::{Path, PathBuf};

/// None: no file there. Some(Err): there, but it cannot be read as `T` (unreadable, not UTF-8, not JSON, wrong shape).
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<Result<T, String>> {
    if !path.is_file() {
        return None;
    }
    Some(
        std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())),
    )
}

/// A file that cannot be read is set aside as `<name>.broken`, so the next save does not overwrite it.
pub fn set_aside(path: &Path) {
    let _ = std::fs::rename(path, with_suffix(path, ".broken"));
}

/// Whole or not at all: written to `<name>.tmp` beside it, then put in its place, so a crash never leaves half a file.
/// The text is the one Python's `json.dumps(value, indent=indent)` gives: `": "` between key and value, non-ASCII as `\uXXXX`.
pub fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T, indent: usize) -> io::Result<()> {
    let spaces = vec![b' '; indent];
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(
        &mut out,
        serde_json::ser::PrettyFormatter::with_indent(&spaces),
    );
    value.serialize(&mut ser).map_err(io::Error::other)?;
    let text = String::from_utf8(out).map_err(io::Error::other)?;
    // Non-ASCII can only stand inside strings, so escaping every such character is what ensure_ascii does.
    let mut ascii = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            ascii.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                ascii.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = with_suffix(path, &format!(".tmp.{}.{n}", std::process::id()));
    let res = std::fs::File::create(&tmp)
        .and_then(|mut f| {
            use std::io::Write;
            f.write_all(ascii.as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
