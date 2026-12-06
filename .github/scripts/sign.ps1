# Developed by @davdxpx
# Authenticode signature for the files given (docs/specs/signing.md, The code signature), SHA-256. Inno Setup calls it for the
# setup and its uninstaller (its SignTool), the workflow for the program. What signs comes from the environment:
#   PNB_SIGN=azure  Azure Artifact Signing through signtool and its dlib: SIGNING_DLIB, SIGNING_ENDPOINT, SIGNING_ACCOUNT,
#                   SIGNING_PROFILE; signed in with `azure/login` before (OIDC, no secret). Time stamped.
#   PNB_SIGN=test   a throwaway certificate in Cert:\CurrentUser\My, by its thumbprint SIGNING_THUMBPRINT (the pull request check).
# SIGNTOOL may name signtool.exe; else the newest of the Windows SDK is taken.
param([Parameter(Mandatory, ValueFromRemainingArguments)] [string[]] $Files)

$ErrorActionPreference = 'Stop'

function Find-SignTool {
    if ($env:SIGNTOOL) { return $env:SIGNTOOL }
    $found = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
    if (-not $found) { throw "signtool.exe was not found (Windows SDK)" }
    return $found.FullName
}

function Get-Needed([string] $name) {
    $value = [Environment]::GetEnvironmentVariable($name)
    if (-not $value) { throw "$name is not set" }
    return $value
}

$signtool = Find-SignTool
switch ($env:PNB_SIGN) {
    'azure' {
        $metadata = Join-Path ([IO.Path]::GetTempPath()) "pnb-signing-metadata.json"
        [ordered]@{
            Endpoint = Get-Needed 'SIGNING_ENDPOINT'
            CodeSigningAccountName = Get-Needed 'SIGNING_ACCOUNT'
            CertificateProfileName = Get-Needed 'SIGNING_PROFILE'
        } | ConvertTo-Json | Set-Content -Encoding utf8NoBOM $metadata
        $how = @('/fd', 'SHA256', '/tr', 'http://timestamp.acs.microsoft.com', '/td', 'SHA256',
                 '/dlib', (Get-Needed 'SIGNING_DLIB'), '/dmdf', $metadata)
    }
    'test' {
        $how = @('/fd', 'SHA256', '/s', 'My', '/sha1', (Get-Needed 'SIGNING_THUMBPRINT'))
    }
    default { throw "PNB_SIGN is '$env:PNB_SIGN': azure or test" }
}

foreach ($file in $Files) {
    & $signtool sign /v @how $file
    if ($LASTEXITCODE -ne 0) { throw "signtool could not sign $file (exit $LASTEXITCODE)" }
}
