# Installs scry and scryned from this checkout on Windows (spec 022,
# Install). See scripts/install.sh, which this mirrors.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install.ps1 [-Only scry|scryned] [-Prefix DIR] [-Bin DIR]
#
#   -Only NAME   build and install one program: scry, the client, or
#                scryned, the daemon (default: both)
#   -Prefix DIR  where the programs go (default: %USERPROFILE%\.local\bin)
#   -Bin DIR     install the programs in DIR instead of building them with
#                `cargo build --release`
#
# What is installed replaces the same program in the prefix, and with -Only
# the other program there is left alone. A running daemon keeps running with its
# sessions: Windows refuses to replace a running program, so a running
# scry.exe or scryned.exe is renamed to *.exe.old beside it, and *.exe.old
# files are deleted at the next install once nothing runs them; no other
# copies are kept. The script prints the installed versions, says when the
# prefix is not on PATH, and repeats what the installed `scry version` notes
# about the running daemon: `scry daemon retire` when it is older, and
# `scry daemon stop` too when it speaks another protocol.

param(
    [ValidateSet('', 'scry', 'scryned')]
    [string]$Only = '',
    [string]$Prefix = '',
    [string]$Bin = ''
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$programs = if ($Only) { @($Only) } else { @('scry', 'scryned') }
$named = $programs -join ' and '

function Say([string]$Text) { Write-Host "install: $Text" }

if (-not $Prefix) {
    if (-not $env:USERPROFILE) { throw 'USERPROFILE is not set; give -Prefix' }
    $Prefix = Join-Path $env:USERPROFILE '.local\bin'
}
if (-not $Bin) {
    Say "building $named (release)"
    $app = Join-Path $repo 'app'
    Push-Location $app
    try {
        $packages = $programs | ForEach-Object { "--package=$_" }
        & cargo build --release $packages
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
Say "installed $named in $Prefix"

$scry = Join-Path $Prefix 'scry.exe'
$scryned = Join-Path $Prefix 'scryned.exe'
if ($programs -contains 'scry') {
    & $scry --version
    if ($LASTEXITCODE -ne 0) { throw "$scry --version failed" }
}
if ($programs -contains 'scryned') {
    & $scryned version
    if ($LASTEXITCODE -ne 0) { throw "$scryned version failed" }
}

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

# The scry in the prefix compares the scryned beside it with the running
# daemon; its notes say what to do about an older one. Without a scry that
# runs there is nothing to ask, and without a scryned it looks for one as it
# always does. Its standard
# error is dropped, which Windows PowerShell turns into errors unless they
# only continue.
$savedBin = $env:SCRYNED_BIN
$savedPreference = $ErrorActionPreference
if (Test-Path -LiteralPath $scryned) { $env:SCRYNED_BIN = $scryned }
$version = @()
$ErrorActionPreference = 'Continue'
try {
    if (Test-Path -LiteralPath $scry) { $version = & $scry version 2>$null }
} catch {
    $version = @()
} finally {
    $ErrorActionPreference = $savedPreference
    $env:SCRYNED_BIN = $savedBin
}
foreach ($line in @($version)) {
    if ("$line".StartsWith("note`t")) { Say ("$line".Substring(5)) }
}
