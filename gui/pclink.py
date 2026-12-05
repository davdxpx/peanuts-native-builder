# Developed by @davdxpx
"""The PC link (docs/plan/on-the-device.md, format in docs/plan/app-additions.md): what the PC tells the app, and what the app asks of it.

    ctl/pc.json, written whole (pc.json.tmp, then renamed) while a device is connected and no game runs on it: at least every
    WRITE_EVERY s, and at once when that device's running tasks change. It holds the bar (from the running device tasks), the offers
    (library games not on the device that fit, and updates the PC has) and the requests the PC took (handled).
    status.json › pc_requests, read with cat every LOOK_EVERY s: each new request becomes tasks for that device (copy, or update:
    build if needed, then copy). Nothing is ever deleted for a request.

Nothing is written while a game runs, nor once the device left: the file goes stale and the app stops showing it. The ctl folder
is the app's own; the PC never makes it (one made by adb lacks the setgid bit and locks adb out of status.json, see control.py).
"""
from __future__ import annotations

import json
import platform
import re
import shlex
import time
from pathlib import Path

import adb
import control
import tasks
import transfers

LOOK_EVERY = 5.0
WRITE_EVERY = 30.0
WANTS = ("copy", "update")
BAR_WORDS = {"copy": "Copying {}", "saves": "Bringing the save of {}", "clean": "Cleaning up", "move": "Moving game files to the PC",
             "scan": "Telling the app about the new games"}
HOLD = ("copy", "saves")  # a pulled cable would cut these short: the bar adds "Do not unplug"


# ---- The file, without a window ----


def bar(rows: list[dict], serial: str, run: list[str], building: str = "", overall: float = 0.0) -> dict | None:
    """pc.json › bar for one device from the Tasks list's rows: the device task that runs, else the build a copy for it waits on, else None."""
    mine = [r for r in rows if r.get("serial") == serial and r.get("kind") in tasks.DEVICE_KINDS]
    now = next((r for r in mine if r["state"] == "running"), None)
    if now is None:
        wait = next((r for r in mine if r["kind"] == "copy" and r["state"] == "waiting" and building and building in (r.get("after") or [])), None)
        return {"text": f"Building {wait['name']}", "progress": round(overall, 2), "hold": False} if wait else None
    text = BAR_WORDS[now["kind"]].format(now.get("name") or "the game")
    if now["kind"] == "copy":
        copies = [r for r in mine if r["kind"] == "copy" and (r["id"] in run or r["state"] in ("waiting", "running"))]
        if len(copies) > 1:
            text += f" ({sum(r['state'] not in ('waiting', 'running') for r in copies) + 1} of {len(copies)})"
    return {"text": text, "progress": round((now.get("progress") or {}).get("fraction", 0.0), 2), "hold": now["kind"] in HOLD}


def offers(records: list[dict], games: list[dict], free: int) -> list[dict]:
    """pc.json › offers. records: the library as BuildQueue.judged gives it (state, inputsOk, copySize); games: the device's, as the
    inventory's findings list them. new: a game the device lacks whose pack is on the PC and fits; update: a game the inventory says
    the PC has newer."""
    on = {(g.get("title_id") or "").upper(): g for g in games}
    out = []
    for tid in dict.fromkeys((r.get("app") or "").upper() for r in records):
        g = on.get(tid)
        if not tid or (g is not None and g.get("state") != "update_pc"):
            continue
        r = tasks._best(records, tid, g.get("version") if g else None)
        if not r or not r.get("copySize") or (r.get("state") != "ready" and not r.get("inputsOk")):
            continue
        if g is None and r["copySize"] * transfers.ROOM > free:
            continue
        out.append({"title_id": tid, "name": r.get("name") or tid, "version": r.get("version") or "", "bytes": r["copySize"],
                    "kind": "update" if g else "new"})
    return out


def document(pc: str, bar_now: dict | None, offers_now: list[dict], handled: list[str], now: float | None = None) -> dict:
    return {"schema": 1, "written": int((time.time() if now is None else now) * 1000), "pc": pc, "bar": bar_now, "offers": offers_now,
            "handled": list(handled)}


def requests(status: dict | None) -> list[dict]:
    """The well-formed entries of status.json › pc_requests; anything else is passed over."""
    found = (status or {}).get("pc_requests")
    out = []
    for r in found if isinstance(found, list) else []:
        if (isinstance(r, dict) and isinstance(r.get("id"), str) and 0 < len(r["id"]) <= 64 and r.get("want") in WANTS
                and isinstance(r.get("title_id"), str) and re.fullmatch(r"[0-9A-Fa-f]{16}", r["title_id"])):
            out.append({"id": r["id"], "title_id": r["title_id"].upper(), "want": r["want"]})
    return out


