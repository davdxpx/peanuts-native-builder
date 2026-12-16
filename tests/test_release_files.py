# Developed by @davdxpx
import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load(name: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / ".github" / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


release_files = load("release_files")
publish = load("publish_release")

WINDOWS = ["PeanutsBuilder-Windows-Portable-1.4.0.zip", "PeanutsBuilder-Setup-1.4.0.exe", "packer-abd711af.zip"]
LINUX = ["PeanutsBuilder-Linux-x86_64-1.4.0.AppImage", "packer-abd711af-linux-x86_64.zip"]


def folder(names: list[str]) -> Path:
    f = Path(tempfile.mkdtemp())
    for n in names:
        (f / n).write_bytes(n.encode() * 10)
    return f


def sha(f: Path, name: str) -> str:
    return hashlib.sha256((f / name).read_bytes()).hexdigest()


class ReleaseFilesTests(unittest.TestCase):
    def test_windows_keys_stay_and_linux_goes_under_its_own_key(self) -> None:
        f = folder(WINDOWS + LINUX)
        r = release_files.info(f, "1.4.0", "0.1.12", "abd711af", ("PeanutsNative-0.1.12.apk", "v0.1.12", "e" * 64))
        self.assertEqual(list(r), ["builder", "peanuts", "upstream", "files", "packer", "peanuts_apk", "linux"])
        # files names the setup and the zip alone, as 1.2's and 1.3.0's self-update want it
        self.assertEqual(r["files"], {WINDOWS[0]: sha(f, WINDOWS[0]), WINDOWS[1]: sha(f, WINDOWS[1])})
        self.assertEqual(r["packer"]["name"], "packer-abd711af.zip")
        self.assertEqual(r["linux"], {"files": {LINUX[0]: sha(f, LINUX[0])},
                                      "packer": {"name": LINUX[1], "sha256": sha(f, LINUX[1]), "size": (f / LINUX[1]).stat().st_size}})

    def test_a_hotfix_of_peanuts_native_goes_into_peanuts_full(self) -> None:
        # builders up to 1.4.5 take only MAJOR.MINOR.PATCH in peanuts
        r = release_files.info(folder(WINDOWS), "1.4.0", "0.2.2.1", "abd711af", windows_only=True)
        self.assertEqual(list(r)[:3], ["builder", "peanuts", "peanuts_full"])
        self.assertEqual((r["peanuts"], r["peanuts_full"]), ("0.2.2", "0.2.2.1"))
        self.assertIn("Peanuts Native 0.2.2**", release_files.notes("Peanuts Native {version}**", r))

    def test_a_release_without_linux_only_when_asked_for(self) -> None:
        # without the Linux files and without the run's windows_only input: no release
        with self.assertRaisesRegex(SystemExit, "--windows-only"):
            release_files.info(folder(WINDOWS), "1.4.0", "0.1.12", "abd711af")
        r = release_files.info(folder(WINDOWS), "1.4.0", "0.1.12", "abd711af", windows_only=True)
        self.assertNotIn("linux", r)
        self.assertNotIn("peanuts_apk", r)
        # asked for, but the Linux build made its files after all: they go in
        self.assertIn("linux", release_files.info(folder(WINDOWS + LINUX), "1.4.0", "0.1.12", "abd711af", windows_only=True))
        # the command line, as release-files runs it
        f = folder(WINDOWS)
        with self.assertRaises(SystemExit):
            release_files.main([str(f), "--builder", "1.4.0", "--peanuts", "0.1.12", "--upstream", "abd711af", "--commit", "c" * 40])
        release_files.main([str(f), "--builder", "1.4.0", "--peanuts", "0.1.12", "--upstream", "abd711af", "--commit", "c" * 40,
                            "--windows-only"])
        self.assertNotIn("linux", json.loads((f / "release.json").read_text(encoding="utf-8")))
        with self.assertRaises(SystemExit):
            release_files.info(folder(WINDOWS + LINUX[:1]), "1.4.0", "0.1.12", "abd711af")
        with self.assertRaises(SystemExit):
            release_files.info(folder(WINDOWS[1:] + LINUX), "1.4.0", "0.1.12", "abd711af")

    def test_the_notes_name_every_download(self) -> None:
        f = folder(WINDOWS + LINUX)
        r = release_files.info(f, "1.4.0", "0.1.12", "abd711af")
        text = release_files.notes("**{builder}** on {version} ({sha})\n```text\n{sums}\n```\n", r)
        self.assertEqual(text.splitlines()[0], "**1.4.0** on 0.1.12 (abd711af)")
        for name in [WINDOWS[0], WINDOWS[1], LINUX[0]]:
            self.assertIn(f"{sha(f, name)}  {name}", text)
        # the real template leaves no placeholder
        real = release_files.notes((ROOT / ".github" / "release-notes.md").read_text(encoding="utf-8"), r)
        self.assertNotIn("{", real.split("```")[0])

    def test_the_notes_say_whether_the_files_are_signed(self) -> None:
        r = release_files.info(folder(WINDOWS + LINUX), "1.4.0", "0.1.12", "abd711af")
        self.assertTrue(release_files.notes("{signing}", r).startswith("The files are not signed."))
        signed = release_files.notes("{signing}", r, True, "owner/repo")
        self.assertIn("SignPath Foundation", signed)
        self.assertIn("https://github.com/owner/repo#code-signing-policy", signed)

    def test_publish_takes_what_it_writes(self) -> None:
        f = folder(WINDOWS + LINUX)
        release_files.main([str(f), "--builder", "1.4.0", "--peanuts", "0.1.12", "--upstream", "abd711af", "--commit", "c" * 40,
                            "--release", "--apk", "PeanutsNative-0.1.12.apk", "v0.1.12", "e" * 64])
        meta, info = publish.check_files(f)
        self.assertEqual((meta["tag"], meta["release"]), ("v1.4.0", True))
        names = [Path(c).name for c in publish.create_command(f, meta, info)[-7:]]
        self.assertEqual(names, [*publish.files("1.4.0"), "packer-abd711af.zip", *LINUX, "release.json", "release.json.sig"])
        self.assertEqual(json.loads((f / "release.json").read_text(encoding="utf-8"))["peanuts_apk"]["tag"], "v0.1.12")


if __name__ == "__main__":
    unittest.main()
