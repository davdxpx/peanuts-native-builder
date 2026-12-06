# Developed by @davdxpx
"""Publishes a packer kit that packer-kit.yml built, with packers.json naming it, signed with the builder's update key, from the
owner's PC (docs/specs/signing.md). CI never signs: the private key is never on GitHub.

    python .github/scripts/publish_packer.py <run id>             # check, sign, publish
    python .github/scripts/publish_packer.py <run id> --dry-run   # check and sign, show the new list, publish nothing
    python .github/scripts/publish_packer.py --adopt [--dry-run]  # sign a packers.json published before signing, as it is

The run must be a successful run of packer-kit.yml on the default branch with one artifact packer-kit-<version>
(packer-<upstream commit>.zip and packer-meta.json). The kit's commit must be the one its Peanuts Native tag points at, the
version must not be listed yet, and the published packers.json must check out with the builder's update keys. The kit is
uploaded first, then packers.json with packers.json.sig. Needs the GitHub CLI (gh), signed in, and openssl.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import packer_kit  # noqa: E402
import signing  # noqa: E402
from signing import Refused  # noqa: E402

UPSTREAM = "igawa6/peanuts-native"
TAG = "packer"
WORKFLOW = "Packer kit"
ARTIFACT = "packer-kit-"


def gh(*args: str) -> str:
    r = subprocess.run(["gh", *args], capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        raise Refused(f"gh {' '.join(args[:3])} failed: {(r.stderr or r.stdout or '').strip()}")
    return r.stdout


def listing_bytes(entries: list) -> bytes:
    """packers.json as packer_kit.py writes it."""
    return (json.dumps(entries, indent=1) + "\n").encode("utf-8")


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def release_assets(repo: str) -> dict | None:
    """The packer release's files by name ({name: {size, digest}}); None when there is no packer release yet."""
    r = subprocess.run(["gh", "api", f"repos/{repo}/releases/tags/{TAG}"], capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        if "404" in (r.stderr + r.stdout):
            return None
        raise Refused(f"the packer release could not be read: {(r.stderr or r.stdout).strip()}")
    return {a["name"]: a for a in json.loads(r.stdout).get("assets", [])}


def published_list(repo: str, folder: Path) -> tuple[bytes | None, bytes | None, dict | None]:
    """(packers.json, packers.json.sig, the release's files) as published; None for what is not there."""
    assets = release_assets(repo)
    got: dict[str, bytes | None] = {}
    for name in ("packers.json", "packers.json.sig"):
        got[name] = None
        if assets and name in assets:
            gh("release", "download", TAG, "--repo", repo, "--pattern", name, "--dir", str(folder), "--clobber")
            got[name] = (folder / name).read_bytes()
    return got["packers.json"], got["packers.json.sig"], assets


def check_signed(listing: bytes | None, sig: bytes | None, keys: list[Path] | None = None) -> Path | None:
    """The update key the published packers.json checks out with; None when no list is published yet. An unsigned list, or one
    another key signed, is refused."""
    if listing is None:
        return None
    if sig is None:
        raise Refused("packers.json on the packer release is not signed: sign it once with publish_packer.py --adopt")
    pub = signing.signed_by(listing, sig, keys if keys is not None else signing.public_keys())
    if pub is None:
        raise Refused("packers.json on the packer release does not check out with the builder's update keys")
    return pub


def check_artifact(folder: Path) -> tuple[dict, Path]:
    """(packer-meta.json, the kit) of a downloaded artifact, every field checked."""
    meta = json.loads((folder / "packer-meta.json").read_text(encoding="utf-8-sig"))
    peanuts, tag, upstream = (str(meta.get(k) or "") for k in ("peanuts", "tag", "upstream"))
    if not re.fullmatch(r"\d+\.\d+\.\d+", peanuts):
        raise Refused(f"packer-meta.json names no Peanuts Native version ({peanuts!r})")
    if not re.fullmatch(r"v[0-9A-Za-z.-]{1,40}", tag):
        raise Refused(f"packer-meta.json names no release tag ({tag!r})")
    if not re.fullmatch(r"[0-9a-f]{7,40}", upstream):
        raise Refused(f"packer-meta.json names no upstream commit ({upstream!r})")
    kit = folder / f"packer-{upstream}.zip"
    if not kit.is_file():
        raise Refused(f"{kit.name} is not in the artifact")
    return meta, kit


def new_list(listing: bytes | None, meta: dict, kit: Path) -> bytes:
    """packers.json with the kit added (packer_kit.add: never removes an entry, refuses a version listed already)."""
    old = json.loads(listing) if listing is not None else []
    try:
        return listing_bytes(packer_kit.add(old, kit, meta["peanuts"], meta["upstream"]))
    except SystemExit as e:
        raise Refused(str(e)) from None


def check_entries(listing: bytes, assets: dict) -> list[dict]:
    """The entries of packers.json, each kit on the release with the size and SHA-256 listed."""
    entries = json.loads(listing)
    if not isinstance(entries, list):
        raise Refused("packers.json is not a list")
    for e in entries:
        a = assets.get(str(e.get("name")))
        if a is None:
            raise Refused(f"{e.get('name')} is listed but not on the packer release")
        if a.get("size") != e.get("size") or a.get("digest") != f"sha256:{e.get('sha256')}":
            raise Refused(f"{e.get('name')} on the packer release is not the size and SHA-256 listed")
    return entries


def upstream_says(tag: str) -> tuple[str, str]:
    """(the commit `tag` points at upstream, upstream's latest release tag)."""
    commit = gh("api", f"repos/{UPSTREAM}/commits/{tag}", "--jq", ".sha").strip()
    latest = gh("api", f"repos/{UPSTREAM}/releases/latest", "--jq", ".tag_name").strip()
    return commit, latest


def show(entries: list) -> None:
    for e in entries:
        print(f"  Peanuts Native {e.get('peanuts')}: {e.get('name')}, {e.get('size')} bytes, format {e.get('format')}")


def adopt(repo: str, key: Path, dry_run: bool) -> int:
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        listing, sig, assets = published_list(repo, folder)
        if listing is None:
            print("No packers.json is published yet: nothing to sign.")
            return 0
        if sig is not None:
            pub = signing.signed_by(listing, sig, signing.public_keys())
            if pub is None:
                raise Refused("packers.json carries a signature that does not check out: look at the packer release first")
            print(f"packers.json is signed already (keys/{pub.name}).")
            return 0
        print("packers.json as published, unsigned:")
        show(check_entries(listing, assets or {}))
        new_sig, pub = signing.sign_checked(listing, key)
        print(f"  signed as it is, checks out with keys/{pub.name}")
        if dry_run:
            print("dry run: nothing uploaded")
            return 0
        (folder / "out").mkdir()
        (folder / "out" / "packers.json.sig").write_bytes(new_sig)
        gh("release", "upload", TAG, "--repo", repo, str(folder / "out" / "packers.json.sig"))
        print("packers.json.sig uploaded")
        return 0


def publish(repo: str, run_id: str, key: Path, dry_run: bool) -> int:
    run = json.loads(gh("run", "view", run_id, "--repo", repo, "--json", "conclusion,status,headBranch,headSha,workflowName"))
    branch = json.loads(gh("repo", "view", repo, "--json", "defaultBranchRef"))["defaultBranchRef"]["name"]
    if run.get("status") != "completed" or run.get("conclusion") != "success":
        raise Refused(f"run {run_id} is {run.get('status')} / {run.get('conclusion')}, not a success")
    if run.get("workflowName") != WORKFLOW or run.get("headBranch") != branch:
        raise Refused(f"run {run_id} is {run.get('workflowName')} on {run.get('headBranch')}, not {WORKFLOW} on {branch}")
    names = [x["name"] for x in json.loads(gh("api", f"repos/{repo}/actions/runs/{run_id}/artifacts"))["artifacts"]
             if x["name"].startswith(ARTIFACT) and not x.get("expired")]
    if len(names) != 1:
        raise Refused(f"run {run_id} has {len(names)} packer kit artifacts ({', '.join(names) or 'none'}); it may have expired")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        (folder / "kit").mkdir()
        (folder / "published").mkdir()
        gh("run", "download", run_id, "--repo", repo, "--name", names[0], "--dir", str(folder / "kit"))
        meta, kit = check_artifact(folder / "kit")
        if names[0] != f"{ARTIFACT}{meta['peanuts']}":
            raise Refused(f"the artifact {names[0]} holds the kit of Peanuts Native {meta['peanuts']}")
        commit, latest = upstream_says(meta["tag"])
        print(f"Packer kit of Peanuts Native {meta['peanuts']}: {kit.name}, {kit.stat().st_size} bytes")
        print(f"  built by run {run_id} from {str(run.get('headSha'))[:8]} on {branch}")
        print(f"  upstream {meta['tag']} at {meta['upstream']}; {meta['tag']} points at {commit[:8]} upstream")
        print(f"  upstream's latest release: {latest}")
        if not commit.startswith(meta["upstream"]):
            raise Refused(f"{meta['tag']} points at {commit[:8]} upstream, not at the kit's {meta['upstream']}")
        listing, sig, assets = published_list(repo, folder / "published")
        if listing is not None:
            print(f"  packers.json as published checks out with keys/{check_signed(listing, sig).name}")
        if assets and kit.name in assets:
            a = assets[kit.name]
            if a.get("size") != kit.stat().st_size or a.get("digest") != f"sha256:{sha256(kit)}":
                raise Refused(f"another {kit.name} is on the packer release already")
        new = new_list(listing, meta, kit)
        new_sig, pub = signing.sign_checked(new, key)
        print(f"  the new packers.json is signed, checks out with keys/{pub.name}:")
        show(json.loads(new))
        if dry_run:
            print("dry run: nothing uploaded")
            return 0
        if assets is None:
            gh("release", "create", TAG, "--repo", repo, "--prerelease", "--title", "Packer kits", "--notes",
               "The packer kit of each Peanuts Native release, fetched by the builder (packers.json lists them, "
               "packers.json.sig signs that list). Not a builder release.")
        if not (assets and kit.name in assets):
            gh("release", "upload", TAG, "--repo", repo, str(kit))  # the kit first: packers.json never names a file not there
        out = folder / "out"
        out.mkdir()
        (out / "packers.json").write_bytes(new)
        (out / "packers.json.sig").write_bytes(new_sig)
        gh("release", "upload", TAG, "--repo", repo, str(out / "packers.json"), str(out / "packers.json.sig"), "--clobber")
        print("Published: the kit, packers.json and packers.json.sig")
        return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("run", nargs="?", help="the packer-kit.yml run id (its URL ends with it)")
    ap.add_argument("--adopt", action="store_true", help="sign the packers.json published before signing, as it is")
    ap.add_argument("--dry-run", action="store_true", help="check and sign, publish nothing")
    ap.add_argument("--key", help="the private update key (default: PNB_UPDATE_KEY, else ~/.peanuts-builder/update-1.pem)")
    ap.add_argument("--repo", default="davdxpx/peanuts-native-builder")
    a = ap.parse_args(argv)
    if bool(a.run) == a.adopt:
        ap.error("give a run id, or --adopt")
    try:
        key = signing.key_file(a.key)
        return adopt(a.repo, key, a.dry_run) if a.adopt else publish(a.repo, a.run, key, a.dry_run)
    except Refused as e:
        print(f"Not published: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
