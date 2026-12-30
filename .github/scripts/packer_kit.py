# Developed by @davdxpx
"""Makes the packer kit (docs/plan/rust.md) from the Windows bundle, or the Linux one (docs/plan/linux.md): everything the packer
needs, without the window.

    python .github/scripts/packer_kit.py <bundle folder> <packer kit .zip>
    python .github/scripts/packer_kit.py add <packers listing> <packer kit .zip> <Peanuts Native version> <upstream commit>

Each system has its own listing on the `packer` release and its own kit names (LISTS): packers.json lists the Windows kits
packer-<commit>.zip, which 1.3.0 reads; packers-linux-x86_64.json the Linux kits packer-<commit>-linux-x86_64.zip.

Left out: gui/, the window's Qt for Python (PySide6, shiboken6), and the games' tables in upstream/games (or upstream/dm/games
before the B layout), which come as build kits. Of each game the kit keeps game.tsv and patches.py, as Peanuts Native's own
tools.zip does for build kits: a kit never brings code, so the packer's patches.py come from here. It also keeps pc_build.tsv
(since Peanuts Native 0.2.0: what a PC does with the game's Oodle or Unreal shaders), which no build kit carries. The files
beside the game folders (game.py, settings.py and the like) are the packer's own and stay. Python, .NET, the importer and the
tools stay.
"""
from __future__ import annotations

import hashlib
import json
import os
import stat
import sys
import zipfile
from pathlib import Path

# the kit's form the builder drives (PACKER_FORMAT in crates/kits): raise it only when the builder must change to drive the
# packer (its command line, its folder layout); a builder skips kits of a newer format and says it needs an update
FORMAT = 1
SITE = "env/Lib/site-packages/"
QT = ("pyside6", "shiboken6")
# each listing and the end of its kits' names: a builder reads only its own system's listing
LISTS = {"packers.json": ".zip", "packers-linux-x86_64.json": "-linux-x86_64.zip"}


def is_qt_package(rel: str) -> bool:
    low = rel.lower()
    if low.startswith(SITE.lower()):
        return low[len(SITE):].startswith(QT)
    if low.startswith("env/lib/python") and "/site-packages/" in low:
        tail = low.split("/site-packages/", 1)[1]
        return tail.startswith(QT)
    return False


def wanted(rel: str) -> bool:
    """Whether a file of the bundle, by its path with /, goes into the packer kit."""
    if rel.startswith("gui/"):
        return False
    if is_qt_package(rel):
        return False
    for games in ("upstream/games/", "upstream/dm/games/"):
        if rel.startswith(games):
            # the packer's own modules beside the game folders (game.py, settings.py, ...), and of each game what no kit brings
            sub = rel[len(games):]
            return "/" not in sub or (sub.count("/") == 1 and sub.rsplit("/", 1)[1] in ("game.tsv", "patches.py", "pc_build.tsv"))
    return True


def entries(bundle: Path) -> list[Path]:
    """Every file and symbolic link of the bundle, links to folders included but not followed, in the order of the kit."""
    found = []
    for root, dirs, files in os.walk(bundle):
        found += [Path(root, d) for d in dirs if Path(root, d).is_symlink()]
        found += [Path(root, f) for f in files]
    return sorted(found)


def link_target(link: Path, bundle: Path) -> str:
    """What a symbolic link of the bundle points at, relative to the link, as the builder's unzip takes it (zip's
    ExtractRecursiveInFolder). A broken link, or one that leaves the bundle, stops the kit build with its path."""
    resolved = link.resolve()
    if not resolved.exists():
        raise SystemExit(f"{link}: a broken symbolic link, the packer kit is not made")
    if not resolved.is_relative_to(bundle.resolve()):
        raise SystemExit(f"{link}: a symbolic link out of the bundle (to {resolved}), the packer kit is not made")
    target = os.readlink(link)
    return os.path.relpath(resolved, link.parent.resolve()) if os.path.isabs(target) else target


def make(bundle: Path, out: Path) -> int:
    """Writes the kit; the number of files in it. A file keeps its mode, and a symbolic link (the Linux environment has many) stays
    a link; a broken one, or one out of the bundle, stops the build (link_target)."""
    n = 0
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in entries(bundle):
            rel = f.relative_to(bundle).as_posix()
            if not wanted(rel):
                continue
            if f.is_symlink():
                info = zipfile.ZipInfo(rel)
                info.create_system = 3  # Unix: the mode below is read
                info.external_attr = (stat.S_IFLNK | 0o777) << 16
                z.writestr(info, link_target(f, bundle))
            elif f.is_file():
                z.write(f, rel)
            else:
                continue
            n += 1
    return n


def add(packers: list, kit: Path, peanuts: str, upstream: str, listing: str = "packers.json") -> list:
    """The listing with this kit added. Entries are never removed: a builder offline or pinned keeps using its kit. A listing takes
    only its own system's kits, so packers.json never gets a Linux kit."""
    if listing not in LISTS:
        raise SystemExit(f"{listing} is not a packers listing ({', '.join(LISTS)})")
    if any(e.get("peanuts") == peanuts for e in packers):
        raise SystemExit(f"{listing} has a packer kit of Peanuts Native {peanuts} already")
    if kit.name != f"packer-{upstream}{LISTS[listing]}":
        raise SystemExit(f"{kit.name} is not packer-{upstream}{LISTS[listing]}, the kit {listing} lists")
    sha = hashlib.sha256(kit.read_bytes()).hexdigest()
    return [*packers, {"format": FORMAT, "peanuts": peanuts, "upstream": upstream, "name": kit.name,
                       "size": kit.stat().st_size, "sha256": sha}]


if __name__ == "__main__":
    if sys.argv[1] == "add":
        listing = Path(sys.argv[2])
        old = json.loads(listing.read_text(encoding="utf-8")) if listing.is_file() else []
        new = add(old, Path(sys.argv[3]), sys.argv[4], sys.argv[5], listing.name)
        listing.write_bytes((json.dumps(new, indent=1) + "\n").encode("utf-8"))
    else:
        bundle, out = Path(sys.argv[1]), Path(sys.argv[2])
        print(f"{out.name}: {make(bundle, out)} files, {out.stat().st_size} bytes")
