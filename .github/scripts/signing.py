# Developed by @davdxpx
"""The update signature (docs/specs/signing.md): ECDSA P-256 over the SHA-256 of a file's exact bytes, DER-encoded, as
`openssl dgst -sha256 -sign` writes it. The builder checks it with the public keys in keys/ (crates/base/src/signature.rs).

Signing runs only on the owner's PC: the private key is never on GitHub. Its path comes from --key, else PNB_UPDATE_KEY,
else KEY_FILE below. Needs openssl (Git for Windows brings one).
"""
from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

KEYS = Path(__file__).resolve().parents[2] / "keys"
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


def key_file(given: str | None = None) -> Path:
    """The private update key: --key, else PNB_UPDATE_KEY, else KEY_FILE; it must exist."""
    path = Path(given or os.environ.get("PNB_UPDATE_KEY") or KEY_FILE)
    if not path.is_file():
        raise Refused(f"the private update key {path} is not there (give it with --key or PNB_UPDATE_KEY)")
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
