# Developed by @davdxpx
"""Publishes the release files a workflow run built, from the account gh is signed in to (the owner's), not from GitHub Actions.

    python .github/scripts/publish_release.py <run id>          # check, sign, then publish
    python .github/scripts/publish_release.py <run id> --dry-run # check and sign, show what would be published

The run must have succeeded and carry the artifact release-<version> (zip, Setup.exe, release.json, release-notes.md,
release-meta.json, the packer kit packer-<upstream commit>.zip when release.json names one, and from 1.4 on the Linux AppImage
and its packer kit, which release.json names under `linux`). Every file is checked against release.json's SHA-256 before
anything is published, the tag must not exist yet, the release points at the commit the run built, and each packers listing
on the packer release (packers.json, packers-linux-x86_64.json) must be signed (a signed builder refuses an unsigned one).
release.json is then signed with the builder's update key (docs/specs/signing.md) and published with release.json.sig; the
signature covers the Linux files too. Needs the GitHub CLI (gh), signed in, and openssl.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import packer_kit  # noqa: E402
import publish_packer  # noqa: E402
import signing  # noqa: E402
from signing import Refused  # noqa: E402

def files(version: str) -> tuple[str, str]:
    """The release's two files, named with the builder's version (self-update takes these names since 1.2.1)."""
    return f"PeanutsBuilder-Windows-Portable-{version}.zip", f"PeanutsBuilder-Setup-{version}.exe"


def linux_files(info: dict) -> tuple[str, str]:
    """The Linux AppImage and its packer kit (docs/plan/linux.md), as release.json's `linux` must name them."""
    return f"PeanutsBuilder-Linux-x86_64-{info.get('builder')}.AppImage", f"packer-{info.get('upstream')}-linux-x86_64.zip"


def gh(*args: str, capture: bool = True) -> str:
    r = subprocess.run(["gh", *args], capture_output=capture, text=True, encoding="utf-8")
    if r.returncode != 0:
        raise Refused(f"gh {' '.join(args[:3])} failed: {(r.stderr or r.stdout or '').strip()}")
    return r.stdout if capture else ""


def check_kit(folder: Path, kit, name: str, where: str) -> None:
    """A packer kit release.json names: its name, and its size and SHA-256 against the file."""
    if not isinstance(kit, dict) or kit.get("name") != name:
        raise Refused(f"release.json's {where} is not {name}")
    if not (folder / name).is_file():
        raise Refused(f"{name} is not in the artifact")
    if (folder / name).stat().st_size != kit.get("size") or sha256(folder / name) != kit.get("sha256"):
        raise Refused(f"{name} does not match its size and SHA-256 in release.json")


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def check_files(folder: Path) -> tuple[dict, dict]:
    """(meta, release.json) of a downloaded artifact, after every file matched its SHA-256 in release.json."""
    meta = json.loads((folder / "release-meta.json").read_text(encoding="utf-8-sig"))
    info = json.loads((folder / "release.json").read_text(encoding="utf-8-sig"))
    if meta.get("tag") != f"v{info.get('builder')}":
        raise Refused(f"release-meta.json's tag {meta.get('tag')} is not release.json's builder {info.get('builder')}")
    for name in files(str(info.get("builder"))):
        want = (info.get("files") or {}).get(name)
        if not want:
            raise Refused(f"release.json names no SHA-256 for {name}")
        if not (folder / name).is_file():
            raise Refused(f"{name} is not in the artifact")
        if sha256(folder / name) != want:
            raise Refused(f"{name} does not match its SHA-256 in release.json")
    packer = info.get("packer")
    if packer is not None:
        check_kit(folder, packer, f"packer-{info.get('upstream')}.zip", "packer")
    linux = info.get("linux")
    if linux is not None:
        image, kit = linux_files(info)
        if not isinstance(linux, dict) or set((linux.get("files") or {})) != {image}:
            raise Refused(f"release.json's linux files are not {image} alone")
        if not (folder / image).is_file():
            raise Refused(f"{image} is not in the artifact")
        if sha256(folder / image) != linux["files"][image]:
            raise Refused(f"{image} does not match its SHA-256 in release.json")
        check_kit(folder, linux.get("packer"), kit, "linux packer")
    import re
    notes_head = (folder / "release-notes.md").read_text(encoding="utf-8-sig").split("```")[0] if (folder / "release-notes.md").is_file() else ""
    if not (folder / "release-notes.md").is_file() or re.search(r"\{(builder|version|sha|signing|sums)\}", notes_head):
        raise Refused("release-notes.md is missing or still has a {placeholder}")
    return meta, info


