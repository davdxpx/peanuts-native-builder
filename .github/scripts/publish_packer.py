# Developed by @davdxpx
"""Publishes the packer kits that packer-kit.yml built, each with its system's list naming it (packers.json for Windows,
packers-linux-x86_64.json for Linux), signed with the builder's update key, from the owner's PC (docs/specs/signing.md,
docs/plan/linux.md). CI never signs: the private key is never on GitHub.

    python .github/scripts/publish_packer.py <run id>             # check, sign, publish
    python .github/scripts/publish_packer.py <run id> --dry-run   # check and sign, show the new list, publish nothing
    python .github/scripts/publish_packer.py --adopt [--dry-run]  # sign a packers.json published before signing, as it is

The run must be a successful run of packer-kit.yml on the default branch, from a commit that is on it, with at most one artifact
per system: packer-kit-<version> (packer-<upstream commit>.zip and packer-meta.json) and packer-kit-linux-<version>
(packer-<upstream commit>-linux-x86_64.zip and packer-meta.json). Every kit is checked and signed before anything is uploaded. The version must be its Peanuts Native tag's, the
kit's commit the one that tag points at, the version not listed yet, and the published packers.json must check out with the
builder's update keys. The new list's signature must check out with the keys of this working tree and of the latest builder
release. The kit is uploaded first, then packers.json with packers.json.sig. --adopt downloads every kit listed and checks its
size, SHA-256 and upstream commit before it signs. What CI built is trusted as built: this checks where it came from, not
what is inside. Needs the GitHub CLI (gh), signed in, openssl and git.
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
# each system's artifact and the list naming its kits (packer_kit.LISTS says how its kits are named)
SYSTEMS = (("packer-kit-", "packers.json"), ("packer-kit-linux-", "packers-linux-x86_64.json"))


def system_of(artifact: str) -> str | None:
    """The list a packer kit artifact goes into, by the artifact's name; None for another artifact."""
    for prefix, listing in SYSTEMS:
        if re.fullmatch(re.escape(prefix) + r"\d+\.\d+\.\d+", artifact):
            return listing
    return None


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


def published_list(repo: str, folder: Path, listing: str = "packers.json") -> tuple[bytes | None, bytes | None, dict | None]:
    """(the list, its signature, the release's files) as published; None for what is not there."""
    assets = release_assets(repo)
    got: dict[str, bytes | None] = {}
    for name in (listing, f"{listing}.sig"):
        got[name] = None
        if assets and name in assets:
            gh("release", "download", TAG, "--repo", repo, "--pattern", name, "--dir", str(folder), "--clobber")
            got[name] = (folder / name).read_bytes()
    return got[listing], got[f"{listing}.sig"], assets


def check_signed(listing: bytes | None, sig: bytes | None, keys: list[Path] | None = None, name: str = "packers.json") -> Path | None:
    """The update key the published list `name` checks out with; None when no such list is published yet. An unsigned list, or
    one another key signed, is refused."""
    if listing is None:
        return None
    if sig is None:
        raise Refused(f"{name} on the packer release is not signed: sign it once with publish_packer.py --adopt")
    pub = signing.signed_by(listing, sig, keys if keys is not None else signing.public_keys())
    if pub is None:
        raise Refused(f"{name} on the packer release does not check out with the builder's update keys")
    return pub


def check_artifact(folder: Path, listing: str = "packers.json") -> tuple[dict, Path]:
    """(packer-meta.json, the kit) of a downloaded artifact for the list `listing`, every field checked."""
    meta = json.loads((folder / "packer-meta.json").read_text(encoding="utf-8-sig"))
    peanuts, tag, upstream = (str(meta.get(k) or "") for k in ("peanuts", "tag", "upstream"))
    if not re.fullmatch(r"\d+\.\d+\.\d+", peanuts):
        raise Refused(f"packer-meta.json names no Peanuts Native version ({peanuts!r})")
    if not re.fullmatch(r"v[0-9A-Za-z.-]{1,40}", tag):
        raise Refused(f"packer-meta.json names no release tag ({tag!r})")
    if not re.fullmatch(r"[0-9a-f]{7,40}", upstream):
        raise Refused(f"packer-meta.json names no upstream commit ({upstream!r})")
    kit = folder / f"packer-{upstream}{packer_kit.LISTS[listing]}"
    if not kit.is_file():
        raise Refused(f"{kit.name} is not in the artifact")
    return meta, kit


