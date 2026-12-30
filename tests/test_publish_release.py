# Developed by @davdxpx
import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("publish_release", Path(__file__).resolve().parents[1] / ".github" / "scripts" / "publish_release.py")
publish = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publish)


IMAGE, LINUX_KIT = "PeanutsBuilder-Linux-x86_64-1.1.0.AppImage", "packer-abd711af-linux-x86_64.zip"


def artifact(folder: Path, notes: str = "**Peanuts Native Builder 1.1.0**\n\n```text\nab  x\n```\n", tag: str = "v1.1.0", packer: bool = False,
             linux: bool = False) -> Path:
    files = {}
    extra = {}
    if packer:
        (folder / "packer-abd711af.zip").write_bytes(b"packer" * 100)
        extra["packer"] = {"name": "packer-abd711af.zip", "sha256": hashlib.sha256(b"packer" * 100).hexdigest(), "size": 600}
    if linux:
        (folder / IMAGE).write_bytes(b"appimage")
        (folder / LINUX_KIT).write_bytes(b"linux" * 10)
        extra["linux"] = {"files": {IMAGE: hashlib.sha256(b"appimage").hexdigest()},
                          "packer": {"name": LINUX_KIT, "sha256": hashlib.sha256(b"linux" * 10).hexdigest(), "size": 50}}
    for name in publish.files("1.1.0"):
        (folder / name).write_bytes(name.encode() * 100)
        files[name] = hashlib.sha256((folder / name).read_bytes()).hexdigest()
    (folder / "release.json").write_text(json.dumps({"builder": "1.1.0", "peanuts": "0.1.11", "upstream": "abd711af", "files": files, **extra}), encoding="utf-8")
    (folder / "release-meta.json").write_text(json.dumps({"tag": tag, "title": "Peanuts Native Builder 1.1.0",
                                                          "commit": "c" * 40, "release": True}), encoding="utf-8-sig")
    (folder / "release-notes.md").write_text(notes, encoding="utf-8")
    return folder


class PublishReleaseTests(unittest.TestCase):
    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())

    def test_good_files_give_the_gh_command(self) -> None:
        meta, info = publish.check_files(artifact(self.dir))
        cmd = publish.create_command(self.dir, meta, info)
        self.assertEqual(cmd[:6], ["release", "create", "v1.1.0", "--target", "c" * 40, "--title"])
        self.assertEqual([Path(c).name for c in cmd[-4:]], [*publish.files("1.1.0"), "release.json", "release.json.sig"])
        self.assertEqual(info["peanuts"], "0.1.11")

    def test_a_changed_file_is_refused(self) -> None:
        artifact(self.dir)
        (self.dir / publish.files("1.1.0")[0]).write_bytes(b"changed")
        with self.assertRaisesRegex(publish.Refused, "does not match"):
            publish.check_files(self.dir)

    def test_a_tag_that_is_not_the_version_is_refused(self) -> None:
        with self.assertRaisesRegex(publish.Refused, "tag"):
            publish.check_files(artifact(self.dir, tag="v1.0.9"))

    def test_notes_with_a_placeholder_are_refused(self) -> None:
        with self.assertRaisesRegex(publish.Refused, "placeholder"):
            publish.check_files(artifact(self.dir, notes="**Peanuts Native Builder {builder}**\n"))

    def test_notes_with_prose_braces_are_allowed(self) -> None:
        publish.check_files(artifact(self.dir, notes="**Peanuts Native Builder 1.1.0**\n\nFixed `{app_dir}` path handling.\n"))

    def test_the_packer_kit_is_checked_and_published(self) -> None:
        meta, info = publish.check_files(artifact(self.dir, packer=True))
        cmd = publish.create_command(self.dir, meta, info)
        self.assertEqual([Path(c).name for c in cmd[-5:]], [*publish.files("1.1.0"), "packer-abd711af.zip", "release.json",
                                                            "release.json.sig"])

    def test_a_changed_packer_kit_is_refused(self) -> None:
        artifact(self.dir, packer=True)
        (self.dir / "packer-abd711af.zip").write_bytes(b"changed")
        with self.assertRaisesRegex(publish.Refused, "packer"):
            publish.check_files(self.dir)


    def test_the_linux_files_are_checked_and_published(self) -> None:
        meta, info = publish.check_files(artifact(self.dir, packer=True, linux=True))
        cmd = publish.create_command(self.dir, meta, info)
        self.assertEqual([Path(c).name for c in cmd[-7:]],
                         [*publish.files("1.1.0"), "packer-abd711af.zip", IMAGE, LINUX_KIT, "release.json", "release.json.sig"])

    def test_wrong_linux_files_are_refused(self) -> None:
        for change, words in (
            (lambda f: (f / IMAGE).write_bytes(b"changed"), "does not match"),
            (lambda f: (f / LINUX_KIT).write_bytes(b"changed"), "does not match"),
            (lambda f: (f / IMAGE).unlink(), "not in the artifact"),
        ):
            folder = Path(tempfile.mkdtemp())
            artifact(folder, packer=True, linux=True)
            change(folder)
            with self.assertRaisesRegex(publish.Refused, words):
                publish.check_files(folder)
        # release.json naming another file, or a Windows kit as the Linux one
        for linux in ({"files": {IMAGE: "0" * 64, "other.AppImage": "0" * 64}}, {"files": {}}, "x"):
            folder = artifact(Path(tempfile.mkdtemp()), linux=True)
            info = json.loads((folder / "release.json").read_text(encoding="utf-8"))
            info["linux"] = linux
            (folder / "release.json").write_text(json.dumps(info), encoding="utf-8")
            with self.assertRaisesRegex(publish.Refused, "linux"):
                publish.check_files(folder)
        folder = artifact(Path(tempfile.mkdtemp()), packer=True, linux=True)
        info = json.loads((folder / "release.json").read_text(encoding="utf-8"))
        info["linux"]["packer"]["name"] = "packer-abd711af.zip"
        (folder / "release.json").write_text(json.dumps(info), encoding="utf-8")
        with self.assertRaisesRegex(publish.Refused, "linux packer"):
            publish.check_files(folder)

    def test_release_json_is_signed_as_it_is(self) -> None:
        from test_signing import make_key
        artifact(self.dir)
        keys = Path(tempfile.mkdtemp())
        key, pub = make_key(keys, "update-1")
        other, _ = make_key(keys, "other")
        before = (self.dir / "release.json").read_bytes()
        sig, got = publish.signing.sign_checked(before, key, [pub])
        self.assertEqual(got, pub)
        # sign_release checks against the keys the builder carries (keys/): a throwaway key is not one of them
        with self.assertRaisesRegex(publish.Refused, "not one of the builder's update keys"):
            publish.sign_release(self.dir, other)
        self.assertFalse((self.dir / "release.json.sig").exists(), "nothing is written for a refused key")
        self.assertEqual((self.dir / "release.json").read_bytes(), before, "the bytes signed are the bytes published")


if __name__ == "__main__":
    unittest.main()
