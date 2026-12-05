#!/usr/bin/env python3
"""Peanuts Native Builder for Windows: what the window drives (builder_app.py and qml/ draw it)."""
from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

APP_TITLE = "Peanuts Native Builder"
UPSTREAM_REPO = "igawa6/peanuts-native"
UPSTREAM_BRANCH = "dev"
UPSTREAM_TARBALL = f"https://codeload.github.com/{UPSTREAM_REPO}/tar.gz/refs/heads/{UPSTREAM_BRANCH}"
UPSTREAM_COMMIT_API = f"https://api.github.com/repos/{UPSTREAM_REPO}/commits/{UPSTREAM_BRANCH}"
RELEASES_URL = "https://github.com/davdxpx/peanuts-native-builder/releases"
CONFIG_PATH = Path.home() / ".peanuts_builder_win.json"

IMPORT_EXTS = {".nsp", ".xci", ".nsz", ".xcz"}
RE_TAG = re.compile(r"\s*\[[^\]]*\]")
RE_TITLE_ID = re.compile(r"\[([0-9A-Fa-f]{16})\]")
RE_SPLIT = re.compile(r"^progress:\s*(\d+)/(\d+)")
RE_BUILD = re.compile(r"^progress\s+(\d+)\s+(\d+)\s*(.*)")
RE_MOD = re.compile(r"^\s+(\S+):\s+(rewriting|done|unchanged|kept)")
RE_PACK_OUT = re.compile(r"^pack:\s+(.+?)\s*$")
RE_GAME_OUT = re.compile(r"^game:\s+(.+?)(?:\s+\(dry run:.*\))?\s*$")
RE_IMPORT = re.compile(r"^\s+\[\s*[\d.]+s\] .+?\s(\d+) / (\d+) MiB\s*$")
RE_PROBE_FILE = re.compile(r"^(.+)  \(\d+ titles?, [0-9.]+s\)$")
RE_PROBE_TITLE = re.compile(
    r'^\s+title ([0-9A-Fa-f]{16})\s+app ([0-9A-Fa-f]{16})\s+kind (\S+)\s+version (\d+)\s+name "(.*)"\s+publisher "(.*)"\s*$'
)
RE_PROBE_SIZE = re.compile(r"^\s+size ([0-9A-Fa-f]{16})\s+(\d+)\s+unpack (\d+)")
RE_TOOL = re.compile(r"^(ok |\[RED\] )(.+?)(?:: (.*))?$")


def app_root() -> Path:
    return Path(__file__).resolve().parents[1]


def upstream_root(base: Path | None = None) -> Path:
    root = base or app_root()
    bundled = root / "upstream"
    if bundled.is_dir():
        return bundled
    return root


def importer_path(base: Path | None = None) -> Path | None:
    env_imp = os.environ.get("NX_IMPORTER", "").strip()
    if env_imp and Path(env_imp).is_file():
        return Path(env_imp)
    root = base or app_root()
    for cand in (root / "tools" / "nximport_cli.exe", root / "tools" / "nximport_cli"):
        if cand.is_file():
            return cand
    return None


def default_keys_path() -> str:
    raw = os.environ.get("NX_KEYS") or str(Path.home() / ".switch" / "prod.keys")
    p = Path(raw).expanduser()
    return str(p) if p.is_file() else ""


def builder_version(base: Path | None = None) -> str:
    """The builder's own version (VERSION at the app's root), not the Peanuts Native version it is based on."""
    try:
        return ((base or app_root()) / "VERSION").read_text(encoding="utf-8").strip()
    except OSError:
        return ""


def data_dir() -> Path:
    """Where the builder keeps what it records (library, queue, logs); PEANUTS_BUILDER_DATA moves it, tests use that."""
    raw = os.environ.get("PEANUTS_BUILDER_DATA", "").strip()
    return Path(raw) if raw else Path(os.environ.get("LOCALAPPDATA") or Path.home()) / "PeanutsNativeBuilder" / "data"


def load_saved_prefs() -> dict:
    try:
        data = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def save_prefs(data: dict) -> None:
    try:
        CONFIG_PATH.write_text(json.dumps(data, indent=2), encoding="utf-8")
    except OSError:
        pass


