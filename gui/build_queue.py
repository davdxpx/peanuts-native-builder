# Developed by @davdxpx
"""The Tasks list (docs/specs/build-queue.md, docs/specs/tasks.md): builds one after another and device work beside them, their
order, queue.json, the logs, the taskbar. The plan of Bring it up to date and the run rules are in tasks.py."""
from __future__ import annotations

import ctypes
import json
import os
import shutil
import sys
import time
import uuid
from pathlib import Path

from PySide6.QtCore import Property, QAbstractListModel, QByteArray, QModelIndex, QObject, Qt, QTimer, Signal, Slot
from PySide6.QtGui import QImage

import peanuts_gui_win as core
import tasks
import transfers

FINISHED = tasks.SETTLED
KEEP_LOGS = 50


def is_dump(path: Path) -> bool:
    return path.is_dir() and ((path / "base" / "exefs").is_dir() or (path / "exefs").is_dir())


def sort_inputs(inputs: list[str]) -> tuple[list[str], list[str], list[str]]:
    """What was dropped, by kind: .nup files, dump folders and game files. A folder that is no dump is looked through one level deep."""
    nups: list[str] = []
    dumps: list[str] = []
    files: list[str] = []

    def take(p: Path, deeper: bool) -> None:
        if is_dump(p):
            dumps.append(str(p))
        elif p.is_dir() and deeper:
            for child in sorted(p.iterdir()):
                if not child.name.startswith("."):
                    take(child, False)
        elif p.is_file() and p.suffix.lower() == ".nup":
            nups.append(str(p))
        elif p.is_file() and p.suffix.lower() in core.IMPORT_EXTS:
            files.append(str(p))

    for raw in inputs:
        take(Path(raw), True)
    return list(dict.fromkeys(nups)), list(dict.fromkeys(dumps)), list(dict.fromkeys(files))


def group_titles(titles: list[dict], files: list[str]) -> list[tuple[list[dict], list[str]]]:
    """The probe's titles by base game (their application id), each with the files they are in, in the order they came."""
    groups: dict[str, list[dict]] = {}
    for t in titles:
        groups.setdefault(t["app"], []).append(t)
    named = {os.path.normcase(os.path.normpath(f)): f for f in files}
    out = []
    for group in groups.values():
        own = dict.fromkeys(named.get(os.path.normcase(os.path.normpath(t["file"])), t["file"]) for t in group)
        out.append((group, list(own)))
    return out


def space(game: dict, output: str) -> dict:
    """What an import of these files writes against what is free where it writes."""
    need = game.get("size", 0) + game.get("unpack", 0)
    try:
        free = shutil.disk_usage(output or str(Path(game["baseFile"]).parent)).free
    except (OSError, KeyError):
        free = None
    words = lambda n: f"{n / 1073741824:.1f} GB"  # noqa: E731
    return {"need": words(need), "free": words(free) if free is not None else "", "tight": free is not None and free < need}


def skip_reason(game: dict, options: dict) -> str:
    """Why a game cannot be built here, in the list's words ("" = it can)."""
    support = game.get("support")
    if support == "profile":
        return "No profile for this game yet"
    if support == "phone":
        return "Has to be built on the device"
    if support == "version" and not options.get("anyVersion"):
        return "This version is not supported yet"
    if game.get("tight"):
        return "Not enough space"
    return ""


def summary_words(states: list[str], word: str = "ready") -> str:
    """4 ready, 1 failed."""
    counts = [
        (sum(s in ("ready", "copied", "done") for s in states), word), (states.count("failed"), "failed"),
        (states.count("stopped"), "stopped"), (states.count("skipped"), "skipped"),
    ]
    return ", ".join(f"{n} {word}" for n, word in counts if n) or "Nothing was built"


def new_id() -> str:
    return time.strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:6]


def write_json(path: Path, data) -> None:
    """Whole or not at all: a crash never leaves half a file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(data, indent=1), encoding="utf-8")
    os.replace(tmp, path)


def saved_ok(e) -> bool:
    """One waiting task of queue.json: a build (1.0 wrote builds without a kind) or a device task with its device's serial."""
    if not isinstance(e, dict) or not isinstance(e.get("id"), str):
        return False
    if e.get("kind", "build") == "build":
        return isinstance(e.get("inputs"), list) and isinstance(e.get("game"), dict) and isinstance(e.get("options"), dict)
    return e["kind"] in tasks.DEVICE_KINDS and isinstance(e.get("serial"), str) and isinstance(e.get("package"), str)


