# Developed by @davdxpx
"""Writes the fixtures of pnb-devices' tests with the Python builder's own code, so the Rust side reads and writes what 1.2 does.

Run from the repository root: python crates/pnb-devices/tests/fixtures/make_fixtures.py
copies.json is written by gui/transfers.py itself, and copies.after.json is what its forget() leaves. runs.json is written as
gui/reports.py's write_runs writes it (json.dumps with indent 2, non-ASCII as it is); reports.py needs PySide6 to load, so the call is
repeated here. The devices and the saves of 1.2 are pnb-core's fixtures.
"""
import json
import os
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
DATA = HERE / "data"
os.environ["PEANUTS_BUILDER_DATA"] = str(DATA)
sys.path.insert(0, str(ROOT / "gui"))

import transfers  # noqa: E402

SERIAL = "7f4b4626"
ZELDA, KART = "0100F2C0115B6000", "0100152000022000"
FUTURE = {"from": "a newer builder", "ü": "ö"}

shutil.rmtree(DATA, ignore_errors=True)
pack = "/storage/emulated/0/Peanut Roms/Zelda ü/0100F2C0115B6000-work/android-pack"
transfers._write_records(SERIAL, {
    "games": {
        ZELDA: {"files": {f"{pack}/pack.tsv": {"size": 120, "time": 1764870000, "sha256": "a" * 64},
                          f"{pack}/shaders/0.bin": {"size": 100000, "time": 1764870001, "sha256": "b" * 64}},
                "copied": "2026-12-04T21:00:00", "future": FUTURE},
        KART: {"files": {"/sdcard/Peanut Roms/Kart.nup": {"size": 300000, "time": 1764870002, "sha256": "c" * 64}}, "copied": "2026-12-04T21:05:00"},
    },
    "speed": 31457280,
    "future": FUTURE,
})
folder = transfers.records_file(SERIAL).parent
shutil.copy(folder / "copies.json", HERE / "copies.json")
transfers.forget(SERIAL, KART)
shutil.copy(folder / "copies.json", HERE / "copies.after.json")

runs = {
    f"{ZELDA}-20261204-234004": {"title_id": ZELDA, "name": "Zelda: Tränen", "ended_as": "native", "ended": 1764888124,
                                 "app": {"version": "0.1.12", "commit": "719d4f7b6ffd"}, "version": 65536, "pack": pack,
                                 "folders": ["/storage/emulated/0/Peanut Roms/Zelda ü"], "gathered": True},
    f"{KART}-20261205-101500": {"title_id": KART, "name": "Kart", "ended_as": "stopped", "ended": 1764926100,
                                "app": {"version": "0.1.12", "commit": ""}, "version": None, "pack": "", "folders": []},
}
(HERE / "runs.json").write_text(json.dumps(runs, indent=2, ensure_ascii=False), encoding="utf-8")
shutil.rmtree(DATA, ignore_errors=True)
# Python's text mode writes CRLF on Windows; the repository keeps LF, and the Rust side writes LF (both read the same)
for name in ("copies.json", "copies.after.json", "runs.json"):
    (HERE / name).write_bytes((HERE / name).read_bytes().replace(b"\r\n", b"\n"))
