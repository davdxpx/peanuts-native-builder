# Developed by @davdxpx
"""The builder's window: the state the QML in qml/ shows, and the work it starts (peanuts_gui_win.py has the parts without a window)."""
from __future__ import annotations

import ctypes
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from PySide6.QtCore import (
    Property, QAbstractListModel, QByteArray, QModelIndex, QObject, QPointF, QRectF, QSize, Qt, QTimer, QUrl, Signal, Slot,
)
from PySide6.QtGui import QBrush, QColor, QDesktopServices, QFont, QGuiApplication, QIcon, QImage, QPainter, QPainterPath, QPen, QPixmap
from PySide6.QtQml import QQmlApplicationEngine, qmlRegisterType
from PySide6.QtQuick import QQuickImageProvider, QQuickPaintedItem, QQuickWindow
from PySide6.QtSvg import QSvgRenderer

import adb
import build_queue
import peanuts_gui_win as core
import selfupdate
import storage
import transfers

QML = Path(__file__).resolve().parent / "qml"
WINDOWS = sys.platform == "win32"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
PROJECT_URL = f"https://github.com/{core.UPSTREAM_REPO}"
LINKS = {"releases": core.RELEASES_URL, "project": PROJECT_URL}
OPTIONS = {"update": "", "anyVersion": False, "forceNup": False, "noShaders": False, "dryRun": False, "push": False, "serial": ""}
PREFS = {"theme": "System", "motion": "System", "keys": "", "output": "", "jobs": "", "window": "", "onConnect": "Show what it needs", "backupSaves": "on", "continueSaves": "on", "liveLog": "off"}


def local_paths(urls) -> list[str]:
    """The files and folders a dialog or a drop names, as Windows paths."""
    return [os.path.normpath(QUrl(u).toLocalFile()) for u in urls if QUrl(u).isLocalFile()]


def run_quiet(cmd: list[str], **kw) -> subprocess.CompletedProcess:
    return subprocess.run(
        cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW, **kw
    )


def title_id(name: str) -> str:
    m = core.RE_TITLE_ID.search(name)
    return m.group(1).upper() if m else ""


def same_file(path: str) -> str:
    return os.path.normcase(os.path.normpath(path))


# ---- Add update or DLC ----

WHERE = {"folder": "next to it", "watched": "in a watched folder", "library": "in the library's files"}


def judge_added(read: dict[str, list[dict]], paths: list[str], game: dict) -> tuple[list[str], list[str]]:
    """Which picked files join the game: (the files, why each other one does not). read: the probe's titles of each file."""
    ok, refused = [], []
    app, name = game.get("app", ""), game.get("name") or "this game"
    for p in paths:
        titles, file = read.get(p, []), Path(p).name
        other = next((t for t in titles if t["app"] != app), None)
        if not titles:
            refused.append(f"{file} could not be read. Check that it is complete and that prod.keys fits it.")
        elif other:
            refused.append(f"{file} belongs to {other['name'] or other['app']}, not to {name}.")
        elif any(t["kind"] == "base" for t in titles):
            refused.append(f"{file} is the base game, not an update or DLC of {name}.")
        else:
            ok.append(p)
    return ok, refused


def update_candidates(game: dict, inputs: list[str], watched_files: dict, records: list[dict]) -> list[tuple[str, str]]:
    """Files that may be the update a game needs, with where they are (folder, watched, library): files next to the base file
    whose name has the update's or the base's title ID, the watched folders' files of the game, and the library's files of the
    game. Only names and what is recorded are looked at here; nothing is read."""
    app = (game.get("app") or "").upper()
    names = (app.lower(), core.update_title(app).lower())
    have = {same_file(p) for p in inputs}
    found: dict[str, tuple[str, str]] = {}

    def take(path: str, where: str) -> None:
        k = same_file(path)
        if k not in have and k not in found and Path(path).suffix.lower() in core.IMPORT_EXTS and Path(path).is_file():
            found[k] = (path, where)

    named = lambda n: any(x and x in n.lower() for x in names)  # noqa: E731
    try:
        for e in os.scandir(Path(game.get("baseFile", "")).parent):
            if named(e.name):
                take(e.path, "folder")
    except OSError:
        pass  # the folder is gone, or a drive that is not there now
    for path, f in watched_files.items():
        if (f.get("app") or "").upper() == app and f.get("kind") == "update" or named(Path(path).name):
            take(path, "watched")
    for r in records:
        if (r.get("app") or "").upper() == app:
            for path in r.get("inputs") or []:
                take(path, "library")
    return list(found.values())


def pick_update(read: dict[str, list[dict]], candidates: list[tuple[str, str]], game: dict, builds: dict[int, str]) -> dict:
    """The candidate that is an update the profile supports, the one it wants first: {file, name, label, version, where}; {} if none."""
    app, wanted = game.get("app", ""), (game.get("wanted") or {}).get("version")
    best = {}
    for path, where in candidates:
        for t in read.get(path, []):
            if t["app"] == app and t["kind"] == "update" and t["version"] in builds:
                rank = (t["version"] == wanted, t["version"])
                if not best or rank > best["rank"]:
                    best = {"file": path, "name": Path(path).name, "label": builds[t["version"]], "version": t["version"],
                            "where": WHERE[where], "rank": rank}
    best.pop("rank", None)
    return best


# ---- Pictures ----


class Icons(QQuickImageProvider):
    """image://icon/<name>/<ink>/<kernel>: an icon of qml/icons, its shell in the ink and its kernel in the kernel colour."""

    def __init__(self) -> None:
        super().__init__(QQuickImageProvider.ImageType.Image)

    def requestImage(self, ident: str, size: QSize, requested: QSize) -> QImage:
        name, ink, kernel = ident.split("/")
        svg = (QML / "icons" / f"{name}.svg").read_text(encoding="utf-8")
        svg = svg.replace("var(--pi-kernel, currentColor)", f"#{kernel}").replace("currentColor", f"#{ink}")
        return draw_svg(svg.encode(), requested if requested.width() > 0 else QSize(24, 24))


class Art(QQuickImageProvider):
    """image://art/<name>: a drawing of qml/art; image://art/tile/<alpha>: the background's repeating tile of peanuts."""

    TILE = (124, 192)  # one step across, two rows down: BananaGrid's STEP_DP and 2 x ROW_DP
    PEANUT = 76

    def __init__(self) -> None:
        super().__init__(QQuickImageProvider.ImageType.Image)

    def requestImage(self, ident: str, size: QSize, requested: QSize) -> QImage:
        name, _, alpha = ident.partition("/")
        if name != "tile":
            return draw_svg((QML / "art" / f"{name}.svg").read_bytes(), requested if requested.width() > 0 else QSize(108, 108))
        w, h = self.TILE
        scale = requested.width() / w if requested.width() > 0 else 1.0
        image = QImage(round(w * scale), round(h * scale), QImage.Format.Format_ARGB32_Premultiplied)
        image.fill(Qt.GlobalColor.transparent)
        renderer = QSvgRenderer(QByteArray((QML / "art" / "peanut.svg").read_bytes()))
        p = QPainter(image)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.scale(scale, scale)
        p.setOpacity(int(alpha) / 255)
        half = self.PEANUT / 2
        # every peanut also as its neighbour tiles draw it, so the edges meet
        for row, (y, shift, tilt) in enumerate(((h / 4, w / 2, 28), (3 * h / 4, 0, -8))):
            for dx in (-w, 0, w):
                for dy in (-h, 0, h):
                    p.save()
                    p.translate(shift + dx, y + dy)
                    p.rotate(tilt)
                    renderer.render(p, QRectF(-half, -half, 2 * half, 2 * half))
                    p.restore()
        p.end()
        return image


