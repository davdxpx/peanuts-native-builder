# Developed by @davdxpx
# The setup's uninstaller, unsigned, for a signer outside Inno Setup (docs/specs/signing.md, The code signature). With
# SignedUninstaller=yes, a SignedUninstallerDir and no SignTool, ISCC writes the uninstaller it needs into that folder as
# uninst-<version>-<hash>.e32 and stops, as Inno Setup's help describes; once that file is signed under the same name, a second
# ISCC run with the same settings takes it into the setup. This runs the first pass and copies the file to <Out>\unins.exe
# (signers go by the extension), with its name in the folder in <Out>\unins.name.
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $Dir,
    [Parameter(Mandatory)] [string] $Out
)

$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Dir, $Out | Out-Null
Get-ChildItem $Dir -Filter *.e32 | Remove-Item -Force
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" /Q "/DMyAppVersion=$Version" "/DSignedUninstallerDir=$Dir" "/O$env:RUNNER_TEMP" /Fpass-1 installer\PeanutsBuilder.iss
"ISCC's first pass ended with $LASTEXITCODE (it stops there by design, asking for the signed uninstaller)"
$e32 = @(Get-ChildItem $Dir -Filter *.e32)
if ($e32.Count -ne 1) { throw "ISCC wrote $($e32.Count) uninstallers into $Dir, not one" }
Copy-Item $e32[0].FullName (Join-Path $Out 'unins.exe')
Set-Content -NoNewline -Encoding ascii (Join-Path $Out 'unins.name') $e32[0].Name
"unsigned uninstaller: $($e32[0].Name)"
$global:LASTEXITCODE = 0
