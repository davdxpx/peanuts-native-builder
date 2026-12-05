# Developed by @davdxpx
import importlib.util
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
                    "upstream/dm/games/0100000011D90000/shader_map.tsv", "upstream/dm/games/0100000011D90000/sub/game.tsv"):
            (bundle / rel).parent.mkdir(parents=True, exist_ok=True)
            (bundle / rel).write_bytes(b"x")
        out = bundle.parent / (bundle.name + ".zip")
        packer_kit.make(bundle, out)
        with zipfile.ZipFile(out) as z:
            self.assertEqual(sorted(z.namelist()), ["env/Lib/site-packages/numpy/core.py", "env/python.exe", "tools/nximport_cli.exe",
                                                    "upstream/dm/games/0100000011D90000/game.tsv", "upstream/dm/games/0100000011D90000/patches.py",
                                                    "upstream/scripts/peanuts_build.py"])


if __name__ == "__main__":
    unittest.main()
