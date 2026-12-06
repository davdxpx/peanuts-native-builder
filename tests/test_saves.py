# Developed by @davdxpx
import importlib.util
import json
import os
import shutil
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
import saves
from fake_adb import FakeAdb, files
from test_control import FakeApp

SERIAL, TEST, TID, OTHER = "7f4b4626", "dev.nxnative.android.test.peanuts", "01006F8002326000", "0100000000B10000"
SAVES = control.app_dir(TEST) + "/saves"
PIXEL = "R5CT30"
GAME_IN_FRONT = "dev.nxnative.android.peanuts/dev.nxnative.android.GameActivity"


def at(*when) -> float:
    """Local time (year, month, day, hour, minute) as seconds."""
    return time.mktime((*when, 0, 0, 0, -1))


def low(words: str) -> str:
    """As the questions put a time mid-sentence: "today 14:02", "4 Dec 14:02"."""
    return words[0].lower() + words[1:]


def later(path: Path, data: bytes) -> None:
    """A save the game wrote again: new bytes (or the same) and a later time."""
    t = path.stat().st_mtime + 60
    path.write_bytes(data)
    os.utime(path, (t, t))


class Device(unittest.TestCase):
    """A device whose storage is a temporary folder, with the app's side of the control interface; the save of one game in the app's
    saves/ folder: two files of the first user, the device save beside it, and the app's lock file."""

    def setUp(self) -> None:
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, True)
        env = mock.patch.dict(os.environ, {"PEANUTS_BUILDER_DATA": str(self.tmp / "data")})
        env.start()
        self.addCleanup(env.stop)
        self.app = FakeApp(self.tmp / "device")
        self.fake = FakeAdb(self.tmp / "device", shell=None)
        self.fake.shell = files(self.fake, self.app)
        self.fake.__enter__()
        self.addCleanup(self.fake.__exit__)
        self.status({})
        self.save = self.fake.path(SAVES)
        self.write(f"{TID}/save.bin", b"first")
        self.write(f"{TID}/0001/slot.dat", b"slot one")
        self.write(f"{TID}_device/device.bin", b"device")
        (self.save / f"{TID}.lock").write_bytes(b"")

    def status(self, extra: dict) -> None:
        """What the app writes into status.json at every command; the file is there already too."""
        self.app.knows = {"app": {"package": TEST, "version": "0.1.11"}, **extra}
        self.app.status.parent.mkdir(parents=True, exist_ok=True)
        self.app.status.write_text(json.dumps({"schema": 1, **self.app.knows}), encoding="utf-8")

    def write(self, rel: str, data: bytes) -> None:
        p = self.save / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)

    def asked(self, *prefixes: str) -> list[str]:
        return [r for r in self.fake.requests if r.startswith(prefixes)]

    def pulled(self) -> list[str]:
        return [r.split(" ", 1)[1] for r in self.asked("sync:RCV2 ", "sync:RECV ")]

    def sent(self) -> list[str]:
        """What was written on the device, but the PC link's pc.json (pclink.py), which it keeps fresh beside any save work."""
        return [r.split(" ", 1)[1] for r in self.asked("sync:SND2 ", "sync:SEND ") if "/ctl/pc.json" not in r]

    def played_on_the_pixel(self) -> tuple[str, str]:
        """The Thor's save was backed up and given to the Pixel, which played on; the Thor holds that save again. One storage stands for
        both devices: the device names the PC reads are swapped. Returns (the Thor's backup, the Pixel's newer one)."""
        saves.backup(SERIAL, TEST)
        thor = saves.seen(SERIAL)[TID]["id"]
        with mock.patch.object(saves, "serial_of", return_value=PIXEL):
            saves.put(SERIAL, TEST, TID, thor)
            later(self.save / TID / "save.bin", b"played on the Pixel")
            pixel = saves.backup(SERIAL, TEST)[0]["id"]
        saves.put(SERIAL, TEST, TID, thor)  # the Thor's own save, as it was when the PC last saw it
        self.assertEqual(saves.seen(SERIAL)[TID]["id"], thor)
        self.assertEqual(saves.seen(PIXEL)[TID]["id"], pixel)
        return thor, pixel

    def look(self) -> dict | None:
        """The Thor connects: its backup, then the question due for the game."""
        was, looked = saves.seen(SERIAL), {}
        saves.backup(SERIAL, TEST, looked=looked)
        return saves.offer(SERIAL, TID, was.get(TID), looked[TID])


