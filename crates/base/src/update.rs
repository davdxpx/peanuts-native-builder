// Developed by @davdxpx
//! Self-update: notices a new builder release, downloads it, checks it and installs it, and tidies up after an update
//! (docs/specs/self-update.md). A release is taken only when its `release.json` is signed with the builder's update keys
//! (docs/specs/signing.md). [`Updates`] is what Settings › Updates and the notice on the Build page show; the window drives
//! it and is told through [`Hooks`].

use crate::signature::{self, Key};
use chrono::{Local, NaiveDateTime, TimeZone};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const LATEST: &str =
    "https://github.com/davdxpx/peanuts-native-builder/releases/latest/download/release.json";
pub const RELEASES: &str = "https://github.com/davdxpx/peanuts-native-builder/releases";
/// The names of releases up to 1.2.x.
pub const SETUP: &str = "PeanutsBuilder-Setup.exe";
pub const PORTABLE: &str = "PeanutsBuilder-Windows-Portable.zip";
/// The helper that swaps a portable copy's folder once the builder has closed.
pub const SWAP: &str = include_str!("update_swap.ps1");
const TIMEOUT: Duration = Duration::from_secs(10);
/// `release.json` is a few hundred bytes; a larger answer is not one.
pub const MAX_RELEASE: usize = 65536;
const DAY: i64 = 24 * 3600;

pub const OFFLINE: &str = "Could not reach GitHub. Check the internet connection, then try again.";
pub const UNREADABLE: &str = "The newest release could not be read. Try again later.";
pub const MISMATCH: &str = "The download did not match the release, so it was thrown away. Nothing was changed. Try again.";
pub const NOT_FOUND: &str = "No release was found to update from.";
pub const UNPACK: &str = "The new builder could not be unpacked. Nothing was changed. Check the free space, then try again.";
pub const NOT_PREPARED: &str = "The update could not be prepared. Nothing was changed.";
pub const NOT_STARTED: &str =
    "The new builder could not be started. Nothing was changed. Try again.";
pub const NEWEST: &str = "This is the newest version.";
pub const NOT_WRITABLE: &str = "The AppImage's folder cannot be written, so nothing was changed. Move the AppImage to a folder of yours, or download the new version from the release page.";
pub const RESTART: &str =
    "The builder is updated. Close it and start it again to use the new version.";
pub const BY_HAND: &str = "This copy was not started from its AppImage, so it cannot update itself. Download the new version from the release page (What's new).";
pub const UNSIGNED: &str =
    "The newest release is not signed, so it was not taken. Nothing was changed.";
pub const NOT_OURS: &str = "The newest release is not signed with the builder's key, so it was not taken. Nothing was changed.";
pub const DATA_INSIDE: &str = "This copy keeps its data inside its own folder, so the update cannot replace that folder. Nothing was changed. Unpack the new version into a new folder instead.";

/// Whether `inner` is `outer` or inside it, as Windows compares paths: without case, resolving symlinks/junctions when present.
pub fn within(inner: &Path, outer: &Path) -> bool {
    let norm = |p: &Path| -> PathBuf {
        let mut cur = p.to_path_buf();
        let mut tail = Vec::new();
        while !cur.exists() {
            let Some(name) = cur.file_name() else { break };
            tail.push(name.to_os_string());
            if !cur.pop() {
                break;
            }
        }
        let resolved = if let Ok(mut base) = fs::canonicalize(&cur) {
            for part in tail.into_iter().rev() {
                base.push(part);
            }
            base
        } else {
            p.to_path_buf()
        };
        PathBuf::from(resolved.to_string_lossy().to_lowercase())
    };
    norm(inner).starts_with(norm(outer))
}

/// What went wrong, in words for the window; or the user cancelled.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Words(&'static str),
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Words(w) => write!(f, "{w}"),
            Error::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for Error {}

/// The setup's and the portable zip's names from 1.3.0 on; releases up to 1.2.x carry [`SETUP`] and [`PORTABLE`].
pub fn file_names(version: &str) -> (String, String) {
    (
        format!("PeanutsBuilder-Setup-{version}.exe"),
        format!("PeanutsBuilder-Windows-Portable-{version}.zip"),
    )
}