def clean_game_folder_name(game_path: str | Path) -> str:
    stem = Path(game_path).stem
    cleaned = RE_TAG.sub("", stem).strip()
    return cleaned or stem


def export_for_phone(game_path: str | Path, pack_path: str | Path, dest_root: str | Path) -> Path:
    """Copy only the .nup (or dump), optional .png icon, and <titleID>-work/android-pack into dest_root/<Game Name>/."""
    gp = Path(game_path) if game_path else Path("")
    pp = Path(pack_path)
    if not pp.is_dir():
        raise FileNotFoundError(f"Pack folder not found: {pp}")
    if gp.is_file():
        folder_name = clean_game_folder_name(gp)
    elif gp.is_dir():
        folder_name = gp.name
    else:
        folder_name = pp.parent.name.replace("-work", "")
    target = Path(dest_root) / folder_name
    target.mkdir(parents=True, exist_ok=True)
    if gp.is_file():
        shutil.copy2(gp, target / gp.name)
        icon = gp.with_suffix(".png")
        if icon.is_file():
            shutil.copy2(icon, target / icon.name)
    elif gp.is_dir() and (gp / "base" / "exefs").is_dir():
        for sub in (Path("base/exefs"), Path("dlc")):
            sdir = gp / sub
            if sdir.is_dir():
                shutil.copytree(sdir, target / sub, dirs_exist_ok=True)
        ups_dir = gp / "updates"
        if ups_dir.is_dir():
            ups = sorted((p for p in ups_dir.iterdir() if p.is_dir() and p.name.isdigit()), key=lambda p: int(p.name))
            if ups:
                shutil.copytree(ups[-1], target / "updates" / ups[-1].name, dirs_exist_ok=True)
    elif gp.is_dir() and (gp / "exefs").is_dir():
        shutil.copytree(gp / "exefs", target / "exefs", dirs_exist_ok=True)
    pack_rel = Path(pp.parent.name) / pp.name if pp.parent.name.endswith("-work") else Path(pp.name)
    pack_dest = target / pack_rel
    if pack_dest.exists():
        shutil.rmtree(pack_dest)
    pack_dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copytree(pp, pack_dest)
    return target


def collect_import_files(inputs: list[str]) -> list[str]:
    found: list[str] = []
    seen: set[str] = set()
    for raw in inputs:
        p = Path(raw)
        if p.is_file() and p.suffix.lower() in IMPORT_EXTS:
            rp = str(p)
            if rp not in seen:
                seen.add(rp)
                found.append(rp)
        elif p.is_dir() and not (p / "base" / "exefs").is_dir():
            for child in sorted(p.iterdir()):
                if child.is_file() and not child.name.startswith(".") and child.suffix.lower() in IMPORT_EXTS:
                    rp = str(child)
                    if rp not in seen:
                        seen.add(rp)
                        found.append(rp)
    return found


def build_check_command(importer: Path, keys: str, files: list[str]) -> list[str]:
    if not files:
        raise ValueError("No importable .nsp/.xci/.nsz/.xcz files to check.")
    cmd = [str(importer)]
    if keys.strip():
        cmd += ["--keys", keys.strip()]
    cmd += ["check", *[str(f) for f in files]]
    return cmd


def parse_progress_line(line: str) -> dict | None:
    m = RE_IMPORT.match(line)
    if m:
        return {"kind": "progress", "step": "import", "done": int(m[1]), "total": int(m[2])}
    m = RE_SPLIT.match(line)
    if m:
        return {"kind": "progress", "step": "find", "done": int(m[1]), "total": int(m[2])}
    m = RE_BUILD.match(line)
    if m:
        # the packer counts its code step in thousandths; every other count is the shader library's
        step = "code" if m[3].strip() == "code" else "make"
        return {"kind": "progress", "step": step, "done": int(m[1]), "total": int(m[2])}
    if RE_MOD.match(line):
        return {"kind": "step", "step": "code"}
    if line.startswith("shaders: splitting"):
        return {"kind": "step", "step": "find"}
    if line.startswith("shaders: building"):
        return {"kind": "step", "step": "make"}
    if line.startswith("done: "):
        return {"kind": "step", "step": "finish"}
    if line.startswith("+ "):
        if "push-pack.py" in line:
            return {"kind": "step", "step": "copy"}
        if "pack_android.py" in line:
            return {"kind": "step", "step": "code"}
        if "nximport_cli" in line:
            return {"kind": "step", "step": "import"}
    if line.startswith("[RED] "):
        return {"kind": "problem", "text": line[6:].strip()}
    m = RE_PACK_OUT.match(line)
    if m:
        return {"kind": "pack_out", "path": m[1]}
    m = RE_GAME_OUT.match(line)
    if m:
        return {"kind": "game_out", "path": m[1]}
    return None