class Covers(QQuickImageProvider):
    """image://cover/<number>/<radius>: the chosen game's picture with round corners (the corners in thousandths of its side);
    image://cover/<title ID>/<radius>: a picture files names (Tools › Storage)."""

    def __init__(self) -> None:
        super().__init__(QQuickImageProvider.ImageType.Image)
        self.picture = QImage()
        self.queued: dict[str, QImage] = {}
        self.files: dict[str, str] = {}  # a title ID's saved cover file (Tools › Storage)

    def requestImage(self, ident: str, size: QSize, requested: QSize) -> QImage:
        side = max(1, requested.width())
        out = QImage(side, side, QImage.Format.Format_ARGB32_Premultiplied)
        out.fill(Qt.GlobalColor.transparent)
        key = ident.split("/")[0]
        if key.startswith("q"):
            picture = self.queued.get(key[1:], QImage())  # q<id>: a row of the list
        else:
            picture = QImage(self.files[key]) if key in self.files else self.picture
        if picture.isNull():
            return out
        radius = side * int(ident.split("/")[1]) / 1000
        path = QPainterPath()
        path.addRoundedRect(QRectF(0, 0, side, side), radius, radius)
        scaled = picture.scaled(
            side, side, Qt.AspectRatioMode.KeepAspectRatioByExpanding, Qt.TransformationMode.SmoothTransformation
        )
        p = QPainter(out)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setBrush(QBrush(scaled))
        p.setPen(Qt.PenStyle.NoPen)
        p.drawPath(path)
        p.end()
        return out


def draw_svg(data: bytes, size: QSize) -> QImage:
    image = QImage(size, QImage.Format.Format_ARGB32_Premultiplied)
    image.fill(Qt.GlobalColor.transparent)
    p = QPainter(image)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    QSvgRenderer(QByteArray(data)).render(p)
    p.end()
    return image