/// The Linux AppImage of a release from 1.4 on, for this processor (docs/plan/linux.md).
pub fn appimage_name(version: &str) -> String {
    format!(
        "PeanutsBuilder-Linux-{}-{version}.AppImage",
        std::env::consts::ARCH
    )
}

/// `release.json`, with the fields self-update reads; `peanuts` is `peanuts_full` when the file has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub builder: String,
    pub peanuts: String,
    pub upstream: String,
    pub files: BTreeMap<String, String>,
}

fn hex(text: &str, lengths: std::ops::RangeInclusive<usize>) -> bool {
    lengths.contains(&text.len()) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `release.json` from the network, every field checked; None when anything does not pass. Other keys (`packer`,
/// `peanuts_apk`) are not looked at.
pub fn parse_release(raw: &[u8]) -> Option<Release> {
    parse_release_for(raw, crate::LINUX)
}

/// [`parse_release`] for the Windows builder or the Linux one. Windows reads `files`, which names the setup and the zip, as 1.3.0
/// does; Linux reads `linux` › `files`, which names the AppImage alone. Each leaves the other's files alone.
pub fn parse_release_for(raw: &[u8], linux: bool) -> Option<Release> {
    let data: Map<String, Value> = serde_json::from_slice(raw).ok()?;
    let text = |k: &str| data.get(k).and_then(Value::as_str).map(str::to_string);
    let (builder, peanuts, upstream) = (text("builder")?, text("peanuts")?, text("upstream")?);
    // `peanuts` stays MAJOR.MINOR.PATCH, which builders up to 1.4.5 require; `peanuts_full` carries a hotfix number (0.2.2.1)
    let full = match data.get("peanuts_full") {
        Some(v) => v.as_str()?.to_string(),
        None => peanuts.clone(),
    };
    if crate::version_key(&builder).is_none()
        || crate::version_key(&peanuts).is_none()
        || crate::version_key(&full).is_none()
        || !hex(&upstream, 7..=40)
    {
        return None;
    }
    let listed = if linux {
        data.get("linux")?.get("files")?
    } else {
        data.get("files")?
    };
    let mut files = BTreeMap::new();
    for (name, sha) in listed.as_object()? {
        files.insert(
            name.clone(),
            sha.as_str().filter(|s| hex(s, 64..=64))?.to_string(),
        );
    }
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    let fits = if linux {
        names == [appimage_name(&builder).as_str()]
    } else {
        let (setup, portable) = file_names(&builder);
        let mut want = [[setup.as_str(), portable.as_str()], [SETUP, PORTABLE]];
        want.iter_mut().for_each(|w| w.sort());
        want.iter().any(|w| names == w)
    };
    fits.then_some(Release {
        builder,
        peanuts: full,
        upstream,
        files,
    })
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        .timeout_per_read(Some(TIMEOUT)) // a stall, not the whole download: a slow line takes minutes for the setup
        .http_status_as_error(false)
        .user_agent("PeanutsNativeBuilder-update")
        .build()
        .into()
}

/// Why a signed file was not taken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SignedError {
    /// The file or its signature could not be fetched.
    Get(GetError),
    /// The file is larger than it may be.
    TooLarge,
    /// There is no signature beside it.
    Unsigned,
    /// The signature is not one of `keys` over these bytes.
    NotOurs,
}

/// A small file at `url` (at most `max` bytes) and its signature `<url>.sig`; the file only when one of `keys` signed its exact bytes.
pub fn get_signed(url: &str, max: usize, keys: &[Key]) -> Result<Vec<u8>, SignedError> {
    let raw = get(url).map_err(SignedError::Get)?;
    if raw.len() > max {
        return Err(SignedError::TooLarge);
    }
    let sig = match get(&format!("{url}.sig")) {
        Ok(sig) => sig,
        Err(GetError::NotFound) => return Err(SignedError::Unsigned),
        Err(e) => return Err(SignedError::Get(e)),
    };
    if !signature::check(keys, &raw, &sig) {
        return Err(SignedError::NotOurs);
    }
    Ok(raw)
}

/// The newest release's `release.json` at `url` ([`LATEST`]), when one of `keys` ([`signature::update_keys`]) signed it.
pub fn fetch_release(url: &str, keys: &[Key]) -> Result<Release, Error> {
    fetch_release_for(url, keys, crate::LINUX)
}

/// [`fetch_release`] for the Windows builder or the Linux one. On Linux a signed release that carries only the Windows files (a
/// hotfix for Windows) is no update: [`NEWEST`], not [`UNREADABLE`].
pub fn fetch_release_for(url: &str, keys: &[Key], linux: bool) -> Result<Release, Error> {
    let raw = get_signed(url, MAX_RELEASE, keys).map_err(|e| {
        Error::Words(match e {
            SignedError::Get(GetError::NotFound) => NOT_FOUND,
            SignedError::Get(GetError::Status(_)) | SignedError::TooLarge => UNREADABLE,
            SignedError::Get(GetError::Offline) => OFFLINE,
            SignedError::Unsigned => UNSIGNED,
            SignedError::NotOurs => NOT_OURS,
        })
    })?;
    match parse_release_for(&raw, linux) {
        Some(r) => Ok(r),
        None if linux && parse_release_for(&raw, false).is_some() => Err(Error::Words(NEWEST)),
        None => Err(Error::Words(UNREADABLE)),
    }
}

/// Why [`get`] brought nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GetError {
    /// HTTP 404.
    NotFound,
    /// Another HTTP status than 200 and 404.
    Status(u16),
    /// No connection, a timeout, or the body broke off.
    Offline,
}

