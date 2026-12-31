# Developed by @davdxpx
"""The update signature (docs/specs/signing.md): ECDSA P-256 over the SHA-256 of a file's exact bytes, DER-encoded, as
`openssl dgst -sha256 -sign` writes it. The builder checks it with the public keys in keys/ (crates/base/src/signature.rs).

Signing runs only on the owner's PC: the private key is never on GitHub. Its path comes from --key, else PNB_UPDATE_KEY,
else KEY_FILE below, and the file must be readable by the owner's account only. A new signature must check out with the keys
of this working tree and with the keys the builders out there carry (require_installed), so no publish locks them out.
Needs openssl (Git for Windows brings one) and git.
"""
from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
KEYS = ROOT / "keys"
# where the current private update key lives on the owner's PC, outside the repository
KEY_FILE = Path.home() / ".peanuts-builder" / "update-1.pem"


class Refused(Exception):
    pass


def openssl() -> str:
    """The openssl program: on PATH, else the one Git for Windows brings."""
    found = shutil.which("openssl")
    if found:
        return found
    for root in {os.environ.get("ProgramFiles", r"C:\Program Files"), r"C:\Program Files"}:
        for sub in ("Git/usr/bin/openssl.exe", "Git/mingw64/bin/openssl.exe"):
            if (Path(root) / sub).is_file():
                return str(Path(root) / sub)
    raise Refused("openssl was not found: install Git for Windows or put openssl on PATH")


def owner_only(path: Path) -> bool:
    """Whether only this account may read the file: on Windows its ACL names this account's SID alone, elsewhere no group or other
    bits are set."""
    if os.name != "nt":
        return path.stat().st_mode & 0o077 == 0
    ps = (
        "$me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value; "
        "$sids = (Get-Acl -LiteralPath $env:PNB_ACL_PATH).Access | ForEach-Object { "
        "try { $_.IdentityReference.Translate([System.Security.Principal.SecurityIdentifier]).Value } "
        "catch { $_.IdentityReference.Value } }; "
        "Write-Output $me; Write-Output '---'; $sids"
    )
    acl = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", ps],
                         capture_output=True, text=True, env={**os.environ, "PNB_ACL_PATH": str(path)})
    if acl.returncode != 0 or "---" not in acl.stdout:
        return False
    me_part, sids_part = acl.stdout.split("---", 1)
    me = me_part.strip().lower()
    who = {line.strip().lower() for line in sids_part.splitlines() if line.strip()}
    return bool(me) and who == {me}


def key_file(given: str | None = None) -> Path:
    """The private update key: --key, else PNB_UPDATE_KEY, else KEY_FILE; it must exist and be readable by this account only."""
    path = Path(given or os.environ.get("PNB_UPDATE_KEY") or KEY_FILE)
    if not path.is_file():
        raise Refused(f"the private update key {path} is not there (give it with --key or PNB_UPDATE_KEY)")
    if not owner_only(path):
        raise Refused(f"the private update key {path} can be read by other accounts: make it readable by yours only, then try again")
    return path


def public_keys(folder: Path = KEYS) -> list[Path]:
    """The public update keys the builder carries, keys/update-<n>.pub."""
    found = sorted(folder.glob("update-*.pub"))
    if not found:
        raise Refused(f"{folder} holds no update-<n>.pub")
    return found


