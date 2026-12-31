# Developed by @davdxpx
# Swaps the portable builder's folder for the new one once the builder has closed, then starts it (docs/specs/self-update.md).
# The old folder stays as <folder>.old until the new builder starts and removes it. If the swap fails, the old builder starts again.
param([int]$Wait = 0, [string]$Root, [string]$New, [int]$Tries = 60)

$ErrorActionPreference = 'Stop'
$name = Split-Path -Leaf $Root
$old = "$Root.old"
# started by the builder, this process works in the program folder, and Windows renames no folder a process works in: it works
# beside it instead (this script can sit inside it too, when the data folder does)
$parent = Split-Path -Parent $Root
if (-not $parent) { $parent = $Root }
Set-Location -LiteralPath $parent
[Environment]::CurrentDirectory = $parent

function Fail-Swap([string]$msg, [int]$code) {
    try { Set-Content -LiteralPath (Join-Path $Root 'update-swap-failed.txt') -Value $msg -Encoding UTF8 } catch {}
    Start-Builder
    exit $code
}
function Start-Builder { $exe = Join-Path $Root 'PeanutsBuilder.exe'; if (Test-Path -LiteralPath $exe) { Start-Process -FilePath $exe -WorkingDirectory $Root } }

if ($Wait) { Wait-Process -Id $Wait -Timeout 120 -ErrorAction SilentlyContinue }
if (Test-Path -LiteralPath $old) {
    try { Remove-Item -LiteralPath $old -Recurse -Force } catch { Fail-Swap "Could not remove old folder $old ($($_.Exception.Message))" 3 }
}

# files of the closing builder can stay locked for a moment
$moved = $false
for ($i = 0; $i -lt $Tries -and -not $moved; $i++) {
    try { Rename-Item -LiteralPath $Root -NewName "$name.old"; $moved = $true } catch { Start-Sleep -Milliseconds 500 }
}
if (-not $moved) { Fail-Swap "Could not replace $Root because files stayed in use." 1 }

try { Rename-Item -LiteralPath $New -NewName $name }
catch { Rename-Item -LiteralPath $old -NewName $name; Fail-Swap "Could not move $New into place ($($_.Exception.Message))" 2 }
Start-Builder