class SavesTest(Device):
    def test_a_first_backup_and_a_second_that_stores_only_what_changed(self) -> None:
        self.write(f"{TID}.old/save.bin", b"the app's own journal")  # beside the save, never part of it
        made = saves.backup(SERIAL, TEST)
        self.assertEqual(len(made), 1)
        self.assertEqual(sorted(made[0]["files"]), [f"{TID}/0001/slot.dat", f"{TID}/save.bin", f"{TID}_device/device.bin"])
        self.assertEqual(len(self.pulled()), 3)
        for rel, f in made[0]["files"].items():
            self.assertEqual((saves.objects() / f["sha256"]).read_bytes(), (self.save / rel).read_bytes())
        self.assertEqual(made[0]["changed"], int((self.save / TID / "save.bin").stat().st_mtime))

        self.fake.requests.clear()
        self.assertEqual(saves.backup(SERIAL, TEST), [])  # nothing changed: nothing hashed, nothing fetched
        self.assertEqual(self.asked("shell:sha256sum") + self.pulled(), [])

        later(self.save / TID / "save.bin", b"second")
        later(self.save / TID / "0001" / "slot.dat", b"slot one")  # written again with the same bytes: hashed, not fetched
        self.write(f"{TID}/0002/slot.dat", b"slot two")
        self.fake.requests.clear()
        made = saves.backup(SERIAL, TEST)
        self.assertEqual(len(made[0]["files"]), 4)
        self.assertEqual(sorted(self.pulled()), [f"{SAVES}/{TID}/0002/slot.dat", f"{SAVES}/{TID}/save.bin"])
        self.assertEqual(len(list(saves.objects().iterdir())), 5)  # each file once
        self.assertEqual(len(saves.records(TID, SERIAL)), 2)

        t = time.time() + 600
        os.utime(self.save / TID / "save.bin", (t, t))  # only its time changed: no new backup
        self.assertEqual(saves.backup(SERIAL, TEST), [])
        self.assertEqual(len(saves.records(TID, SERIAL)), 2)
        self.fake.requests.clear()
        saves.backup(SERIAL, TEST)
        self.assertEqual(self.asked("shell:sha256sum"), [])  # its new time was noted
        self.assertFalse([r for r in self.fake.requests if f"{TID}.old" in r and "LIST" not in r])

    def test_the_keep_rule(self) -> None:
        now = at(2026, 6, 30, 12, 0)
        kept = {
            at(2026, 6, 30, 9, 0): True, at(2026, 6, 29, 8, 0): True, at(2026, 6, 29, 20, 0): True,  # the last 7 days: every one
            at(2026, 6, 20, 9, 0): False, at(2026, 6, 20, 21, 0): True, at(2026, 6, 19, 10, 0): True,  # up to 30 days: the last of each day
            at(2026, 5, 10, 9, 0): False, at(2026, 5, 20, 9, 0): True, at(2026, 4, 2, 9, 0): True,  # older: the last of each month
        }
        self.assertEqual(saves.keep(list(kept), now), {t for t, k in kept.items() if k})

        made = saves.backup(SERIAL, TEST)[0]
        folder = saves.store() / TID / SERIAL
        only = saves.objects() / ("0" * 64)
        only.write_bytes(b"in the dropped backup alone")
        for name, t, extra in (("20260510-090000", at(2026, 5, 10, 9, 0), {"x.bin": {"sha256": "0" * 64, "size": 27, "time": 1}}),
                               ("20260520-090000", at(2026, 5, 20, 9, 0), {})):
            rec = {k: v for k, v in made.items() if k != "id"}
            (folder / f"{name}.json").write_text(json.dumps({**rec, "made": t, "files": {**rec["files"], **extra}}), encoding="utf-8")
        saves.prune(TID, SERIAL, now)
        self.assertEqual(sorted(p.stem for p in folder.glob("*.json")), sorted(["20260520-090000", made["id"].split("/")[1]]))
        self.assertFalse(only.exists())  # no backup names it any more
        self.assertEqual(len(list(saves.objects().iterdir())), 3)

    def test_a_restore_backs_up_first_and_swaps(self) -> None:
        first = saves.backup(SERIAL, TEST)[0]
        later(self.save / TID / "save.bin", b"played on")
        self.write(f"{TID}/0003/new.dat", b"a slot made since")
        self.fake.requests.clear()
        got = saves.put(SERIAL, TEST, TID, saves.backups(TID)[0])

        before = saves.records(TID, SERIAL)[0]
        self.assertEqual((got["from"], got["before"], before["why"]), (first["id"], before["id"], "before"))
        self.assertEqual((saves.objects() / before["files"][f"{TID}/save.bin"]["sha256"]).read_bytes(), b"played on")
        self.assertIn(f"{TID}/0003/new.dat", before["files"])
        for rel, f in first["files"].items():
            self.assertEqual((self.save / rel).read_bytes(), (saves.objects() / f["sha256"]).read_bytes())
            self.assertEqual(int((self.save / rel).stat().st_mtime), f["time"])  # the time the save had
        self.assertFalse((self.save / TID / "0003").exists())
        self.assertTrue((self.save / f"{TID}.lock").exists())
        self.assertFalse(list(self.save.glob("*.tmp")))

        sent = self.sent()
        self.assertEqual(len(sent), 3)
        self.assertTrue(all(".tmp/" in p and self.fake.modes[p] == 0o660 for p in sent))  # never straight into the save; the app's file mode
        self.assertEqual(sorted(self.asked("shell:chmod 660 ")[0].split()[2:]), sorted(sent))  # also where adbd would leave 644
        for folder in (f"{SAVES}/{TID}.tmp", f"{SAVES}/{TID}.tmp/0001", f"{SAVES}/{TID}_device.tmp"):
            self.assertEqual(self.fake.modes[folder], 0o2770)
        order = self.asked("shell:am start", "sync:RCV2 ", "sync:SND2 ", "shell:rm -rf", "shell:mv ")
        self.assertIn("-e cmd status", order[0])  # the app's status written anew first
        self.assertTrue(order[1].startswith(f"sync:RCV2 {SAVES}/{TID}/"))  # the device's save is backed up before anything is sent
        swap = f"shell:rm -rf {SAVES}/{TID} && mv {SAVES}/{TID}.tmp {SAVES}/{TID}"
        self.assertGreater(order.index(swap), max(i for i, r in enumerate(order) if r.startswith("sync:SND2 ")))

        self.fake.requests.clear()
        again = saves.put(SERIAL, TEST, TID, first["id"])  # the same save once more: the device's save was backed up already
        self.assertEqual(again["before"], "")

    def test_a_save_from_another_device(self) -> None:
        import devices

        saves.backup(SERIAL, TEST)
        pixel = saves.store() / TID / "R5CT30"
        (saves.store() / TID / SERIAL).rename(pixel)  # as the Pixel made it
        for path in pixel.glob("*.json"):
            path.write_text(json.dumps({**json.loads(path.read_text(encoding="utf-8")), "serial": "R5CT30"}), encoding="utf-8")
        devices.save(devices.devices_file(), [{"serial": "R5CT30", "name": "Pixel 8"}, {"serial": SERIAL, "name": "Thor"}])
        shutil.rmtree(self.save)  # the Thor has no save of it, nor a saves folder
        self.assertFalse(saves.has_save(SERIAL, TEST, TID))

        listed = saves.backups(TID)
        self.assertEqual([(b["device"], b["count"], b["why"]) for b in listed], [("Pixel 8", 3, "")])
        self.assertEqual(saves.put(SERIAL, TEST, TID, listed[0])["before"], "")
        self.assertTrue(saves.has_save(SERIAL, TEST, TID))
        self.assertEqual(self.fake.modes[SAVES], 0o2770)  # the folder the PC made has the app's mode
        self.assertEqual(saves.last_played(SERIAL), {})
        saves.backup(SERIAL, TEST)
        self.assertEqual(saves.last_played(SERIAL), {TID: listed[0]["changed"]})
        self.assertEqual(saves.last_played("R5CT30"), {TID: listed[0]["changed"]})

    def test_continue_where_another_device_left_off(self) -> None:
        import devices

        devices.save(devices.devices_file(), [{"serial": PIXEL, "name": "Pixel 8"}, {"serial": SERIAL, "name": "Thor"}])
        thor, pixel = self.played_on_the_pixel()
        o = self.look()
        self.assertEqual((o["kind"], o["theirs"]["id"], o["theirs"]["device"], o["mine"]), ("one", pixel, "Pixel 8", None))
        changed = o["theirs"]["changed"]
        self.assertEqual(saves.continue_words("Thor", "Zelda", o),
                         {"title": f"Continue Zelda where you left it on the Pixel 8 ({low(saves.when(changed))})?",
                          "detail": "The Thor's save is backed up first and stays in the backups.", "rows": []})
        self.assertEqual(self.look()["theirs"]["id"], pixel)  # asked again until it is answered

        self.fake.requests.clear()
        saves.put(SERIAL, TEST, TID, pixel)  # the yes
        self.assertEqual((self.save / TID / "save.bin").read_bytes(), b"played on the Pixel")
        self.assertEqual(saves.seen(SERIAL)[TID]["id"], pixel)
        self.assertIsNone(self.look())  # the Thor holds the newest save now

    def test_both_devices_moved_on(self) -> None:
        thor, pixel = self.played_on_the_pixel()
        later(self.save / TID / "save.bin", b"played on the Thor as well")
        o = self.look()
        mine = saves.seen(SERIAL)[TID]["id"]
        self.assertNotEqual(mine, thor)
        self.assertEqual((o["kind"], o["theirs"]["id"], o["mine"]["id"]), ("both", pixel, mine))
        words = saves.continue_words("Thor", "Zelda", o)
        self.assertEqual(words["title"], "Which save of Zelda goes on the Thor?")
        self.assertEqual([r["id"] for r in words["rows"]], [pixel, mine])
        self.assertEqual([r["title"] for r in words["rows"]], [f"The {PIXEL}'s", "The Thor's own"])  # no name on this PC: its serial
        self.assertTrue(words["rows"][1]["value"].endswith("· Stays as it is"))

    def test_nothing_is_offered_when_nothing_moved_on(self) -> None:
        self.assertIsNone(self.look())  # the first look: the PC knew no save on the Thor
        self.assertIsNone(self.look())  # no other device has the game
        thor, pixel = self.played_on_the_pixel()
        saves.see(SERIAL, TID, no=pixel)
        self.assertIsNone(self.look())  # turned down: not asked again until the Pixel's save changes
        with mock.patch.object(saves, "serial_of", return_value=PIXEL):
            saves.put(SERIAL, TEST, TID, thor)  # the Pixel went back to the Thor's save
        saves.put(SERIAL, TEST, TID, thor)
        self.assertIsNone(self.look())  # both hold the same save
        later(self.save / TID / "save.bin", b"played on the Thor")
        self.assertIsNone(self.look())  # only the Thor moved on

    def test_the_save_a_device_holds_outlives_the_keep_rule(self) -> None:
        made = saves.backup(SERIAL, TEST)[0]
        later(self.save / TID / "save.bin", b"later")
        newer = saves.backup(SERIAL, TEST)[0]
        old = saves.store() / TID / f"{made['id']}.json"
        old.write_text(json.dumps({**json.loads(old.read_text(encoding="utf-8")), "made": newer["made"] - 1}), encoding="utf-8")
        saves.see(SERIAL, TID, made["id"])  # the Thor holds the older save of the two
        year = newer["made"] + 400 * 86400  # a year on, the rule keeps one backup of that month
        saves.prune(TID, SERIAL, year)
        self.assertEqual(sorted(r["id"] for r in saves.records(TID, SERIAL)), sorted([made["id"], newer["id"]]))
        saves.see(SERIAL, TID, newer["id"])
        saves.prune(TID, SERIAL, year)
        self.assertEqual([r["id"] for r in saves.records(TID, SERIAL)], [newer["id"]])

    def test_no_backup_and_no_restore_while_a_game_runs_or_the_app_builds(self) -> None:
        saves.backup(SERIAL, TEST)
        chosen = saves.backups(TID)[0]
        cases = (("its game runs", lambda: setattr(self.app, "game", True), control.GameRunning),
                 ("a game is in front", lambda: setattr(self.app, "front", GAME_IN_FRONT), control.GameRunning),
                 ("the app builds", lambda: self.status({"build": {"running": True, "title_id": OTHER}}), saves.AppBuilding),
                 ("the app prepares", lambda: self.status({"job": {"state": "running", "title_id": OTHER}}), saves.AppBuilding))
        for why, make, error in cases:
            with self.subTest(why):
                self.app.game, self.app.front = False, f"{TEST}/dev.nxnative.android.MainActivity"
                self.status({})
                later(self.save / TID / "save.bin", why.encode())
                make()
                self.fake.requests.clear()
                with self.assertRaises(error):
                    saves.backup(SERIAL, TEST)
                with self.assertRaises(error):
                    saves.put(SERIAL, TEST, TID, chosen)
                self.assertEqual(self.pulled() + self.sent() + self.asked("shell:sha256sum", "shell:rm", "shell:mv", "shell:mkdir"), [])
                if error is control.GameRunning:
                    self.assertEqual(self.asked("shell:am"), [])  # nothing is sent to the app while a game runs
        self.assertEqual(len(saves.records(TID)), 1)

    def test_a_picked_save_folder_is_reported_not_guessed(self) -> None:
        saves.backup(SERIAL, TEST)
        later(self.save / TID / "save.bin", b"no longer the save the game uses")
        self.write(f"{OTHER}/save.bin", b"other game")
        self.status({"library": [{"title_id": TID, "name": "Picked", "picked": True, "save": "/storage/emulated/0/My saves/Picked"},
                                 {"title_id": OTHER, "name": "Other", "picked": False, "save": f"{SAVES}/{OTHER}"}]})
        self.fake.requests.clear()
        made = saves.backup(SERIAL, TEST)
        self.assertEqual([r["title_id"] for r in made], [OTHER])  # only saves in the app's own folder
        self.assertEqual(len(saves.records(TID)), 1)
        self.assertFalse([r for r in self.fake.requests if "My saves" in r])  # the picked folder is never read, nor searched for
        self.assertEqual(saves.picked(json.loads(self.app.status.read_text(encoding="utf-8"))), {TID})
        with self.assertRaisesRegex(saves.SaveError, "picked in the app"):
            saves.put(SERIAL, TEST, TID, saves.backups(TID)[0])
        self.assertEqual(self.sent(), [])

    def test_a_save_adb_may_not_read_is_reported_and_the_others_backed_up(self) -> None:
        saves.backup(SERIAL, TEST)
        later(self.save / TID / "save.bin", b"written by the app with its own group")
        self.fake.denied.add(f"{SAVES}/{TID}/save.bin")  # as on the AYN Thor: a folder without the setgid bit, files 640 of the app's group
        self.write(f"{OTHER}/save.bin", b"other game")
        left = {}
        made = saves.backup(SERIAL, TEST, left=left)
        self.assertEqual([r["title_id"] for r in made], [OTHER])
        self.assertEqual(left, {TID: f"adb may not read {TID}/save.bin on the device (Permission denied)"})
        self.assertEqual(len(saves.records(TID)), 1)
        self.fake.requests.clear()
        with self.assertRaisesRegex(saves.SaveError, "could not be backed up first"):  # its save cannot be kept: nothing replaces it
            saves.put(SERIAL, TEST, TID, saves.backups(TID)[0])
        self.assertEqual(self.sent() + self.asked("shell:rm", "shell:mv"), [])

    def test_an_unfinished_change_of_the_app_or_a_damaged_backup_is_refused(self) -> None:
        rec = saves.backup(SERIAL, TEST)[0]
        (self.save / f"{TID}_device.pend1").write_text("the app's journal", encoding="utf-8")
        with self.assertRaisesRegex(saves.SaveError, "Start the game once"):
            saves.put(SERIAL, TEST, TID, rec["id"])
        (self.save / f"{TID}_device.pend1").unlink()
        (saves.objects() / rec["files"][f"{TID}/save.bin"]["sha256"]).write_bytes(b"broken")
        with self.assertRaisesRegex(saves.SaveError, "damaged"):
            saves.put(SERIAL, TEST, TID, rec["id"])
        for bad in ("../x/y", f"{SERIAL}/nothing", ""):
            with self.assertRaises(saves.SaveError):
                saves.put(SERIAL, TEST, TID, bad)
        self.assertEqual(self.sent(), [])
        self.assertEqual((self.save / TID / "save.bin").read_bytes(), b"first")

    def test_the_question_and_the_times(self) -> None:
        now = at(2026, 12, 4, 15, 0)
        chosen = {"device": "Pixel", "changed": at(2026, 12, 3, 21, 10)}
        self.assertEqual(saves.question("Thor", "Zelda", at(2026, 12, 4, 14, 2), chosen, now),
                         "Replace the Thor's save of Zelda (changed today 14:02) with the Pixel's from yesterday 21:10? The Thor's save stays in the backups.")
        self.assertEqual(saves.question("Thor", "Zelda", None, chosen, now), "Put the Pixel's save of Zelda from yesterday 21:10 on the Thor?")
        self.assertEqual(saves.when(at(2026, 11, 28, 9, 5), now), "28 Nov 09:05")
        self.assertEqual(saves.when(at(2025, 11, 28, 9, 5), now), "28 Nov 2025 09:05")

    def test_the_storage_section_lists_the_backups_without_a_delete(self) -> None:
        import storage

        saves.backup(SERIAL, TEST)
        lines = storage.scan("", core.data_dir(), self.tmp / "builder", self.tmp / "temp")["lines"]
        line = next(x for x in lines if x["kind"] == "saves")
        self.assertEqual((line["deletable"], line["size"]), (False, saves.space()["size"]))
        self.assertNotIn(line, storage.freeable(lines, True))


