// Developed by @davdxpx
//! The sessions played on a device: the reports Peanuts Native 0.2.3 on writes of each (`files/reports/<title ID>-<start>.json`),
//! kept in `devices/<serial>/sessions/`, and what the Devices tab and the session card say of them.

use crate::{Adb, Error, Result, device_dir, num, s};
use adb::control;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Sessions kept for each device.
pub const KEEP: usize = 60;
/// A report is 2 KB; what is much larger is none.
const MOST: u64 = 256 << 10;
/// Shorter ones say nothing about how a game runs.
const SHORTEST: f64 = 60.0;

/// `<title ID>-<yyyyMMdd>-<HHmm>.json`; latest.json is the newest once more.
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9A-Fa-f]{16})-(\d{8}-\d{4})\.json$").unwrap());
static LIMIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(\d+) fps").unwrap());

pub fn dir(data: &Path, serial: &str) -> PathBuf {
    device_dir(data, serial).join("sessions")
}

/// The time a session began, as its file says it; "" for another file.
fn began(name: &str) -> &str {
    NAME.captures(name)
        .and_then(|c| c.get(2))
        .map_or("", |m| m.as_str())
}

/// The reports of the newest sessions the PC does not have as they are now; how many came. One adb may not read is tried again
/// the next time.
pub fn fetch(
    adb: &Adb,
    data: &Path,
    serial: &str,
    transport: &str,
    package: &str,
) -> Result<usize> {
    let here = dir(data, serial);
    let folder = format!("{}/reports", control::app_dir(package));
    let listed = match adb.listdir(transport, &folder) {
        Ok(list) => list,
        Err(adb::Error::Adb(msg)) if msg.contains("No such file") || msg.contains("not found") => {
            return Ok(0); // no session yet, or an app before 0.2.3
        }
        Err(e) => return Err(Error::Adb(e)),
    };
    let mut on_device: Vec<_> = listed
        .into_iter()
        .filter(|e| !began(&e.name).is_empty() && e.stat.size <= MOST)
        .collect();
    on_device.sort_by(|a, b| began(&b.name).cmp(began(&a.name)));
    let mut came = 0;
    for e in on_device.into_iter().take(KEEP) {
        let local = here.join(&e.name);
        let same = std::fs::metadata(&local).is_ok_and(|m| {
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            m.len() == e.stat.size && mtime.abs_diff(e.stat.mtime) <= 2
        });
        if same {
            continue;
        }
        std::fs::create_dir_all(&here)
            .map_err(|err| Error::Transfer(format!("{} cannot be made ({err})", here.display())))?;
        if adb
            .pull(transport, &format!("{folder}/{}", e.name), &local, None)
            .is_ok()
        {
            crate::set_mtime(&local, e.stat.mtime as f64);
            came += 1;
        }
    }
    let mut kept = names(&here);
    for old in kept.drain(..).skip(KEEP) {
        let _ = std::fs::remove_file(here.join(old));
    }
    Ok(came)
}

/// The session files in the folder, newest first.
fn names(here: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(here)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !began(n).is_empty())
        .collect();
    names.sort_by(|a, b| began(b).cmp(began(a)));
    names
}