# The steps of a build in the app's own words (dev.peanuts.ui.BuildSteps), with the share of the whole each one takes.
# shortcut: fixed shares, measured times per game would be truer once the builder keeps a history
STEPS = (
    ("import", "Importing the game", 20),
    ("code", "Converting the game's code", 10),
    ("find", "Finding the shaders", 15),
    ("make", "Making the shaders", 45),
    ("finish", "Finishing up", 5),
    ("copy", "Copying to the phone", 15),
)


def build_steps(needs_import: bool, no_shaders: bool, push: bool) -> list[str]:
    """The steps this build runs, in order."""
    skip = set()
    if not needs_import:
        skip.add("import")
    if no_shaders:
        skip |= {"find", "make"}
    if not push:
        skip.add("copy")
    return [key for key, _label, _share in STEPS if key not in skip]


def overall_fraction(steps: list[str], current: str, fraction: float) -> float:
    """How far the whole build is, from the step it is in and how far that one is (0 to 1)."""
    if current not in steps:
        return 0.0
    shares = {key: share for key, _label, share in STEPS}
    before = sum(shares[k] for k in steps[: steps.index(current)])
    return (before + shares[current] * min(1.0, max(0.0, fraction))) / sum(shares[k] for k in steps)


# What stopped a build, in words a player reads first: (the [RED] line, what happened, what to do). The line itself stays in the log.
PROBLEMS = (
    (r"no keys file", "prod.keys is missing", "Choose your own prod.keys, then build again."),
    (r"no base game", "The base game is missing", "Add the base game's file together with its update and DLC."),
    (r"several games", "These files belong to several games", "Add the files of one game at a time."),
    (
        r"no profile for",
        "This game has no profile yet",
        "Update the game profiles. If it is still missing, the game is not supported yet.",
    ),
    (
        r"has no build for update .*\(the profile supports: (?P<have>.+?)\); pass",
        "This update is not supported yet",
        "Supported: {have}. Add that update, or turn on Any update version under Advanced.",
    ),
    (
        r"computer cannot run|build it on the phone|Oodle",
        "This game has to be built on the device",
        "A step of it only works in the Peanuts app. Copy the game files to the device and use Build there.",
    ),
    (
        r"may be too small|No space left|not enough space",
        "There is not enough space",
        "Free some space on the drive, or choose another folder to save to.",
    ),
    (
        r"probe failed|found no title",
        "The game files could not be read",
        "Check that the files are complete and that prod.keys fits them.",
    ),
    (
        r"nup failed|verify failed|damaged",
        "The import did not finish",
        "A game file may be damaged or incomplete. Your files are unchanged, the log names the file.",
    ),
    (
        r"push-pack\.py failed",
        "The pack was not copied to the phone",
        "The pack itself is finished. Check the cable and that USB debugging is allowed, then build again.",
    ),
    (r"^stopped$", "The build was stopped", "Finished parts are kept. The next build goes on from there."),
    (
        r"No such file or directory: .*[\\/]upstream[\\/]",
        "A part of the builder is missing",
        "Extract the full archive again, or install the latest release. Your game files are unchanged.",
    ),
)


def explain_problem(lines: list[str]) -> tuple[str, str]:
    """(what happened, what to do) for a build that stopped, from the [RED] lines it printed."""
    for text in reversed(lines):
        for pattern, title, advice in PROBLEMS:
            m = re.search(pattern, text, re.IGNORECASE)
            if m:
                return title, advice.format(**m.groupdict())
    return "The build did not finish", "Your game files are unchanged. The log says where it stopped."


