# Developed by @davdxpx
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
        self.assertEqual(signing.key_file(str(self.current)), self.current)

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