class Peanut(QQuickPaintedItem):
    """The app's peanut (dev.peanuts.ui.PeanutArt, 108 units across): a crack runs down it, then its halves swing apart and show the kernels."""

    ZIG = ((54, 18), (57, 27), (51, 36), (57, 45), (52, 54), (57, 63), (51, 72), (56, 81), (54, 92))
    openChanged = Signal()

    def __init__(self, parent=None) -> None:
        super().__init__(parent)
        self.setAntialiasing(True)
        self._open = 0.0
        self.shell = path_of(
            "M54 20C65 20 71 29 69 39C68 46 62 50 58 54C62 58 69 62 70 71C72 82 65 90 54 90C43 90 36 82 38 71"
            "C39 62 46 58 50 54C46 50 40 46 39 39C37 29 43 20 54 20Z"
        )
        self.shade = path_of("M58 54C62 58 69 62 70 71C72 82 65 90 54 90C49 90 45 88 42 85C50 85 59 80 61 70C63 62 60 56 58 54Z")
        self.left, self.right = QPainterPath(QPointF(0, 0)), QPainterPath(QPointF(108, 0))
        for side in (self.left, self.right):
            for x, y in self.ZIG:
                side.lineTo(x, y)
        self.left.lineTo(0, 108)
        self.right.lineTo(108, 108)
        self.left.closeSubpath()
        self.right.closeSubpath()

    def _get_open(self) -> float:
        return self._open

    def _set_open(self, value: float) -> None:
        value = min(1.0, max(0.0, value))
        if value != self._open:
            self._open = value
            self.openChanged.emit()
            self.update()

    open = Property(float, _get_open, _set_open, notify=openChanged)

    def paint(self, p: QPainter) -> None:
        side = min(self.width(), self.height())
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.translate(self.width() / 2, self.height() / 2)
        p.scale(side / 108 * 1.16, side / 108 * 1.16)  # the shell is 70 of the 108 units high
        p.translate(-54, -55)
        crack, swing = min(1.0, self._open / 0.4), max(0.0, (self._open - 0.4) / 0.6)
        angle = 30 * swing * swing * (3 - 2 * swing)
        if swing <= 0:
            self._shell(p)  # still closed: one shell, so no hairline shows between two clipped halves
        else:
            p.save()
            p.setOpacity(p.opacity() * min(1.0, swing * 2))
            for body, light in (((45, 27, 18, 24), (49, 30, 5, 10)), ((44, 58, 20, 26), (48, 62, 6, 11))):
                for rect, colour in ((body, "#B5532A"), (light, "#D9825A")):
                    p.setPen(Qt.PenStyle.NoPen)
                    p.setBrush(QColor(colour))
                    p.drawEllipse(QRectF(*rect))
            p.restore()
            for half, turn in ((self.left, -angle), (self.right, angle)):
                p.save()
                p.translate(54, 90)
                p.rotate(turn)
                p.translate(-54, -90)
                p.setClipPath(half)
                self._shell(p)
                p.restore()
        if crack > 0 and swing < 1:
            p.save()
            p.setClipPath(self.shell)
            p.setOpacity(p.opacity() * (1 - swing))
            p.setPen(QPen(QColor("#5E3A17"), 1.8, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawPath(self._seam(18 + (92 - 18) * crack))
            p.restore()

    def _seam(self, end: float) -> QPainterPath:
        seam = QPainterPath(QPointF(*self.ZIG[0]))
        for (x0, y0), (x1, y1) in zip(self.ZIG, self.ZIG[1:]):
            if y1 > end:
                f = (end - y0) / (y1 - y0)
                seam.lineTo(x0 + (x1 - x0) * f, end)
                break
            seam.lineTo(x1, y1)
        return seam

    def _shell(self, p: QPainter) -> None:
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor("#D9A066"))
        p.drawPath(self.shell)
        p.setBrush(QColor("#C08A52"))
        p.drawPath(self.shade)
        p.setPen(QPen(QColor("#8C5A2B"), 2, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawPath(self.shell)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor("#8C5A2B"))
        for x, y, w, h in ((48, 27.2, 4.4, 5.6), (60, 30.7, 3.6, 4.6), (46, 65.7, 3.6, 4.6), (59, 72.2, 4.4, 5.6)):
            p.drawEllipse(QRectF(x, y, w, h))


class Ring(QQuickPaintedItem):
    """A ring and an arc of span degrees on it, from the top (the window turns it)."""

    changed = Signal()

    def __init__(self, parent=None) -> None:
        super().__init__(parent)
        self.setAntialiasing(True)
        self._span, self._thickness = 90.0, 3.0
        self._colour, self._track = QColor("#F2B705"), QColor(0, 0, 0, 0)
        self.changed.connect(self.update)

    def _prop(kind, name, changed=changed):
        def get(self):
            return getattr(self, name)

        def put(self, value):
            if value != getattr(self, name):
                setattr(self, name, value)
                self.changed.emit()

        return Property(kind, get, put, notify=changed)

    span = _prop(float, "_span")
    thickness = _prop(float, "_thickness")
    colour = _prop(QColor, "_colour")
    track = _prop(QColor, "_track")
    del _prop

    def paint(self, p: QPainter) -> None:
        inset = self._thickness / 2 + 0.5
        box = QRectF(inset, inset, self.width() - 2 * inset, self.height() - 2 * inset)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setPen(QPen(self._track, self._thickness))
        p.drawEllipse(box)
        p.setPen(QPen(self._colour, self._thickness, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        p.drawArc(box, 90 * 16, int(-self._span * 16))


def path_of(data: str) -> QPainterPath:
    """A path of absolute M, C and Z commands."""
    path = QPainterPath()
    for part in data.replace("Z", "|Z").replace("M", "|M").replace("C", "|C").split("|"):
        n = [float(v) for v in part[1:].split()]
        if part[:1] == "M":
            path.moveTo(*n)
        elif part[:1] == "C":
            path.cubicTo(*n)
        elif part[:1] == "Z":
            path.closeSubpath()
    return path


# ---- The log ----


class Log(QAbstractListModel):
    """The lines the tools print. A count that goes on replaces its last line, so a long build stays readable."""

    TEXT, TONE = Qt.ItemDataRole.UserRole + 1, Qt.ItemDataRole.UserRole + 2
    countChanged = Signal()

    def __init__(self, parent=None) -> None:
        super().__init__(parent)
        self.lines: list[str] = []
        self._counting = ""

    def rowCount(self, parent=QModelIndex()) -> int:
        return 0 if parent.isValid() else len(self.lines)

    def roleNames(self) -> dict:
        return {self.TEXT: QByteArray(b"line"), self.TONE: QByteArray(b"tone")}

    def data(self, index, role=Qt.ItemDataRole.DisplayRole):
        line = self.lines[index.row()]
        return self.tone(line) if role == self.TONE else line

    @staticmethod
    def tone(line: str) -> str:
        if line.startswith(("[RED]", "[ERROR]")):
            return "bad"
        if line.startswith("[YELLOW]"):
            return "warn"
        return "quiet" if line.startswith(("+ ", "$ ")) else ""

    def add(self, line: str, counting: str = "") -> None:
        if counting and counting == self._counting:
            self.lines[-1] = line
            row = self.index(len(self.lines) - 1)
            self.dataChanged.emit(row, row)
            return
        self._counting = counting
        n = len(self.lines)
        self.beginInsertRows(QModelIndex(), n, n)
        self.lines.append(line)
        self.endInsertRows()
        self.countChanged.emit()

    def clear(self) -> None:
        self.beginResetModel()
        self.lines.clear()
        self._counting = ""
        self.endResetModel()
        self.countChanged.emit()

    count = Property(int, rowCount, notify=countChanged)


# ---- The window's state ----


class Backend(QObject):
    """What the window shows and starts. Only the window's thread changes it; work runs on threads and comes back through _call."""

    stateChanged = Signal()
    gameChanged = Signal()
    progressChanged = Signal()
    problemChanged = Signal()
    resultChanged = Signal()
    optionsChanged = Signal()
    prefsChanged = Signal()
    lookChanged = Signal()
    toolsChanged = Signal()
    profilesChanged = Signal()
    devicesChanged = Signal()
    busyChanged = Signal()
    moreChanged = Signal()
    moreWanted = Signal()  # Add update or DLC: the window opens the picker
    toast = Signal(str)
    finished = Signal()
    packBuilt = Signal("QVariantMap")  # once per pack a build made: the game that was built, see docs/specs/README.md
    _call = Signal(object)

    def __init__(self, repo_dir: Path | None = None, parent=None) -> None:
        super().__init__(parent)
        self.repo_dir = repo_dir or core.upstream_root()
        saved = core.load_saved_prefs()
        self._prefs = {**PREFS, **{k: saved[k] for k in PREFS if isinstance(saved.get(k), str)}}
        if self._prefs["theme"] not in ("System", "Light", "Dark"):
            self._prefs["theme"] = "System"
        self._state = "empty"
        self._inputs: list[str] = []
        self._game: dict = {}
        self._progress: dict = {}
        self._problem: dict = {}
        self._result: dict = {}
        self._options = dict(OPTIONS)
        self._tools: dict = {"state": "", "rows": []}
        self._profiles: dict = {"state": "", "message": "", "sha": "", "games": []}
        self._devices: dict = {"state": "", "list": []}
        self._busy = ""
        self._more: dict = {}  # Add update or DLC: {checking, refused, found}, see docs/specs/build-page.md
        self._log = Log(self)
        self.covers = Covers()
        self._cover_number = 0
        self._cover_dir = tempfile.TemporaryDirectory(prefix="peanuts_cover_")
        self._read_number = 0
        self._lines: queue.Queue = queue.Queue()
        self._job = None  # the process that runs, or None
        self._stopping = False
        self._problems: list[str] = []
        self._steps: list[str] = []
        self._started = 0.0
        self._importing = ""  # the .nup an import writes now
        self._built: dict = {}  # what the running build makes: its entry id, game, files and options
        self._storage = storage.Storage(self)

        self._call.connect(self._run_call, Qt.ConnectionType.QueuedConnection)
        self._drain = QTimer(self, interval=80, timeout=self._drain_lines)
        self._clock = QTimer(self, interval=1000, timeout=self.progressChanged.emit)
        hints = QGuiApplication.styleHints()
        hints.colorSchemeChanged.connect(self.lookChanged)
        self._apply_theme()
        self._load_profiles()
        self._queue = build_queue.BuildQueue(self)
        self._queue.changed.connect(self._storage.changed)  # Storage deletes nothing while the list runs
        self.covers.queued = self._queue.pictures
        import library  # it builds on this module

        self._library = library.Library(self)
        self._updates = selfupdate.Updates(self)
        import devices

        self._hub = devices.Hub(self)  # it follows the adb server once run() starts it
        import inventory

        self._watch = inventory.Watch(self)  # reads each device the hub finds ready
        import saves

        self._saves = saves.Saves(self)  # backs up a device's saves once it settled
        import reports

        self._reports = reports.Reports(self)  # fetches a device's logs once it settled
        self._hub.deviceReady.connect(self._queue.came)  # tasks waiting for the device start
        self._hub.found.connect(self._queue.found)
        import watched

        self._watched = watched.Watched(self)  # game files that land in the user's folders
        import setup

        self._setup = setup.Setup(self)  # the setup sheet and the cards' Update Peanuts Native
        import pclink

        self._pclink = pclink.PcLink(self)  # pc.json for each connected device, and the requests its app makes

    # -- what QML reads --

    state = Property(str, lambda self: self._state, notify=stateChanged)
    game = Property("QVariantMap", lambda self: self._game, notify=gameChanged)
    problem = Property("QVariantMap", lambda self: self._problem, notify=problemChanged)
    result = Property("QVariantMap", lambda self: self._result, notify=resultChanged)
    options = Property("QVariantMap", lambda self: self._options, notify=optionsChanged)
    prefs = Property("QVariantMap", lambda self: self._prefs, notify=prefsChanged)
    tools = Property("QVariantMap", lambda self: self._tools, notify=toolsChanged)
    profiles = Property("QVariantMap", lambda self: self._profiles, notify=profilesChanged)
    devices = Property("QVariantMap", lambda self: self._devices, notify=devicesChanged)
    busy = Property(str, lambda self: self._busy, notify=busyChanged)  # "": nothing runs; export, check
    more = Property("QVariantMap", lambda self: self._more, notify=moreChanged)
    log = Property(QObject, lambda self: self._log, constant=True)
    upNext = Property(QObject, lambda self: self._queue, constant=True)
    library = Property(QObject, lambda self: self._library, constant=True)
    storage = Property(QObject, lambda self: self._storage, constant=True)
    updates = Property(QObject, lambda self: self._updates, constant=True)
    hub = Property(QObject, lambda self: self._hub, constant=True)
    watch = Property(QObject, lambda self: self._watch, constant=True)
    saves = Property(QObject, lambda self: self._saves, constant=True)
    reports = Property(QObject, lambda self: self._reports, constant=True)
    watched = Property(QObject, lambda self: self._watched, constant=True)
    setup = Property(QObject, lambda self: self._setup, constant=True)

    def _read_progress(self) -> dict:
        seconds = int(time.monotonic() - self._started) if self._started else 0
        return {**self._progress, "elapsed": f"{seconds // 60}:{seconds % 60:02d}"}

    progress = Property("QVariantMap", _read_progress, notify=progressChanged)

    def _is_dark(self) -> bool:
        if self._prefs["theme"] != "System":
            return self._prefs["theme"] == "Dark"
        return QGuiApplication.styleHints().colorScheme() == Qt.ColorScheme.Dark

    dark = Property(bool, _is_dark, notify=lookChanged)
    reduced = Property(bool, lambda self: self._prefs["motion"] == "Reduced" or not system_animations(), notify=lookChanged)

    @Property(str, notify=prefsChanged)
    def keysFile(self) -> str:
        saved = self._prefs["keys"]
        return saved if saved and Path(saved).is_file() else core.default_keys_path()

    builderVersion = Property(str, lambda self: core.builder_version(), constant=True)

    @Property(str, notify=profilesChanged)
    def version(self) -> str:
        try:
            return (self.repo_dir / "peanuts" / "VERSION").read_text(encoding="utf-8").strip()
        except OSError:
            return ""

    # -- small helpers --

    def _set(self, name: str, value) -> None:
        setattr(self, f"_{name}", value)
        getattr(self, f"{name}Changed").emit()

    @Slot(object)
    def _run_call(self, fn) -> None:
        fn()

    def _work(self, work, then) -> None:
        """Runs work on a thread, then then(its result) here; an exception comes as the result."""

        def go() -> None:
            try:
                got = work()
            except Exception as exc:
                got = exc
            self._call.emit(lambda: then(got))

        threading.Thread(target=go, daemon=True).start()

    def _apply_theme(self) -> None:
        scheme = {"Light": Qt.ColorScheme.Light, "Dark": Qt.ColorScheme.Dark}.get(self._prefs["theme"], Qt.ColorScheme.Unknown)
        QGuiApplication.styleHints().setColorScheme(scheme)
        self.lookChanged.emit()

    @Slot(str, "QVariant")
    def setPref(self, name: str, value) -> None:
        self._prefs = {**self._prefs, name: value}
        core.save_prefs({**core.load_saved_prefs(), **self._prefs})
        self.prefsChanged.emit()
        if name in ("theme", "motion"):
            self._apply_theme()
        if name == "keys" and self._inputs and self._state in ("empty", "failed"):
            self._read_inputs()
        if name == "output":
            self._refresh_space()

    @Slot(str, "QVariant")
    def setOption(self, name: str, value) -> None:
        self._options = {**self._options, name: value}
        self.optionsChanged.emit()
        if name == "update":
            self._refresh_support()
        if name == "push" and value and not self._devices["state"]:
            self.findDevices()

    def _refresh_support(self) -> None:
        app, updates = self._game.get("app"), self._game.get("updates")
        if not app:
            return
        picked = self._options["update"] or (updates[0]["version"] if updates else 0)
        version = self._game.get("number") if self._game["kind"] == "nup" else None if self._game["kind"] != "files" and not updates else int(picked)
        self._work(
            lambda: core.support(self.repo_dir, app, version),
            lambda got: isinstance(got, dict) and self._game.get("app") == app and self._set("game", {**self._game, **got}),
        )

    @Slot(str)
    def open(self, link: str) -> None:
        QDesktopServices.openUrl(QUrl(LINKS[link]))

    @Slot("QVariant")
    def chooseKeys(self, url) -> None:
        for path in local_paths([url]):
            self.setPref("keys", path)

    @Slot("QVariant")
    def chooseOutput(self, url) -> None:
        for path in local_paths([url]):
            self.setPref("output", path)

    @Slot()
    def copyLog(self) -> None:
        QGuiApplication.clipboard().setText("\n".join(self._log.lines))
        self.toast.emit("Log copied")

    # -- choosing a game --

    @Slot("QVariantList")
    def addFiles(self, urls) -> None:
        paths = local_paths(urls)
        keys = [p for p in paths if p.lower().endswith(".keys")]
        if keys:
            self.setPref("keys", keys[0])
            self.toast.emit("prod.keys chosen")
        paths = [p for p in paths if p not in keys]
        if paths and (self._state in ("building", "reading") or self._queue.running):
            self._queue.read(paths)  # on the list: the build that runs goes on
            return
        if not paths or self._busy:
            return
        # More files for the game that is shown (its update, its DLC) join it, unless it is finished
        add = self._state == "ready" and self._game.get("kind") == "files" and all(core.collect_import_files([p]) for p in paths)
        if add:
            self._join(paths)
        else:
            self._inputs = paths
            self._read_inputs()

    def _join(self, paths: list[str], refused: list[str] | None = None) -> None:
        """Files join the game that is shown, which is read again with them."""
        have = {same_file(p) for p in self._inputs}
        self._inputs = [*self._inputs, *(p for p in paths if same_file(p) not in have)]
        self._read_inputs()
        if refused:
            self._set("more", {"refused": refused})

    def _adding(self) -> bool:
        """Files can join the game that is shown: a game read from its files, and nothing runs."""
        return self._state == "ready" and self._game.get("kind") == "files" and not self._busy and not self._job

    @Slot("QVariantList")
    def addMore(self, urls) -> None:
        """Add update or DLC: the picked files are read, and those that are an update or DLC of this game join it."""
        paths = [p for p in local_paths(urls) if Path(p).suffix.lower() in core.IMPORT_EXTS]
        if not paths or not self._adding():
            return
        have = {same_file(p) for p in build_queue.sort_inputs(self._inputs)[2]}
        new = [p for p in paths if same_file(p) not in have]
        if not new:
            self._set("more", {**self._more, "refused": ["These files are in this game already."]})
            return
        number, game, keys = self._read_number, dict(self._game), self.keysFile
        self._set("more", {**self._more, "checking": True, "refused": []})

        def then(got) -> None:
            if number != self._read_number:
                return  # another game, or the game read again meanwhile
            if isinstance(got, Exception):
                got = {}
            ok, refused = judge_added(got, new, game)
            if ok:
                self._join(ok, refused)
            else:
                self._set("more", {**self._more, "checking": False, "refused": refused})

        self._work(lambda: self._probe(new, keys), then)

    @Slot()
    def addFound(self) -> None:
        """Add it: the update the search found joins the game."""
        found = self._more.get("found") or {}
        if found and self._adding():
            self._join([found["file"]])

    @Slot(str)
    def removeFile(self, path: str) -> None:
        """A file leaves the game, which is read again without it. The last file stays: Another game is for that."""
        if not self._adding():
            return
        files = build_queue.sort_inputs(self._inputs)[2]
        left = [p for p in files if same_file(p) != same_file(path)]
        if len(left) == len(files) or not left:
            return
        self._inputs = left
        self._read_inputs()

    def _probe(self, files: list[str], keys: str) -> dict[str, list[dict]]:
        """On a thread: the importer's probe of these files only, {file: its titles}."""
        import watched  # it builds on this module

        return watched.probe(files, keys)

    def _look_for_update(self) -> None:
        """A game read without an update its profile supports: the update is looked for next to the base file, in the watched
        folders and in the library. Only the files whose name or record fits are read; nothing joins without Add it."""
        game = self._game
        if game.get("kind") != "files" or game.get("support") != "version" or not game.get("wanted"):
            return
        number, inputs, keys, repo = self._read_number, build_queue.sort_inputs(self._inputs)[2], self.keysFile, self.repo_dir
        watched_files = dict(self._watched._files)
        records = [dict(r) for r in self._library._records]

        def work() -> dict:
            candidates = update_candidates(game, inputs, watched_files, records)
            if not candidates:
                return {}
            return pick_update(self._probe([p for p, _ in candidates], keys), candidates, game, core.profile_builds(repo, game["app"]))

        def then(got) -> None:
            if number == self._read_number and isinstance(got, dict) and got:
                self._set("more", {**self._more, "found": got})

        self._work(work, then)

    @Slot()
    def clearGame(self) -> None:
        self._read_number += 1
        self._inputs = []
        self._set("more", {})
        self._set("game", {})
        self._set("problem", {})
        self._set("result", {})
        self._set("options", dict(OPTIONS, push=self._options["push"], serial=self._options["serial"]))
        self._set("state", "empty")

    def _read_inputs(self) -> None:
        self._read_number += 1
        number, inputs, keys = self._read_number, list(self._inputs), self.keysFile
        self._set("problem", {})
        self._set("more", {})
        self._set("options", {**self._options, "update": ""})
        self._set("state", "reading")

        def then(got) -> None:
            if number != self._read_number:
                return  # other files were chosen meanwhile
            if isinstance(got, Exception):
                got = {"problem": ("The game files could not be read", str(got))}
            if got.get("problem"):
                title, advice = got["problem"]
                self._set("problem", {"title": title, "advice": advice, "keys": bool(got.get("needKeys"))})
                self._set("state", "empty")
                return
            if got.get("games"):  # files of several games: one entry each
                self._queue.add_found(got, inputs, dict(self._options))
                self.clearGame()
                return
            got.pop("inputs", None)
            picture = got.pop("picture", None)
            self.covers.picture = picture or QImage()
            self._cover_number += 1
            got["cover"] = f"image://cover/{self._cover_number}" if picture else ""
            if got.get("baseFile"):
                got["baseFolder"] = QUrl.fromLocalFile(str(Path(got["baseFile"]).parent)).toString()  # where Add update or DLC opens
            self._set("game", got)
            self._refresh_space()
            self._set("state", "ready")
            self._look_for_update()

        self._work(lambda: self._inspect(inputs, keys), then)

    def _inspect(self, inputs: list[str], keys: str) -> dict:
        """On a thread: what the chosen files are. {"problem": (what happened, what to do)} when they cannot be built;
        {"games": [...]} when they hold several games, each with its own "inputs"."""
        nups, dumps, files = build_queue.sort_inputs(inputs)
        games = [{**self._inspect_nup(Path(p)), "inputs": [p]} for p in nups]
        games += [{**self._inspect_dump(Path(p)), "inputs": [p]} for p in dumps]
        if files:
            games += self._inspect_files(files, keys)
        if not games:
            return {"problem": ("No game files there", "Add .nsp, .xci, .nsz or .xcz files, a .nup, or a dump folder with exefs or base/exefs.")}
        return games[0] if len(games) == 1 else {"games": games}

    def _inspect_files(self, files: list[str], keys: str) -> list[dict]:
        """One game for each base game in the files, with its updates and DLC."""
        stuck = {"name": Path(files[0]).name, "inputs": files}
        importer = core.importer_path()
        if not importer:
            return [{**stuck, "problem": ("The importer is missing", "Extract the full archive again, or install the latest release.")}]
        if not keys:
            return [{**stuck, "problem": ("prod.keys is missing", "Choose your own prod.keys, the files are read right after."), "needKeys": True}]
        probe = run_quiet([str(importer), "--keys", keys, "probe", *files])
        titles = core.parse_probe(probe.stdout)
        if not titles:
            return [{**stuck, "problem": core.explain_problem(["probe failed"]), "needKeys": True}]
        games = []
        for group, own in build_queue.group_titles(titles, files):
            game = core.describe_game(self.repo_dir, group)
            if game["problem"]:
                games.append({"name": Path(own[0]).name, "inputs": own, "problem": core.explain_problem(["no base game"])})
            else:
                games.append({**game, "kind": "files", "files": len(own), "inputs": own, **self._read_cover(importer, keys, game)})
        return games

    def _read_cover(self, importer: Path, keys: str, game: dict) -> dict:
        out = Path(self._cover_dir.name) / f"{game['app']}.png"
        if not out.is_file():
            run_quiet([str(importer), "--keys", keys, "icon", game["baseFile"], game["app"], str(out)])
        picture = QImage(str(out))
        return {"picture": None, "pictureFile": ""} if picture.isNull() else {"picture": picture, "pictureFile": str(out)}

    def _inspect_nup(self, nup: Path) -> dict:
        tags = core.RE_TAG.findall(nup.stem)
        app = title_id(nup.stem)
        number = next((int(t.strip()[2:-1]) for t in tags if t.strip()[1:2] == "v" and t.strip()[2:-1].isdigit()), None)
        picture = QImage(str(nup.with_suffix(".png")))
        builds = core.profile_builds(self.repo_dir, app) if app else {}
        return {
            "problem": "", "kind": "nup", "number": number, "app": app, "name": core.clean_game_folder_name(nup), "publisher": "",
            "version": builds.get(number, f"v{number}" if number else ""), "updates": [], "dlc": 0, "size": nup.stat().st_size,
            "picture": None if picture.isNull() else picture, "pictureFile": "" if picture.isNull() else str(nup.with_suffix(".png")),
            **(core.support(self.repo_dir, app, number) if app else {"support": "ready", "supported": ""}),
        }

    def _inspect_dump(self, dump: Path) -> dict:
        app = title_id(dump.name)
        builds = core.profile_builds(self.repo_dir, app) if app else {}
        updates = dump / "updates"
        numbers = sorted((int(d.name) for d in updates.iterdir() if d.is_dir() and d.name.isdigit()), reverse=True) if updates.is_dir() else []
        newest = numbers[0] if numbers else None
        return {
            "problem": "", "kind": "dump", "app": app, "name": core.clean_game_folder_name(dump), "publisher": "",
            "version": builds.get(newest, f"v{newest}" if newest else ""), "dlc": 0, "picture": None,
            "updates": [{"version": n, "label": builds.get(n, f"v{n}")} for n in numbers],
            **(core.support(self.repo_dir, app, newest) if app else {"support": "ready", "supported": ""}),
        }

    def _refresh_space(self) -> None:
        """What the import writes against what is free where it writes (only a game from its files is imported)."""
        if self._game.get("kind") == "files":
            self._set("game", {**self._game, **build_queue.space(self._game, self._prefs["output"])})

    # -- building --

    @Slot()
    def build(self, entry: str = "") -> None:
        """Builds the game on the Build page; entry: the list's entry it is (the list calls it so)."""
        if not self._inputs or self._job or self._state in ("building", "reading"):
            return
        o = self._options
        try:
            cmd = core.build_command(
                python_exe=sys.executable, repo_dir=self.repo_dir, inputs=self._inputs, keys_path=self.keysFile,
                output_dir=self._prefs["output"], importer_exe=core.importer_path(), update=str(o["update"]),
                jobs=self._prefs["jobs"], no_shaders=o["noShaders"], any_version=o["anyVersion"], force_nup=o["forceNup"],
                dry_run=o["dryRun"], made_by=f"Peanuts Native Builder {core.builder_version()}".strip(),
            )  # Copy to the phone runs after the build, through transfers
        except ValueError as exc:
            self.toast.emit(str(exc))
            return
        if self._prefs["output"]:
            try:
                Path(self._prefs["output"]).mkdir(parents=True, exist_ok=True)
            except OSError:
                self.toast.emit("The folder to save to cannot be made. Choose another one in Files")
                return
        self._built = {"id": entry or build_queue.new_id(), "game": dict(self._game), "inputs": list(self._inputs), "options": dict(o)}
        self._queue.open_log(self._built["id"], subprocess.list2cmdline(cmd))
        self._steps = core.build_steps(self._game.get("kind") == "files", o["noShaders"], o["push"])
        self._importing = ""
        self._log.clear()
        self._problems = []
        self._set("result", {})
        self._set("problem", {})
        self._show_step(self._steps[0])
        self._set("state", "building")
        self._start(cmd, self._build_line, self._build_done)

    def _show_step(self, step: str, done: int = 0, total: int = 0, count: str = "") -> None:
        if step not in self._steps:
            return
        at, before = self._steps.index(step), self._progress.get("step")
        if self._state == "building" and before in self._steps and at < self._steps.index(before):
            return  # a late count of a step that is over
        labels = {key: label for key, label, _share in core.STEPS}
        now = time.monotonic()
        times = dict(self._progress.get("times", {})) if self._state == "building" else {}
        times.setdefault(step, now)
        fraction = min(1.0, done / total) if total > 0 else 0.0
        rows = []
        for i, key in enumerate(self._steps):
            took = ""
            if i < at and key in times:
                end = min((t for t in times.values() if t > times[key]), default=now)
                took = f"{int(end - times[key]) // 60}:{int(end - times[key]) % 60:02d}"
            rows.append({"label": labels[key], "state": "done" if i < at else "now" if i == at else "next", "took": took})
        whole = core.overall_fraction(self._steps, step, fraction)
        self._set("progress", {
            "step": step, "label": labels[step], "rows": rows, "times": times, "fraction": fraction, "counted": total > 0,
            "count": count or (f"{done:,} of {total:,}" if total > 0 and step in ("find", "make") else ""),
            "overall": whole, "percent": int(whole * 100),
        })

    def _build_line(self, line: str) -> None:
        hint = core.parse_progress_line(line)
        kind = hint["kind"] if hint else ""
        self._queue.log_line(line)
        self._log.add(line, hint["step"] if kind == "progress" else "")
        if kind == "progress":
            self._show_step(hint["step"], hint["done"], hint["total"])
        elif kind == "step" and hint["step"] != self._progress.get("step"):
            self._show_step(hint["step"])
        elif kind == "problem":
            self._problems.append(hint["text"])
        elif kind == "pack_out":
            self._result["pack"] = hint["path"]
        elif kind == "game_out":
            self._result["game"] = hint["path"]
        elif line.startswith("importing into "):
            self._importing = line[len("importing into "):].strip()

    def _build_done(self, code: int | None) -> None:
        o = self._built["options"]
        pack = self._result.get("pack", "")
        if code == 0 and o["push"] and not o["dryRun"] and pack and Path(pack).is_dir():
            self._copy_built(pack, self._result.get("game", ""), o["serial"])
        else:
            self._build_end(code)

    def _copy_built(self, pack: str, game: str, serial: str) -> None:
        """Copy to the phone after the build: only what changed, never half a pack on the phone."""
        self._job = "copy"  # Stop works while it copies
        self._show_step("copy")
        self._clock.start()
        self._log.add(f"Copying to the phone: {pack}")

        def shown(p: dict) -> None:
            self._call.emit(lambda: self._state == "building" and self._show_step("copy", p["done"], p["total"], transfers.speed_words(p)))

        def work():
            import devices  # as in __init__

            return transfers.to_phone(serial, Path(pack), Path(game) if game else None, devices.bundled_adb(self.repo_dir),
                                      progress=shown, stop=lambda: self._stopping)

        def then(got) -> None:
            self._job = None
            self._clock.stop()
            if isinstance(got, Exception):
                self._log.add(f"[ERROR] {got}")
                stopped = isinstance(got, transfers.Stopped)
                self._build_end(0, {"title": "The copy was stopped" if stopped else "The pack was not copied to the phone",
                                    "advice": "The pack itself is finished. " + ("Copy it again from the Library." if stopped else
                                              f"{got}." if isinstance(got, transfers.TransferError) else
                                              "Check the cable and that USB debugging is allowed, then copy it again from the Library."),
                                    "stopped": stopped})
            else:
                self._log.add(f"Copied {got['files']} changed files ({transfers.size_words(got['sent'])}) in {got['took']:.0f} s.")
                if got.get("note"):
                    self._log.add(f"[YELLOW] {got['note']}.")
                    self.toast.emit(got["note"])
                self._build_end(0)

        self._work(work, then)

    def _build_end(self, code: int | None, copy_problem: dict | None = None) -> None:
        took = int(time.monotonic() - self._started)
        self._started = 0.0
        built, o = self._built, self._built["options"]  # the game that was built, whatever the page shows now
        if code == 0:
            self._set("result", {
                **self._result, "took": f"{took // 60} min {took % 60} s" if took >= 60 else f"{took} s",
                "dryRun": o["dryRun"], "pushed": o["push"] and not o["dryRun"] and not copy_problem,
                "ready": Path(self._result.get("pack", "")).is_dir() if self._result.get("pack") else False,
            })
            if copy_problem:
                self._set("problem", copy_problem)
            self._set("state", "failed" if copy_problem else "done")
            if self._result["ready"] and not o["dryRun"]:
                g = built["game"]
                self.packBuilt.emit({
                    "app": g.get("app", ""), "name": g.get("name", ""), "version": g.get("version", ""), "kind": g.get("kind", ""), "dlc": g.get("dlc", 0),
                    "inputs": list(built["inputs"]), "pack": self._result["pack"], "game": self._result.get("game", ""),
                    "options": dict(o), "took": took, "finished": time.strftime("%Y-%m-%dT%H:%M:%S"),
                    "builder": core.builder_version(), "peanuts": self.version,
                })
        else:
            if self._stopping and self._importing:
                self._work(lambda nup=self._importing: core.drop_unfinished_import(Path(nup)), lambda _got: None)
            # the [RED] lines, and the last lines before them for what a tool said when it fell over
            title, advice = core.explain_problem(["stopped"] if self._stopping else self._log.lines[-40:] + self._problems)
            self._log.add("Stopped." if self._stopping else f"Exited with code {code}.")
            self._set("problem", {"title": title, "advice": advice, "stopped": self._stopping})
            self._set("state", "failed")
        if not self._queue.after_build(built["id"], 1 if copy_problem else code):
            self.finished.emit()  # the taskbar button lights up once, when the list is done

    def _start(self, cmd: list[str], on_line, on_done) -> None:
        """Runs a tool; its lines and its end come back here in order."""
        self._stopping = False
        self._started = time.monotonic()
        self._lines = lines = queue.Queue()
        self._on_line, self._on_done = on_line, on_done
        self._log.add("$ " + subprocess.list2cmdline(cmd))

        def read() -> None:
            code = None
            try:
                job = subprocess.Popen(
                    cmd, cwd=str(self.repo_dir), env=core.tool_env(self.repo_dir), stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace",
                    creationflags=NO_WINDOW | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0),
                )
                self._job = job
                with job:
                    if self._stopping:
                        end_process(job)
                    for raw in job.stdout:
                        lines.put(raw.rstrip("\r\n"))
                code = job.returncode
            except Exception as exc:
                lines.put(f"[ERROR] {exc}")
            lines.put(code if code is not None else -1)

        self._job = threading.Thread(target=read, daemon=True)  # something runs, until the process itself is there
        self._job.start()
        self._drain.start()
        self._clock.start()

    def _drain_lines(self) -> None:
        for _ in range(2000):  # a burst of output never holds the window
            try:
                item = self._lines.get_nowait()
            except queue.Empty:
                return
            if isinstance(item, int):
                self._drain.stop()
                self._clock.stop()
                self._job = None
                self._on_done(item)
                return
            if item.strip():
                self._on_line(item)

    @Slot()
    def stop(self) -> None:
        if not self._job or self._stopping:
            return
        self._stopping = True
        self._set("progress", {**self._progress, "stopping": True})
        if isinstance(self._job, subprocess.Popen):
            threading.Thread(target=end_process, args=(self._job,), daemon=True).start()

    @Slot()
    def stopNow(self) -> None:
        """The window closes over a running build."""
        self._queue.closing()
        self._stopping = True
        if isinstance(self._job, subprocess.Popen):
            end_process(self._job)
            try:
                self._job.wait(timeout=5)
            except subprocess.TimeoutExpired:
                pass
        if self._importing:  # the window closes before _build_done could clean up
            core.drop_unfinished_import(Path(self._importing))

    def close(self) -> None:
        self._watched.close()
        self._cover_dir.cleanup()

    @Slot()
    def checkFiles(self) -> None:
        importer, files = core.importer_path(), core.collect_import_files(self._inputs)
        if self._job or self._state != "ready" or not importer or not files:
            return
        cmd = core.build_check_command(importer, self.keysFile, files)
        self._log.clear()
        self._set("progress", {"label": "Checking the files", "fraction": 0.0, "counted": False})
        self._set("busy", "check")

        def line(text: str) -> None:
            hint = core.parse_progress_line(text)
            counted = bool(hint and hint["kind"] == "progress")
            self._log.add(text, "check" if counted else "")
            if counted and hint["total"]:
                self._set("progress", {**self._progress, "fraction": hint["done"] / hint["total"], "counted": True})

        def done(code: int) -> None:
            self._started = 0.0
            self._set("busy", "")
            if self._stopping:
                self._set("game", {**self._game, "checked": ""})
            else:
                bad = code != 0 or any("DAMAGED" in t for t in self._log.lines)
                self._set("game", {**self._game, "checked": "bad" if bad else "good"})

        self._start(cmd, line, done)

    # -- after a build --

    @Slot("QVariant")
    def exportTo(self, url) -> None:
        targets = local_paths([url])
        pack, game = self._result.get("pack", ""), self._result.get("game", "")
        if not targets or not pack or self._busy:
            return
        self._set("busy", "export")

        def then(got) -> None:
            self._set("busy", "")
            if isinstance(got, Exception):
                self._log.add(f"[ERROR] Export failed: {got}")
                self.toast.emit("The export did not finish. The log says why")
            else:
                self._set("result", {**self._result, "exported": str(got)})

        self._work(lambda: core.export_for_phone(game, pack, targets[0]), then)

    @Slot()
    def openOutput(self) -> None:
        folder = self._result.get("exported") or (str(Path(self._result["pack"]).parent) if self._result.get("pack") else "")
        if folder and Path(folder).is_dir():
            QDesktopServices.openUrl(QUrl.fromLocalFile(folder))

    # -- profiles, tools, phones --

    def _load_profiles(self) -> None:
        self._work(
            lambda: (core.list_games(self.repo_dir), core.profile_sha(self.repo_dir)),
            lambda got: isinstance(got, tuple) and self._set("profiles", {**self._profiles, "games": got[0], "sha": got[1]}),
        )

    @Slot()
    def updateProfiles(self) -> None:
        if self._profiles["state"] == "updating" or self._job:
            return
        self._set("profiles", {**self._profiles, "state": "updating", "message": ""})
        notes: list[str] = []

        def then(got) -> None:
            if isinstance(got, Exception):
                self._log.add(f"[ERROR] Profile update failed: {got}")
                state, message = "failed", "The update did not finish. The profiles are unchanged. Check the internet connection, then try again."
            elif got[0]:
                state, message = "done", ""
                self.toast.emit("The profiles are up to date")
            else:
                state, message = "release", "The new profiles need a newer builder. Install the latest release."
            for note in notes:
                self._log.add(note)
            self._set("profiles", {**self._profiles, "state": state, "message": message})
            self._load_profiles()
            if self._state == "ready":
                self._refresh_support()

        self._work(lambda: core.sync_upstream_profiles(self.repo_dir, notes.append), then)

    @Slot()
    def checkTools(self) -> None:
        if self._tools["state"] == "checking":
            return
        self._set("tools", {**self._tools, "state": "checking"})

        def work() -> list[dict]:
            env = core.tool_env(self.repo_dir)
            importer = core.importer_path()
            server = adb.running()
            rows = [
                {"name": "Game importer", "ok": bool(importer), "detail": str(importer or "missing")},
                {"name": "Phone connection (adb)", "ok": server, "detail": f"An adb server answers on port {adb.port()}" if server
                 else "No adb server answers. The builder starts its own when it looks for devices"},
            ]
            script = self.repo_dir / "scripts" / "bananative_env.py"
            if not script.is_file():
                return [*rows, {"name": "Packer", "ok": False, "detail": "scripts/bananative_env.py is missing"}]
            check = run_quiet([sys.executable, str(script)], cwd=str(self.repo_dir), env=env)
            return rows + core.parse_tool_check(check.stdout + check.stderr)

        def then(got) -> None:
            if isinstance(got, Exception):
                got = [{"name": "Tool check", "ok": False, "detail": str(got)}]
            self._set("tools", {"state": "done", "rows": got})

        self._work(work, then)

    @Slot()
    def findDevices(self) -> None:
        """Look again: the hub follows the adb server by itself; this asks it once more, the same as a change would."""
        if self._devices["state"] == "looking":
            return
        self._set("devices", {**self._devices, "state": "looking"})
        self._work(self._find_phones, lambda got: self._hub.seen([] if isinstance(got, Exception) else got, gone=isinstance(got, Exception)))

    def _find_phones(self) -> list[dict]:
        """On a thread: the devices the adb server sees (serial, name, ready, state)."""
        return adb.devices()


def end_process(job: subprocess.Popen) -> None:
    """Ends the tool and everything it started. On Windows at once: a Ctrl+Break never reaches a tool started without a console."""
    try:
        if WINDOWS:
            run_quiet(["taskkill", "/F", "/T", "/PID", str(job.pid)])
        else:
            job.terminate()
            job.wait(timeout=3)
    except Exception:
        try:
            job.kill()
        except Exception:
            pass


# ---- Windows ----


def system_animations() -> bool:
    """Windows' "Show animations" setting."""
    if not WINDOWS:
        return True
    on = ctypes.c_int(1)
    ctypes.windll.user32.SystemParametersInfoW(0x1042, 0, ctypes.byref(on), 0)  # SPI_GETCLIENTAREAANIMATION
    return bool(on.value)


def colour_title_bar(window: QQuickWindow, background: QColor, text: QColor) -> None:
    """The title bar in the window's own colours (Windows 11; older ones keep theirs)."""
    if not WINDOWS or QGuiApplication.platformName() != "windows":
        return
    for attribute, c in ((35, background), (36, text)):  # DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR
        value = ctypes.c_int(c.red() | c.green() << 8 | c.blue() << 16)
        ctypes.windll.dwmapi.DwmSetWindowAttribute(ctypes.c_void_p(int(window.winId())), attribute, ctypes.byref(value), 4)


def make_app(argv: list[str]) -> QGuiApplication:
    os.environ.setdefault("QT_QUICK_CONTROLS_STYLE", "Basic")
    if WINDOWS:
        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("Peanuts.NativeBuilder")
    app = QGuiApplication(argv)
    app.setApplicationDisplayName(core.APP_TITLE)
    for family in ("Segoe UI Variable Display", "Segoe UI Variable Text"):
        QFont.insertSubstitution(family, "Segoe UI")  # Windows 10
    QFont.insertSubstitution("Cascadia Mono", "Consolas")
    icon = QIcon()
    for side in (16, 20, 24, 32, 40, 48, 64, 256):
        art = "icon-small.svg" if side <= 24 else "icon.svg"  # the badge is not readable below 32
        icon.addPixmap(QPixmap.fromImage(draw_svg((QML / "art" / art).read_bytes(), QSize(side, side))))
    app.setWindowIcon(icon)
    return app


def make_window(backend: Backend) -> QQmlApplicationEngine:
    QQuickWindow.setTextRenderType(QQuickWindow.TextRenderType.NativeTextRendering)
    qmlRegisterType(Peanut, "PeanutsBuilder", 1, 0, "Peanut")
    qmlRegisterType(Ring, "PeanutsBuilder", 1, 0, "Ring")
    engine = QQmlApplicationEngine()
    engine.addImageProvider("icon", Icons())
    engine.addImageProvider("art", Art())
    engine.addImageProvider("cover", backend.covers)
    engine.addImageProvider("shelf", sys.modules["library"].Shelf())
    engine.rootContext().setContextProperty("backend", backend)
    engine.load(QUrl.fromLocalFile(str(QML / "Main.qml")))
    return engine


def run() -> int:
    app = make_app(sys.argv)
    backend = Backend()
    engine = make_window(backend)
    if not engine.rootObjects():
        return 1
    window = engine.rootObjects()[0]

    def title_bar() -> None:
        colour_title_bar(window, window.property("color"), QColor("#FFF1D2" if backend.dark else "#3B2A1A"))

    title_bar()
    window.colorChanged.connect(title_bar)
    backend._updates.leave.connect(window.close)
    backend._updates.startup()
    backend.finished.connect(lambda: window.alert(0))  # the taskbar button lights up when the window is not in front
    backend.hub.arrived.connect(lambda: window.alert(0))  # never takes the focus
    backend.hub.start()
    if QGuiApplication.platformName() == "windows":
        backend.upNext.taskbar = build_queue.Taskbar(int(window.winId()))
    code = app.exec()
    backend.hub.stop()
    del window, engine  # before the backend their bindings read
    backend.close()
    return code