def _run(args: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run([openssl(), *args], capture_output=True, text=True)


def sign(data: bytes, key: Path) -> bytes:
    """The signature of these exact bytes with the private key at `key`."""
    with tempfile.TemporaryDirectory() as tmp:
        src, out = Path(tmp) / "data", Path(tmp) / "data.sig"
        src.write_bytes(data)
        r = _run(["dgst", "-sha256", "-sign", str(key), "-out", str(out), str(src)])
        if r.returncode != 0 or not out.is_file():
            raise Refused(f"openssl could not sign with {key}: {(r.stderr or r.stdout).strip()}")
        return out.read_bytes()


def signed_by(data: bytes, sig: bytes, keys: list[Path]) -> Path | None:
    """The public key among `keys` that checks out against these bytes and this signature, or None."""
    with tempfile.TemporaryDirectory() as tmp:
        src, sig_file = Path(tmp) / "data", Path(tmp) / "data.sig"
        src.write_bytes(data)
        sig_file.write_bytes(sig)
        for pub in keys:
            if _run(["dgst", "-sha256", "-verify", str(pub), "-signature", str(sig_file), str(src)]).returncode == 0:
                return pub
    return None


def sign_checked(data: bytes, key: Path, keys: list[Path] | None = None) -> tuple[bytes, Path]:
    """Signs, then checks the new signature as the builder will: (signature, the public key it checks out with). A private
    key whose public half the builder does not carry is refused."""
    keys = keys if keys is not None else public_keys()
    sig = sign(data, key)
    pub = signed_by(data, sig, keys)
    if pub is None:
        raise Refused(f"{key} is not one of the builder's update keys ({', '.join(p.name for p in keys)})")
    return sig, pub


def git(*args: str, repo: Path = ROOT) -> subprocess.CompletedProcess:
    return subprocess.run(["git", "-C", str(repo), *args], capture_output=True)


def keys_at(ref: str, repo: Path = ROOT) -> list[bytes] | None:
    """The public update keys a commit or tag carries (keys/update-<n>.pub); None when it carries none, as builders before
    signing. Fetches the ref from origin when it is not here."""
    if git("cat-file", "-e", f"{ref}^{{commit}}", repo=repo).returncode != 0:
        git("fetch", "-q", "origin", f"+refs/tags/{ref}:refs/tags/{ref}" if ref.startswith("v") else ref, repo=repo)
    listed = git("ls-tree", "--name-only", f"{ref}:keys", repo=repo)
    if git("cat-file", "-e", f"{ref}^{{commit}}", repo=repo).returncode != 0:
        raise Refused(f"{ref} is not in this repository or on origin")
    names = [n for n in listed.stdout.decode().split() if n.startswith("update-") and n.endswith(".pub")]
    if listed.returncode != 0 or not names:
        return None
    return [git("show", f"{ref}:keys/{n}", repo=repo).stdout for n in names]


def require_installed(data: bytes, sig: bytes, refs: dict[str, str], repo: Path = ROOT) -> list[str]:
    """Refuses a signature that a builder already published (or about to be) would not take: it must check out with the keys
    each of `refs` ({what: commit or tag}) carries. What it found, one line for each."""
    said = []
    for what, ref in refs.items():
        pems = keys_at(ref, repo)
        if pems is None:
            said.append(f"{what} ({ref}) carries no keys and checks no signature")
            continue
        with tempfile.TemporaryDirectory() as tmp:
            paths = []
            for i, pem in enumerate(pems):
                (Path(tmp) / f"{i}.pub").write_bytes(pem)
                paths.append(Path(tmp) / f"{i}.pub")
            if signed_by(data, sig, paths) is None:
                raise Refused(f"the signature does not check out with the keys {what} ({ref}) carries: those builders would "
                              "refuse it. Nothing was published")
        said.append(f"checks out with the keys {what} ({ref}) carries")
    return said


def latest_release(repo: str) -> str | None:
    """The tag of the newest builder release (pre-releases too: they are installed as well); None before the first."""
    r = subprocess.run(["gh", "release", "list", "--repo", repo, "--limit", "1000", "--json", "tagName,isDraft"],
                       capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        raise Refused(f"the releases could not be listed: {(r.stderr or r.stdout).strip()}")
    import json
    import re
    tags = [x["tagName"] for x in json.loads(r.stdout) if not x.get("isDraft")]
    versions = [(tuple(int(x) for x in m.group(1).split(".")), t) for t in tags if (m := re.fullmatch(r"v(\d+\.\d+\.\d+(?:\.\d+)?)", t))]
    return max(versions)[1] if versions else None