def sign_release(folder: Path, key: Path) -> Path:
    """Signs release.json's exact bytes into release.json.sig beside it; the public key the signature checks out with."""
    sig, pub = signing.sign_checked((folder / "release.json").read_bytes(), key)
    (folder / "release.json.sig").write_bytes(sig)
    return pub


def create_command(folder: Path, meta: dict, info: dict) -> list[str]:
    """gh's command: it uploads every file to a draft and publishes the release only then, so release.json never stands
    without its signature."""
    names = (*files(info["builder"]), *([info["packer"]["name"]] if info.get("packer") else []),
             *(linux_files(info) if info.get("linux") else ()), "release.json", "release.json.sig")
    return ["release", "create", meta["tag"], "--target", meta["commit"], "--title", meta["title"],
            "--notes-file", str(folder / "release-notes.md"), *(str(folder / n) for n in names)]


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("run", help="the workflow run id (its URL ends with it)")
    ap.add_argument("--dry-run", action="store_true", help="check and sign everything, print the gh command, publish nothing")
    ap.add_argument("--key", help="the private update key (default: PNB_UPDATE_KEY, else ~/.peanuts-builder/update-1.pem)")
    a = ap.parse_args(argv)
    try:
        key = signing.key_file(a.key)
        run = json.loads(gh("run", "view", a.run, "--json", "conclusion,headSha,status"))
        if run.get("status") != "completed" or run.get("conclusion") != "success":
            raise Refused(f"run {a.run} is {run.get('status')} / {run.get('conclusion')}, not a success")
        repo = json.loads(gh("repo", "view", "--json", "nameWithOwner"))["nameWithOwner"]
        names = [x["name"] for x in json.loads(gh("api", f"repos/{repo}/actions/runs/{a.run}/artifacts"))["artifacts"]
                 if x["name"].startswith("release-") and not x.get("expired")]
        if len(names) != 1:
            raise Refused(f"run {a.run} has {len(names)} release artifacts ({', '.join(names) or 'none'}); it may have expired")
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            gh("run", "download", a.run, "--name", names[0], "--dir", str(folder))
            meta, info = check_files(folder)
            if meta.get("commit") != run.get("headSha"):
                raise Refused(f"release-meta.json's commit {meta.get('commit')} is not the run's {run.get('headSha')}")
            tags = gh("release", "list", "--limit", "1000", "--json", "tagName", "--jq", ".[].tagName").split()
            if meta["tag"] in tags:
                raise Refused(f"{meta['tag']} is released already")
            # each system's list of packer kits: a signed builder refuses an unsigned one
            list_keys = {}
            for listing_name in packer_kit.LISTS:
                (folder / "published" / listing_name).mkdir(parents=True)
                listing, list_sig, _ = publish_packer.published_list(repo, folder / "published" / listing_name, listing_name)
                list_keys[listing_name] = publish_packer.check_signed(listing, list_sig, name=listing_name)
            pub = sign_release(folder, key)
            latest = signing.latest_release(repo)
            installed = signing.require_installed((folder / "release.json").read_bytes(), (folder / "release.json.sig").read_bytes(),
                                                  {**({"the latest release": latest} if latest else {}), "the run's commit": meta["commit"]})
            cmd = create_command(folder, meta, info)
            print(f"{meta['title']}\n  commit {meta['commit'][:8]}, Peanuts Native {info.get('peanuts_full', info['peanuts'])} ({info['upstream']})")
            print(f"  release.json signed, checks out with keys/{pub.name}")
            for line in installed:
                print(f"  {line}")
            for listing_name, list_key in list_keys.items():
                print(f"  {listing_name} on the packer release: {f'signed (keys/{list_key.name})' if list_key else 'none published yet'}")
            if a.dry_run:
                print("dry run, would run: gh " + " ".join(cmd))
                return 0
            print(gh(*cmd).strip())
            return 0
    except Refused as e:
        print(f"Not published: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
