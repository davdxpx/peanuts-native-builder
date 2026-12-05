# Developed by @davdxpx
import importlib.util
import json
import os
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
os.environ.setdefault("QT_QUICK_BACKEND", "software")
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "gui"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import control
import peanuts_gui_win as core
import pclink
from fake_adb import FakeAdb, files
from test_control import TEST, FakeApp

GB = 1024 ** 3
THOR = "7f4b4626"
ZELDA, KART, BIG = "0100F2C0115B6000", "0100152000022000", "0100000000990000"
FIELDS = ["schema", "written", "pc", "bar", "offers", "handled"]


def ctl(root: Path) -> Path:
    return root / control.app_dir(TEST).lstrip("/") / "ctl"


class FileTests(unittest.TestCase):
    """pc.json's parts and its write, without a window."""

    def test_the_bar_follows_the_running_device_task(self):
        rows = [{"id": "c1", "serial": THOR, "kind": "copy", "name": "Zelda", "state": "copied"},
                {"id": "c2", "serial": THOR, "kind": "copy", "name": "Kart", "state": "running", "progress": {"fraction": 0.4321}},
                {"id": "c3", "serial": THOR, "kind": "copy", "name": "Odyssey", "state": "waiting"},
                {"id": "c9", "serial": "other", "kind": "copy", "name": "Else", "state": "running"}]
        self.assertEqual(pclink.bar(rows, THOR, ["c1", "c2"]), {"text": "Copying Kart (2 of 3)", "progress": 0.43, "hold": True})
        rows[1]["kind"], rows[1]["name"] = "scan", "Peanuts Native"
        self.assertEqual(pclink.bar(rows, THOR, ["c1", "c2"])["hold"], False)
        build = [{"id": "b1", "kind": "build", "name": "Kart", "state": "building"},
                 {"id": "c4", "serial": THOR, "kind": "copy", "name": "Kart", "state": "waiting", "after": ["b1"]}]
        self.assertEqual(pclink.bar(build, THOR, [], "b1", 0.5), {"text": "Building Kart", "progress": 0.5, "hold": False})
        self.assertIsNone(pclink.bar(build, THOR, []))  # nothing runs for it: no bar
        self.assertIsNone(pclink.bar([], THOR, []))

    def test_offers_are_games_that_fit_and_updates_the_pc_has(self):
        records = [{"app": ZELDA, "name": "Zelda", "version": "1.2.0", "number": 2, "state": "ready", "inputsOk": True, "copySize": 2 * GB},
                   {"app": KART, "name": "Kart", "version": "3.0.0", "number": 3, "state": "ready", "inputsOk": True, "copySize": GB},
                   {"app": BIG, "name": "Big", "version": "1.0.0", "number": 1, "state": "ready", "inputsOk": True, "copySize": 9 * GB},
                   {"app": "0100000000880000", "name": "Gone", "version": "1.0.0", "state": "missing", "inputsOk": False, "copySize": 0}]
        games = [{"title_id": KART, "state": "update_pc", "version": 2}, {"title_id": "0100000000770000", "state": "ready"}]
        self.assertEqual(pclink.offers(records, games, 5 * GB), [
            {"title_id": ZELDA, "name": "Zelda", "version": "1.2.0", "bytes": 2 * GB, "kind": "new"},
            {"title_id": KART, "name": "Kart", "version": "3.0.0", "bytes": GB, "kind": "update"}])  # Big does not fit, Gone has no pack
        games[0]["state"] = "ready"
        self.assertEqual([o["title_id"] for o in pclink.offers(records, games, 5 * GB)], [ZELDA])

    def test_only_well_formed_requests_count(self):
        status = {"pc_requests": [{"id": "r-1", "title_id": ZELDA.lower(), "want": "copy", "time": 1}, {"id": "r-2", "title_id": ZELDA, "want": "delete"},
                                  {"id": 3, "title_id": ZELDA, "want": "copy"}, {"id": "r-4", "title_id": "../x", "want": "update"}, "r-5"]}
        self.assertEqual(pclink.requests(status), [{"id": "r-1", "title_id": ZELDA, "want": "copy"}])
        self.assertEqual(pclink.requests({"pc_requests": "r-1"}), [])
        self.assertEqual(pclink.requests(None), [])

    def test_written_whole_then_renamed_in_place(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ctl(root).mkdir(parents=True)
            with FakeAdb(root) as fake:
                fake.shell = files(fake)
                doc = pclink.document("DESKTOP-4F2K", {"text": "Copying Zelda", "progress": 0.4, "hold": True}, [], ["r-17"], now=1764870000)
                pclink.write(THOR, TEST, doc, root / "pc" / "pc.json")
                written = json.loads((ctl(root) / "pc.json").read_text(encoding="utf-8"))
                self.assertEqual(list(written), FIELDS)
                self.assertEqual(written, {"schema": 1, "written": 1764870000000, "pc": "DESKTOP-4F2K",
                                           "bar": {"text": "Copying Zelda", "progress": 0.4, "hold": True}, "offers": [], "handled": ["r-17"]})
                self.assertFalse((ctl(root) / "pc.json.tmp").exists())
                final = control.app_dir(TEST) + "/ctl/pc.json"
                steps = [r for r in fake.requests if r.startswith(("sync:SND2", "sync:SEND", "shell:"))]
                self.assertTrue(steps[0].startswith("sync:SND2 " + final + ".tmp") or steps[0].startswith("sync:SEND " + final + ".tmp"))
                self.assertEqual(steps[-2:], [f"shell:chmod 644 {final}.tmp", f"shell:mv -f {final}.tmp {final}"])
                self.assertEqual(fake.modes.get(final + ".tmp"), 0o644)  # the app reads it even where the device's FUSE left it 0660


@unittest.skipUnless(importlib.util.find_spec("PySide6"), "the window needs PySide6")
class LinkTests(unittest.TestCase):
    """The link in a window that is never shown, with a stand-in device and app."""

    @classmethod
    def setUpClass(cls):
        from PySide6.QtGui import QGuiApplication

        import builder_app

        cls.tmp = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.repo = Path(cls.tmp.name) / "repo"
        cls.repo.mkdir()
        for p in (mock.patch.object(core, "CONFIG_PATH", cls.repo / "prefs.json"),
                  mock.patch.dict(os.environ, {"PEANUTS_BUILDER_DATA": str(cls.repo / "data")})):
            p.start()
            cls.addClassCleanup(p.stop)
        cls.app = QGuiApplication.instance() or builder_app.make_app(["test"])
        cls.backend = builder_app.Backend(cls.repo)
        cls.addClassCleanup(cls.backend.close)
        cls.link, cls.hub, cls.q = cls.backend._pclink, cls.backend.hub, cls.backend.upNext
        cls.link._timer.stop()  # the test looks when it wants

    def setUp(self):
        self.wait(lambda: not self.q.running)
        tmp = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        pack = self.root / "pc" / f"{ZELDA}-work" / "android-pack"
        pack.mkdir(parents=True)
        (pack / "pack.tsv").write_bytes(b"x" * 1000)
        self.backend._library._records = [{"id": "z1", "app": ZELDA, "name": "Zelda", "version": "1.2.0", "kind": "nup", "dlc": 0, "inputs": [],
                                           "pack": str(pack), "game": "", "options": {}}]
        self.hub.records, self.hub.live, self.hub.extra = {THOR: {"serial": THOR, "name": "Thor", "app": TEST, "free": 30 * GB,
                                                                  "apps": [{"package": TEST, "version": "0.1.11"}]}}, {}, {}
        self.link.links = {}
        self.app_side = FakeApp(self.root)
        self.ran = []
        self.q.work = lambda e, transport, progress, stop, folder: self.ran.append((e["kind"], e.get("title_id"))) or {"state": "copied" if e["kind"] == "copy" else "done", "note": ""}
        for e in list(self.q.entries.rows):
            self.q.entries.take(e["id"])
        self.status({})

    def status(self, extra: dict) -> None:
        """status.json as the app keeps it; its commands (the inventory's status) write the requests back as the app does."""
        self.app_side.knows = {"game": {"running": False}, **extra}
        ctl(self.root).mkdir(parents=True, exist_ok=True)
        (ctl(self.root) / "status.json").write_text(json.dumps({"schema": 1, "app": {"package": TEST}, "game": {"running": False}, **extra}), encoding="utf-8")

    def wait(self, done, seconds=10):
        from PySide6.QtCore import QCoreApplication

        end = time.monotonic() + seconds
        while time.monotonic() < end and not done():
            QCoreApplication.processEvents()
            time.sleep(0.01)
        self.assertTrue(done())

    def plug(self, on: bool) -> None:
        if on:
            self.hub.live[THOR] = {"state": "device", "serial": THOR}
        else:
            self.hub.live.pop(THOR, None)

    def look(self) -> None:
        self.link.tick()
        self.wait(lambda: not any(l["busy"] for l in self.link.links.values()))

    def written(self) -> dict | None:
        f = ctl(self.root) / "pc.json"
        return json.loads(f.read_text(encoding="utf-8")) if f.is_file() else None

    def test_a_request_becomes_a_task_and_is_handled(self):
        with FakeAdb(self.root) as fake:
            fake.shell = files(fake, self.app_side)
            self.plug(True)
            self.look()
            doc = self.written()
            self.assertEqual(list(doc), FIELDS)
            self.assertEqual((doc["schema"], doc["pc"], doc["bar"], doc["handled"]), (1, self.link.pc, None, []))
            self.assertLess(abs(doc["written"] / 1000 - time.time()), 60)
            self.wait(lambda: self.link.links[THOR]["offers"])  # the library's game the Thor has not got
            self.assertEqual(self.link.links[THOR]["offers"], [{"title_id": ZELDA, "name": "Zelda", "version": "1.2.0", "bytes": 1000, "kind": "new"}])

            self.status({"pc_requests": [{"id": "r-17", "title_id": ZELDA, "want": "copy", "time": 1}]})  # Get it on the device
            self.look()
            self.wait(lambda: self.written()["handled"] == ["r-17"])
            self.wait(lambda: ("copy", ZELDA) in self.ran)
            self.assertEqual([o["title_id"] for o in self.written()["offers"]], [ZELDA])
            copy = next(e for e in self.q.entries.rows if e["kind"] == "copy")
            self.assertEqual((copy["serial"], copy["title_id"], copy["pack"]), (THOR, ZELDA, self.backend._library._records[0]["pack"]))
            self.assertFalse(any(r.startswith("shell:rm") for r in fake.requests))  # nothing is deleted for a request

            self.look()  # the same request again: not taken twice
            self.assertEqual(sum(e["kind"] == "copy" for e in self.q.entries.rows), 1)
            self.status({})  # the app dropped it: so does handled
            self.link.links[THOR]["written"] = 0
            self.look()
            self.assertEqual(self.written()["handled"], [])

    def test_a_restarted_builder_does_not_take_a_handled_request_again(self):
        with FakeAdb(self.root) as fake:
            fake.shell = files(fake, self.app_side)
            self.status({"pc_requests": [{"id": "r-3", "title_id": ZELDA, "want": "copy", "time": 1}]})
            (ctl(self.root) / "pc.json").write_text(json.dumps({"schema": 1, "written": 0, "handled": ["r-3"]}), encoding="utf-8")
            self.plug(True)
            self.look()
            self.assertEqual(self.written()["handled"], ["r-3"])
            self.assertFalse(any(e["kind"] == "copy" for e in self.q.entries.rows))

    def test_an_absent_device_and_one_that_left_get_no_writes(self):
        with FakeAdb(self.root) as fake:
            fake.shell = files(fake, self.app_side)
            self.look()  # known, not connected
            self.assertIsNone(self.written())
            self.assertEqual(fake.requests, [])
            self.plug(True)
            self.look()
            self.assertIsNotNone(self.written())
            self.plug(False)  # it left
            before = len(fake.requests)
            self.link.links.get(THOR, {}).update(written=0)
            self.look()
            self.q.changed.emit()
            self.assertEqual(self.link.links, {})
            self.assertEqual(len(fake.requests), before)

    def test_an_unreadable_status_gets_no_writes(self):
        with FakeAdb(self.root) as fake:
            inner = files(fake, self.app_side)
            # a ctl folder made by adb shell (no setgid): the app's status.json is 0660 in its own group, and an older app leaves it so
            fake.shell = lambda serial, line: (("", f"cat: {line.split()[-1]}: Permission denied\n", 1) if line.startswith("cat ") and line.endswith("/ctl/status.json")
                                               else inner(serial, line))
            self.plug(True)
            self.look()
            self.assertIsNone(self.written())
            self.assertFalse(any(r.startswith(("sync:SND2", "sync:SEND", "shell:chmod", "shell:mv", "shell:mkdir")) for r in fake.requests))

    def test_nothing_is_written_while_a_game_runs(self):
        with FakeAdb(self.root) as fake:
            fake.shell = files(fake, self.app_side)
            self.app_side.game = True
            self.status({"pc_requests": [{"id": "r-1", "title_id": ZELDA, "want": "copy", "time": 1}]})
            self.plug(True)
            self.look()
            self.assertIsNone(self.written())
            self.assertFalse(any(e["kind"] == "copy" for e in self.q.entries.rows))  # requests wait too
            self.assertFalse(any(r.startswith(("sync:SND2", "sync:SEND", "shell:mv")) for r in fake.requests))
            self.app_side.game, self.app_side.front = False, f"{TEST}/dev.nxnative.android.GameActivity"  # a game in front counts too
            self.look()
            self.assertIsNone(self.written())
            self.app_side.front = f"{TEST}/dev.nxnative.android.MainActivity"  # closed: written again, and the request taken
            self.look()
            self.assertIsNotNone(self.written())
            self.wait(lambda: self.written()["handled"] == ["r-1"] and ("copy", ZELDA) in self.ran and not self.q.running)

    def test_the_bar_is_written_at_once_when_a_task_starts(self):
        with FakeAdb(self.root) as fake:
            fake.shell = files(fake, self.app_side)
            self.plug(True)
            self.look()
            self.assertIsNone(self.written()["bar"])
            self.q.entries.insert({"id": "c1", "serial": THOR, "kind": "copy", "name": "Zelda", "state": "running", "progress": {"fraction": 0.25},
                                   "reason": "", "note": "", "cover": "", "picture": "", "version": ""})
            self.q.changed.emit()
            self.wait(lambda: (self.written() or {}).get("bar") == {"text": "Copying Zelda", "progress": 0.25, "hold": True})
            self.q.entries.take("c1")


if __name__ == "__main__":
    unittest.main()