def request_plan(device: dict, request: dict, records: list[dict], version: int | None = None) -> dict:
    """tasks.plan for one request: copy brings the library's pack (built first when it is out of date), update the newer one the PC has.
    device: {serial, name, picture, package, free}; version: the device's own of that game, for an update."""
    game = {"title_id": request["title_id"], "name": request["title_id"], "version": version if request["want"] == "update" else None,
            "state": "update_pc" if request["want"] == "update" else "build"}
    p = tasks.plan([{**device, "games": [game], "leftovers": []}], records)
    for line in p["lines"]:
        named = tasks._best(records, request["title_id"], None)
        line["name"] = (named or {}).get("name") or line["name"]
    return p


def ctl_dir(package: str) -> str:
    return control.app_dir(package) + "/ctl"


def read(transport: str, package: str, first: bool = False) -> dict:
    """On a thread, one look: {"status": readable, "game": a game runs, "requests", "handled"?}. Only cat, pidof and dumpsys: nothing is
    sent to the app. first: also the handled ids of the pc.json there, so a restarted builder does not take a request twice."""
    status = control.read_status(transport, package)
    if status is None:
        return {"status": False, "game": False, "requests": []}
    game = bool((status.get("game") or {}).get("running")) or control.game_running(transport, package) or control.game_in_front(transport)
    out = {"status": True, "game": game, "requests": requests(status)}
    if first:
        r = adb.shell(transport, f"cat {shlex.quote(ctl_dir(package) + '/pc.json')}")
        try:
            was = json.loads(r.out) if r.code == 0 else {}
        except ValueError:
            was = {}
        out["handled"] = [h for h in (was.get("handled") or []) if isinstance(h, str)] if isinstance(was, dict) else []
    return out


def write(transport: str, package: str, doc: dict, local: Path) -> None:
    """pc.json whole: pushed as pc.json.tmp, then renamed in place, so the app never reads half a file."""
    final = transfers.device_path(ctl_dir(package) + "/pc.json")
    tmp = final + ".tmp"
    local.parent.mkdir(parents=True, exist_ok=True)
    local.write_text(json.dumps(doc), encoding="utf-8")
    adb.push(transport, local, tmp)
    # readable for all before the rename: a file left 0660 by the device's FUSE is one the app cannot read
    for cmd in (f"chmod 644 {shlex.quote(tmp)}", f"mv -f {shlex.quote(tmp)} {shlex.quote(final)}"):
        r = adb.shell(transport, cmd)
        if r.code != 0:
            raise adb.AdbError((r.out + r.err).strip() or f"{cmd.split()[0]} ended with {r.code}")


# ---- The window's side ----

try:
    from PySide6.QtCore import QObject, QTimer, Slot
except ImportError:  # the functions above need no Qt
    QObject = object


