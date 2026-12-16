# Developed by @davdxpx
import contextlib
import hashlib
import io
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / ".github" / "scripts"))
import publish_packer  # noqa: E402
import signing  # noqa: E402
from test_signing import make_key  # noqa: E402


def artifact(folder: Path, peanuts: str = "0.1.12", tag: str = "v0.1.12-1", upstream: str = "663e598b") -> Path:
    (folder / f"packer-{upstream}.zip").write_bytes(b"kit" * 100)
    (folder / "packer-meta.json").write_text(json.dumps({"peanuts": peanuts, "tag": tag, "upstream": upstream}), encoding="utf-8")
    return folder


LINUX = "packers-linux-x86_64.json"


class FakeGitHub:
    """The gh calls publish() makes, against a packer release held in memory (`assets`: {name: bytes}); an upload of a name in
    `broken` fails."""

    def __init__(self, artifacts: dict[str, Path]) -> None:
        self.artifacts, self.assets, self.exists, self.broken, self.uploads = artifacts, {}, False, set(), []

    def release_assets(self, repo: str) -> dict | None:
        return {n: {} for n in self.assets} if self.exists else None

    def gh(self, *args: str) -> str:
        if args[:2] == ("run", "view"):
            return json.dumps({"status": "completed", "conclusion": "success", "headBranch": "main", "headSha": "c" * 40,
                               "workflowName": publish_packer.WORKFLOW})
        if args[:2] == ("repo", "view"):
            return json.dumps({"defaultBranchRef": {"name": "main"}})
        if args[0] == "api" and args[1].endswith("/artifacts"):
            return json.dumps({"artifacts": [{"name": n} for n in self.artifacts]})
        if args[0] == "api" and "/compare/" in args[1]:
            return "ahead\n"
        if args[:2] == ("run", "download"):
            folder = Path(args[args.index("--dir") + 1])
            for f in self.artifacts[args[args.index("--name") + 1]].iterdir():
                shutil.copy(f, folder / f.name)
            return ""
        if args[:2] == ("release", "download"):
            name = args[args.index("--pattern") + 1]
            (Path(args[args.index("--dir") + 1]) / name).write_bytes(self.assets[name])
            return ""
        if args[:2] == ("release", "create"):
            self.exists = True
            return ""
        if args[:2] == ("release", "upload"):
            for f in [Path(a) for a in args[5:] if a != "--clobber"]:
                if f.name in self.broken:
                    raise signing.Refused(f"gh release upload failed: {f.name} broke off")
                if f.name in self.assets and "--clobber" not in args:
                    raise signing.Refused(f"gh release upload failed: {f.name} is there already")
                self.assets[f.name] = f.read_bytes()
                self.uploads.append(f.name)
            return ""
        raise AssertionError(f"unexpected gh {args}")


class PublishPackerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())
        self.key, self.pub = make_key(self.dir, "update-1")
        self.next, self.next_pub = make_key(self.dir, "update-2")
        self.other, _ = make_key(self.dir, "other")
        self.keys = [self.pub, self.next_pub]

    def test_the_kit_is_added_to_the_published_list(self) -> None:
        meta, kit = publish_packer.check_artifact(artifact(self.dir))
        old = publish_packer.listing_bytes([{"format": 1, "peanuts": "0.1.11", "upstream": "abd711af", "name": "packer-abd711af.zip",
                                             "size": 1, "sha256": "0" * 64}])
        new = json.loads(publish_packer.new_list(old, meta, kit))
        self.assertEqual([e["peanuts"] for e in new], ["0.1.11", "0.1.12"])
        self.assertEqual(new[1], {"format": 1, "peanuts": "0.1.12", "upstream": "663e598b", "name": "packer-663e598b.zip",
                                  "size": 300, "sha256": hashlib.sha256(b"kit" * 100).hexdigest()})
        # the first kit ever: no list yet
        self.assertEqual(len(json.loads(publish_packer.new_list(None, meta, kit))), 1)

    def test_a_hotfix_of_peanuts_native_is_a_version_of_its_own(self) -> None:
        meta, kit = publish_packer.check_artifact(artifact(self.dir, peanuts="0.2.2.1", tag="v0.2.2.1-1"))
        self.assertEqual(publish_packer.tag_version(meta["tag"]), "0.2.2.1")
        old = publish_packer.listing_bytes([{"format": 1, "peanuts": "0.2.2", "upstream": "7ee9f0c9", "name": "packer-7ee9f0c9.zip",
                                             "size": 1, "sha256": "0" * 64}])
        self.assertEqual([e["peanuts"] for e in json.loads(publish_packer.new_list(old, meta, kit))], ["0.2.2", "0.2.2.1"])
        for i, bad in enumerate(("0.2.2.1.1", "0.2.2.", "0.2.2.x")):
            (self.dir / f"bad{i}").mkdir()
            with self.subTest(bad), self.assertRaisesRegex(signing.Refused, "version"):
                publish_packer.check_artifact(artifact(self.dir / f"bad{i}", peanuts=bad))

    def test_a_version_listed_already_is_refused(self) -> None:
        meta, kit = publish_packer.check_artifact(artifact(self.dir))
        listed = publish_packer.new_list(None, meta, kit)
        with self.assertRaisesRegex(signing.Refused, "already"):
            publish_packer.new_list(listed, meta, kit)

    def test_an_artifact_that_is_not_one_is_refused(self) -> None:
        for kwargs, why in (({"peanuts": "0.1"}, "version"), ({"tag": "../x"}, "tag"), ({"upstream": "XYZ"}, "commit")):
            folder = self.dir / why
            folder.mkdir()
            with self.subTest(why), self.assertRaisesRegex(signing.Refused, why):
                publish_packer.check_artifact(artifact(folder, **kwargs))
        (self.dir / "nokit").mkdir()
        artifact(self.dir / "nokit")
        (self.dir / "nokit" / "packer-663e598b.zip").unlink()
        with self.assertRaisesRegex(signing.Refused, "not in the artifact"):
            publish_packer.check_artifact(self.dir / "nokit")

    def test_the_published_list_must_be_signed_with_an_update_key(self) -> None:
        listing = publish_packer.listing_bytes([])
        self.assertIsNone(publish_packer.check_signed(None, None, self.keys), "no list yet")
        with self.assertRaisesRegex(signing.Refused, "not signed"):
            publish_packer.check_signed(listing, None, self.keys)
        with self.assertRaisesRegex(signing.Refused, "does not check out"):
            publish_packer.check_signed(listing, signing.sign(listing, self.other), self.keys)
        with self.assertRaisesRegex(signing.Refused, "does not check out"):
            publish_packer.check_signed(listing + b" ", signing.sign(listing, self.key), self.keys)
        self.assertEqual(publish_packer.check_signed(listing, signing.sign(listing, self.key), self.keys), self.pub)
        self.assertEqual(publish_packer.check_signed(listing, signing.sign(listing, self.next), self.keys), self.next_pub)

    def test_adopting_checks_every_kit_on_the_release(self) -> None:
        entry = {"format": 1, "peanuts": "0.1.11", "upstream": "abd711af", "name": "packer-abd711af.zip", "size": 3,
                 "sha256": "a" * 64}
        listing = publish_packer.listing_bytes([entry])
        kits = {"packer-abd711af.zip": (3, "a" * 64)}
        commits = {"0.1.11": ["abd711af" + "0" * 32]}
        self.assertEqual(publish_packer.check_entries(listing, kits, commits), [entry])
        with self.assertRaisesRegex(signing.Refused, "not on the packer release"):
            publish_packer.check_entries(listing, {}, commits)
        with self.assertRaisesRegex(signing.Refused, "size and SHA-256"):
            publish_packer.check_entries(listing, {"packer-abd711af.zip": (3, "b" * 64)}, commits)
        with self.assertRaisesRegex(signing.Refused, "size and SHA-256"):
            publish_packer.check_entries(listing, {"packer-abd711af.zip": (4, "a" * 64)}, commits)
        # a kit whose commit no release tag of its version points at
        with self.assertRaisesRegex(signing.Refused, "no release tag of Peanuts Native 0.1.11"):
            publish_packer.check_entries(listing, kits, {"0.1.11": ["663e598b" + "0" * 32]})
        with self.assertRaisesRegex(signing.Refused, "no release tag"):
            publish_packer.check_entries(listing, kits, {})
        with self.assertRaisesRegex(signing.Refused, "not a list"):
            publish_packer.check_entries(b"{}", kits, commits)

    def test_the_version_is_its_tags(self) -> None:
        self.assertEqual(publish_packer.tag_version("v0.1.12-1"), "0.1.12")
        self.assertEqual(publish_packer.tag_version("v0.1.12"), "0.1.12")
        self.assertNotEqual(publish_packer.tag_version("v0.1.13-1"), "0.1.12")

    def test_the_list_is_written_as_packer_kit_writes_it(self) -> None:
        self.assertEqual(publish_packer.listing_bytes([{"a": 1}]), b'[\n {\n  "a": 1\n }\n]\n')

    def test_a_run_id_or_adopt(self) -> None:
        with self.assertRaises(SystemExit):
            publish_packer.main(["123", "--adopt"])
        with self.assertRaises(SystemExit):
            publish_packer.main([])


    def test_each_artifact_goes_into_its_systems_list(self) -> None:
        self.assertEqual(publish_packer.system_of("packer-kit-0.1.12"), "packers.json")
        self.assertEqual(publish_packer.system_of("packer-kit-linux-0.1.12"), "packers-linux-x86_64.json")
        self.assertEqual(publish_packer.system_of("packer-kit-0.2.2.1"), "packers.json")
        self.assertEqual(publish_packer.system_of("packer-kit-linux-0.2.2.1"), "packers-linux-x86_64.json")
        for other in ("release-1.4.0", "packer-kit-", "packer-kit-linux-", "packer-kit-0.1", "packer-kit-arm-0.1.12",
                      "packer-kit-0.2.2.1.1", "packer-kit-0.2.2."):
            self.assertIsNone(publish_packer.system_of(other), other)

    def test_the_linux_kit_goes_into_the_linux_list_only(self) -> None:
        folder = self.dir / "linux"
        folder.mkdir()
        (folder / "packer-663e598b-linux-x86_64.zip").write_bytes(b"linux" * 10)
        (folder / "packer-meta.json").write_text(json.dumps({"peanuts": "0.1.12", "tag": "v0.1.12-1", "upstream": "663e598b"}),
                                                 encoding="utf-8")
        meta, kit = publish_packer.check_artifact(folder, "packers-linux-x86_64.json")
        self.assertEqual(kit.name, "packer-663e598b-linux-x86_64.zip")
        new = json.loads(publish_packer.new_list(None, meta, kit, "packers-linux-x86_64.json"))
        self.assertEqual([e["name"] for e in new], ["packer-663e598b-linux-x86_64.zip"])
        # packers.json, which every Windows builder reads, never takes it
        with self.assertRaisesRegex(signing.Refused, "packers.json"):
            publish_packer.new_list(None, meta, kit, "packers.json")
        # nor does an artifact read for Windows find a Linux kit
        with self.assertRaisesRegex(signing.Refused, "not in the artifact"):
            publish_packer.check_artifact(folder, "packers.json")

    def test_an_unsigned_linux_list_is_named(self) -> None:
        listing = publish_packer.listing_bytes([])
        with self.assertRaisesRegex(signing.Refused, "packers-linux-x86_64.json on the packer release is not signed"):
            publish_packer.check_signed(listing, None, self.keys, name="packers-linux-x86_64.json")
        self.assertEqual(publish_packer.check_signed(listing, signing.sign(listing, self.key), self.keys,
                                                     name="packers-linux-x86_64.json"), self.pub)

    def test_a_kit_listed_already_as_the_same_file_is_done(self) -> None:
        meta, kit = publish_packer.check_artifact(artifact(self.dir))
        listed = publish_packer.new_list(None, meta, kit)
        self.assertTrue(publish_packer.listed_already(listed, meta, kit))
        self.assertFalse(publish_packer.listed_already(None, meta, kit))
        self.assertFalse(publish_packer.listed_already(publish_packer.new_list(None, {**meta, "peanuts": "0.1.11"}, kit), meta, kit))
        # the same version with another kit stays refused
        kit.write_bytes(b"other")
        with self.assertRaisesRegex(signing.Refused, "another kit of Peanuts Native 0.1.12"):
            publish_packer.listed_already(listed, meta, kit)

    def fake(self) -> FakeGitHub:
        windows, linux = self.dir / "windows", self.dir / "linux-artifact"
        for f in (windows, linux):
            f.mkdir()
        artifact(windows)
        artifact(linux)
        (linux / "packer-663e598b.zip").rename(linux / "packer-663e598b-linux-x86_64.zip")
        return FakeGitHub({"packer-kit-0.1.12": windows, "packer-kit-linux-0.1.12": linux})

    def publish(self, fake: FakeGitHub, dry_run: bool = False) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with mock.patch.object(publish_packer, "gh", fake.gh), \
                mock.patch.object(publish_packer, "release_assets", fake.release_assets), \
                mock.patch.object(publish_packer, "upstream_says", return_value=("663e598b" + "0" * 32, "v0.1.12-1")), \
                mock.patch.object(publish_packer, "installed", return_value=[]), \
                mock.patch.object(signing, "public_keys", return_value=self.keys), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = publish_packer.publish("owner/repo", "1", self.key, dry_run)
        return code, out.getvalue(), err.getvalue()

    def test_a_refused_system_never_stops_the_other(self) -> None:
        fake = self.fake()
        fake.exists = True
        fake.assets[LINUX] = publish_packer.listing_bytes([])  # published once without its signature
        code, _, err = self.publish(fake, dry_run=True)
        self.assertEqual((code, fake.uploads), (1, []))
        code, out, err = self.publish(fake)
        self.assertEqual(code, 1)
        self.assertIn(f"{LINUX}: not published: {LINUX} on the packer release is not signed", err)
        self.assertIn("packers.json: published packer-663e598b.zip", out)
        # within the system the kit goes first, then its list and the signature
        self.assertEqual(fake.uploads, ["packer-663e598b.zip", "packers.json", "packers.json.sig"])
        self.assertEqual(signing.signed_by(fake.assets["packers.json"], fake.assets["packers.json.sig"], self.keys), self.pub)
        self.assertEqual(fake.assets[LINUX], publish_packer.listing_bytes([]))

    def test_a_run_again_finishes_what_broke_off(self) -> None:
        fake = self.fake()
        fake.broken = {LINUX}
        code, out, err = self.publish(fake)
        self.assertEqual(code, 1)
        self.assertIn(f"{LINUX}: not published: the upload broke off", err)
        self.assertIn("packer-663e598b-linux-x86_64.zip", fake.assets)
        self.assertNotIn(LINUX, fake.assets)
        # the Windows kit is listed now, the same file: done, not refused; the Linux kit is there already, only its list goes up
        fake.broken, fake.uploads = set(), []
        code, out, err = self.publish(fake)
        self.assertEqual((code, err), (0, ""))
        self.assertIn("packers.json: listed already, the same kit", out)
        self.assertEqual(fake.uploads, [LINUX, f"{LINUX}.sig"])
        self.assertEqual([e["name"] for e in json.loads(fake.assets[LINUX])], ["packer-663e598b-linux-x86_64.zip"])
        self.assertEqual(signing.signed_by(fake.assets[LINUX], fake.assets[f"{LINUX}.sig"], self.keys), self.pub)
        # and once more: nothing left to do
        fake.uploads = []
        self.assertEqual(self.publish(fake)[0], 0)
        self.assertEqual(fake.uploads, [])


if __name__ == "__main__":
    unittest.main()
