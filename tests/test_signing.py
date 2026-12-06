# Developed by @davdxpx
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / ".github" / "scripts"))
import signing  # noqa: E402


def make_key(folder: Path, name: str) -> tuple[Path, Path]:
    """A throwaway P-256 key pair, as the owner's keys are made: (private PEM, public PEM)."""
    private, public = folder / f"{name}.pem", folder / f"{name}.pub"
    subprocess.run([signing.openssl(), "ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", str(private)],
                   check=True, capture_output=True)
    subprocess.run([signing.openssl(), "ec", "-in", str(private), "-pubout", "-out", str(public)], check=True, capture_output=True)
    return private, public


def restrict(path: Path) -> None:
    """Readable by this account only, as the owner's key file is."""
    if os.name == "nt":
        me = subprocess.run(["whoami"], capture_output=True, text=True).stdout.strip()
        subprocess.run(["icacls", str(path), "/inheritance:r", "/grant:r", f"{me}:F"], check=True, capture_output=True)
    else:
        path.chmod(0o600)


class SigningTests(unittest.TestCase):
    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())
        self.current, self.current_pub = make_key(self.dir, "update-1")
        self.next, self.next_pub = make_key(self.dir, "update-2")
        self.other, self.other_pub = make_key(self.dir, "other")
        self.keys = [self.current_pub, self.next_pub]
        self.data = b'{"builder": "1.3.1"}\n'

    def test_a_signature_checks_out_with_the_key_that_made_it(self) -> None:
        sig = signing.sign(self.data, self.current)
        self.assertEqual(signing.signed_by(self.data, sig, self.keys), self.current_pub)
        self.assertEqual(sig[0], 0x30, "DER, as the builder reads it")

    def test_changed_bytes_or_another_key_do_not_check_out(self) -> None:
        sig = signing.sign(self.data, self.current)
        self.assertIsNone(signing.signed_by(self.data + b" ", sig, self.keys))
        self.assertIsNone(signing.signed_by(self.data, signing.sign(self.data, self.other), self.keys))
        self.assertIsNone(signing.signed_by(self.data, b"not DER", self.keys))

    def test_the_next_key_after_a_rotation(self) -> None:
        sig, pub = signing.sign_checked(self.data, self.next, self.keys)
        self.assertEqual(pub, self.next_pub)
        self.assertEqual(signing.signed_by(self.data, sig, [self.next_pub]), self.next_pub)

    def test_a_key_the_builder_does_not_carry_is_refused(self) -> None:
        with self.assertRaisesRegex(signing.Refused, "not one of the builder's update keys"):
            signing.sign_checked(self.data, self.other, self.keys)

    def test_a_missing_key_file_is_refused(self) -> None:
        with self.assertRaisesRegex(signing.Refused, "is not there"):
            signing.key_file(str(self.dir / "none.pem"))
        restrict(self.current)
        self.assertEqual(signing.key_file(str(self.current)), self.current)

    def test_a_key_file_others_can_read_is_refused(self) -> None:
        key = self.dir / "shared.pem"
        key.write_bytes(self.current.read_bytes())
        if os.name != "nt":
            key.chmod(0o644)
        # a new file on Windows takes its folder's ACL, which names more accounts than this one
        self.assertFalse(signing.owner_only(key))
        with self.assertRaisesRegex(signing.Refused, "can be read by other accounts"):
            signing.key_file(str(key))
        restrict(key)
        self.assertTrue(signing.owner_only(key))
        self.assertEqual(signing.key_file(str(key)), key)

    def test_the_error_names_the_key_file_but_never_its_contents(self) -> None:
        key = self.dir / "open.pem"
        key.write_bytes(self.current.read_bytes())
        if os.name != "nt":
            key.chmod(0o644)
        with self.assertRaises(signing.Refused) as e:
            signing.key_file(str(key))
        self.assertIn(str(key), str(e.exception))
        self.assertNotIn("PRIVATE", str(e.exception))

    def test_a_signature_installed_builders_would_refuse_is_refused(self) -> None:
        repo = self.dir / "repo"
        git = lambda *a: subprocess.run(["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@t", *a],
                                        check=True, capture_output=True)
        repo.mkdir()
        git("init", "-q")
        (repo / "README").write_text("before signing")
        git("add", "-A")
        git("commit", "-q", "-m", "a builder without keys")
        git("tag", "v1.3.0")
        (repo / "keys").mkdir()
        (repo / "keys" / "update-1.pub").write_bytes(self.current_pub.read_bytes())
        (repo / "keys" / "update-2.pub").write_bytes(self.next_pub.read_bytes())
        git("add", "-A")
        git("commit", "-q", "-m", "keys")
        git("tag", "v1.3.1")
        self.assertIsNone(signing.keys_at("v1.3.0", repo))
        self.assertEqual(len(signing.keys_at("v1.3.1", repo)), 2)
        good = signing.sign(self.data, self.current)
        said = signing.require_installed(self.data, good, {"the latest release": "v1.3.1", "the old one": "v1.3.0"}, repo)
        self.assertEqual(said, ["checks out with the keys the latest release (v1.3.1) carries",
                                "the old one (v1.3.0) carries no keys and checks no signature"])
        # the next key, after a rotation: still a key the installed builders carry
        signing.require_installed(self.data, signing.sign(self.data, self.next), {"the latest release": "v1.3.1"}, repo)
        # a key only this working tree knows, not the builders out there: refused before anything is published
        with self.assertRaisesRegex(signing.Refused, "would refuse it"):
            signing.require_installed(self.data, signing.sign(self.data, self.other), {"the latest release": "v1.3.1"}, repo)
        with self.assertRaisesRegex(signing.Refused, "not in this repository"):
            signing.require_installed(self.data, good, {"a commit": "0" * 40}, repo)

    def test_the_builder_carries_two_update_keys(self) -> None:
        keys = signing.public_keys()
        self.assertEqual([k.name for k in keys], ["update-1.pub", "update-2.pub"])
        self.assertNotEqual(keys[0].read_bytes(), keys[1].read_bytes())
        # the same files the Rust builder compiles in
        rust = (signing.KEYS.parent / "crates" / "base" / "src" / "signature.rs").read_text(encoding="utf-8")
        for k in keys:
            self.assertIn(f"keys/{k.name}", rust)


if __name__ == "__main__":
    unittest.main()