def parse_probe(text: str) -> list[dict]:
    """The titles in nximport_cli's probe output: file, title, app, kind (base, update, dlc), version, name, publisher, size, unpack."""
    titles: list[dict] = []
    path = ""
    for line in text.splitlines():
        m = RE_PROBE_FILE.match(line)
        if m:
            path = m[1]
            continue
        m = RE_PROBE_TITLE.match(line)
        if m:
            titles.append(
                {
                    "file": path,
                    "title": m[1].upper(),
                    "app": m[2].upper(),
                    "kind": m[3],
                    "version": int(m[4]),
                    "name": m[5],
                    "publisher": m[6],
                    "size": 0,
                    "unpack": 0,
                }
            )
            continue
        m = RE_PROBE_SIZE.match(line)
        if m:
            for t in titles:
                if t["file"] == path and t["title"] == m[1].upper():
                    t["size"], t["unpack"] = int(m[2]), int(m[3])
    return titles


def profile_builds(repo_dir: Path, app: str) -> dict[int, str]:
    """The game versions a profile supports: {update number: the version players see}; empty without a profile."""
    tsv = repo_dir / "dm" / "games" / app / "game.tsv"
    if not tsv.is_file():
        return {}
    builds: dict[int, str] = {}
    for line in tsv.read_text(encoding="utf-8", errors="replace").splitlines():
        f = line.split("\t")
        if len(f) >= 3 and f[0] == "build" and f[1][:1] == "v" and f[1][1:].isdigit():
            builds[int(f[1][1:])] = f[2] if f[2] != "?" else f[1]
    return builds


def phone_only_reason(repo_dir: Path, app: str) -> str:
    """Why the bundled build script refuses this game on this computer ("" = it builds here), in its own words."""
    script = repo_dir / "peanuts" / "scripts" / "peanuts_build.py"
    try:
        spec = importlib.util.spec_from_file_location("peanuts_build_rules", script)
        rules = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(rules)
        rules.check_device_steps(app)
        oodle = rules.PC_DECODE.get(app) and sys.platform == "win32" and not os.environ.get("DM_OODLE_OOZ")  # an own worker builds it here
    except SystemExit as stop:
        return str(stop)
    except Exception:
        return ""  # a newer script with other rules: the build itself still says no
    return "Its shaders are packed in a way only the device can read." if oodle else ""


def update_title(app: str) -> str:
    """The title ID of a game's updates: its base title ID with 800 as its last three hex digits."""
    return app[:-3].upper() + "800" if len(app) == 16 else ""


def support(repo_dir: Path, app: str, version: int | None) -> dict:
    """Whether this version of a game can be built here: ready, version, profile or phone (version None: not known). For version,
    wanted is the update the profile wants (its newest) and needs says so; both are empty otherwise."""
    builds = profile_builds(repo_dir, app)
    supported = ", ".join(builds.values())
    if not builds:
        return {"support": "profile", "supported": "", "wanted": {}, "needs": ""}
    if phone_only_reason(repo_dir, app):
        return {"support": "phone", "supported": supported, "wanted": {}, "needs": ""}
    if version is not None and version not in builds:
        return {"support": "version", "supported": supported, **wanted_update(builds, app, version)}
    return {"support": "ready", "supported": supported, "wanted": {}, "needs": ""}


def wanted_update(builds: dict[int, str], app: str, version: int) -> dict:
    """The update a profile wants for a version it does not support, in words: its newest update; when it supports only the base
    game, the update in the files is too much."""
    newest = max((v for v in builds if v > 0), default=None)
    if newest is None:
        return {"wanted": {}, "needs": f"Only the base game {builds[min(builds)]} is supported. Remove the update from the game's files."}
    label = builds[newest]
    return {
        "wanted": {"version": newest, "label": label, "title": update_title(app)},
        "needs": f"Needs update {label} (v{newest})." + (f" The files have a newer one, v{version}." if version > newest else ""),
    }


