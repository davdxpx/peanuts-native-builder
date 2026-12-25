# Developed by @davdxpx
"""Gives a Windows program the UTF-8 code page and long paths, as its application manifest: utf8_manifest.py <program.exe>...

nximport_cli takes its files through main's argv and fopen and prints their names, all in the PC's ANSI code page: a name with a
character that code page lacks could not be opened, and one it has came back as bytes the builder does not read as UTF-8 (#88).
Windows 10 1903 and newer give a program with this manifest UTF-8 for all three. MinGW links a manifest of its own as
language 0, which Windows takes first: this one goes in its place."""

import ctypes
import subprocess
import sys
import tempfile
from ctypes import wintypes
from pathlib import Path

MANIFEST = b"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
</assembly>
"""
RT_MANIFEST, PROGRAM = 24, 1


def embed(exe: Path) -> None:
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.BeginUpdateResourceW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
    k.BeginUpdateResourceW.restype = wintypes.HANDLE
    k.UpdateResourceW.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, wintypes.WORD, ctypes.c_char_p, wintypes.DWORD]
    k.EndUpdateResourceW.argtypes = [wintypes.HANDLE, wintypes.BOOL]
    handle = k.BeginUpdateResourceW(str(exe), False)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    if not k.UpdateResourceW(handle, RT_MANIFEST, PROGRAM, 0, MANIFEST, len(MANIFEST)) or not k.EndUpdateResourceW(handle, False):
        raise ctypes.WinError(ctypes.get_last_error())


def check(exe: Path) -> None:
    """The importer opens names no single ANSI code page holds, and prints them back in UTF-8."""
    with tempfile.TemporaryDirectory() as tmp:
        keys = Path(tmp, "prod.keys")
        keys.write_text(f"header_key = {'00' * 32}\nkey_area_key_application_00 = {'00' * 16}\n", encoding="ascii")
        for name in ("plain.nsp", "Pok\u00e9mon\u2122\ufe0e.nsp", "Bio\ua789 x.nsp", "\u30bc\u30eb\u30c0.nsp"):
            Path(tmp, name).write_bytes(b"PFS0" + bytes(12))
            said = subprocess.run([str(exe.resolve()), "--keys", str(keys), "probe", name], cwd=tmp, capture_output=True).stderr
            if f"{name}: too small" not in said.decode("utf-8", "replace"):
                sys.exit(f"{exe}: {ascii(name)} was not opened: {said!r}")


for arg in sys.argv[1:]:
    embed(Path(arg))
    check(Path(arg))
    print(f"{arg}: UTF-8 and long paths")
