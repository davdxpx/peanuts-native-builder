# Developed by @davdxpx
"""Writes release.json, release-notes.md and release-meta.json beside the files of a release, once build-windows and build-linux
have made them (docs/specs/versioning.md, docs/plan/linux.md).

    python .github/scripts/release_files.py <folder> --builder 1.4.0 --peanuts 0.1.12 --upstream abd711af --commit <sha>
                                            [--release] [--signed --repo <owner/name>] [--apk <name> <tag> <sha256>]
                                            [--notes .github/release-notes.md]

The folder holds PeanutsBuilder-Windows-Portable-<builder>.zip, PeanutsBuilder-Setup-<builder>.exe, packer-<upstream>.zip, and,
when the Linux build ran, PeanutsBuilder-Linux-x86_64-<builder>.AppImage and packer-<upstream>-linux-x86_64.zip. release.json keeps
the keys 1.2 and 1.3 read (builder, peanuts, upstream, files with the setup and the zip, packer, peanuts_apk); the Linux files go
under `linux`, which only the Linux builder reads. peanuts is always MAJOR.MINOR.PATCH; a Peanuts Native hotfix (0.2.2.1) adds
peanuts_full, which builders from 1.4.6 read.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def kit(path: Path) -> dict:
    return {"name": path.name, "sha256": sha256(path), "size": path.stat().st_size}


def info(folder: Path, builder: str, peanuts: str, upstream: str, apk: tuple[str, str, str] | None = None,
         windows_only: bool = False) -> dict:
    """release.json: the Windows keys in the order the Windows build wrote them, then `linux` with the AppImage. A release without
    the Linux files is made only when asked for (`windows_only`, a hotfix while the Linux build is broken): Linux builders then
    see no update."""
    windows = [f"PeanutsBuilder-Windows-Portable-{builder}.zip", f"PeanutsBuilder-Setup-{builder}.exe"]
    missing = [n for n in [*windows, f"packer-{upstream}.zip"] if not (folder / n).is_file()]
    if missing:
        raise SystemExit(f"not in {folder}: {', '.join(missing)}")
    # builders up to 1.4.5 refuse a release.json whose peanuts has a hotfix number (0.2.2.1): it goes into peanuts_full
    short = ".".join(peanuts.split(".")[:3])
    out = {"builder": builder, "peanuts": short, **({"peanuts_full": peanuts} if short != peanuts else {}), "upstream": upstream,
           "files": {n: sha256(folder / n) for n in windows},
           "packer": kit(folder / f"packer-{upstream}.zip")}
    if apk:
        out["peanuts_apk"] = {"name": apk[0], "tag": apk[1], "sha256": apk[2]}
    image, linux_kit = folder / f"PeanutsBuilder-Linux-x86_64-{builder}.AppImage", folder / f"packer-{upstream}-linux-x86_64.zip"
    if image.is_file() != linux_kit.is_file():
        raise SystemExit("the AppImage and the Linux packer kit come together")
    if not image.is_file() and not windows_only:
        raise SystemExit(f"the Linux files are not in {folder}: a release without them needs --windows-only")
    if image.is_file():
        out["linux"] = {"files": {image.name: sha256(image)}, "packer": kit(linux_kit)}
    return out


def signing_words(signed: bool, repo: str) -> str:
    """Whether the Windows files are code-signed; SignPath Foundation asks every download page to name the signing service and
    the certificate (docs/specs/signing.md)."""
    if not signed:
        return 'The files are not signed. If Windows says "Windows protected your PC", choose **More info**, then **Run anyway**.'
    return ("The program and the setup are signed: free code signing provided by [SignPath.io](https://signpath.io), certificate by "
            f"[SignPath Foundation](https://signpath.org) ([code signing policy](https://github.com/{repo}#code-signing-policy)). "
            'While the signature is new, Windows may still say "Windows protected your PC": choose **More info**, then **Run anyway**.')


def notes(template: str, release: dict, signed: bool = False, repo: str = "davdxpx/peanuts-native-builder") -> str:
    """The release text: the versions, the upstream commit, whether the files are signed and the SHA-256 of every download filled
    in."""
    files = {**release["files"], **release.get("linux", {}).get("files", {})}
    sums = "\n".join(f"{sha}  {name}" for name, sha in files.items())
    return (template.replace("{builder}", release["builder"]).replace("{version}", release["peanuts"])
            .replace("{sha}", release["upstream"]).replace("{signing}", signing_words(signed, repo)).replace("{sums}", sums))


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("folder", type=Path)
    ap.add_argument("--builder", required=True)
    ap.add_argument("--peanuts", required=True)
    ap.add_argument("--upstream", required=True)
    ap.add_argument("--commit", required=True)
    ap.add_argument("--release", action="store_true")
    ap.add_argument("--signed", action="store_true", help="the Windows files carry a code signature (CODE_SIGNING)")
    ap.add_argument("--windows-only", action="store_true", help="a release without the Linux files, asked for by the run's input")
    ap.add_argument("--repo", default="davdxpx/peanuts-native-builder")
    ap.add_argument("--apk", nargs=3, metavar=("NAME", "TAG", "SHA256"))
    ap.add_argument("--notes", type=Path, default=Path(__file__).resolve().parents[1] / "release-notes.md")
    a = ap.parse_args(argv)
    release = info(a.folder, a.builder, a.peanuts, a.upstream, tuple(a.apk) if a.apk else None, a.windows_only)
    write = lambda name, text: (a.folder / name).write_bytes(text.encode("utf-8"))
    # self-update reads release.json; keep its shape (docs/specs/versioning.md)
    write("release.json", json.dumps(release, indent=2) + "\n")
    write("release-notes.md", notes(a.notes.read_text(encoding="utf-8"), release, a.signed, a.repo))
    write("release-meta.json", json.dumps({"tag": f"v{a.builder}", "title": f"Peanuts Native Builder {a.builder}",
                                            "commit": a.commit, "release": a.release}, indent=2) + "\n")
    print((a.folder / "release.json").read_text(encoding="utf-8"))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