def game_parts(titles: list[dict], app: str, builds: dict[int, str]) -> tuple[list[dict], str]:
    """What is in each file of a game, base first, then updates, then DLC: [{file, name, words, base}], and all of it in one line
    (Base v0 · Update 1.2.0 · 2 DLC)."""
    by: dict[str, list[dict]] = {}
    for t in titles:
        if t["app"] == app:
            by.setdefault(t["file"], []).append(t)
    parts = []
    for file, own in by.items():
        bases = [t for t in own if t["kind"] == "base"]
        ups = sorted({t["version"] for t in own if t["kind"] == "update"})
        dlc = len({t["title"] for t in own if t["kind"] not in ("base", "update")})
        words = [f"Base v{bases[0]['version']}"] if bases else []
        words += [f"Update {builds.get(v, f'v{v}')}" for v in ups]
        if dlc:
            words.append(f"{dlc} DLC" if dlc > 1 else "DLC")
        order = 0 if bases else 1 if ups else 2
        parts.append({"file": file, "name": Path(file).name, "words": " · ".join(words), "base": bool(bases), "order": order})
    parts.sort(key=lambda x: x["order"])
    base = next((t for t in titles if t["app"] == app and t["kind"] == "base"), None)
    ups = sorted({t["version"] for t in titles if t["app"] == app and t["kind"] == "update"})
    dlc = len({t["title"] for t in titles if t["app"] == app and t["kind"] not in ("base", "update")})
    line = [f"Base v{base['version']}"] if base else []
    if ups:
        line.append(("Update " if len(ups) == 1 else "Updates ") + ", ".join(builds.get(v, f"v{v}") for v in ups))
    if dlc:
        line.append(f"{dlc} DLC")
    return [{k: v for k, v in x.items() if k != "order"} for x in parts], " · ".join(line)


def describe_game(repo_dir: Path, titles: list[dict]) -> dict:
    """What the window says about the chosen files: the game, its versions, and whether it can be built here."""
    bases: dict[str, dict] = {}
    for t in titles:
        if t["kind"] == "base":
            bases.setdefault(t["app"], t)
    if not bases:
        return {"problem": "base"}
    if len(bases) > 1:
        return {"problem": "several"}
    app, base = next(iter(bases.items()))
    updates = {t["version"]: t for t in titles if t["kind"] == "update" and t["app"] == app}
    newest = max(updates, default=0)
    builds = profile_builds(repo_dir, app)
    own = [t for t in titles if t["app"] == app and (t["kind"] != "update" or t["version"] == newest)]
    parts, contents = game_parts(titles, app, builds)
    return {
        "problem": "",
        "app": app,
        "name": base["name"] or updates.get(newest, base)["name"] or app,
        "publisher": base["publisher"],
        "baseFile": base["file"],
        "version": builds.get(newest, f"v{newest}" if newest else ""),
        "updates": [{"version": v, "label": builds.get(v, f"v{v}")} for v in sorted(updates, reverse=True)],
        "dlc": len({t["title"] for t in titles if t["kind"] not in ("base", "update") and t["app"] == app}),
        "size": sum(t["size"] for t in own),
        "unpack": sum(t["unpack"] for t in own),
        "parts": parts,
        "contents": contents,
        **support(repo_dir, app, newest),
    }


def list_games(repo_dir: Path) -> list[dict]:
    """Every game with a profile: title ID, name and the versions it supports, by name."""
    names: dict[str, str] = {}
    try:
        catalog = json.loads((repo_dir / "peanuts" / "games.json").read_text(encoding="utf-8"))
        names = {g["title_id"]: g["name"] for g in catalog["games"]}
    except (OSError, ValueError, KeyError, TypeError):
        pass  # a profile's own name is used then
    games = []
    for tsv in (repo_dir / "dm" / "games").glob("*/game.tsv"):
        app = tsv.parent.name
        name = names.get(app, "")
        if not name:
            m = re.search(r"^name\t(.+)$", tsv.read_text(encoding="utf-8", errors="replace"), re.MULTILINE)
            name = m[1].strip() if m else app
        games.append({"app": app, "name": name, "versions": ", ".join(profile_builds(repo_dir, app).values())})
    return sorted(games, key=lambda g: g["name"].casefold())


def profile_sha(repo_dir: Path) -> str:
    try:
        return str(json.loads((repo_dir / ".builder_upstream.json").read_text(encoding="utf-8-sig")).get("sha", ""))
    except (OSError, ValueError, AttributeError):
        return ""


