# Developed by @davdxpx
import importlib.util
import json
import os
import re
import stat
import subprocess
import sys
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
                    "env/lib/python3.12/site-packages/PySide6/QtCore.so",
                    "env/lib/python3.12/site-packages/shiboken6/libshiboken.so",
                    "gui/builder_app.py", "tools/nximport_cli.exe", "upstream/scripts/peanuts_build.py",
                    "upstream/dm/games/game.py", "upstream/dm/games/settings.tsv",
                    "upstream/dm/games/0100000011D90000/game.tsv", "upstream/dm/games/0100000011D90000/patches.py",
                    "upstream/dm/games/0100000011D90000/shader_map.tsv", "upstream/dm/games/0100000011D90000/sub/game.tsv",
                    "upstream/dm/games/0100000011D90000/pc_build.tsv"):
            (bundle / rel).parent.mkdir(parents=True, exist_ok=True)
            (bundle / rel).write_bytes(b"x")
        out = bundle.parent / (bundle.name + ".zip")
        packer_kit.make(bundle, out)
        with zipfile.ZipFile(out) as z:
            # the packer's modules beside the game folders stay: pack_android.py imports dm/games/game.py
            self.assertEqual(sorted(z.namelist()), ["env/Lib/site-packages/numpy/core.py", "env/python.exe", "tools/nximport_cli.exe",
                                                    "upstream/dm/games/0100000011D90000/game.tsv", "upstream/dm/games/0100000011D90000/patches.py",
                                                    "upstream/dm/games/0100000011D90000/pc_build.tsv", "upstream/dm/games/game.py", "upstream/dm/games/settings.tsv",
                                                    "upstream/scripts/peanuts_build.py"])

    def test_the_kit_keeps_the_same_game_files_in_the_new_layout(self) -> None:
        bundle = Path(tempfile.mkdtemp())
        for rel in ("env/python.exe", "tools/nximport_cli.exe", "upstream/scripts/peanuts_build.py",
                    "upstream/packer/dmsh_chain.py", "upstream/engine/gfx/nvn/dmsh_chain_vk.h",
                    "upstream/games/game.py", "upstream/games/profile_guess.py",
                    "upstream/games/0100000011D90000/game.tsv", "upstream/games/0100000011D90000/patches.py",
                    "upstream/games/0100000011D90000/shader_map.tsv", "upstream/games/0100000011D90000/sub/game.tsv",
                    "upstream/games/0100000011D90000/pc_build.tsv"):
            (bundle / rel).parent.mkdir(parents=True, exist_ok=True)
            (bundle / rel).write_bytes(b"x")
        out = bundle.parent / (bundle.name + ".zip")
        packer_kit.make(bundle, out)
        with zipfile.ZipFile(out) as z:
            self.assertEqual(sorted(z.namelist()), ["env/python.exe", "tools/nximport_cli.exe",
                                                    "upstream/engine/gfx/nvn/dmsh_chain_vk.h",
                                                    "upstream/games/0100000011D90000/game.tsv", "upstream/games/0100000011D90000/patches.py",
                                                    "upstream/games/0100000011D90000/pc_build.tsv", "upstream/games/game.py",
                                                    "upstream/games/profile_guess.py", "upstream/packer/dmsh_chain.py",
                                                    "upstream/scripts/peanuts_build.py"])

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

    def test_each_listing_takes_only_its_own_systems_kits(self) -> None:
        folder = Path(tempfile.mkdtemp())
        windows, linux = folder / "packer-663e598b.zip", folder / "packer-663e598b-linux-x86_64.zip"
        for kit in (windows, linux):
            kit.write_bytes(b"kit")
        self.assertEqual(packer_kit.add([], linux, "0.1.12", "663e598b", "packers-linux-x86_64.json")[0]["name"], linux.name)
        self.assertEqual(packer_kit.add([], windows, "0.1.12", "663e598b", "packers.json")[0]["name"], windows.name)
        # packers.json, which 1.3.0 reads, never gets a Linux kit; the Linux listing never a Windows one
        for listing, kit in (("packers.json", linux), ("packers-linux-x86_64.json", windows), ("packers-other.json", windows)):
            with self.assertRaises(SystemExit, msg=f"{kit.name} in {listing}"):
                packer_kit.add([], kit, "0.1.12", "663e598b", listing)

    def test_the_command_line_names_the_listing_by_its_file(self) -> None:
        folder = Path(tempfile.mkdtemp())
        linux = folder / "packer-663e598b-linux-x86_64.zip"
        linux.write_bytes(b"kit")
        script = Path(packer_kit.__file__)
        bad = subprocess.run([sys.executable, str(script), "add", str(folder / "packers.json"), str(linux), "0.1.12", "663e598b"],
                             capture_output=True, text=True)
        self.assertNotEqual(bad.returncode, 0)
        self.assertFalse((folder / "packers.json").exists())
        listing = folder / "packers-linux-x86_64.json"
        subprocess.run([sys.executable, str(script), "add", str(listing), str(linux), "0.1.12", "663e598b"], check=True)
        self.assertEqual([e["name"] for e in json.loads(listing.read_text(encoding="utf-8"))], [linux.name])

    @unittest.skipIf(os.name == "nt", "the Linux environment's links and modes")
    def test_links_and_modes_stay(self) -> None:
        bundle = Path(tempfile.mkdtemp())
        (bundle / "env/bin").mkdir(parents=True)
        (bundle / "env/lib/dotnet").mkdir(parents=True)
        (bundle / "env/bin/python3.14").write_bytes(b"ELF")
        (bundle / "env/bin/python3.14").chmod(0o755)
        (bundle / "env/lib/dotnet/dotnet").write_bytes(b"ELF")
        os.symlink("python3.14", bundle / "env/bin/python3")
        os.symlink("../lib/dotnet/dotnet", bundle / "env/bin/dotnet")
        os.symlink("../lib", bundle / "env/bin/libs")  # a folder: kept as a link, not followed
        os.symlink(bundle / "env/lib/dotnet/dotnet", bundle / "env/bin/dotnet-abs")  # absolute, inside: kept, made relative
        out = bundle.parent / (bundle.name + ".zip")
        self.assertEqual(packer_kit.make(bundle, out), 6)
        with zipfile.ZipFile(out) as z:
            infos = {i.filename: i for i in z.infolist()}
            self.assertEqual(sorted(infos), ["env/bin/dotnet", "env/bin/dotnet-abs", "env/bin/libs", "env/bin/python3", "env/bin/python3.14",
                                             "env/lib/dotnet/dotnet"])
            link = lambda n: stat.S_ISLNK(infos[n].external_attr >> 16)
            self.assertTrue(all(link(n) for n in ("env/bin/python3", "env/bin/dotnet", "env/bin/libs", "env/bin/dotnet-abs")))
            self.assertEqual(z.read("env/bin/python3"), b"python3.14")
            self.assertEqual(z.read("env/bin/dotnet"), b"../lib/dotnet/dotnet")
            self.assertEqual(z.read("env/bin/dotnet-abs"), b"../lib/dotnet/dotnet")
            self.assertEqual((infos["env/bin/python3.14"].external_attr >> 16) & 0o777, 0o755)

    @unittest.skipIf(os.name == "nt", "the Linux environment's links")
    def test_a_broken_link_or_one_out_of_the_bundle_stops_the_kit(self) -> None:
        outside = Path(tempfile.mkdtemp()) / "libc.so"
        outside.write_bytes(b"libc")
        # a broken link, an absolute one out of the bundle, and a relative one that climbs out of it
        for name, target in (("broken", "nowhere.so"), ("out", str(outside)), ("up", "../../../outside.so")):
            bundle = Path(tempfile.mkdtemp())
            (bundle / "env/lib").mkdir(parents=True)
            (bundle.parent / "outside.so").write_bytes(b"x")
            os.symlink(target, bundle / "env/lib/libx.so")
            with self.assertRaises(SystemExit, msg=name) as e:
                packer_kit.make(bundle, bundle.parent / (bundle.name + ".zip"))
            self.assertIn(str(bundle / "env/lib/libx.so"), str(e.exception.code))

    def test_the_format_is_the_one_the_builder_drives(self) -> None:
        lib = (Path(__file__).resolve().parents[1] / "crates" / "kits" / "src" / "lib.rs").read_text(encoding="utf-8")
        self.assertEqual(int(re.search(r"PACKER_FORMAT: u32 = (\d+);", lib)[1]), packer_kit.FORMAT)


if __name__ == "__main__":
    unittest.main()