def read_saved(path: Path) -> list[dict]:
    """The waiting tasks of queue.json; a file that cannot be read is set aside as queue.json.broken and the list starts empty."""
    if not path.is_file():
        return []
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(data, list) or not all(saved_ok(e) for e in data):
            raise ValueError("not a list of tasks")
        return [{"kind": "build", **e} for e in data]
    except (OSError, ValueError):
        try:
            os.replace(path, path.with_name(path.name + ".broken"))
        except OSError:
            pass
        return []


class Entries(QAbstractListModel):
    """The list's rows: one dict per game (id, name, version, cover, state, reason, note, inputs, options, game, result, problem)."""

    ENTRY = Qt.ItemDataRole.UserRole + 1
    countChanged = Signal()

    def __init__(self, parent=None) -> None:
        super().__init__(parent)
        self.rows: list[dict] = []

    def rowCount(self, parent=QModelIndex()) -> int:
        return 0 if parent.isValid() else len(self.rows)

    def roleNames(self) -> dict:
        return {self.ENTRY: QByteArray(b"entry")}

    def data(self, index, role=Qt.ItemDataRole.DisplayRole):
        return self.rows[index.row()] if role == self.ENTRY else None

    count = Property(int, rowCount, notify=countChanged)

    def at(self, ident: str) -> int:
        return next((i for i, e in enumerate(self.rows) if e["id"] == ident), -1)

    def get(self, ident: str) -> dict | None:
        i = self.at(ident)
        return self.rows[i] if i >= 0 else None

    def insert(self, entry: dict, row: int | None = None) -> None:
        row = len(self.rows) if row is None else row
        self.beginInsertRows(QModelIndex(), row, row)
        self.rows.insert(row, entry)
        self.endInsertRows()
        self.countChanged.emit()

    def change(self, ident: str, **changes) -> None:
        i = self.at(ident)
        if i >= 0:
            self.rows[i] = {**self.rows[i], **changes}
            self.dataChanged.emit(self.index(i), self.index(i))

    def take(self, ident: str) -> None:
        i = self.at(ident)
        if i >= 0:
            self.beginRemoveRows(QModelIndex(), i, i)
            del self.rows[i]
            self.endRemoveRows()
            self.countChanged.emit()

    def move(self, ident: str, by: int) -> bool:
        """A waiting game one place up (-1) or down (1), past another waiting game only."""
        i = self.at(ident)
        j = i + by
        if i < 0 or not 0 <= j < len(self.rows) or self.rows[i]["state"] != "waiting" or self.rows[j]["state"] != "waiting":
            return False
        self.beginMoveRows(QModelIndex(), i, i, QModelIndex(), j + 1 if by > 0 else j)
        self.rows.insert(j, self.rows.pop(i))
        self.endMoveRows()
        return True