def parse_tool_check(text: str) -> list[dict]:
    """The rows of scripts/bananative_env.py's check: name, ok, detail."""
    rows = []
    for line in text.splitlines():
        m = RE_TOOL.match(line)
        if m and not m[2].startswith("Tk"):  # Tk drew an older packer window, nothing here uses it
            rows.append({"name": m[2].strip(), "ok": m[1] == "ok ", "detail": (m[3] or "").strip()})
    return rows


def parse_adb_devices(text: str) -> list[dict]:
    """The devices `adb devices -l` lists: serial, name, ready (False: USB debugging is not allowed yet, or it is offline) and
    adb's state (device, unauthorized, offline, ...)."""
    found = []
    for line in text.splitlines():
        f = line.split()
        if len(f) >= 2 and not line.startswith(("List of", "*")):
            model = next((w[6:].replace("_", " ") for w in f if w.startswith("model:")), f[0])
            found.append({"serial": f[0], "name": model, "ready": f[1] == "device", "state": f[1]})
    return found


def drop_unfinished_import(nup: Path) -> None:
    """A build stopped in its import leaves the .nup it was writing: <nup>.tmp, and a solid .nsz's unpacked copy beside it."""
    tmp = nup.with_name(nup.name + ".tmp")
    tmp.unlink(missing_ok=True)
    shutil.rmtree(tmp.with_name(f".{tmp.name}.unpack"), ignore_errors=True)


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check_lock_compatible(current_lock: Path, new_lock: Path) -> tuple[bool, str]:
    if not current_lock.is_file():
        return True, "No local dmsh_chain.lock found; allowing update."
    if not new_lock.is_file():
        return False, "Downloaded archive is missing dm/gfx/tools/dmsh_chain.lock."
    if sha256_file(current_lock) == sha256_file(new_lock):
        return True, "Shader chain lock matches."
    return (
        False,
        "Upstream updated the shader translator chain (dmsh_chain.lock). "
        "Please download the latest Peanuts Native Builder release so the bundled translator matches.",
    )


def build_command(
    python_exe: str,
    repo_dir: Path,
    inputs: list[str],
    keys_path: str = "",
    output_dir: str = "",
    importer_exe: Path | None = None,
    update: str = "",
    jobs: str = "",
    no_shaders: bool = False,
    any_version: bool = False,
    force_nup: bool = False,
    dry_run: bool = False,
    push_adb: bool = False,
    dest: str = "",
    serial: str = "",
    made_by: str = "",
) -> list[str]:
    if not inputs:
        raise ValueError("Select at least one game file, .nup, or folder.")
    script = repo_dir / "peanuts" / "scripts" / "peanuts_build.py"
    cmd = [python_exe, "-u", str(script), *inputs]
    if keys_path.strip():
        cmd += ["--keys", keys_path.strip()]
    if update.strip():
        cmd += ["--update", update.strip()]
    out_clean = output_dir.strip()
    single_in = Path(inputs[0]) if len(inputs) == 1 else None
    is_direct_pack = bool(
        single_in is not None
        and (
            single_in.suffix.lower() == ".nup"
            or (single_in.is_dir() and ((single_in / "base" / "exefs").is_dir() or (single_in / "exefs").is_dir()))
        )
    )
    if out_clean and not is_direct_pack:
        cmd += ["--nup", out_clean]
    if importer_exe and importer_exe.is_file():
        cmd += ["--importer", str(importer_exe)]
    if any_version:
        cmd.append("--any-version")
    if force_nup:
        cmd.append("--force-nup")
    if dry_run:
        cmd.append("--dry-run")
    if push_adb:
        cmd.append("--push")
        if dest.strip():
            cmd += ["--dest", dest.strip()]
        if serial.strip():
            cmd += ["--serial", serial.strip()]

    extra: list[str] = []
    if out_clean and is_direct_pack and single_in is not None:
        m_tid = RE_TITLE_ID.search(single_in.name)
        work_name = f"{m_tid.group(1).upper()}-work" if m_tid else f"{single_in.stem}-work"
        extra += ["--out", str(Path(out_clean) / work_name / "android-pack")]
    if jobs.strip().isdigit() and int(jobs.strip()) > 0:
        extra += ["-J", str(int(jobs.strip()))]
    if no_shaders:
        extra.append("--no-shaders")
    if made_by:
        extra += ["--made-by", made_by]  # pack.tsv's made_by row: the inventory tells the PC's packs from the app's ("app <version>")
    if extra:
        cmd += ["--", *extra]
    return cmd


