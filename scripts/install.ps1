# Installs scry and scryned from this checkout on Windows (spec 022,
# Install). See scripts/install.sh, which this mirrors.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install.ps1 [-Prefix DIR] [-Bin DIR]
#
#   -Prefix DIR  where both programs go (default: %USERPROFILE%\.local\bin)
#   -Bin DIR     install the scry.exe and scryned.exe in DIR instead of
#                building them with `cargo build --release`
#
# Both programs are installed together, replacing the scry.exe and
# scryned.exe in the prefix. A running daemon keeps running with its
# sessions: Windows refuses to replace a running program, so a running
# scry.exe or scryned.exe is renamed to *.exe.old beside it, and *.exe.old
# files are deleted at the next install once nothing runs them; no other
# copies are kept. The script prints the installed versions, says when the
# prefix is not on PATH, and repeats what the installed `scry version` notes
# about the running daemon: `scry daemon retire` when it is older, and
# `scry daemon stop` too when it speaks another protocol.

param(
    [string]$Prefix = '',
    [string]$Bin = ''
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$programs = @('scry', 'scryned')

function Say([string]$Text) { Write-Host "install: $Text" }

if (-not $Prefix) {
    if (-not $env:USERPROFILE) { throw 'USERPROFILE is not set; give -Prefix' }
    $Prefix = Join-Path $env:USERPROFILE '.local\bin'
}
if (-not $Bin) {
    Say 'building scry and scryned (release)'
    $app = Join-Path $repo 'app'
    Push-Location $app
    try {
        & cargo build --release -p scry -p scryned
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    } finally {
        Pop-Location
    }
    # CARGO_TARGET_DIR, when set, is where cargo built them, relative to app\.
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    if (-not [System.IO.Path]::IsPathRooted($target)) { $target = Join-Path $app $target }
    $Bin = Join-Path $target 'release'
}
$Bin = (Resolve-Path -LiteralPath $Bin).Path
foreach ($program in $programs) {
    if (-not (Test-Path -LiteralPath (Join-Path $Bin "$program.exe") -PathType Leaf)) {
        throw "no $program.exe in $Bin"
    }
}

New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
# Through GetFullPath, as each PATH entry is below: Windows PowerShell's
# expands a short (8.3) name such as RUNNER~1, so the prefix must be
# expanded the same way to match an entry naming it.
$Prefix = [System.IO.Path]::GetFullPath((Resolve-Path -LiteralPath $Prefix).Path).TrimEnd('\')

# The copies an earlier install renamed aside, once nothing runs them.
foreach ($program in $programs) {
    $old = Join-Path $Prefix "$program.exe.old"
    if (Test-Path -LiteralPath $old) {
        try {
            Remove-Item -LiteralPath $old -Force
        } catch {
            Say "$program.exe.old still runs; the next install deletes it"
        }
    }
}

# Each program is copied beside its old one and moved into place. A running
# one cannot be deleted but can be renamed, and keeps running as *.exe.old.
foreach ($program in $programs) {
    $target = Join-Path $Prefix "$program.exe"
    $new = Join-Path $Prefix ".$program.exe.installing"
    try {
        Copy-Item -LiteralPath (Join-Path $Bin "$program.exe") -Destination $new -Force
        if (Test-Path -LiteralPath $target) {
            try {
                Remove-Item -LiteralPath $target -Force
            } catch {
                $old = "$target.old"
                if (Test-Path -LiteralPath $old) {
                    throw "$program.exe and $program.exe.old both run; end them with ``scry daemon retire --rev REV`` or ``scry daemon stop --rev REV``, the revision ``scry daemon inspect`` shows, and install again"
                }
                Move-Item -LiteralPath $target -Destination $old
                Say "$program.exe runs, so it is now $program.exe.old, which keeps running; the next install deletes it once nothing runs it"
            }
        }
        Move-Item -LiteralPath $new -Destination $target
    } finally {
        if (Test-Path -LiteralPath $new) { Remove-Item -LiteralPath $new -Force }
    }
}
Say "installed scry and scryned in $Prefix"

$scry = Join-Path $Prefix 'scry.exe'
$scryned = Join-Path $Prefix 'scryned.exe'
& $scry --version
if ($LASTEXITCODE -ne 0) { throw "$scry --version failed" }
& $scryned version
if ($LASTEXITCODE -ne 0) { throw "$scryned version failed" }

$onPath = $false
foreach ($entry in ($env:PATH -split ';')) {
    if (-not $entry) { continue }
    try {
        $full = [System.IO.Path]::GetFullPath([Environment]::ExpandEnvironmentVariables($entry)).TrimEnd('\')
    } catch {
        continue
    }
    if ($full -ieq $Prefix) { $onPath = $true }
}
if (-not $onPath) {
    Say "$Prefix is not on PATH; add it to your user Path in Edit environment variables for your account, then open a new terminal"
}

# The installed scry compares the scryned installed beside it with the
# running daemon; its notes say what to do about an older one. Its standard
# error is dropped, which Windows PowerShell turns into errors unless they
# only continue.
$savedBin = $env:SCRYNED_BIN
$savedPreference = $ErrorActionPreference
$env:SCRYNED_BIN = $scryned
$ErrorActionPreference = 'Continue'
try {
    $version = & $scry version 2>$null
} finally {
    $ErrorActionPreference = $savedPreference
    $env:SCRYNED_BIN = $savedBin
}
foreach ($line in @($version)) {
    if ("$line".StartsWith("note`t")) { Say ("$line".Substring(5)) }
}