/// A whole small file from `url` (at most [`MAX_SMALL`] bytes), not cached on the way (`release.json` and its signature).
pub fn get(url: &str) -> Result<Vec<u8>, GetError> {
    let r = agent()
        .get(url)
        .header("Cache-Control", "no-cache")
        .call()
        .map_err(|_| GetError::Offline)?;
    match r.status().as_u16() {
        200 => {}
        404 => return Err(GetError::NotFound),
        s => return Err(GetError::Status(s)),
    }
    let mut raw = Vec::new();
    r.into_body()
        .into_with_config()
        .limit(u64::MAX)
        .reader()
        .take(MAX_SMALL)
        .read_to_end(&mut raw)
        .map_err(|_| GetError::Offline)?;
    Ok(raw)
}

/// What [`get`] reads at most: a file cut off there fails its signature or its checks.
pub const MAX_SMALL: u64 = 1 << 20;

/// Installed (Inno Setup's uninstaller is beside the program) or portable on Windows; on Linux the AppImage, or a copy that was
/// not started from one (unpacked, or run from source), which cannot update itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Installed,
    Portable,
    AppImage,
    ByHand,
}

pub fn copy_kind(root: &Path) -> Kind {
    copy_kind_in(root, appimage().as_deref(), crate::LINUX)
}

/// [`copy_kind`] with the AppImage this builder runs from given, on Linux or not.
pub fn copy_kind_in(root: &Path, appimage: Option<&Path>, linux: bool) -> Kind {
    match (appimage, linux) {
        // APPIMAGE means something only on Linux: on Windows the kind stays the folder's
        (Some(_), true) => Kind::AppImage,
        (None, true) => Kind::ByHand,
        _ if root.join("unins000.exe").is_file() && root.join("PeanutsBuilder.exe").is_file() => {
            Kind::Installed
        }
        _ => Kind::Portable,
    }
}

/// The AppImage this builder runs from: `APPIMAGE`, which the AppImage's runtime sets, when it names a file.
pub fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

/// The file of `release` for this kind of copy: its name and SHA-256.
pub fn pick(release: &Release, kind: Kind) -> (String, String) {
    let (setup, portable) = file_names(&release.builder);
    let name = match (kind, release.files.contains_key(&setup)) {
        (Kind::AppImage | Kind::ByHand, _) => appimage_name(&release.builder),
        (Kind::Installed, true) => setup,
        (Kind::Portable, true) => portable,
        (Kind::Installed, false) => SETUP.into(), // a release up to 1.2.x
        (Kind::Portable, false) => PORTABLE.into(),
    };
    let sha = release.files.get(&name).cloned().unwrap_or_default();
    (name, sha)
}