def tool_env(repo_dir: Path, base_env: dict[str, str] | None = None) -> dict[str, str]:
    env = dict(base_env or os.environ)
    env["PYTHONUTF8"] = "1"
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONUNBUFFERED"] = "1"
    py_dir = Path(sys.executable).resolve().parent
    dotnet_dir = next((p for p in (py_dir / "dotnet", py_dir / "Library" / "dotnet") if p.is_dir()), None)
    extra_bins = [py_dir, py_dir / "Library" / "bin", py_dir / "Scripts"]
    if dotnet_dir is not None:
        extra_bins.append(dotnet_dir)
    existing = env.get("PATH", "").split(os.pathsep)
    add = [str(p) for p in extra_bins if p.is_dir()]
    env["PATH"] = os.pathsep.join(add + [p for p in existing if p and p not in add])
    if dotnet_dir is not None:
        env["DOTNET_ROOT"] = str(dotnet_dir)
        env["DOTNET_MULTILEVEL_LOOKUP"] = "0"
    tools_dir = app_root() / "tools"
    if tools_dir.is_dir():
        env["PATH"] = str(tools_dir) + os.pathsep + env["PATH"]
    env["PEANUTS_REPO"] = str(repo_dir)
    meta = repo_dir / ".builder_upstream.json"
    if meta.is_file() and "DM_PACKER_COMMIT" not in env:
        try:
            sha = json.loads(meta.read_text(encoding="utf-8-sig")).get("sha", "")
            if sha and sha != "latest":
                env["DM_PACKER_COMMIT"] = sha
        except Exception:
            pass
    return env


def _replace_dir(src: Path, dst: Path, preserve_subdirs: tuple[str, ...] = ()) -> None:
    """Replace dst with src cleanly so deleted upstream files don't linger, while preserving specified subdirs."""
    preserved: list[tuple[str, Path]] = []
    if dst.is_dir():
        with tempfile.TemporaryDirectory(prefix="peanuts_keep_", dir=str(dst.parent)) as keep_tmp:
            keep_root = Path(keep_tmp)
            for name in preserve_subdirs:
                sub = dst / name
                if sub.exists():
                    saved = keep_root / name
                    shutil.move(str(sub), str(saved))
                    preserved.append((name, saved))
            shutil.rmtree(dst)
            shutil.copytree(src, dst)
            for name, saved in preserved:
                target = dst / name
                if target.exists():
                    shutil.rmtree(target) if target.is_dir() else target.unlink()
                shutil.move(str(saved), str(target))
    else:
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(src, dst)


