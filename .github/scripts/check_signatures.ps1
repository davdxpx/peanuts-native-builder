# Developed by @davdxpx
# Checks the Authenticode signatures CI made (docs/specs/signing.md): each file given and the setup with `signtool verify /pa`,
# then the uninstaller after a silent install of the setup into a temporary folder, which is uninstalled again. Fails on the first
# file without a valid signature. -Publisher, when given, must be the signer's name. Prints who signed, and each file's product
# name and version (SignPath Foundation signs only files that carry the project's).
param(
    [Parameter(Mandatory)] [string] $Setup,
    [string[]] $Files = @(),
    [string] $Publisher = ''
)

$ErrorActionPreference = 'Stop'
$signtool = if ($env:SIGNTOOL) { $env:SIGNTOOL } else {
    (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
        Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1).FullName
}

function Test-Signed([string] $file) {
    & $signtool verify /pa /q $file | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "$file carries no valid signature" }
    $signer = (Get-AuthenticodeSignature $file).SignerCertificate.GetNameInfo('SimpleName', $false)
    if ($Publisher -and $signer -ne $Publisher) { throw "$file is signed by '$signer', not '$Publisher'" }
    $info = (Get-Item $file).VersionInfo
    "signed by ${signer}: $(Split-Path -Leaf $file) (product '$($info.ProductName)', version '$($info.ProductVersion)')"
}

foreach ($f in @($Files) + $Setup) { Test-Signed $f }

# the uninstaller exists only once installed: install silently, look, uninstall
$dir = Join-Path $env:RUNNER_TEMP "pnb-setup-check"
$p = Start-Process -FilePath $Setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOICONS', "/DIR=`"$dir`"" -PassThru -Wait
if ($p.ExitCode -ne 0) { throw "the setup did not install (exit $($p.ExitCode))" }
Start-Sleep -Seconds 2
# a silent install starts the builder again ([Run] for updates): close it
Get-Process PeanutsBuilder -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$dir\*" } | Stop-Process -Force
try {
    $uninstaller = Join-Path $dir 'unins000.exe'
    if (Test-Path $uninstaller) {
        Test-Signed $uninstaller
    }
} finally {
    $u = Start-Process -FilePath (Join-Path $dir 'unins000.exe') -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru -Wait
    "uninstalled (exit $($u.ExitCode))"
}