def new_list(listing: bytes | None, meta: dict, kit: Path, name: str = "packers.json") -> bytes:
    """The list `name` with the kit added (packer_kit.add: never removes an entry, refuses a version listed already and a kit of
    the other system)."""
    old = json.loads(listing) if listing is not None else []
    try:
        return listing_bytes(packer_kit.add(old, kit, meta["peanuts"], meta["upstream"], name))
    except SystemExit as e:
        raise Refused(str(e)) from None


def entries_of(listing: bytes) -> list[dict]:
    entries = json.loads(listing)
    if not isinstance(entries, list):
        raise Refused("packers.json is not a list")
    return entries


def check_entries(listing: bytes, kits: dict, commits: dict) -> list[dict]:
    """The entries of packers.json, each kit with the size and SHA-256 listed (`kits`: {name: (size, sha256)} as measured
    from the release's files) and built from a commit a release tag of its Peanuts Native version points at (`commits`:
    {version: [commit, ...]} upstream)."""
    entries = entries_of(listing)
    for e in entries:
        name = str(e.get("name"))
        if name not in kits:
            raise Refused(f"{name} is listed but not on the packer release")
        if kits[name] != (e.get("size"), e.get("sha256")):
            raise Refused(f"{name} on the packer release is not the size and SHA-256 listed")
        upstream = str(e.get("upstream") or "")
        if not (upstream and any(c.startswith(upstream) for c in commits.get(e.get("peanuts"), []))):
            raise Refused(f"{name} names commit {upstream or '(none)'}, which no release tag of Peanuts Native {e.get('peanuts')} points at")
    return entries


def tag_version(tag: str) -> str:
    """The Peanuts Native version of a release tag, as packer-kit.yml takes it: v0.1.12-1 -> 0.1.12."""
    return re.sub(r"^v", "", tag).split("-")[0]


def upstream_says(tag: str) -> tuple[str, str]:
    """(the commit `tag` points at upstream, upstream's latest release tag)."""
    commit = gh("api", f"repos/{UPSTREAM}/commits/{tag}", "--jq", ".sha").strip()
    latest = gh("api", f"repos/{UPSTREAM}/releases/latest", "--jq", ".tag_name").strip()
    return commit, latest


def upstream_commits(versions: set[str]) -> dict[str, list[str]]:
    """{version: the commits upstream's release tags of that version point at}."""
    tags = gh("api", "--paginate", f"repos/{UPSTREAM}/releases", "--jq", ".[].tag_name").split()
    return {v: [gh("api", f"repos/{UPSTREAM}/commits/{t}", "--jq", ".sha").strip() for t in tags if tag_version(t) == v]
            for v in versions}


def measure(repo: str, name: str, folder: Path) -> tuple[int, str]:
    """(size, SHA-256) of a file on the packer release, downloaded: GitHub's own digest is missing on older files."""
    gh("release", "download", TAG, "--repo", repo, "--pattern", name, "--dir", str(folder), "--clobber")
    path = folder / name
    got = (path.stat().st_size, sha256(path))
    path.unlink()
    return got


def on_branch(repo: str, sha: str, branch: str) -> bool:
    """Whether the commit is on the branch (the branch has it or is it)."""
    return gh("api", f"repos/{repo}/compare/{sha}...{branch}", "--jq", ".status").strip() in ("ahead", "identical")