class BuildQueue(QObject):
    """The Tasks list: builds one at a time, device tasks beside them (tasks.next_steps decides which). The Backend reads the games and
    runs the builds; this keeps the order, starts what may start and records how each went. running stays true while any task of the
    list runs or waits, so self-update and storage clean-up wait for the whole list."""

    changed = Signal()
    planChanged = Signal()

    def __init__(self, backend) -> None:
        super().__init__(backend)
        self.b = backend
        self.entries = Entries(self)
        self.running = False  # Start was pressed and the list goes on by itself
        self.current = ""  # the entry that builds now
        self.restored = 0  # tasks still waiting from the last time, until Start or Clear
        self.summary: dict = {}
        self.taskbar = None
        self.plan: dict = {}  # the plan sheet's plan while it is open
        self._run: list[str] = []  # the entries this run started
        self._stops: dict[str, bool] = {}  # device task id -> Stop was pressed
        self._auto: set[str] = set()  # devices that connected with Bring it up to date without asking, until their findings come
        self._log = None
        self.pictures: dict[str, QImage] = {}
        self.work = tasks.run  # tests put a stand-in here
        for entry in read_saved(self.path):
            # shortcut: a picture from the Build page's temporary folder is gone after a restart, the row shows the first letter then
            self._put({**entry, "state": "waiting", "reason": ""}, QImage(entry["picture"]) if entry.get("picture") else None)
        self.restored = len(self.entries.rows)
        self._recheck = QTimer(self, interval=int(tasks.RECHECK * 1000), timeout=self.pump)  # a running game, an away device
        backend.progressChanged.connect(self._show_progress)

    # -- what QML reads --

    def _count(self, *states: str) -> int:
        return sum(e["state"] in states for e in self.entries.rows)

    model = Property(QObject, lambda self: self.entries, constant=True)
    waiting = Property(int, lambda self: self._count("waiting"), notify=changed)
    finishedCount = Property(int, lambda self: self._count(*FINISHED), notify=changed)
    isRunning = Property(bool, lambda self: self.running, notify=changed)
    restoredCount = Property(int, lambda self: self.restored, notify=changed)
    summaryCard = Property("QVariantMap", lambda self: self.summary, notify=changed)
    building = Property(str, lambda self: self.current, notify=changed)
    planSheet = Property("QVariantMap", lambda self: self.plan, notify=planChanged)

    @property
    def path(self) -> Path:
        return core.data_dir() / "queue.json"

    @property
    def logs(self) -> Path:
        return core.data_dir() / "logs"

    def _changed(self) -> None:
        try:
            write_json(self.path, [
                {k: v for k, v in e.items() if k not in ("cover", "result", "problem", "progress", "retry")}
                for e in self.entries.rows if e["state"] == "waiting"
            ])
        except OSError:
            pass  # the list still works, it is only not kept for the next start
        self.changed.emit()
        self._show_progress()

    # -- adding --

    def _put(self, entry: dict, picture: QImage | None) -> dict:
        entry = {"kind": "build", "reason": "", "note": "", "cover": "", "picture": "", "name": "", "version": "", **entry}
        if picture is not None and not picture.isNull():
            self.pictures[entry["id"]] = picture
            entry["cover"] = f"image://cover/q{entry['id']}"
        self.entries.insert(entry)
        return entry

    def add(self, game: dict, inputs: list[str], options: dict, picture: QImage | None = None) -> dict:
        """A game on the list with the options it was added with; one that cannot be built here is marked and skipped."""
        game = {k: v for k, v in game.items() if k not in ("picture", "inputs", "cover", "checked")}
        if game.get("kind") == "files" and "need" not in game:
            game.update(space(game, self.b._prefs["output"]))
        reason = skip_reason(game, options)
        entry = self._put({
            "id": new_id(), "name": game.get("name") or Path(inputs[0]).name, "version": game.get("version", ""),
            "picture": game.get("pictureFile", ""), "inputs": list(inputs), "options": dict(options), "game": game,
            "state": "skipped" if reason else "waiting", "reason": reason,
        }, picture)
        self._changed()
        return entry

    def add_found(self, got, inputs: list[str], options: dict) -> None:
        """What a read found: one entry per game, a game that could not be read marked with why."""
        if isinstance(got, Exception):
            got = {"problem": ("The game files could not be read", str(got))}
        for game in got.get("games") or [{"inputs": inputs, "name": Path(inputs[0]).name, **got}]:
            game = dict(game)
            if game.get("problem"):
                self._put({
                    "id": new_id(), "name": game.get("name", ""), "inputs": game["inputs"], "options": dict(options),
                    "game": {}, "state": "skipped", "reason": game["problem"][0],
                }, None)
                self._changed()
            else:
                self.add(game, game["inputs"], options, game.get("picture"))

    def read(self, paths: list[str]) -> None:
        """A drop while a build runs: read on a thread, a Reading row meanwhile. It never touches the running build."""
        b = self.b
        reading = self._put({
            "id": new_id(), "name": Path(paths[0]).name, "inputs": list(paths), "options": {}, "game": {}, "state": "reading",
        }, None)
        options, keys = dict(b._options, update=""), b.keysFile
        self._changed()

        def then(got) -> None:
            self.entries.take(reading["id"])
            self.add_found(got, paths, options)
            self._changed()

        b._work(lambda: b._inspect(list(paths), keys), then)

    @Slot()
    def addCurrent(self) -> None:
        """Add to queue: the game on the Build page goes on the list without starting."""
        b = self.b
        if b._state != "ready" or not b._game:
            return
        self.add(dict(b._game), list(b._inputs), dict(b._options), QImage(b.covers.picture))
        b.clearGame()

    # -- the list --

    @Slot(str)
    def moveUp(self, ident: str) -> None:
        if self.entries.move(ident, -1):
            self._changed()

    @Slot(str)
    def moveDown(self, ident: str) -> None:
        if self.entries.move(ident, 1):
            self._changed()

    @Slot(str)
    def remove(self, ident: str) -> None:
        entry = self.entries.get(ident)
        if entry and entry["state"] not in ("building", "reading", "running"):
            self.entries.take(ident)
            self.pictures.pop(ident, None)
            self._changed()

    @Slot()
    def clearFinished(self) -> None:
        for e in [e for e in self.entries.rows if e["state"] in FINISHED]:
            self.entries.take(e["id"])
        self.summary = {}
        self._changed()

    @Slot()
    def clearWaiting(self) -> None:
        for e in [e for e in self.entries.rows if e["state"] == "waiting"]:
            self.entries.take(e["id"])
        self.restored = 0
        self._changed()

    @Slot()
    def dismissSummary(self) -> None:
        self.summary = {}
        self.changed.emit()

    @Slot(str)
    def openEntry(self, ident: str) -> None:
        """A finished row on the Build page: the result card of a ready game, the problem card of a failed one, with its log."""
        b, entry = self.b, self.entries.get(ident)
        if not entry or entry["kind"] != "build" or entry["state"] not in FINISHED or self.running or b._job:
            return
        b._inputs = list(entry["inputs"])
        b._set("options", dict(b._options, **entry["options"]))
        self._show_game(entry)
        b._set("result", dict(entry.get("result") or {}))
        problem = dict(entry.get("problem") or {})
        if entry["state"] == "skipped" and not entry["game"]:
            problem = {"title": entry["reason"], "advice": "Your files are unchanged. Drop them again once that is fixed."}
        b._set("problem", problem)
        b._log.clear()
        try:
            for line in (self.logs / f"{ident}.log").read_text(encoding="utf-8", errors="replace").splitlines()[-2000:]:
                b._log.add(line)
        except OSError:
            pass
        state = {"ready": "done", "copied": "done", "skipped": "ready" if entry["game"] else "empty"}.get(entry["state"], "failed")
        if state == "empty":
            b._set("game", {})
        b._set("state", state)

    @Slot(str)
    def addTo(self, ident: str) -> None:
        """Add update or DLC on a game the list skipped for its version: the game goes back to the Build page and the picker opens."""
        entry = self.entries.get(ident)
        if not entry or entry["state"] != "skipped" or (entry.get("game") or {}).get("kind") != "files":
            return
        self.openEntry(ident)
        if self.b._state == "ready":
            self.entries.take(ident)
            self.pictures.pop(ident, None)
            self._changed()
            self.b.moreWanted.emit()

    def _show_game(self, entry: dict) -> None:
        b = self.b
        b._read_number += 1  # a read of the Build page that still runs is not shown over it
        picture = self.pictures.get(entry["id"])
        b.covers.picture = QImage(picture) if picture is not None else QImage()
        b._cover_number += 1
        b._set("game", {**entry["game"], "cover": f"image://cover/{b._cover_number}" if picture is not None else ""})

    # -- running --

    @Slot()
    def start(self) -> None:
        """Start: the list runs, builds one after another and device work beside them. A game on the Build page joins it at the end."""
        b = self.b
        if self.running or b._job or b._busy:
            return
        if b._state == "ready" and b._game:
            self.addCurrent()
        self._go()

    def _go(self) -> None:
        self.running, self.restored, self.summary, self._run = True, 0, {}, []
        self._recheck.start()
        self.pump()

    @Slot()
    def stopAll(self) -> None:
        """Stop what runs and the rest of the list: the tasks that wait stay on it."""
        self.running = False
        self._recheck.stop()
        for ident in self._stops:
            self._stops[ident] = True
        self.changed.emit()
        self.b.stop()

    @Slot(str)
    def stopTask(self, ident: str) -> None:
        """Stop this device task: the copy stops at its next block and leaves nothing half done."""
        if ident in self._stops:
            self._stops[ident] = True
            self.entries.change(ident, reason="Stopping")

    @Slot()
    def pump(self, *_args) -> None:
        """Starts what may start now: the next build when none runs, and device tasks by tasks.next_steps. Ends the run when nothing
        is left. Called after every change: a build or a task ended, a device came, the 10 s clock."""
        if not self.running:
            return
        b = self.b
        if not self.current and not b._job and b._state not in ("building", "reading"):
            while self.running and not self.current:
                entry = next((e for e in self.entries.rows if e["state"] == "waiting" and e["kind"] == "build"), None)
                if entry is None or self._start_build(entry):
                    break
        self._device_steps()
        if self.running and not any(e["state"] in ("waiting", "building", "running") for e in self.entries.rows):
            self._finish()

    def _start_build(self, entry: dict) -> bool:
        """True when it runs (or looks for a phone first); False when it could not start and the next one may."""
        self._run.append(entry["id"])
        self.current = entry["id"]
        self.entries.change(entry["id"], state="building")
        self._changed()
        o = entry["options"]
        if o.get("push") and not o.get("dryRun"):

            def found(got, e=entry) -> None:
                if not self._launch(e, isinstance(got, list) and any(d["ready"] for d in got)):
                    self.pump()

            self.b._work(self.b._find_phones, found)
            return True
        return self._launch(entry, True)

    def connected(self) -> dict[str, str]:
        """{serial: the connection to use} of every device that can take tasks now: plugged in, allowed, its app answering."""
        import devices

        hub = getattr(self.b, "_hub", None)
        if hub is None:
            return {}
        out = {}
        for serial, record in hub.records.items():
            transport = hub._transport(serial)
            if transport and devices.app_state(record) == "ready":  # a running game is checked right before each task
                out[serial] = transport
        return out

    def _device_steps(self) -> None:
        if not any(e["kind"] in tasks.DEVICE_KINDS and e["state"] == "waiting" for e in self.entries.rows):
            return
        links = self.connected()
        start, waits, ends = tasks.next_steps(self.entries.rows, set(links), time.monotonic())
        for ident, got in ends.items():
            if isinstance(got, dict):  # a copy takes its finished build's pack before it starts
                self.entries.change(ident, **got)
            else:
                self._run.append(ident)
                self.entries.change(ident, state=got[0], reason=got[1])
        for ident, reason in waits.items():
            if self.entries.get(ident)["reason"] != reason:
                self.entries.change(ident, reason=reason)
        for ident in start:
            self._start_task(self.entries.get(ident), links[self.entries.get(ident)["serial"]])
        if ends or start:
            self._changed()
            if ends:
                self.pump()

    def _start_task(self, entry: dict, transport: str) -> None:
        ident = entry["id"]
        self._run.append(ident)
        self._stops[ident] = False
        self.entries.change(ident, state="running", reason="", pack=entry.get("pack", ""), nup=entry.get("nup", ""), progress={})
        folder = None
        if entry["kind"] == "move":
            folder = self.b._library.moves.folder()

        def shown(p: dict) -> None:
            words = transfers.speed_words(p)
            self.b._call.emit(lambda: self._progress(ident, p, words))

        def then(got) -> None:
            self._stops.pop(ident, None)
            import control

            if isinstance(got, control.GameRunning):
                self.entries.change(ident, state="waiting", reason="Waits until the game is closed", retry=time.monotonic() + tasks.RECHECK, progress={})
                self._run.remove(ident)
            elif isinstance(got, Exception) and not isinstance(got, transfers.TransferError) and entry["serial"] not in self.connected():
                self.entries.change(ident, state="waiting", reason=f"Waits for the {entry.get('device') or 'device'}", progress={})  # unplugged halfway
                self._run.remove(ident)
            elif isinstance(got, Exception):
                state, reason = tasks.ended(got, entry)
                self.entries.change(ident, state=state, reason=reason, progress={})
            else:
                self.entries.change(ident, state=got["state"], note=got["note"], reason="" if got["state"] != "failed" else got["note"], progress={})
                if got["state"] == "copied":  # its Tell the app has something to say, even once this row is cleared
                    for scan in [e for e in self.entries.rows if e["kind"] == "scan" and ident in (e.get("after") or [])]:
                        self.entries.change(scan["id"], new=True)
                if entry["kind"] == "scan" and getattr(self.b, "_watch", None):
                    self.b._watch.lookAgain(entry["serial"])  # the device's games as they are now
            was = self.running
            self._changed()
            self.pump()
            if was and not self.running:
                self.b.finished.emit()

        self.b._work(lambda: self.work(entry, transport, shown, lambda: self._stops.get(ident, True), folder), then)

    def _progress(self, ident: str, p: dict, words: str) -> None:
        if self.entries.get(ident) and self.entries.get(ident)["state"] == "running":
            self.entries.change(ident, progress={"fraction": p["done"] / p["total"] if p.get("total") else 0.0, "words": words})
            self._show_progress()

    def _launch(self, entry: dict, phone: bool) -> bool:
        b, ident = self.b, entry["id"]
        if self.current != ident:
            return False  # the window closes meanwhile
        if not self.running:
            self.current = ""
            self.entries.change(ident, state="waiting")
            self._changed()
            return False
        options = dict(entry["options"])
        if options.get("push") and not phone and not options.get("dryRun"):
            options["push"] = False  # the pack is kept; the row says it was not copied
            self.entries.change(ident, note="Built, not copied: no phone found")
        b._inputs = list(entry["inputs"])
        b._set("options", options)
        self._show_game(entry)
        b._set("problem", {})
        b._set("result", {})
        b._set("state", "ready")
        b.build(ident)
        if b._state == "building":
            return True
        self.current = ""
        self.entries.change(ident, state="failed", reason="The build could not start")  # build() said why in a toast
        self._changed()
        return False

    def after_build(self, ident: str, code: int | None) -> bool:
        """A build ended (any build: one of the list's or the Build page's own). True when the list goes on."""
        self._close_log()
        entry = self.entries.get(ident)
        if entry:
            result, problem = dict(self.b._result), dict(self.b._problem)
            if code == 0:
                state, reason = ("copied" if result.get("pushed") and result.get("ready") else "ready"), ""
            else:
                state, reason = ("stopped", "") if problem.get("stopped") else ("failed", problem.get("title", ""))
            self.entries.change(ident, state=state, reason=reason, result=result, problem=problem)
            # its copies carry the pack themselves from now on: Clear finished or a restart cannot take it from them
            for copy in [e for e in self.entries.rows if e["kind"] == "copy" and e["state"] == "waiting" and e.get("after") == [ident]]:
                got = tasks.built(self.entries.get(ident))
                if isinstance(got, dict):
                    self.entries.change(copy["id"], **got)
                else:
                    self.entries.change(copy["id"], state=got[0], reason=got[1])
        if ident == self.current:
            self.current = ""
        self._changed()
        if not (self.running and entry):
            return False
        self.pump()
        return self.running

    def _finish(self) -> None:
        was = self.running
        self.running, self.current = False, ""
        self._recheck.stop()
        if was and self._run:
            done = [e for e in self.entries.rows if e["id"] in self._run]
            word = "done" if any(e["kind"] != "build" for e in done) else "ready"
            self.summary = {
                "words": summary_words([e["state"] for e in done], word),
                "bad": any(e["state"] == "failed" for e in done),
                "games": [{"id": e["id"], "name": e["name"], "state": e["state"]} for e in done if e["kind"] == "build"],
            }
        self._changed()

    def closing(self) -> None:
        """The window closes over the list: the build and the device tasks that run wait again for the next start."""
        self.running = False
        self._recheck.stop()
        for ident in self._stops:
            self._stops[ident] = True
            self.entries.change(ident, state="waiting", progress={})
        if self.current:
            self.entries.change(self.current, state="waiting")
            self.current = ""
        self._changed()
        self._close_log()

    # -- Bring it up to date --

    @Slot("QVariantList")
    def bring(self, serials: list) -> None:
        """Bring it up to date, on one device or the ones the panel shows: the plan sheet opens once the plan is made."""
        self._make_plan([str(s) for s in serials])

    @Slot()
    def bringAll(self) -> None:
        """Bring all devices up to date: one plan for every known device, plugged in or not."""
        hub = getattr(self.b, "_hub", None)
        self._make_plan(list(hub.records) if hub else [])

    def came(self, serial: str, *_args) -> None:
        """A device connected: its waiting tasks may start, and with Bring it up to date without asking its plan starts once read."""
        import devices

        if self.b._prefs.get("onConnect") == devices.BRING:
            self._auto.add(serial)
        self.pump()

    def found(self, serial: str) -> None:
        if serial in self._auto:
            self._auto.discard(serial)
            self._make_plan([serial], auto=True)

    def _make_plan(self, serials: list[str], auto: bool = False, offered: dict | None = None) -> None:
        """offered: {serial: title IDs} a watched folder's notice brings to the device, even where its game looks ready."""
        import devices

        hub = self.b._hub
        found = []
        for serial in serials:
            record = hub.records.get(serial)
            findings = hub.extra.get(serial, {}).get("findings") or (record or {}).get("inventory")
            if not record or not findings:
                continue
            speed = transfers.read_records(serial).get("speed")
            lift = (offered or {}).get(serial, ())
            games = [{**g, "state": "update_pc"} if g.get("title_id", "").upper() in lift and g.get("state") in ("ready", "newer") else g
                     for g in findings.get("games", [])]
            found.append({"serial": serial, "name": record.get("name") or serial, "package": record.get("app", ""),
                          "picture": devices.picture(record.get("maker", "") + " " + record.get("model", "")),
                          "free": record.get("free") or 0, "speed": speed, "connected": bool(hub._transport(serial)),
                          "games": games, "leftovers": findings.get("leftovers", [])})
        if not found:
            if not auto:
                self.b.toast.emit("Plug the device in once so the PC can see what it needs")
            return
        if self.plan.get("busy") or (auto and self.plan):
            return  # one plan at a time; the sheet that is open stays
        title = f"Bring the {found[0]['name']} up to date" if len(found) == 1 else "Bring all devices up to date"
        self.plan = {"busy": True, "auto": auto, "title": title, "lines": [], "notes": [], "top": "Looking at what is needed"}
        self.planChanged.emit()

        def then(got) -> None:
            if not self.plan.get("busy"):
                return  # closed meanwhile
            if isinstance(got, Exception):
                self.plan = {}
                self.b.toast.emit(f"The plan could not be made. {got}")
            else:
                self.plan = {**got, "busy": False, "auto": auto, "title": title, "top": tasks.summary(got)}
            self.planChanged.emit()
            if auto and self.plan:
                self.startPlan()

        self.judged(lambda records: tasks.plan(found, records), then)

    def judged(self, make, then) -> None:
        """make(records) on a thread, with the library's records judged as a plan needs them (and a watched folder's newest update in
        place of its game's pack); then gets its plan with "records" ({id: record}) added, or the exception."""
        library, repo, peanuts = self.b._library, self.b.repo_dir, self.b.version
        # a game's newest update or DLC in a watched folder is built in place of the library's pack of it (watch-folders.md)
        watched = [dict(r) for r in self.b._watched.records()] if getattr(self.b, "_watched", None) else []
        records = [dict(r) for r in library._records if (r.get("app") or "").upper() not in {w["app"] for w in watched}] + watched

        def work():
            import library as lib

            numbers: dict[str, dict] = {}
            for r in records:
                app = (r.get("app") or "").upper()
                if app not in numbers:
                    numbers[app] = {v: n for n, v in core.profile_builds(repo, app).items()}
                label = r.get("version") or ""
                r["number"] = numbers[app].get(label) or (int(label[1:]) if label[:1] == "v" and label[1:].isdigit() else None)
                r["state"] = "old" if r.get("watched") else lib.judge(r, repo, peanuts)[0]  # a watched update is always built
                r["inputsOk"] = bool(r.get("inputs")) and not lib.gone_inputs(r)
                r["copySize"] = tasks.size_of(r) if r["state"] != "missing" else 0
            return {**make(records), "records": {r["id"]: r for r in records}}

        self.b._work(work, then)

    @Slot(str, bool)
    def tick(self, key: str, on: bool) -> None:
        if not self.plan.get("lines"):
            return
        self.plan["lines"] = [{**line, "ticked": on and line["can"]} if line["key"] == key else line for line in self.plan["lines"]]
        self.plan = {**self.plan, "top": tasks.summary(self.plan)}
        self.planChanged.emit()

    @Slot()
    def closePlan(self) -> None:
        self.plan = {}
        self.planChanged.emit()

    @Slot()
    def startPlan(self) -> None:
        """Start: the ticked lines become tasks on the list, and the list runs."""
        p, self.plan = self.plan, {}
        self.planChanged.emit()
        self.run_plan(p)

    def run_plan(self, p: dict) -> list[str]:
        """A plan's ticked lines become tasks on the list, and the list runs. Returns the new entries' ids."""
        if not p.get("lines"):
            return []
        records, made = p["records"], tasks.entries(p, new_id)
        for e in made:
            r = records.get(e.get("record", ""), {})
            if e["kind"] == "build":
                self._put({**e, "state": "waiting", "inputs": list(r.get("inputs") or []), "picture": "",
                           "game": {"name": r.get("name") or e["name"], "app": r.get("app", ""), "version": r.get("version", ""), "kind": r.get("kind", "")},
                           "options": {**self.b._options, **(r.get("options") or {}), "push": False, "dryRun": False, "serial": ""}}, None)
            else:
                if e["kind"] == "copy" and not e["after"]:
                    e.update(pack=r.get("pack", ""), nup=r.get("game", ""))
                self._put({**e, "state": "waiting"}, None)
        self._changed()
        if self.running:
            self.pump()
        else:  # the Build page's own game stays where it is; a build that runs on its own is waited for
            self._go()
        return [e["id"] for e in made]

    # -- logs --

    def open_log(self, ident: str, cmd: str) -> None:
        """Each build's whole log in logs/<entry id>.log; only the newest KEEP_LOGS are kept."""
        self._close_log()
        try:
            self.logs.mkdir(parents=True, exist_ok=True)
            for old in sorted(self.logs.glob("*.log"), key=lambda p: p.stat().st_mtime)[:-(KEEP_LOGS - 1)]:
                old.unlink(missing_ok=True)
            self._log = open(self.logs / f"{ident}.log", "w", encoding="utf-8")
            self._log.write(f"$ {cmd}\n")
        except OSError:
            self._log = None  # the build runs without its file

    def log_line(self, line: str) -> None:
        if self._log:
            try:
                self._log.write(line + "\n")
            except OSError:
                self._close_log()

    def _close_log(self) -> None:
        if self._log:
            try:
                self._log.close()
            except OSError:
                pass
            self._log = None

    # -- the taskbar --

    def _show_progress(self) -> None:
        """The whole list on the taskbar button: tasks done plus the share of the ones running, builds and device tasks alike."""
        if self.taskbar:
            self.taskbar.progress(self.fraction())

    def fraction(self) -> float | None:
        if not self.running:
            return None
        run = [e for e in self.entries.rows if e["id"] in self._run]
        total = len(run) + self._count("waiting")
        share = self.b._progress.get("overall", 0) if self.b._state == "building" and self.current else 0
        done = sum(e["state"] in FINISHED for e in run) + share + sum((e.get("progress") or {}).get("fraction", 0) for e in run if e["state"] == "running")
        return done / total if total else None