def sync_upstream_profiles(repo_dir: Path, log_fn) -> tuple[bool, str]:
    """Download latest upstream tarball and update profiles/scripts if shader lock matches."""
    req = urllib.request.Request(
        UPSTREAM_COMMIT_API,
        headers={"User-Agent": "PeanutsNativeBuilder/1.0"},
    )
    short_sha = ""
    try:
        with urllib.request.urlopen(req, timeout=20) as resp:
            data = json.loads(resp.read().decode("utf-8"))
            short_sha = data.get("sha", "")[:8]
    except Exception:
        pass

    log_fn(f"Downloading {UPSTREAM_REPO} ({UPSTREAM_BRANCH} @ {short_sha or 'latest'})...")
    with tempfile.TemporaryDirectory(prefix="peanuts_upd_") as tmp:
        tmp_path = Path(tmp)
        tar_path = tmp_path / "upstream.tar.gz"
        dl_req = urllib.request.Request(
            UPSTREAM_TARBALL,
            headers={"User-Agent": "PeanutsNativeBuilder/1.0"},
        )
        with urllib.request.urlopen(dl_req, timeout=90) as resp, tar_path.open("wb") as out:
            shutil.copyfileobj(resp, out)

        with tarfile.open(tar_path, "r:gz") as tf:
            members = tf.getmembers()
            top_prefix = members[0].name.split("/")[0]
            needed = (
                f"{top_prefix}/dm/games/",
                f"{top_prefix}/dm/gfx/nvn/",
                f"{top_prefix}/dm/gfx/tools/",
                f"{top_prefix}/dm/ios/tools/ios_metal.py",
                f"{top_prefix}/dm/peanuts/profile/",
                f"{top_prefix}/dm/peanuts/reuse/",
                f"{top_prefix}/dm/third_party/ryujinx/src/Ryujinx.Graphics.Shader/",
                f"{top_prefix}/dm/tools/",
                f"{top_prefix}/peanuts/scripts/",
                f"{top_prefix}/peanuts/VERSION",
                f"{top_prefix}/peanuts/games.tsv",
                f"{top_prefix}/peanuts/games.json",
                f"{top_prefix}/peanuts/release-titles.txt",
                f"{top_prefix}/scripts/",
            )
            skip_bins = (
                f"{top_prefix}/dm/gfx/tools/dmsh_xlate_bin/",
                f"{top_prefix}/dm/gfx/tools/spirv_cross_bin/",
            )
            filtered = [
                m for m in members
                if any(m.name == p.rstrip("/") or m.name.startswith(p) for p in needed)
                and not any(m.name == s.rstrip("/") or m.name.startswith(s) for s in skip_bins)
                and ".." not in Path(m.name).parts
            ]
            try:
                tf.extractall(tmp_path, members=filtered, filter="data")
            except TypeError:
                tf.extractall(tmp_path, members=filtered)

        extracted = tmp_path / top_prefix
        ok, msg = check_lock_compatible(
            repo_dir / "dm" / "gfx" / "tools" / "dmsh_chain.lock",
            extracted / "dm" / "gfx" / "tools" / "dmsh_chain.lock",
        )
        if not ok:
            return False, msg

        for rel in (
            "dm/games",
            "dm/gfx/nvn",
            "dm/peanuts/profile",
            "dm/peanuts/reuse",
            "dm/third_party/ryujinx/src/Ryujinx.Graphics.Shader",
            "dm/tools",
            "peanuts/scripts",
            "scripts",
        ):
            src = extracted / rel
            dst = repo_dir / rel
            if src.is_dir():
                _replace_dir(src, dst)

        gfx_tools_src = extracted / "dm" / "gfx" / "tools"
        if gfx_tools_src.is_dir():
            _replace_dir(gfx_tools_src, repo_dir / "dm" / "gfx" / "tools", preserve_subdirs=("dmsh_xlate_bin", "spirv_cross_bin"))

        for rel in (
            "dm/ios/tools/ios_metal.py",
            "peanuts/VERSION",
            "peanuts/games.tsv",
            "peanuts/games.json",
            "peanuts/release-titles.txt",
        ):
            src = extracted / rel
            dst = repo_dir / rel
            if src.is_file():
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(src, dst)

        meta = repo_dir / ".builder_upstream.json"
        if not short_sha and meta.is_file():
            try:
                prev = json.loads(meta.read_text(encoding="utf-8-sig")).get("sha", "")
                if prev and prev != "latest":
                    short_sha = prev
            except Exception:
                pass
        meta_obj = {"repo": UPSTREAM_REPO, "branch": UPSTREAM_BRANCH}
        if short_sha:
            meta_obj["sha"] = short_sha
        meta.write_text(json.dumps(meta_obj, indent=2), encoding="utf-8")
        count = sum(1 for _ in (repo_dir / "dm" / "games").glob("*/game.tsv"))
        return True, f"Updated to {short_sha or 'latest'} ({count} game profiles available)."


def main() -> None:
    try:
        from builder_app import run

        code = run()
    except Exception as exc:  # there is no console to say it on
        if sys.platform != "win32":
            raise
        import ctypes

        text = f"The builder could not start. Extract the full archive again, or install the latest release.\n\n{exc}"
        ctypes.windll.user32.MessageBoxW(None, text, APP_TITLE, 0x10)
        code = 1
    sys.exit(code)


if __name__ == "__main__":
    main()
