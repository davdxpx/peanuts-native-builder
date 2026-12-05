# Developed by @davdxpx
"""Writes the fixtures of pnb-core's tests with the Python builder's own code, so the Rust side reads what 1.2 really writes.

Run from the repository root, with PySide6 installed: python crates/pnb-core/tests/fixtures/make_fixtures.py
Every record carries a field the builder does not know ("future"): the Rust side must keep it.
"""
import os
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
DATA = HERE / "data"
os.environ["PEANUTS_BUILDER_DATA"] = str(DATA)
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
sys.path.insert(0, str(ROOT / "gui"))

import peanuts_gui_win as core  # noqa: E402
import builder_app  # noqa: E402,F401  library needs it loaded first
import build_queue  # noqa: E402
import devices  # noqa: E402
import library  # noqa: E402
import saves  # noqa: E402
import watched  # noqa: E402

APP = "0100000000010000"
FUTURE = {"from": "a newer builder", "list": [1, 2.5, None, True], "ü": "ö"}

shutil.rmtree(DATA, ignore_errors=True)
core.CONFIG_PATH = HERE / "home" / ".peanuts_builder_win.json"
core.CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
core.save_prefs({**builder_app.PREFS, "theme": "Dark", "output": "D:\\Packs", "jobs": "4", "future": FUTURE})

library.save(library.library_file(), [
    {"app": APP, "name": "Süper Game ™", "version": "1.2.0", "kind": "files", "inputs": ["D:\\Games\\game.nsp", "D:\\Games\\update.nsp"],
     "pack": f"D:\\Packs\\{APP}-work\\android-pack", "game": f"D:\\Packs\\{APP}.nup", "options": {"anyVersion": False, "jobs": 4},
     "took": 812.5, "finished": "2026-11-30T21:04:11", "builder": "1.2.1", "peanuts": "0.1.12", "dlc": 2,
     "id": "5f0c6a1e2b7d4c3a9e8f1a2b3c4d5e6f", "profile": "ab12cd34", "size": None, "stamp": None, "future": FUTURE},
    {"app": "0100F2C0115B6000", "name": "Second", "version": "v131072", "kind": "dump", "inputs": [], "pack": "E:\\x\\android-pack",
     "game": "", "options": {}, "took": None, "finished": "", "builder": "1.0.0", "peanuts": "0.1.11", "dlc": 0,
     "id": "0a", "profile": "", "size": 123456789012, "stamp": [1733000000.25, 17]},
])

devices.save(devices.devices_file(), [
    {"serial": "R5CT1234ABC", "name": "Galaxy S23", "firstSeen": 1733000000.5, "model": "SM S911B", "maker": "samsung", "android": "14",
     "gpu": "Adreno (TM) 740", "apps": [{"package": "dev.peanuts.native", "version": "0.1.12"}], "free": 51234567890, "whole": 256000000000,
     "app": "dev.peanuts.native", "appVersion": "0.1.12", "lastSeen": 1733400000.0, "inventory": None, "link": "cable", "future": FUTURE},
    {"serial": "192.168.1.20:5555", "name": "Handheld", "firstSeen": 1733000001, "apps": [], "app": "", "inventory": {"read": "x", "games": []}},
])

build_queue.write_json(core.data_dir() / "queue.json", [
    {"kind": "build", "id": "20261130-210411-a1b2c3", "name": "Süper Game ™", "version": "1.2.0", "state": "waiting", "reason": "",
     "note": "", "picture": "", "inputs": ["D:\\Games\\game.nsp"], "options": {"anyVersion": True}, "game": {"app": APP, "titles": []},
     "future": FUTURE},
    {"id": "20261130-210412-d4e5f6", "inputs": [], "game": {}, "options": {}},  # 1.0 wrote builds without a kind
    {"kind": "copy", "id": "20261130-210413-0718aa", "serial": "R5CT1234ABC", "package": "dev.peanuts.native", "state": "waiting",
     "app": APP, "future": FUTURE},
])

watched_files = {
    "D:\\Downloads\\game [v131072].nsp": {"size": 734003200, "mtime": 1733300000.123456, "app": APP, "title": "0100000000010800",
                                         "kind": "update", "version": 131072, "name": "Süper Game ™", "dismissed": False, "future": FUTURE},
    "D:\\Downloads\\broken.xci": {"size": 1, "mtime": 1733300001.0, "app": "", "title": "", "kind": "", "version": 0, "name": ""},
}
build_queue.write_json(watched.watched_file(), {"folders": ["D:\\Downloads", "E:\\Spiele"], "files": watched_files, "future": FUTURE})

saves.see("R5CT1234ABC", APP.lower(), ident="R5CT1234ABC/1733400000")
saves.see("R5CT1234ABC", APP, no="192.168.1.20_5555/1733300000")
saves.see("192.168.1.20:5555", "0100F2C0115B6000", ident="192.168.1.20_5555/1733300000")
record = {"title_id": APP, "serial": "R5CT1234ABC", "package": "dev.peanuts.native", "made": 1733400000.75, "changed": 1733399000,
          "why": "", "files": {f"{APP}/save.bin": {"sha256": "ab" * 32, "size": 4096, "time": 1733399000},
                               f"{APP}_device/Ö.dat": {"sha256": "cd" * 32, "size": 0, "time": 1733390000}}, "future": FUTURE}
saves._write(saves.store() / APP / "R5CT1234ABC" / "1733400000.json", record)
print("fixtures written to", HERE)
