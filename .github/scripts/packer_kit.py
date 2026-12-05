# Developed by @davdxpx
"""Makes the packer kit (docs/plan/rust.md) from the Windows bundle: everything the packer needs, without the window.

    python .github/scripts/packer_kit.py <bundle folder> <packer-<upstream commit>.zip>

Left out: gui/, the window's Qt for Python (PySide6, shiboken6), and the games' tables in upstream/dm/games, which come
as build kits. Of each game the kit keeps game.tsv and patches.py, as Peanuts Native's own tools.zip does for build
kits: a kit never brings code, so the packer's patches.py come from here. Python, .NET, the importer and the tools stay.
"""
from __future__ import annotations

import sys
import zipfile
from pathlib import Path

SITE = "env/Lib/site-packages/"
QT = ("pyside6", "shiboken6")


def wanted(rel: str) -> bool:
    """Whether a file of the bundle, by its path with /, goes into the packer kit."""
    if rel.startswith("gui/"):
        return False
    if rel.startswith(SITE) and rel[len(SITE):].lower().startswith(QT):
        return False
    if rel.startswith("upstream/dm/games/"):
        return rel.count("/") == 4 and rel.rsplit("/", 1)[1] in ("game.tsv", "patches.py")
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


if __name__ == "__main__":
    bundle, out = Path(sys.argv[1]), Path(sys.argv[2])
    print(f"{out.name}: {make(bundle, out)} files, {out.stat().st_size} bytes")