def installed(repo: str, data: bytes, sig: bytes) -> list[str]:
    """Refuses a list signature the latest builder release would not take; what it checked."""
    latest = signing.latest_release(repo)
    return signing.require_installed(data, sig, {"the latest release": latest}) if latest else ["no builder release yet"]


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
        entries = entries_of(listing)
        (folder / "kits").mkdir()
        kits = {e["name"]: measure(repo, e["name"], folder / "kits") for e in entries if (assets or {}).get(str(e.get("name")))}
        show(check_entries(listing, kits, upstream_commits({str(e.get("peanuts")) for e in entries})))
        print("  every kit downloaded: size, SHA-256 and upstream commit as listed")
        new_sig, pub = signing.sign_checked(listing, key)
        print(f"  signed as it is, checks out with keys/{pub.name}")
        for line in installed(repo, listing, new_sig):
            print(f"  {line}")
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
             if system_of(x["name"]) and not x.get("expired")]
    lists = [system_of(n) for n in names]
    if not names or len(set(lists)) != len(lists):
        raise Refused(f"run {run_id} has {len(names)} packer kit artifacts ({', '.join(names) or 'none'}), not one per system; "
                      "they may have expired")
    if not on_branch(repo, str(run.get("headSha")), branch):
        raise Refused(f"the run built {str(run.get('headSha'))[:8]}, which is not on {branch}")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        ready = []  # every kit checked and its list signed before anything is uploaded
        for name, listing_name in zip(names, lists):
            own = folder / listing_name
            for sub in ("kit", "published", "there", "out"):
                (own / sub).mkdir(parents=True)
            gh("run", "download", run_id, "--repo", repo, "--name", name, "--dir", str(own / "kit"))
            meta, kit = check_artifact(own / "kit", listing_name)
            if not name.endswith(f"-{meta['peanuts']}"):
                raise Refused(f"the artifact {name} holds the kit of Peanuts Native {meta['peanuts']}")
            commit, latest = upstream_says(meta["tag"])
            print(f"Packer kit of Peanuts Native {meta['peanuts']} for {listing_name}: {kit.name}, {kit.stat().st_size} bytes")
            print(f"  built by run {run_id} from {str(run.get('headSha'))[:8]} on {branch}")
            print(f"  upstream {meta['tag']} at {meta['upstream']}; {meta['tag']} points at {commit[:8]} upstream")
            print(f"  upstream's latest release: {latest}")
            if tag_version(meta["tag"]) != meta["peanuts"]:
                raise Refused(f"the kit says Peanuts Native {meta['peanuts']}, but its tag {meta['tag']} is {tag_version(meta['tag'])}")
            if not commit.startswith(meta["upstream"]):
                raise Refused(f"{meta['tag']} points at {commit[:8]} upstream, not at the kit's {meta['upstream']}")
            print(f"  version and tag agree, the commit is upstream's, {str(run.get('headSha'))[:8]} is on {branch}")
            listing, sig, assets = published_list(repo, own / "published", listing_name)
            if listing is not None:
                print(f"  {listing_name} as published checks out with keys/{check_signed(listing, sig, name=listing_name).name}")
            if assets and kit.name in assets:
                if measure(repo, kit.name, own / "there") != (kit.stat().st_size, sha256(kit)):
                    raise Refused(f"another {kit.name} is on the packer release already")
            new = new_list(listing, meta, kit, listing_name)
            new_sig, pub = signing.sign_checked(new, key)
            for line in installed(repo, new, new_sig):
                print(f"  {line}")
            print(f"  the new {listing_name} is signed, checks out with keys/{pub.name}:")
            show(json.loads(new))
            (own / "out" / listing_name).write_bytes(new)
            (own / "out" / f"{listing_name}.sig").write_bytes(new_sig)
            ready.append((kit, own / "out" / listing_name, assets))
        if dry_run:
            print("dry run: nothing uploaded")
            return 0
        if release_assets(repo) is None:
            gh("release", "create", TAG, "--repo", repo, "--prerelease", "--title", "Packer kits", "--notes",
               "The packer kit of each Peanuts Native release, fetched by the builder (packers.json lists the Windows kits, "
               "packers-linux-x86_64.json the Linux kits; each .sig signs its list). Not a builder release.")
        for kit, out, assets in ready:
            if not (assets and kit.name in assets):
                gh("release", "upload", TAG, "--repo", repo, str(kit))  # the kit first: a list never names a file not there
            gh("release", "upload", TAG, "--repo", repo, str(out), f"{out}.sig", "--clobber")
            print(f"Published: {kit.name}, {out.name} and {out.name}.sig")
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
