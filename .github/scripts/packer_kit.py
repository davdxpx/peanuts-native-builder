# Developed by @davdxpx
"""Makes the packer kit (docs/plan/rust.md) from the Windows bundle: everything the packer needs, without the window.

    python .github/scripts/packer_kit.py <bundle folder> <packer-<upstream commit>.zip>
    python .github/scripts/packer_kit.py add <packers.json> <packer-<upstream commit>.zip> <Peanuts Native version> <upstream commit>

Left out: gui/, the window's Qt for Python (PySide6, shiboken6), and the games' tables in upstream/dm/games, which come
as build kits. Every file directly in dm/games stays: it is the packer's own code beside the games (game.py, settings.py,
...), which pack_android.py imports. Of each game the kit keeps game.tsv and patches.py, as Peanuts Native's own tools.zip does for build
kits: a kit never brings code, so the packer's patches.py come from here. Python, .NET, the importer and the tools stay.
"""
from __future__ import annotations

import hashlib
import json
import sys
import zipfile
from pathlib import Path

# the kit's form the builder drives (PACKER_FORMAT in crates/kits): raise it only when the builder must change to drive the
# packer (its command line, its folder layout); a builder skips kits of a newer format and says it needs an update
FORMAT = 1
SITE = "env/Lib/site-packages/"
QT = ("pyside6", "shiboken6")


def wanted(rel: str) -> bool:
    """Whether a file of the bundle, by its path with /, goes into the packer kit."""
    if rel.startswith("gui/"):
        return False
    if rel.startswith(SITE) and rel[len(SITE):].lower().startswith(QT):
        return False
    if rel.startswith("upstream/dm/games/"):
        # every file directly in dm/games (the packer's own code), and of each game its game.tsv and patches.py
        return rel.count("/") == 3 or (rel.count("/") == 4 and rel.rsplit("/", 1)[1] in ("game.tsv", "patches.py"))
    return True


def make(bundle: Path, out: Path) -> int:
    """Writes the kit; the number of files in it."""
    n = 0
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in sorted(bundle.rglob("*")):
            rel = f.relative_to(bundle).as_posix()
            if f.is_file() and wanted(rel):
                z.write(f, rel)
                n += 1
    return n


def add(packers: list, kit: Path, peanuts: str, upstream: str) -> list:
    """packers.json with this kit added. Entries are never removed: a builder offline or pinned keeps using its kit."""
    if any(e.get("peanuts") == peanuts for e in packers):
        raise SystemExit(f"packers.json has a packer kit of Peanuts Native {peanuts} already")
    if kit.name != f"packer-{upstream}.zip":
        raise SystemExit(f"{kit.name} is not packer-{upstream}.zip")
    sha = hashlib.sha256(kit.read_bytes()).hexdigest()
    return [*packers, {"format": FORMAT, "peanuts": peanuts, "upstream": upstream, "name": kit.name,
                       "size": kit.stat().st_size, "sha256": sha}]


if __name__ == "__main__":
    if sys.argv[1] == "add":
        listing = Path(sys.argv[2])
        old = json.loads(listing.read_text(encoding="utf-8")) if listing.is_file() else []
        listing.write_text(json.dumps(add(old, Path(sys.argv[3]), sys.argv[4], sys.argv[5]), indent=1) + "\n", encoding="utf-8")
    else:
        bundle, out = Path(sys.argv[1]), Path(sys.argv[2])
        print(f"{out.name}: {make(bundle, out)} files, {out.stat().st_size} bytes")