class Taskbar:
    """The window's taskbar button as a progress bar, through ITaskbarList3 (Qt 6 has no taskbar extras). Does nothing where it cannot."""

    CLSID = "{56FDF344-FD6D-11d0-958A-006097C9A090}"
    IID = "{EA1AFB91-9E28-4B86-90E9-9E9F8A5EEFAF}"

    def __init__(self, hwnd: int) -> None:
        self.hwnd, self.ptr, self.shown = hwnd, None, None
        if sys.platform != "win32":
            return
        try:
            ole = ctypes.oledll.ole32
            clsid, iid, ptr = (ctypes.c_byte * 16)(), (ctypes.c_byte * 16)(), ctypes.c_void_p()
            ole.CLSIDFromString(self.CLSID, ctypes.byref(clsid))
            ole.IIDFromString(self.IID, ctypes.byref(iid))
            ole.CoCreateInstance(ctypes.byref(clsid), None, 1, ctypes.byref(iid), ctypes.byref(ptr))  # CLSCTX_INPROC_SERVER
            self.ptr = ptr
            self._call(3, ())  # HrInit
        except OSError:
            self.ptr = None

    def _call(self, slot: int, types: tuple, *args) -> None:
        table = ctypes.cast(self.ptr, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
        ctypes.WINFUNCTYPE(ctypes.HRESULT, ctypes.c_void_p, *types)(table[slot])(self.ptr, *args)

    def progress(self, fraction: float | None) -> None:
        """A share of the bar, or None for no bar."""
        value = None if fraction is None else int(min(1.0, max(0.0, fraction)) * 1000)
        if not self.ptr or value == self.shown:
            return
        self.shown = value
        try:
            if value is None:
                self._call(10, (ctypes.c_void_p, ctypes.c_int), self.hwnd, 0)  # SetProgressState: TBPF_NOPROGRESS
            else:
                self._call(10, (ctypes.c_void_p, ctypes.c_int), self.hwnd, 2)  # TBPF_NORMAL
                self._call(9, (ctypes.c_void_p, ctypes.c_ulonglong, ctypes.c_ulonglong), self.hwnd, value, 1000)  # SetProgressValue
        except OSError:
            self.ptr = None  # it said no once: no half-shown bar after that
