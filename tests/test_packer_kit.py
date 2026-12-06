# Developed by @davdxpx
import importlib.util
import re
import tempfile
import unittest
import zipfile
from pathlib import Path

spec = importlib.util.spec_from_file_location("packer_kit", Path(__file__).resolve().parents[1] / ".github" / "scripts" / "packer_kit.py")
packer_kit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(packer_kit)


class PackerKitTests(unittest.TestCase):
    def test_the_kit_has_the_packer_without_the_window_or_the_tables(self) -> None:
        bundle = Path(tempfile.mkdtemp())
        for rel in ("env/python.exe", "env/Lib/site-packages/numpy/core.py", "env/Lib/site-packages/PySide6/QtCore.pyd",
                    "env/Lib/site-packages/shiboken6/x.pyd", "env/Lib/site-packages/PySide6_Essentials-6.12.1.dist-info/LICENSE",
                    "gui/builder_app.py", "tools/nximport_cli.exe", "upstream/scripts/peanuts_build.py",
                    "upstream/dm/games/0100000011D90000/game.tsv", "upstream/dm/games/0100000011D90000/patches.py",
                    "upstream/dm/games/0100000011D90000/shader_map.tsv", "upstream/dm/games/0100000011D90000/sub/game.tsv",
                    # the packer's own code beside the games, which pack_android.py imports, and a helper it may add later
                    "upstream/dm/games/game.py", "upstream/dm/games/profile_guess.py", "upstream/dm/games/settings.py",
                    "upstream/dm/games/settings.tsv", "upstream/dm/games/new_helper.py"):
            (bundle / rel).parent.mkdir(parents=True, exist_ok=True)
            (bundle / rel).write_bytes(b"x")
        out = bundle.parent / (bundle.name + ".zip")
        packer_kit.make(bundle, out)
        with zipfile.ZipFile(out) as z:
            self.assertEqual(sorted(z.namelist()), ["env/Lib/site-packages/numpy/core.py", "env/python.exe", "tools/nximport_cli.exe",
                                                    "upstream/dm/games/0100000011D90000/game.tsv", "upstream/dm/games/0100000011D90000/patches.py",
                                                    "upstream/dm/games/game.py", "upstream/dm/games/new_helper.py",
                                                    "upstream/dm/games/profile_guess.py", "upstream/dm/games/settings.py",
                                                    "upstream/dm/games/settings.tsv", "upstream/scripts/peanuts_build.py"])

    def test_an_entry_is_added_and_none_removed(self) -> None:
        kit = Path(tempfile.mkdtemp()) / "packer-663e598b.zip"
        kit.write_bytes(b"kit")
        old = [{"format": 1, "peanuts": "0.1.11", "upstream": "11111111", "name": "packer-11111111.zip", "size": 1, "sha256": "0" * 64}]
        new = packer_kit.add(old, kit, "0.1.12", "663e598b")
        self.assertEqual(new[0], old[0])
        self.assertEqual(new[1]["peanuts"], "0.1.12")
        self.assertEqual((new[1]["size"], new[1]["format"]), (3, packer_kit.FORMAT))
        with self.assertRaises(SystemExit):
            packer_kit.add(new, kit, "0.1.12", "663e598b")

    def test_the_format_is_the_one_the_builder_drives(self) -> None:
        lib = (Path(__file__).resolve().parents[1] / "crates" / "kits" / "src" / "lib.rs").read_text(encoding="utf-8")
        self.assertEqual(int(re.search(r"PACKER_FORMAT: u32 = (\d+);", lib)[1]), packer_kit.FORMAT)


if __name__ == "__main__":
    unittest.main()