@unittest.skipUnless(importlib.util.find_spec("PySide6"), "the window needs PySide6")
class SavesWindowTests(Device):
    """backend.saves through the hub's settled signal, the Saves sheet, the restore question and Settings › Saves, without a QML error."""

    @classmethod
    def setUpClass(cls):
        from PySide6.QtCore import qInstallMessageHandler
        from PySide6.QtGui import QGuiApplication

        import builder_app

        cls.messages = []
        qInstallMessageHandler(lambda _kind, _ctx, text: cls.messages.append(text))
        cls.root = Path(tempfile.mkdtemp())
        cls.addClassCleanup(shutil.rmtree, cls.root, True)
        (cls.root / "repo" / "peanuts").mkdir(parents=True)
        patches = [mock.patch.object(core, "CONFIG_PATH", cls.root / "prefs.json"),
                   mock.patch.dict(os.environ, {"ANDROID_ADB_SERVER_PORT": "1", "PEANUTS_BUILDER_DATA": str(cls.root / "data")}),
                   mock.patch.object(builder_app, "run_quiet", side_effect=AssertionError("no tool runs here"))]
        for p in patches:
            p.start()
            cls.addClassCleanup(p.stop)
        cls.qapp = QGuiApplication.instance() or builder_app.make_app(["test"])
        cls.backend = builder_app.Backend(cls.root / "repo")
        cls.engine = builder_app.make_window(cls.backend)

    @classmethod
    def tearDownClass(cls):
        del cls.engine
        cls.backend.close()

    def setUp(self):
        super().setUp()
        hub = self.hub = self.backend.hub
        hub.records = {SERIAL: {"serial": SERIAL, "name": "Thor", "model": "AYN Thor", "maker": "AYN", "app": TEST,
                                "apps": [{"package": TEST, "version": "0.1.11"}], "lastSeen": time.time()}}
        hub.live, hub.extra, hub.shown = {SERIAL: {"state": "device", "serial": SERIAL}}, {}, []
        hub._save()  # devices.json names the device, as after it was plugged in
        self.backend.setPref("backupSaves", "on")
        self.backend.watch.last = {SERIAL: {"games": [{"title_id": TID, "save": {"size": 19, "time": at(2026, 12, 4, 14, 2)}}]}}
        looked = mock.patch.object(self.backend.watch, "lookAgain")
        self.looked = looked.start()
        self.addCleanup(looked.stop)

    def wait(self, done, seconds=20):
        from PySide6.QtCore import QCoreApplication

        end = time.monotonic() + seconds
        while time.monotonic() < end and not done():
            QCoreApplication.processEvents()
            time.sleep(0.01)
        self.assertTrue(done())

    def test_a_device_that_settles_is_backed_up_and_its_save_put_back(self):
        s = self.backend.saves
        self.backend.setPref("backupSaves", "off")
        self.hub.settled.emit(SERIAL, SERIAL, TEST)
        self.wait(lambda: not s.working)
        self.assertEqual((saves.records(TID), self.pulled()), ([], []))  # switched off: nothing is read

        self.backend.setPref("backupSaves", "on")
        self.status({"build": {"running": True}})
        self.hub.settled.emit(SERIAL, SERIAL, TEST)
        self.wait(lambda: SERIAL in s.waiting)  # the app builds: it waits for the next read of the device
        self.status({})
        self.hub.found.emit(SERIAL)
        self.wait(lambda: len(saves.records(TID)) == 1 and not s.working)
        self.assertNotIn(SERIAL, s.waiting)
        self.wait(lambda: s.summary.get("backups") == 1)
        self.assertRegex(s.summary["words"], r"^\d+ KB · 1 backup of 1 game$")

        rows = s.forGame(SERIAL, TID)["rows"]
        self.assertEqual(len(rows), 1)
        self.assertRegex(rows[0]["title"], r"^Today \d\d:\d\d, Thor$")
        self.assertEqual(s.ask(SERIAL, TID, "Zelda", rows[0]["id"]),
                         f"Replace the Thor's save of Zelda (changed {low(saves.when(at(2026, 12, 4, 14, 2)))}) with the Thor's from "
                         f"{low(saves.when(saves.backups(TID)[0]['changed']))}? The Thor's save stays in the backups.")
        later(self.save / TID / "save.bin", b"played on")
        toasts = []
        self.backend.toast.connect(toasts.append)
        self.addCleanup(self.backend.toast.disconnect, toasts.append)
        s.put(SERIAL, TID, rows[0]["id"])
        self.assertEqual(s.busy, "put")
        self.wait(lambda: s.busy == "")
        self.assertEqual(toasts, ["The save is on the Thor"])
        self.assertEqual((self.save / TID / "save.bin").read_bytes(), b"first")
        self.looked.assert_called_once_with(SERIAL)
        self.assertEqual([r["value"].endswith("Kept before a save was put on it") for r in s.forGame(SERIAL, TID)["rows"]], [True, False])

        self.status({"library": [{"title_id": TID, "picked": True}]})
        self.hub.settled.emit(SERIAL, SERIAL, TEST)
        self.wait(lambda: s.forGame(SERIAL, TID)["picked"])

    def test_continue_is_asked_and_nothing_put_without_a_yes(self):
        from PySide6.QtCore import QObject

        import devices

        s = self.backend.saves
        self.hub.records[SERIAL]["inventory"] = {"games": [{"title_id": TID, "name": "Zelda"}]}
        self.hub._save()
        devices.save(devices.devices_file(), [*devices.load(devices.devices_file()), {"serial": PIXEL, "name": "Pixel 8"}])
        thor, pixel = self.played_on_the_pixel()
        window = self.engine.rootObjects()[0]
        sheet = window.findChild(QObject, "continue")
        self.fake.requests.clear()
        self.hub.settled.emit(SERIAL, SERIAL, TEST)
        self.wait(lambda: s.offer.get("title"))
        self.assertRegex(s.offer["title"], r"^Continue Zelda where you left it on the Pixel 8 \(today \d\d:\d\d\)\?$")
        self.wait(lambda: sheet.property("opened"))
        self.assertEqual(self.sent(), [])  # asked, nothing put

        s.carryOn("")  # Not now
        self.wait(lambda: not sheet.property("opened") and not s.working)
        self.wait(lambda: saves.seen(SERIAL)[TID].get("no") == pixel)
        self.hub.settled.emit(SERIAL, SERIAL, TEST)
        self.wait(lambda: not s.working)
        self.assertEqual((s.offer, self.sent()), ({}, []))  # turned down: not asked again
        self.assertEqual((self.save / TID / "save.bin").read_bytes(), b"first")

        self.backend.setPref("continueSaves", "off")
        saves.see(SERIAL, TID, no="")
        self.hub.settled.emit(SERIAL, SERIAL, TEST)
        self.wait(lambda: not s.working)
        self.assertEqual(s.offer, {})  # switched off

        self.backend.setPref("continueSaves", "on")
        self.hub.settled.emit(SERIAL, SERIAL, TEST)
        self.wait(lambda: s.offer.get("theirs") == pixel and not s.working)
        s.carryOn(pixel)  # the yes
        self.wait(lambda: s.busy == "")
        self.assertEqual((self.save / TID / "save.bin").read_bytes(), b"played on the Pixel")
        self.assertEqual(saves.seen(SERIAL)[TID]["id"], pixel)
        self.wait(lambda: not sheet.property("opened"))

    def test_the_sheets_and_settings_draw_without_an_error(self):
        from PySide6.QtCore import Q_ARG, QMetaObject, QObject

        saves.backup(SERIAL, TEST)
        self.backend.saves.count()
        self.hub.setFindings(SERIAL, {"lines": [], "games": [{"title_id": TID, "name": "Zelda", "state": "ready", "line": "Ready", "action": ""}]})
        window = self.engine.rootObjects()[0]
        window.setProperty("page", "devices")
        page = window.findChild(QObject, "devices")
        for theme in ("Light", "Dark"):
            self.backend.setPref("theme", theme)
            for width in (1400, 900):
                window.setProperty("width", width)
                page.setProperty("picked", SERIAL)
                window.grabWindow()
                sheet, ask = page.findChild(QObject, "saves"), page.findChild(QObject, "restore")
                QMetaObject.invokeMethod(sheet, "ask", Q_ARG("QVariant", {"title_id": TID, "name": "Zelda"}))
                self.assertEqual(len(sheet.property("found")["rows"]), 1)
                sheet.setProperty("chosen", sheet.property("found")["rows"][0]["id"])
                window.grabWindow()
                QMetaObject.invokeMethod(ask, "ask")
                self.assertTrue(ask.property("words").startswith("Replace the Thor's save of Zelda (changed "))
                window.grabWindow()
                ask.close()
                sheet.close()
                page.setProperty("picked", "")
        window.setProperty("page", "settings")
        window.grabWindow()
        window.setProperty("page", "tools")
        window.grabWindow()
        window.setProperty("page", "build")
        self.assertEqual([m for m in self.messages if ".qml" in m], [])


if __name__ == "__main__":
    unittest.main()
