# Developed by @davdxpx
import importlib.util
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
os.environ.setdefault("QT_QUICK_BACKEND", "software")
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "gui"))
import peanuts_gui_win as core

ONE, TWO = "0100000000010000", "0100000000020000"
UPDATE = ONE[:-3] + "800"


class WordsTests(unittest.TestCase):
    """The update a profile wants, and what is in a game, in words."""

    def test_the_update_title_id(self):
        self.assertEqual(core.update_title(ONE), "0100000000010800")
        self.assertEqual(core.update_title("short"), "")

    def test_the_wanted_update(self):
        got = core.wanted_update({131072: "1.2.0", 65536: "1.1.0"}, ONE, 0)
        self.assertEqual(got["wanted"], {"version": 131072, "label": "1.2.0", "title": UPDATE})
        self.assertEqual(got["needs"], "Needs update 1.2.0 (v131072).")
        self.assertEqual(core.wanted_update({131072: "1.2.0"}, ONE, 196608)["needs"],
                         "Needs update 1.2.0 (v131072). The files have a newer one, v196608.")
        only_base = core.wanted_update({0: "1.0.0"}, ONE, 65536)
        self.assertEqual((only_base["wanted"], only_base["needs"]),
                         ({}, "Only the base game 1.0.0 is supported. Remove the update from the game's files."))

    def test_what_is_in_a_game(self):
        t = lambda f, kind, title, v=0: {"file": f, "app": ONE, "kind": kind, "title": title, "version": v}  # noqa: E731
        parts, line = core.game_parts(
            [t("d.nsp", "dlc", ONE[:-4] + "1001"), t("d.nsp", "dlc", ONE[:-4] + "1002"), t("u.nsp", "update", UPDATE, 131072),
             t("b.nsp", "base", ONE)], ONE, {131072: "1.2.0"})
        self.assertEqual(line, "Base v0 · Update 1.2.0 · 2 DLC")
        self.assertEqual([(p["name"], p["words"], p["base"]) for p in parts],
                         [("b.nsp", "Base v0", True), ("u.nsp", "Update 1.2.0", False), ("d.nsp", "2 DLC", False)])