class PcLink(QObject):
    """Looks at each connected device every LOOK_EVERY s and keeps its pc.json fresh. Only the window's thread changes it; the adb work
    runs on the backend's threads, one at a time per device."""

    def __init__(self, backend) -> None:
        super().__init__(backend)
        self.b = backend
        self.pc = platform.node() or "PC"
        self.links: dict[str, dict] = {}  # serial -> what this connection of the device needs: kept only while it is connected
        self._timer = QTimer(self, interval=int(LOOK_EVERY * 1000), timeout=self.tick)
        self._timer.start()
        backend.upNext.changed.connect(self.moved)  # a device task started or ended: the bar is written at once
        backend.hub.found.connect(self.refresh)  # new findings: the offers again
        backend.library.packsChanged.connect(lambda: [self.refresh(s) for s in list(self.links)])

    def _connected(self) -> dict[str, str]:
        links = self.b.upNext.connected()
        for serial in [s for s in self.links if s not in links]:
            del self.links[serial]  # it left: nothing more is written for it
        for serial, transport in links.items():
            link = self.links.get(serial)
            if link is None or link["transport"] != transport:
                self.links[serial] = {"transport": transport, "handled": [], "taking": set(), "offers": [], "bar": None, "written": None,
                                      "first": True, "busy": False, "again": False, "dirty": False}
                self.refresh(serial)
        return links

    def _bar(self, serial: str) -> dict | None:
        q = self.b.upNext
        return bar(q.entries.rows, serial, q._run, q.current, self.b._progress.get("overall", 0.0) if q.current else 0.0)

    @Slot()
    def tick(self) -> None:
        for serial in self._connected():
            self._cycle(serial)

    @Slot()
    def moved(self) -> None:
        for serial in self._connected():
            if self._bar(serial) != self.links[serial]["bar"]:
                self._cycle(serial, look=False)

    def _cycle(self, serial: str, look: bool = True) -> None:
        """One look at the device; pc.json is written when it is due, the bar changed or a request was taken. look=False: only when
        a write is due."""
        link = self.links.get(serial)
        record = self.b.hub.records.get(serial) or {}
        if link is None or not record.get("app"):
            return
        bar_now = self._bar(serial)
        due = link["dirty"] or bar_now != link["bar"] or link["written"] is None or time.monotonic() - link["written"] >= WRITE_EVERY
        if not look and not due:
            return
        if link["busy"]:
            link["again"] = True
            return
        link["busy"] = True
        transport, package, first = link["transport"], record["app"], link["first"]
        handled, offers_now, local = list(link["handled"]), list(link["offers"]), self._local(serial)

        def work():
            seen = read(transport, package, first)
            if not seen["status"] or seen["game"]:
                return seen, None
            listed = {r["id"] for r in seen["requests"]}
            kept = [h for h in dict.fromkeys(seen.get("handled", []) + handled) if h in listed]  # the app dropped the others already
            if due:
                write(transport, package, document(self.pc, bar_now, offers_now, kept), local)
            return seen, kept

        def then(got) -> None:
            link["busy"] = False
            if self.links.get(serial) is not link:
                return  # it left meanwhile
            if not isinstance(got, Exception):  # an exception: the cable was pulled or adb hiccuped, the next look tries again
                seen, kept = got
                if kept is not None:
                    listed = {r["id"] for r in seen["requests"]}
                    link["handled"] = [h for h in dict.fromkeys(kept + link["handled"]) if h in listed]  # with any taken meanwhile
                    link["first"] = False
                    if due:
                        link.update(bar=bar_now, written=time.monotonic(), dirty=link["handled"] != kept)
                    for r in seen["requests"]:
                        self._take(serial, r)
            if link["again"]:
                link["again"] = False
                self._cycle(serial)

        self.b._work(work, then)

    def _local(self, serial: str) -> Path:
        import devices

        return devices.device_dir(serial) / "pc.json"

    def _device(self, serial: str) -> dict:
        import devices

        record = self.b.hub.records.get(serial) or {}
        return {"serial": serial, "name": record.get("name") or serial, "package": record.get("app", ""), "free": record.get("free") or 0,
                "picture": devices.picture(record.get("maker", "") + " " + record.get("model", ""))}

    def _games(self, serial: str) -> list[dict]:
        hub = self.b.hub
        findings = hub.extra.get(serial, {}).get("findings") or (hub.records.get(serial) or {}).get("inventory") or {}
        return list(findings.get("games") or [])

    @Slot(str)
    def refresh(self, serial: str) -> None:
        """The offers for a device, from the library judged on a thread; written with the next look."""
        if serial not in self.links:
            return
        games, free = self._games(serial), self._device(serial)["free"]

        def then(got) -> None:
            link = self.links.get(serial)
            if link is not None and not isinstance(got, Exception) and got["offers"] != link["offers"]:
                link.update(offers=got["offers"], dirty=True)

        self.b.upNext.judged(lambda records: {"offers": offers(records, games, free)}, then)

    def _take(self, serial: str, request: dict) -> None:
        """A new request becomes tasks for the device, once; its id goes into handled whatever came of it, so the app drops it."""
        link = self.links[serial]
        if request["id"] in link["handled"] or request["id"] in link["taking"]:
            return
        link["taking"].add(request["id"])
        device, tid = self._device(serial), request["title_id"]
        version = next((g.get("version") for g in self._games(serial) if (g.get("title_id") or "").upper() == tid), None)

        def then(got) -> None:
            link["taking"].discard(request["id"])
            q = self.b.upNext
            if isinstance(got, Exception):
                self.b.log.add(f"[ERROR] The {device['name']} asked for {tid}: {got}")
            elif any(r.get("serial") == serial and r.get("title_id") == tid and r["kind"] == "copy" and r["state"] in ("waiting", "running") for r in q.entries.rows):
                pass  # already on the list
            elif any(line["ticked"] and line["can"] for line in got["lines"]):
                q.run_plan(got)
            else:
                why = next((line["why"] for line in got["lines"]), "") or "the PC has no files of this game"
                self.b.log.add(f"[WARN] The {device['name']} asked for {tid}, which the PC cannot bring: {why}")
            if self.links.get(serial) is link:
                link["handled"].append(request["id"])
                link["dirty"] = True
                self._cycle(serial, look=False)

        q = self.b.upNext
        q.judged(lambda records: request_plan(device, request, records, version), then)