pub fn sha256(path: &Path) -> io::Result<String> {
    let (mut h, mut f, mut buf) = (Sha256::new(), File::open(path)?, vec![0; 1 << 20]);
    loop {
        match f.read(&mut buf)? {
            0 => break,
            n => h.update(&buf[..n]),
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Downloads `url` to `dest`, resuming `dest.part` when the server allows it; a file that fails its check is deleted.
/// `progress(done, total)` returning false cancels it, and the part stays for the next try.
pub fn download(
    url: &str,
    dest: &Path,
    sha: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<PathBuf, Error> {
    let io_err = |_| Error::Words(NOT_PREPARED);
    if let Some(d) = dest.parent() {
        fs::create_dir_all(d).map_err(io_err)?;
    }
    let part = with_suffix(dest, ".part");
    let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let mut req = agent().get(url);
    if have > 0 {
        req = req.header("Range", format!("bytes={have}-"));
    }
    let r = req.call().map_err(|_| Error::Words(OFFLINE))?;
    match r.status().as_u16() {
        206 if have > 0 => {}
        200 => have = 0,      // the server sends it whole
        416 if have > 0 => {} // the part is already whole
        _ => return Err(Error::Words(OFFLINE)),
    }
    if r.status() != 416 {
        let total = r
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .map_or(0, |len| have + len);
        let mut out = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(have > 0)
            .truncate(have == 0)
            .open(&part)
            .map_err(io_err)?;
        let mut body = r.into_body().into_with_config().limit(u64::MAX).reader();
        let mut buf = vec![0; 1 << 20];
        loop {
            if !progress(have, total) {
                return Err(Error::Cancelled);
            }
            let n = body.read(&mut buf).map_err(|_| Error::Words(OFFLINE))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(io_err)?;
            have += n as u64;
        }
        out.sync_all().map_err(io_err)?;
        drop(out);
        progress(have, total);
    }
    if sha256(&part).ok().as_deref() != Some(sha) {
        let _ = fs::remove_file(&part);
        return Err(Error::Words(MISMATCH));
    }
    fs::rename(&part, dest).map_err(io_err)?;
    Ok(dest.to_path_buf())
}

/// Unpacks the portable zip beside the program folder, as `<folder>.new`.
pub fn unpack(archive: &Path, root: &Path) -> Result<PathBuf, Error> {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let new = root.with_file_name(format!("{name}.new"));
    let _ = fs::remove_dir_all(&new);
    let done = File::open(archive)
        .map_err(|e| e.to_string())
        .and_then(|f| zip::ZipArchive::new(f).map_err(|e| e.to_string()))
        .and_then(|mut z| z.extract(&new).map_err(|e| e.to_string()));
    if done.is_err() {
        let _ = fs::remove_dir_all(&new);
        return Err(Error::Words(UNPACK));
    }
    if !new.join("PeanutsBuilder.exe").is_file() {
        let _ = fs::remove_dir_all(&new);
        return Err(Error::Words(UNREADABLE));
    }
    Ok(new)
}

pub fn swap_command(root: &Path, new: &Path, pid: u32, script: &Path) -> Vec<String> {
    let p = |p: &Path| p.to_string_lossy().into_owned();
    [
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-WindowStyle",
        "Hidden",
        "-File",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([
        p(script),
        "-Wait".into(),
        pid.to_string(),
        "-Root".into(),
        p(root),
        "-New".into(),
        p(new),
    ])
    .collect()
}

fn quiet(cmd: &mut Command, apart: bool) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000; // a hidden console of its own
        // never DETACHED_PROCESS: PowerShell without any console exits at once and runs nothing
        const NEW_GROUP: u32 = 0x0000_0200; // CREATE_NEW_PROCESS_GROUP
        cmd.creation_flags(if apart {
            NO_WINDOW | NEW_GROUP
        } else {
            NO_WINDOW
        });
    }
    let _ = apart;
    cmd
}

/// Starts a command line without a window, apart from this builder so that it outlives it.
pub fn spawn_apart(cmd: &[String]) -> io::Result<()> {
    quiet(Command::new(&cmd[0]).args(&cmd[1..]), true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

/// Runs a command line as [`swap_command`] gives it, without a window; the exit code.
pub fn run_hidden(cmd: &[String]) -> io::Result<i32> {
    Ok(quiet(Command::new(&cmd[0]).args(&cmd[1..]), false)
        .status()?
        .code()
        .unwrap_or(-1))
}

/// Starts the helper that swaps the folders once this builder has closed; its script is written into `folder`, and it works
/// beside the program folder.
pub fn start_swap(root: &Path, new: &Path, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let script = folder.join("update_swap.ps1");
    fs::write(&script, SWAP)?;
    spawn_apart(&swap_command(root, new, std::process::id(), &script))
}

/// Starts the setup silently; it starts the builder again when it is done.
pub fn start_installer(setup: &Path) -> io::Result<()> {
    Command::new(setup)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()
        .map(drop)
}

/// Puts the downloaded AppImage `new` in place of `appimage`: written beside it as `<name>.new`, made executable and renamed over
/// it. The running builder keeps its old file open until it closes. When the folder cannot be written nothing is changed.
pub fn replace_appimage(new: &Path, appimage: &Path) -> Result<(), Error> {
    // the file itself, so a symbolic link to it keeps pointing at the updated AppImage
    let target = fs::canonicalize(appimage).unwrap_or_else(|_| appimage.to_path_buf());
    let next = with_suffix(&target, ".new");
    let done = fs::copy(new, &next)
        .and_then(|_| {
            fs::OpenOptions::new()
                .write(true)
                .open(&next)
                .and_then(|f| f.sync_all())
        })
        .and_then(|()| executable(&next))
        .and_then(|()| fs::rename(&next, &target));
    if done.is_err() {
        let _ = fs::remove_file(&next);
        return Err(Error::Words(NOT_WRITABLE));
    }
    Ok(())
}

fn executable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    let _ = path;
    Ok(())
}

/// The command that starts `appimage` once the process `pid` (this builder) has ended.
pub fn relaunch_command(pid: u32, appimage: &Path) -> Vec<String> {
    [
        "sh",
        "-c",
        "while kill -0 \"$1\" 2>/dev/null; do sleep 0.3; done; exec \"$2\"",
        "sh",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([pid.to_string(), appimage.to_string_lossy().into_owned()])
    .collect()
}

/// Starts the new AppImage once this builder has closed, in a process group of its own so it outlives the window.
pub fn relaunch(appimage: &Path) -> io::Result<()> {
    let cmd = relaunch_command(std::process::id(), appimage);
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..])
        .current_dir(
            appimage
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("/")),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for var in [
        "APPDIR",
        "APPIMAGE",
        "ARGV0",
        "OWD",
        "LD_LIBRARY_PATH",
        "QT_PLUGIN_PATH",
        "QML2_IMPORT_PATH",
    ] {
        c.env_remove(var);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c.spawn().map(drop)
}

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
    let fail_mark = root.join("update-swap-failed.txt");
    if fail_mark.is_file() && fs::remove_file(&fail_mark).is_ok() {
        gone.push(fail_mark);
    }
    let mut remove = |p: PathBuf| {
        if !within(data, &p) && fs::remove_dir_all(&p).is_ok() {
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

// ---- What the window shows ----

/// What the steps of an update do; tests put stand-ins here.
pub trait Ops: Send + Sync {
    fn fetch(&self) -> Result<Release, Error> {
        fetch_release(LATEST, &signature::update_keys())
    }
    fn download(
        &self,
        url: &str,
        dest: &Path,
        sha: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<PathBuf, Error> {
        download(url, dest, sha, progress)
    }
    fn unpack(&self, archive: &Path, root: &Path) -> Result<PathBuf, Error> {
        unpack(archive, root)
    }
    fn start_installer(&self, setup: &Path) -> io::Result<()> {
        start_installer(setup)
    }
    fn start_swap(&self, root: &Path, new: &Path, folder: &Path) -> io::Result<()> {
        start_swap(root, new, folder)
    }
    /// What kind of copy the builder in `root` is.
    fn kind(&self, root: &Path) -> Kind {
        copy_kind(root)
    }
    /// The new AppImage in place of the running one, then started once this builder has closed.
    fn swap_appimage(&self, new: &Path) -> Result<(), Error> {
        let target = appimage().ok_or(Error::Words(NOT_PREPARED))?;
        replace_appimage(new, &target)?;
        relaunch(&target).map_err(|_| Error::Words(RESTART))
    }
}

/// The real steps.
pub struct Real;
impl Ops for Real {}

/// Work that runs off the window's thread.
pub type Work = Box<dyn FnOnce() + Send>;

/// How [`Updates`] reaches the window. `changed` and `leave` can be called from a worker thread: the window queues them onto
/// its own thread.
pub struct Hooks {
    /// Something shown changed: read the properties again.
    pub changed: Box<dyn Fn() + Send + Sync>,
    /// The update runs: the window closes.
    pub leave: Box<dyn Fn() + Send + Sync>,
    /// Whether a build or the task list runs (between two games of the list too).
    pub busy: Box<dyn Fn() -> bool + Send + Sync>,
    /// Runs work off the window's thread.
    pub run: Box<dyn Fn(Work) + Send + Sync>,
}

impl Hooks {
    /// Hooks that do nothing, with work on its own thread; set the fields the window needs.
    pub fn new() -> Self {
        Self {
            changed: Box::new(|| {}),
            leave: Box::new(|| {}),
            busy: Box::new(|| false),
            run: Box::new(|work| {
                std::thread::spawn(work);
            }),
        }
    }
}

impl Default for Hooks {
    fn default() -> Self {
        Self::new()
    }
}

/// `update/state.json`.
#[derive(Debug, Clone, PartialEq)]
struct Saved {
    on_start: bool,
    last: String,
    skipped: String,
}

struct Inner {
    state: &'static str,
    release: Option<Release>,
    message: String,
    done: u64,
    total: u64,
    cancel: bool,
    saved: Saved,
}

struct Shared {
    root: PathBuf,
    folder: PathBuf,
    data: PathBuf,
    current: String,
    ops: Box<dyn Ops>,
    hooks: Hooks,
    inner: Mutex<Inner>,
}

/// What Settings › Updates and the notice on the Build page show. `state`: "", checking, ready, waiting, downloading,
/// unpacking, starting, failed, latest.
#[derive(Clone)]
pub struct Updates(Arc<Shared>);

fn parse_last(last: &str) -> Option<chrono::DateTime<Local>> {
    let naive = NaiveDateTime::parse_from_str(last, "%Y-%m-%dT%H:%M:%S").ok()?;
    Local.from_local_datetime(&naive).earliest()
}

impl Updates {
    /// For the builder in `root` (its `VERSION`), keeping its files in `data`/update.
    pub fn new(root: &Path, data: &Path, ops: Box<dyn Ops>, hooks: Hooks) -> Self {
        let folder = data.join("update");
        let saved = Self::load(&folder);
        Self(Arc::new(Shared {
            root: root.into(),
            folder,
            data: data.into(),
            current: crate::builder_version(root),
            ops,
            hooks,
            inner: Mutex::new(Inner {
                state: "",
                release: None,
                message: String::new(),
                done: 0,
                total: 0,
                cancel: false,
                saved,
            }),
        }))
    }

    /// The real builder: the program's folder and the data folder.
    pub fn for_builder(hooks: Hooks) -> Self {
        Self::new(
            &crate::app_root(),
            &crate::data_dir(),
            Box::new(Real),
            hooks,
        )
    }

    fn load(folder: &Path) -> Saved {
        let mut saved = Saved {
            on_start: true,
            last: String::new(),
            skipped: String::new(),
        };
        let path = folder.join("state.json");
        match crate::read_json::<Value>(&path) {
            None => {}
            Some(Ok(Value::Object(data))) => {
                if let Some(v) = data.get("onStart").and_then(Value::as_bool) {
                    saved.on_start = v;
                }
                if let Some(v) = data.get("last").and_then(Value::as_str) {
                    saved.last = v.into();
                }
                if let Some(v) = data.get("skipped").and_then(Value::as_str) {
                    saved.skipped = v.into();
                }
            }
            Some(_) => crate::set_aside(&path),
        }
        saved
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        (self.0.hooks.changed)()
    }

    fn save(&self, change: impl FnOnce(&mut Saved)) {
        let saved = {
            let mut i = self.lock();
            change(&mut i.saved);
            i.saved.clone()
        };
        let mut m = Map::new();
        m.insert("onStart".into(), saved.on_start.into());
        m.insert("last".into(), saved.last.into());
        m.insert("skipped".into(), saved.skipped.into());
        let _ = fs::create_dir_all(&self.0.folder)
            .and_then(|_| crate::write_json(&self.0.folder.join("state.json"), &m, 2));
        self.changed();
    }

    fn set(&self, state: &'static str, message: &str) {
        {
            let mut i = self.lock();
            i.state = state;
            i.message = message.into();
        }
        self.changed();
    }

    // -- what the window reads --

    pub fn state(&self) -> String {
        self.lock().state.into()
    }
    pub fn release(&self) -> Option<Release> {
        self.lock().release.clone()
    }
    pub fn message(&self) -> String {
        self.lock().message.clone()
    }
    pub fn on_start(&self) -> bool {
        self.lock().saved.on_start
    }
    pub fn shown(&self) -> bool {
        let i = self.lock();
        let builder = i.release.as_ref().map(|r| r.builder.as_str()).unwrap_or("");
        !matches!(i.state, "" | "checking" | "latest") && builder != i.saved.skipped
    }
    pub fn building(&self) -> bool {
        (self.0.hooks.busy)()
    }
    /// (fraction 0..1, "12 MB of 34 MB" or "").
    pub fn progress(&self) -> (f64, String) {
        let i = self.lock();
        if i.total == 0 {
            return (0.0, String::new());
        }
        let mb = |b: u64| (b as f64 / 1048576.0).round();
        (
            (i.done as f64 / i.total as f64).min(1.0),
            format!("{:.0} MB of {:.0} MB", mb(i.done), mb(i.total)),
        )
    }
    pub fn last(&self) -> String {
        let Some(when) = parse_last(&self.lock().saved.last) else {
            return "Not looked yet".into();
        };
        let day = if when.date_naive() == Local::now().date_naive() {
            "today".to_string()
        } else {
            when.format("%d %b %Y").to_string()
        };
        format!("Last looked {day} at {}", when.format("%H:%M"))
    }
    /// The release page of the release found, for **What's new**.
    pub fn whats_new_url(&self) -> String {
        let builder = self.release().map(|r| r.builder).unwrap_or_default();
        format!("{RELEASES}/tag/v{builder}")
    }

    // -- what the window starts --

    /// At the start of the window: tidy up after an update, then look at most once a day.
    pub fn startup(&self) {
        let me = self.clone();
        (self.0.hooks.run)(Box::new(move || {
            tidy(&me.0.root, &me.0.data, &me.0.current);
        }));
        let (on, due) = {
            let i = self.lock();
            let due = parse_last(&i.saved.last)
                .is_none_or(|t| Local::now().timestamp() - t.timestamp() >= DAY);
            (i.saved.on_start, due)
        };
        if on && due {
            self.look(true);
        }
    }

    /// **Look for updates**: also shows a release put away before.
    pub fn check(&self) {
        self.save(|s| s.skipped.clear());
        self.look(false);
    }

    fn look(&self, quiet: bool) {
        if matches!(
            self.lock().state,
            "checking" | "downloading" | "unpacking" | "starting" | "waiting"
        ) {
            return;
        }
        self.set("checking", "");
        let me = self.clone();
        (self.0.hooks.run)(Box::new(move || {
            let got = me.0.ops.fetch();
            if matches!(got, Ok(_) | Err(Error::Words(NEWEST))) {
                me.save(|s| s.last = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string());
            }
            match got {
                Ok(r) if crate::newer(&r.builder, &me.0.current) => {
                    me.lock().release = Some(r);
                    me.set("ready", "");
                }
                Ok(_) | Err(Error::Words(NEWEST)) => me.set("latest", NEWEST),
                Err(e) => me.set("", &if quiet { String::new() } else { e.to_string() }),
            }
        }));
    }

    pub fn set_on_start(&self, on: bool) {
        self.save(|s| s.on_start = on);
    }

    /// Puts the release found away, until a newer one or **Look for updates**.
    pub fn dismiss(&self) {
        let builder = self.release().map(|r| r.builder).unwrap_or_default();
        self.save(|s| s.skipped = builder);
    }

    pub fn update(&self) {
        {
            let i = self.lock();
            if !matches!(i.state, "ready" | "failed") || i.release.is_none() {
                return;
            }
        }
        if self.building() {
            self.set("waiting", ""); // no update while a build runs; it starts when the builds are done
            return;
        }
        self.go();
    }

    pub fn cancel(&self) {
        let waiting = {
            let mut i = self.lock();
            i.cancel = true;
            i.state == "waiting"
        };
        if waiting {
            self.set("ready", "");
        }
    }

    /// The window calls this when a build or the task list starts or ends.
    pub fn builds_changed(&self) {
        self.changed();
        if self.lock().state == "waiting" && !self.building() {
            self.go();
        }
    }

    fn go(&self) {
        let Some(release) = self.release() else {
            return;
        };
        let kind = self.0.ops.kind(&self.0.root);
        if kind == Kind::ByHand {
            return self.set("failed", BY_HAND);
        }
        // the swap renames the whole folder, and the new builder removes the old one: data inside it would go with it
        if kind == Kind::Portable && within(&self.0.data, &self.0.root) {
            return self.set("failed", DATA_INSIDE);
        }
        let (name, sha) = pick(&release, kind);
        let dest = self.0.folder.join(format!("{}-{name}", release.builder));
        let url = format!("{RELEASES}/download/v{}/{name}", release.builder);
        {
            let mut i = self.lock();
            i.cancel = false;
            i.done = 0;
            i.total = 0;
        }
        self.set("downloading", "");
        let me = self.clone();
        (self.0.hooks.run)(Box::new(move || {
            let mut progress = |done: u64, total: u64| {
                let go_on = {
                    let mut i = me.lock();
                    (i.done, i.total) = (done, total);
                    !i.cancel
                };
                me.changed();
                go_on
            };
            let got =
                me.0.ops
                    .download(&url, &dest, &sha, &mut progress)
                    .and_then(|got| {
                        if kind != Kind::Portable {
                            return Ok(got);
                        }
                        me.set("unpacking", "");
                        let new = me.0.ops.unpack(&got, &me.0.root);
                        let _ = fs::remove_file(&got);
                        new
                    });
            let got = match got {
                Ok(got) => got,
                Err(Error::Cancelled) => return me.set("ready", ""),
                Err(e) => return me.set("failed", &e.to_string()),
            };
            me.set("starting", "");
            let not_started = |_| Error::Words(NOT_STARTED);
            let started = match kind {
                Kind::Installed => me.0.ops.start_installer(&got).map_err(not_started),
                Kind::Portable => {
                    me.0.ops
                        .start_swap(&me.0.root, &got, &me.0.folder)
                        .map_err(not_started)
                }
                Kind::AppImage | Kind::ByHand => {
                    let swapped = me.0.ops.swap_appimage(&got);
                    let _ = fs::remove_file(&got);
                    swapped
                }
            };
            if let Err(e) = started {
                if kind == Kind::Portable {
                    let _ = fs::remove_dir_all(&got);
                }
                return me.set("failed", &e.to_string());
            }
            (me.0.hooks.leave)();
        }));
    }
}