@unittest.skipUnless(importlib.util.find_spec("PySide6"), "the window needs PySide6")
class AddUpdateTests(unittest.TestCase):
    """Add update or DLC on the Build page, with a stand-in probe: what joins, what is refused, the update found by itself."""

    probed: list[list[str]] = []

    @classmethod
    def setUpClass(cls):
        from PySide6.QtCore import qInstallMessageHandler
        from PySide6.QtGui import QGuiApplication

        import builder_app

        cls.ba = builder_app
        cls.messages = []
        qInstallMessageHandler(lambda _kind, _ctx, text: cls.messages.append(text))
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.repo = Path(cls.tmp.name)
        for app, name in ((ONE, "First Game"), (TWO, "Second Game")):
            game = cls.repo / "dm" / "games" / app
            game.mkdir(parents=True)
            (game / "game.tsv").write_text(f"name\t{name}\nbuild\tv131072\t1.2.0\tmain=00\n", encoding="utf-8")
        script = cls.repo / "peanuts" / "scripts" / "peanuts_build.py"
        script.parent.mkdir(parents=True)
        script.write_text("PC_DECODE = {}\ndef check_device_steps(app): pass\nif __name__ != '__main__': raise ImportError\n", encoding="utf-8")
        cls.keys = cls.repo / "prod.keys"
        cls.keys.write_text("x", encoding="utf-8")
        patches = [
            mock.patch.object(core, "CONFIG_PATH", cls.repo / "prefs.json"),
            mock.patch.dict(os.environ, {"ANDROID_ADB_SERVER_PORT": "1", "PEANUTS_BUILDER_DATA": str(cls.repo / "data")}),
            mock.patch.object(builder_app, "run_quiet", side_effect=cls.fake_tool),
            mock.patch.object(core, "importer_path", return_value=cls.repo / "nximport_cli.exe"),
        ]
        for p in patches:
            p.start()
            cls.addClassCleanup(p.stop)
        cls.app = QGuiApplication.instance() or builder_app.make_app(["test"])
        cls.backend = builder_app.Backend(cls.repo)
        cls.backend.setPref("keys", str(cls.keys))
        cls.engine = builder_app.make_window(cls.backend)

    @classmethod
    def tearDownClass(cls):
        del cls.engine  # before the backend its bindings read
        cls.backend.close()

    @classmethod
    def fake_tool(cls, cmd, **_kw):
        """The importer's probe: a file named Second is the other game's base, one named update or with the update's title ID is
        First Game's 1.2.0, one named dlc its DLC, any other its base. No pictures, nothing else runs."""
        if "icon" in cmd:
            return subprocess.CompletedProcess(cmd, 1, "", "")
        if "probe" not in cmd:
            raise AssertionError("no tool runs here")
        files = cmd[cmd.index("probe") + 1:]
        cls.probed.append(files)
        out = []
        for f in files:
            name = Path(f).name
            if "Second" in name:
                app, title, kind, version, game = TWO, TWO, "base", 0, "Second Game"
            elif "update" in name or UPDATE in name:
                app, title, kind, version, game = ONE, UPDATE, "update", 131072, "First Game"
            elif "dlc" in name:
                app, title, kind, version, game = ONE, ONE[:-4] + "1001", "dlc", 0, "First Game"
            else:
                app, title, kind, version, game = ONE, ONE, "base", 0, "First Game"
            out += [f"{f}  (1 title, 0.01s)", f'  title {title}  app {app}  kind {kind}  version {version}  name "{game}"  publisher "Maker"']
        return subprocess.CompletedProcess(cmd, 0, "\n".join(out) + "\n", "")

    def setUp(self):
        self.backend.clearGame()
        self.backend._watched._files = {}
        q = self.backend.upNext
        for e in list(q.entries.rows):
            q.entries.take(e["id"])
        q._changed()
        self.probed.clear()

    def wait(self, done, seconds=20):
        from PySide6.QtCore import QCoreApplication

        end = time.monotonic() + seconds
        while time.monotonic() < end and not done():
            QCoreApplication.processEvents()
            time.sleep(0.01)
        self.assertTrue(done())

    def settle(self, seconds=0.6):
        """Lets a search that may run come back."""
        from PySide6.QtCore import QCoreApplication

        end = time.monotonic() + seconds
        while time.monotonic() < end:
            QCoreApplication.processEvents()
            time.sleep(0.01)

    def file(self, folder, name):
        path = self.repo / folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"NSP")
        return path

    def urls(self, *paths):
        from PySide6.QtCore import QUrl

        return [QUrl.fromLocalFile(str(p)) for p in paths]

    def drop(self, *paths):
        self.backend.addFiles(self.urls(*paths))
        self.wait(lambda: self.backend.state != "reading")

    def pick(self, *paths):
        self.backend.addMore(self.urls(*paths))
        self.wait(lambda: self.backend.state != "reading" and not self.backend.more.get("checking"))

    def verdict(self):
        from PySide6.QtCore import QObject
        from PySide6.QtQml import QQmlExpression

        window = self.engine.rootObjects()[0]
        page = window.findChild(QObject, "build")
        expression = QQmlExpression(self.engine.rootContext(), page, "verdict()")
        got = expression.evaluate()
        got = got[0] if isinstance(got, tuple) else got
        return list(got.toVariant() if hasattr(got, "toVariant") else got)

    def test_joining_an_update_makes_the_version_supported(self):
        self.drop(self.file("join", "First Game.nsp"))
        game = self.backend.game
        self.assertEqual((self.backend.state, game["support"], game["contents"]), ("ready", "version", "Base v0"))
        self.assertEqual(game["wanted"], {"version": 131072, "label": "1.2.0", "title": UPDATE})
        self.assertEqual(self.verdict(), ["This version is not supported yet", "Needs update 1.2.0 (v131072). Add it with Add update or DLC."])
        self.pick(self.file("elsewhere", "First Game update.nsp"))
        game = self.backend.game
        self.assertEqual((self.backend.state, game["support"], game["contents"]), ("ready", "ready", "Base v0 · Update 1.2.0"))
        self.assertEqual(len(self.backend._inputs), 2)
        self.assertEqual(self.verdict()[0], "Ready to build")

    def test_a_file_of_another_game_is_refused(self):
        base = self.file("refuse", "First Game.nsp")
        self.drop(base)
        self.pick(self.file("refuse", "Second Game.nsp"), self.file("refuse", "First Game copy.nsp"))
        self.assertEqual(self.backend.state, "ready")
        self.assertEqual(self.backend._inputs, [str(base)])
        self.assertEqual(self.backend.more["refused"], [
            "Second Game.nsp belongs to Second Game, not to First Game.",
            "First Game copy.nsp is the base game, not an update or DLC of First Game.",
        ])
        self.pick(self.file("refuse", "Second Game.nsp"), self.file("refuse", "First Game dlc.nsp"))  # the good one joins, the other is named
        self.assertEqual(self.backend.game["contents"], "Base v0 · 1 DLC")
        self.assertEqual(self.backend.more["refused"], ["Second Game.nsp belongs to Second Game, not to First Game."])

    def test_the_update_next_to_the_base_is_found_by_its_name(self):
        base = self.file("next", f"First Game [{ONE}][v0].nsp")
        near = self.file("next", f"First Game [{UPDATE}][v131072].nsp")
        self.file("next", "Unrelated Game.nsp")
        self.file("next", "notes.txt")
        self.drop(base)
        self.wait(lambda: self.backend.more.get("found"))
        found = self.backend.more["found"]
        self.assertEqual((found["file"], found["label"], found["where"]), (str(near), "1.2.0", "next to it"))
        self.assertEqual(self.probed, [[str(base)], [str(near)]])  # the base when it was chosen, then only the candidate
        self.backend.addFound()
        self.wait(lambda: self.backend.state == "ready" and self.backend.game.get("support") == "ready")
        self.assertEqual(self.backend.game["contents"], "Base v0 · Update 1.2.0")

    def test_the_card_grows_with_the_found_line(self):
        from PySide6.QtCore import QObject

        window = self.engine.rootObjects()[0]
        for width in (900, 1400):
            window.setProperty("width", width)
            self.drop(self.file(f"grow{width}", "First Game.nsp"))
            hero, words = window.findChild(QObject, "hero"), window.findChild(QObject, "heroWords")
            before = hero.property("height")
            self.backend._set("more", {"found": {"file": "x", "name": "First Game [0100000000010800][v131072] with a long name.nsp",
                                                 "label": "1.2.0", "where": "next to it"}})
            window.grabWindow()
            self.assertGreaterEqual(words.property("y"), 0)  # the title stays inside the card
            pad = hero.property("pad")
            self.assertGreaterEqual(hero.property("height"), words.property("implicitHeight") + 2 * pad)
            self.assertGreater(hero.property("height"), before)

    def test_the_update_in_a_watched_folder_is_found(self):
        base = self.file("watched-base", "First Game.nsp")
        far = self.file("downloads", "patch 1.2.0 update.nsp")
        other = self.file("downloads", "Second Game.nsp")
        self.backend._watched._files = {
            str(far): {"size": 3, "mtime": 0, "app": ONE, "title": UPDATE, "kind": "update", "version": 131072, "name": "First Game"},
            str(other): {"size": 3, "mtime": 0, "app": TWO, "title": TWO, "kind": "base", "version": 0, "name": "Second Game"},
        }
        self.drop(base)
        self.wait(lambda: self.backend.more.get("found"))
        self.assertEqual((self.backend.more["found"]["file"], self.backend.more["found"]["where"]), (str(far), "in a watched folder"))
        self.assertEqual(self.probed, [[str(base)], [str(far)]])

    def test_nothing_joins_and_nothing_is_read_without_a_candidate(self):
        self.drop(self.file("alone", "First Game.nsp"))
        self.file("alone", "Unrelated Game.nsp")
        self.settle()
        self.assertEqual(self.backend.more.get("found"), None)
        self.assertEqual(len(self.probed), 1)
        self.assertEqual(len(self.backend._inputs), 1)

    def test_removing_a_file_reads_the_game_again(self):
        base, update, dlc = (self.file("remove", n) for n in ("First Game.nsp", "First Game update.nsp", "First Game dlc.nsp"))
        self.drop(base, update, dlc)
        game = self.backend.game
        self.assertEqual((game["support"], game["contents"]), ("ready", "Base v0 · Update 1.2.0 · 1 DLC"))
        self.assertEqual([p["words"] for p in game["parts"]], ["Base v0", "Update 1.2.0", "DLC"])
        before = len(self.probed)
        self.backend.removeFile(str(update))
        self.assertEqual(self.backend.state, "reading")
        self.wait(lambda: self.backend.state == "ready")
        game = self.backend.game
        self.assertEqual((game["support"], game["contents"], len(game["parts"])), ("version", "Base v0 · 1 DLC", 2))
        self.assertEqual(self.probed[before], [str(base), str(dlc)])

    def test_a_queue_entry_stuck_on_its_version_gets_add_update_or_dlc(self):
        wanted = []
        self.backend.moreWanted.connect(lambda: wanted.append(1))
        self.drop(self.file("queue", "First Game.nsp"), self.file("queue", "Second Game.nsp"))  # two games: two entries
        q = self.backend.upNext
        rows = {e["name"]: e for e in q.entries.rows}
        self.assertEqual(rows["First Game"]["reason"], "This version is not supported yet")
        q.addTo(rows["First Game"]["id"])
        self.assertEqual((self.backend.state, self.backend.game["name"], len(wanted)), ("ready", "First Game", 1))
        self.assertEqual([e["name"] for e in q.entries.rows], ["Second Game"])
        self.pick(self.file("queue", "First Game update.nsp"))
        self.assertEqual(self.backend.game["support"], "ready")

    def test_every_state_of_it_draws_without_an_error(self):
        from PySide6.QtCore import QObject

        window = self.engine.rootObjects()[0]
        self.drop(self.file("draw", "First Game.nsp"), self.file("draw", "First Game dlc.nsp"))
        page = window.findChild(QObject, "build")
        for theme in ("Light", "Dark"):
            self.backend.setPref("theme", theme)
            self.backend._set("more", {"refused": ["Second Game.nsp belongs to Second Game, not to First Game."],
                                       "found": {"file": "x", "name": "First Game update.nsp", "label": "1.2.0", "where": "next to it"}})
            for opened in (False, True):
                for child in page.findChildren(QObject):
                    if child.property("open") is not None and child.metaObject().className().startswith("Card"):
                        child.setProperty("open", opened)
                window.grabWindow()
        self.assertEqual([m for m in self.messages if ".qml" in m], [])


if __name__ == "__main__":
    unittest.main()