/// 42 → "42 min", 72 → "1 h 12 min".
pub fn played(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// The measured rates alone, as FpsLine.known: a pause has none, and a game that starts rushes through a few empty frames.
fn known(v: &[Option<f64>]) -> Vec<f64> {
    let v: Vec<f64> = v.iter().flatten().copied().collect();
    let mut sorted = v.clone();
    sorted.sort_by(f64::total_cmp);
    let most = sorted.get(sorted.len() / 2).map_or(0.0, |m| 2.5 * m);
    v.into_iter().filter(|f| *f <= most).collect()
}

/// Where the rate fell clearly below the session's own average, as FpsLine.dip.
fn dip(v: &[f64]) -> Option<usize> {
    if v.len() < 20 {
        return None;
    }
    let low = (0..v.len()).min_by(|a, b| v[*a].total_cmp(&v[*b]))?;
    (v[low] < 0.8 * v.iter().sum::<f64>() / v.len() as f64).then_some(low)
}

/// "AYN AYN Thor" is the AYN Thor.
fn device(raw: &str) -> String {
    let raw = raw.replace('_', " ");
    match raw.split_once(' ') {
        Some((maker, model)) if model.to_lowercase().starts_with(&maker.to_lowercase()) => {
            model.to_string()
        }
        _ => raw,
    }
}

/// A session as the window shows it; None for a report that is cut short, too short or without a frame rate. `today` is the PC's.
fn show(
    name: &str,
    r: &Map<String, Value>,
    today: chrono::NaiveDate,
) -> Option<Map<String, Value>> {
    let at = chrono::NaiveDateTime::parse_from_str(began(name), "%Y%m%d-%H%M").ok()?;
    let (secs, average) = (num(r, "played_s"), num(r, "fps_avg"));
    if secs < SHORTEST || average <= 0.0 {
        return None;
    }
    let minutes = (secs / 60.0) as u64;
    let day = match (today - at.date()).num_days() {
        0 => "Today".to_string(),
        1 => "Yesterday".into(),
        _ => at.format("%-d %b %Y").to_string(),
    };
    let raw: Vec<Option<f64>> = r
        .get("fps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(Value::as_f64)
        .collect();
    let line = known(&raw);
    let low = dip(&line);
    let dip_words = low.map(|i| {
        let after = minutes * i as u64 / (line.len() as u64 - 1);
        let when = if after < 1 {
            "in the first minute".to_string()
        } else {
            format!("after {}", played(after))
        };
        format!("{:.0} fps {when}", line[i])
    });
    let mut numbers = Vec::new();
    let mut say = |value: String, name: &str| numbers.push(json!({ "value": value, "name": name }));
    let have = |k: &str| r.get(k).and_then(Value::as_f64).filter(|v| *v >= 0.0); // -1: not measured
    if let Some(v) = have("fps_low1").filter(|v| *v > 0.0) {
        say(format!("{v:.0}"), "1% low");
    }
    if let Some(v) = have("stutters") {
        say(format!("{v:.0}"), "Stutters");
    }
    if let Some(v) = have("watts_avg").filter(|v| *v > 0.0) {
        say(format!("{v:.1} W"), "Power");
    }
    if let Some(v) = have("wh_used").filter(|v| *v > 0.0) {
        say(format!("{v:.1} Wh"), "Energy");
    }
    if let Some(v) = have("soc_peak").filter(|v| *v > 0.0) {
        say(format!("{v:.0} °C"), "Peak heat");
    }
    let limit = LIMIT
        .captures(s(r, "settings"))
        .map(|c| format!("{} fps limit", &c[1]));
    let how: Vec<String> = [Some(s(r, "driver").to_string()), limit]
        .into_iter()
        .flatten()
        .filter(|w| !w.is_empty())
        .collect();
    let tid = s(r, "title_id").to_uppercase();
    let shown = [s(r, "name"), &tid]
        .into_iter()
        .find(|n| !n.is_empty())?
        .to_string();
    let clock = at.format("%H:%M");
    json!({
        "id": name.trim_end_matches(".json"),
        "titleId": tid,
        "name": shown,
        "when": format!("{day}, {clock}"),
        "date": at.format("%-d %B %Y").to_string(),
        "played": played(minutes),
        "average": format!("{average:.1}"),
        "words": format!("{day}, {clock}  ·  {}  ·  {average:.1} fps", played(minutes)),
        "numbers": numbers,
        "line": line,
        "dip": low.map_or(-1, |i| i as i64),
        "dipWords": dip_words.unwrap_or_default(),
        "device": device(s(r, "device")),
        "driver": s(r, "driver"),
        "gameVersion": s(r, "version"),
        "minutes": minutes,
        "day": at.format("%Y-%m-%d").to_string(),
        "began": at.format("%Y-%m-%dT%H:%M").to_string(),
        "how": how.join(", "),
        "app": s(r, "app"),
    })
    .as_object()
    .cloned()
}

/// The device's sessions, newest first.
pub fn list(data: &Path, serial: &str) -> Vec<Map<String, Value>> {
    let here = dir(data, serial);
    let today = chrono::Local::now().date_naive();
    names(&here)
        .into_iter()
        .filter_map(|n| match base::read_json::<Value>(&here.join(&n)) {
            Some(Ok(Value::Object(r))) => show(&n, &r, today),
            _ => None, // the app was writing it: it comes again
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
    }

    fn report() -> Map<String, Value> {
        let mut fps: Vec<Value> = (0..100).map(|_| json!(30.0)).collect();
        fps[0] = Value::Null; // no rate yet
        fps[1] = json!(400.0); // the start's empty frames
        fps[50] = json!(18.0);
        json!({ "report": 1, "title_id": "0100aa0000010000", "name": "Moss Knight", "device": "AYN AYN Thor", "driver": "Turnip", "played_s": 2520,
            "fps_avg": 29.81, "fps_low1": 24.2, "stutters": 3, "watts_avg": 7.94, "wh_used": 5.5, "soc_peak": -1, "settings": "30 fps, balanced", "fps": fps })
        .as_object()
        .cloned()
        .unwrap()
    }

    #[test]
    fn a_session_reads_as_the_app_shows_it() {
        let got = show("0100AA0000010000-20261224-1320.json", &report(), today()).unwrap();
        assert_eq!(got["words"], "Today, 13:20  ·  42 min  ·  29.8 fps");
        assert_eq!(got["date"], "24 December 2026");
        assert_eq!(
            (&got["device"], &got["how"]),
            (&json!("AYN Thor"), &json!("Turnip, 30 fps limit"))
        );
        let numbers: Vec<_> = got["numbers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["value"].as_str().unwrap())
            .collect();
        assert_eq!(
            numbers,
            ["24", "3", "7.9 W", "5.5 Wh"],
            "the heat was not measured"
        );
        assert_eq!(got["line"].as_array().unwrap().len(), 98);
        assert_eq!(
            (&got["dip"], &got["dipWords"]),
            (&json!(48), &json!("18 fps after 20 min"))
        );
        let old = show("0100AA0000010000-20261219-0905.json", &report(), today()).unwrap();
        assert_eq!(old["when"], "19 Dec 2026, 09:05");
        assert_eq!(played(72), "1 h 12 min");
    }

    #[test]
    fn a_report_without_numbers_is_no_session() {
        let mut r = report();
        r["fps_avg"] = json!(-1);
        assert_eq!(
            show("0100AA0000010000-20261224-1320.json", &r, today()),
            None
        );
        let mut r = report();
        r["played_s"] = json!(20);
        assert_eq!(
            show("0100AA0000010000-20261224-1320.json", &r, today()),
            None
        );
        assert!(
            began("latest.json").is_empty()
                && began("0100AA0000010000-20261224-1320.txt").is_empty()
        );
    }
}
