# The Scry TUI sandbox for Windows (spec 014). See
# specs/014-tui-prototype-plan.md and scripts/tui-sandbox.sh, which this
# mirrors.
#
#   powershell -ExecutionPolicy Bypass -File scripts\tui-sandbox.ps1 [-Reset] [-Empty] [-NoTui] [-Keep] [-Dir DIR] [-Bin DIR] [<scry tui options>]
#   powershell -ExecutionPolicy Bypass -File scripts\tui-sandbox.ps1 -Stop [-Only alpha|beta]
#
# Two daemons, alpha and beta, each with its own state, settings and runtime
# directories, a fixture repository and projects, and a shell and a fixture
# agent launch profile. Scry connection profiles for both live in the
# sandbox's own client directory: alpha on the local route, beta on a pinned
# WSS route, as a remote workspace is reached. Then `scry tui` runs, and the
# daemons stop when it exits.
#
#   -Reset    stop the daemons and rebuild the sandbox from the fixtures
#   -Empty    the daemons, their launch profiles and the fixture folders
#             under work\, but no connection profiles, projects or roots
#             (spec 018), so `scry tui` opens on its empty states. A sandbox
#             set up the other way is rebuilt, as is an empty one run
#             without -Empty.
#   -NoTui    set up and start the daemons, print how to run `scry tui`
#             against them, and leave them running (-Stop stops them)
#   -Keep     leave the daemons running after `scry tui` exits
#   -Stop     stop both daemons, or the one -Only names
#   -Dir DIR  the sandbox directory (default: app\target\tui-sandbox)
#   -Bin DIR  take scry.exe and scryned.exe from DIR instead of building them
#
# Nothing here reads or changes your own daemon, settings, workspaces,
# connection profiles, credentials or Recycle Bin: each daemon's Trash is a
# folder in the sandbox, alpha\trash and beta\trash.

param(
    [switch]$Reset,
    [switch]$Empty,
    [switch]$NoTui,
    [switch]$Keep,
    [switch]$Stop,
    [ValidateSet('', 'alpha', 'beta')][string]$Only = '',
    [string]$Dir = '',
    [string]$Bin = '',
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$TuiArgs = @()
)

$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$repo = Split-Path -Parent $here
$fixtures = Join-Path $repo 'app\integration-tests\fixtures'
if (-not $Dir) { $Dir = Join-Path $repo 'app\target\tui-sandbox' }
New-Item -ItemType Directory -Force -Path $Dir | Out-Null
$Dir = (Resolve-Path -LiteralPath $Dir).Path

function Say([string]$Text) { Write-Host "tui-sandbox: $Text" }

function Test-Scryned([string]$Id) {
    $process = Get-Process -Id $Id -ErrorAction SilentlyContinue
    return [bool]($process -and $process.ProcessName -eq 'scryned')
}
# Whether a daemon holds the workspace's writer lock: scryned locks the whole
# file, so even its first byte cannot be locked here.
function Test-Locked([string]$Name) {
    $lock = Join-Path $Dir "$Name\state\scryned.lock"
    if (-not (Test-Path -LiteralPath $lock)) { return $false }
    try { $stream = [IO.File]::Open($lock, 'Open', 'ReadWrite', 'ReadWrite') } catch { return $true }
    try {
        $stream.Lock(0, 1)
        $stream.Unlock(0, 1)
        return $false
    } catch { return $true } finally { $stream.Dispose() }
}
# The daemon serving one sandbox workspace: by its PID file, else, while a
# daemon holds the workspace's lock, the newest running scryned its log
# names, since a daemon `scry tui` or Reconnect started has no PID file.
function Get-SandboxPid([string]$Name) {
    $file = Join-Path $Dir "$Name\pid"
    if (Test-Path -LiteralPath $file) {
        $id = (Get-Content -LiteralPath $file -Raw).Trim()
        if ($id -and (Test-Scryned $id)) { return $id }
    }
    $log = Join-Path $Dir "$Name\state\scryned.log"
    if (-not (Test-Path -LiteralPath $log) -or -not (Test-Locked $Name)) { return $null }
    $logged = @(Select-String -LiteralPath $log -Pattern ' scryned\[(\d+)\]: ' |
        ForEach-Object { $_.Matches[0].Groups[1].Value })
    [array]::Reverse($logged)
    foreach ($id in ($logged | Select-Object -Unique)) {
        if (Test-Scryned $id) { return $id }
    }
    return $null
}
function Test-Running([string]$Name) {
    return [bool](Get-SandboxPid $Name)
}
function Stop-Daemon([string]$Name) {
    $id = Get-SandboxPid $Name
    if ($id) {
        Stop-Process -Id $id -Force
        Wait-Process -Id $id -Timeout 5 -ErrorAction SilentlyContinue
        Say "stopped $Name ($id)"
    }
    Remove-Item -LiteralPath (Join-Path $Dir "$Name\pid") -Force -ErrorAction SilentlyContinue
}

if ($Stop) {
    $names = if ($Only) { @($Only) } else { @('alpha', 'beta') }
    foreach ($name in $names) { Stop-Daemon $name }
    exit 0
}

if (-not $Bin) {
    Say 'building scry and scryned'
    Push-Location (Join-Path $repo 'app')
    try {
        & cargo build -q -p scry -p scryned
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    } finally { Pop-Location }
    $Bin = Join-Path $repo 'app\target\debug'
}
$Bin = (Resolve-Path -LiteralPath $Bin).Path
$scry = Join-Path $Bin 'scry.exe'
$scryned = Join-Path $Bin 'scryned.exe'
if (-not ((Test-Path -LiteralPath $scry) -and (Test-Path -LiteralPath $scryned))) {
    Write-Error "tui-sandbox: no scry.exe and scryned.exe in $Bin"
    exit 2
}

# Each command sees only the sandbox's directories.
Remove-Item Env:SCRYNED_RUNTIME_DIR -ErrorAction SilentlyContinue
Remove-Item Env:SCRYNE_SESSION_ID -ErrorAction SilentlyContinue
$env:SCRYNE_CLIENT_DIR = Join-Path $Dir 'client'
$env:SCRYNE_CREDENTIAL_STORE = 'file'
$env:SCRYNED_BIN = $scryned
function Use-Daemon([string]$Name) {
    $env:SCRYNED_STATE_DIR = Join-Path $Dir "$Name\state"
    $env:SCRYNED_CONFIG = Join-Path $Dir "$Name\settings.toml"
    $env:SCRYNED_TEST_TRASH_DIR = Join-Path $Dir "$Name\trash"
}
function Get-Descriptor([string]$Name) {
    Get-Content -LiteralPath (Join-Path $Dir "$Name\state\run\endpoint.json") -Raw | ConvertFrom-Json
}

function Start-Daemon([string]$Name) {
    $running = Get-SandboxPid $Name
    if ($running) {
        # Kept in its PID file, as one this script started is.
        Set-Content -LiteralPath (Join-Path $Dir "$Name\pid") -Value $running
        return
    }
    Use-Daemon $Name
    $descriptor = Join-Path $Dir "$Name\state\run\endpoint.json"
    Remove-Item -LiteralPath $descriptor -Force -ErrorAction SilentlyContinue
    $process = Start-Process -FilePath $scryned -ArgumentList 'serve', '--detached' -WindowStyle Hidden -PassThru
    Set-Content -LiteralPath (Join-Path $Dir "$Name\pid") -Value $process.Id
    for ($i = 0; $i -lt 150; $i++) {
        if ((Test-Path -LiteralPath $descriptor) -and (Get-Item -LiteralPath $descriptor).Length -gt 0) {
            Say "started $Name ($($process.Id))"
            return
        }
        if (-not (Test-Running $Name)) { break }
        Start-Sleep -Milliseconds 100
    }
    $log = Join-Path $Dir "$Name\state\scryned.log"
    if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 20 | ForEach-Object { Write-Host $_ } }
    Write-Error "tui-sandbox: $Name did not start; see $log"
    exit 1
}

# Settings with a shell and the fixture agent; beta's listener keeps the
# port its first start chose, so its WSS profile stays valid.
function Write-Settings([string]$Name, [string]$Address) {
    # A TOML literal string: the path's backslashes stay as they are.
    $agent = "'" + (Join-Path $Dir 'fixtures\fixture-agent.ps1') + "'"
    $text = @"
# Written by scripts/tui-sandbox.ps1 for the $Name sandbox workspace.
# Only the sandbox's own launch profiles: no agent or shell detected on
# this machine's PATH, so a run lists what the tests' sandbox lists.
profileDetection.enabled = false

[[listeners]]
address = "$Address"

[profiles.shell]
name = "Shell"
kind = "shell"
icon = "shell"

[profiles.fixture-agent]
name = "Fixture agent"
kind = "program"
program = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $agent]
agent = true
restore = "resume"
resumeFallback = "resumed"
icon = "agent"
"@
    [IO.File]::WriteAllText((Join-Path $Dir "$Name\settings.toml"), $text)
}

function Invoke-FixtureGit([string]$Path, [string[]]$GitArgs) {
    $all = @('-C', $Path, '-c', 'init.defaultBranch=main', '-c', 'commit.gpgsign=false', '-c', 'core.autocrlf=false',
        '-c', 'user.name=Sandbox', '-c', 'user.email=sandbox@example.invalid') + $GitArgs
    & git @all | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "git $GitArgs failed in $Path" }
}

# The fixture repository, with the files of fixtures\<name> when there is
# such a folder (beacon's release.zip): committed and pushed, then an
# unpushed commit, a staged change, an unstaged change and an untracked file.
function New-Repository([string]$Work, [string]$Name) {
    New-Item -ItemType Directory -Force -Path $Work | Out-Null
    $path = Join-Path $Work $Name
    Copy-Item -Recurse -LiteralPath (Join-Path $fixtures 'repo') -Destination $path
    $own = Join-Path $fixtures $Name
    if (Test-Path -LiteralPath $own -PathType Container) {
        Copy-Item -Recurse -Force -Path (Join-Path $own '*') -Destination $path
    }
    $remote = Join-Path $Work "$Name-remote.git"
    & git init -q --bare $remote | Out-Null
    Invoke-FixtureGit $path 'init', '-q'
    Invoke-FixtureGit $path 'add', '-A'
    Invoke-FixtureGit $path 'commit', '-q', '-m', 'Fixture documents'
    Invoke-FixtureGit $path 'remote', 'add', 'origin', $remote
    Invoke-FixtureGit $path 'push', '-q', '-u', 'origin', 'main'
    [IO.File]::WriteAllText((Join-Path $path 'CHANGELOG.md'), "# Changelog`n`n- Unpushed: the sandbox fixtures.`n")
    Invoke-FixtureGit $path 'add', 'CHANGELOG.md'
    Invoke-FixtureGit $path 'commit', '-q', '-m', 'Add a changelog (unpushed)'
    [IO.File]::AppendAllText((Join-Path $path 'docs\design.md'), "`n- [ ] A staged task`n")
    Invoke-FixtureGit $path 'add', 'docs/design.md'
    [IO.File]::AppendAllText((Join-Path $path 'README.md'), "`nAn unstaged line.`n")
    [IO.File]::WriteAllText((Join-Path $path 'TODO.md'), "# To do`n`nUntracked.`n")
}

function Invoke-Scry([string[]]$ScryArgs) {
    $output = & $scry @ScryArgs
    if ($LASTEXITCODE -ne 0) { throw "scry $ScryArgs failed" }
    return $output
}
# Registers a folder as a root, discovers its repository and makes a project.
function Add-Project([string]$Connection, [string]$Name, [string]$Path) {
    $root = ((Invoke-Scry @('--connection', $Connection, 'root', 'add', $Path)) -split "`t")[0]
    Invoke-Scry @('--connection', $Connection, 'git', 'discover', $root) | Out-Null
    Invoke-Scry @('--connection', $Connection, 'project', 'add', $Name, '--root', $root) | Out-Null
    Say "${Connection}: project $Name at $Path"
}

function Initialize-Sandbox {
    Say "setting up $Dir"
    # scryned and scry make their own state and client directories, this
    # user's alone: a directory made here by an elevated PowerShell would be
    # the Administrators', which they refuse.
    foreach ($sub in 'alpha', 'beta', 'fixtures') {
        New-Item -ItemType Directory -Force -Path (Join-Path $Dir $sub) | Out-Null
    }
    Copy-Item -LiteralPath (Join-Path $fixtures 'fixture-agent.ps1') -Destination (Join-Path $Dir 'fixtures')
    New-Repository (Join-Path $Dir 'work\alpha') 'atlas'
    Copy-Item -Recurse -LiteralPath (Join-Path $fixtures 'notes') -Destination (Join-Path $Dir 'work\alpha\notes')
    New-Repository (Join-Path $Dir 'work\beta') 'beacon'
    Write-Settings 'alpha' '127.0.0.1:0'
    Write-Settings 'beta' '127.0.0.1:0'
    Start-Daemon 'alpha'
    Start-Daemon 'beta'
    $beta = Get-Descriptor 'beta'
    $port = ($beta.url -replace '^wss://[^:]+:', '') -replace '/rpc$', ''
    Write-Settings 'beta' "127.0.0.1:$port"
    if ($Empty) {
        Set-Content -LiteralPath (Join-Path $Dir 'ready') -Value 'empty'
        Say "no connection profiles, projects or roots; the fixture folders are in $(Join-Path $Dir 'work')"
        return
    }

    Use-Daemon 'alpha'
    $secret = & $scryned token new --label tui-sandbox | Select-Object -Last 1
    $secret | & $scry login alpha | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'login alpha failed' }
    Use-Daemon 'beta'
    $secret = & $scryned token new --label tui-sandbox | Select-Object -Last 1
    $secret | & $scry login beta --url $beta.url --workspace $beta.workspaceId --pin "sha256:$($beta.spkiSha256)" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'login beta failed' }
    Use-Daemon 'alpha'
    Invoke-Scry @('use', 'alpha') | Out-Null
    Say "profiles: alpha (local route), beta (WSS route $($beta.url))"

    Add-Project 'alpha' 'atlas' (Join-Path $Dir 'work\alpha\atlas')
    Add-Project 'alpha' 'notes' (Join-Path $Dir 'work\alpha\notes')
    Add-Project 'beta' 'beacon' (Join-Path $Dir 'work\beta\beacon')
    New-Item -ItemType File -Force -Path (Join-Path $Dir 'ready') | Out-Null
}

# Only a directory this script made, or an empty one, is ever cleared.
$marker = Join-Path $Dir '.tui-sandbox'
if ((Get-ChildItem -LiteralPath $Dir -Force | Measure-Object).Count -gt 0 -and -not (Test-Path -LiteralPath $marker)) {
    Write-Error "tui-sandbox: $Dir is not empty and not a sandbox; give another -Dir"
    exit 2
}
# `ready` holds `empty` for an -Empty sandbox; another kind is rebuilt.
$wanted = if ($Empty) { 'empty' } else { 'full' }
$ready = Join-Path $Dir 'ready'
if ((Test-Path -LiteralPath $ready) -and -not $Reset) {
    $made = if ((Get-Content -LiteralPath $ready -Raw) -match '^\s*empty\s*$') { 'empty' } else { 'full' }
    if ($made -ne $wanted) {
        Say "$Dir was set up $made; rebuilding it $wanted"
        $Reset = $true
    }
}
if ($Reset) {
    Stop-Daemon 'alpha'
    Stop-Daemon 'beta'
    Remove-Item -LiteralPath (Join-Path $Dir 'ready') -Force -ErrorAction SilentlyContinue
}
if (Test-Path -LiteralPath (Join-Path $Dir 'ready')) {
    Start-Daemon 'alpha'
    Start-Daemon 'beta'
} else {
    Get-ChildItem -LiteralPath $Dir -Force | Remove-Item -Recurse -Force
    New-Item -ItemType File -Force -Path $marker | Out-Null
    Initialize-Sandbox
}

# `scry` reads the local route's descriptor from alpha's directories.
Use-Daemon 'alpha'
if ($NoTui) {
    Say 'ready. Run the TUI against it with:'
    Write-Host ''
    Write-Host "  `$env:SCRYNE_CLIENT_DIR = '$env:SCRYNE_CLIENT_DIR'; `$env:SCRYNE_CREDENTIAL_STORE = 'file'"
    Write-Host "  `$env:SCRYNED_STATE_DIR = '$env:SCRYNED_STATE_DIR'; `$env:SCRYNED_CONFIG = '$env:SCRYNED_CONFIG'"
    Write-Host "  `$env:SCRYNED_TEST_TRASH_DIR = '$env:SCRYNED_TEST_TRASH_DIR'"
    Write-Host "  `$env:SCRYNED_BIN = '$scryned'; & '$scry' tui"
    Write-Host ''
    # The hints stop this sandbox's daemons: with the -Dir it was given.
    $stopWith = if ($PSBoundParameters.ContainsKey('Dir')) { "$PSCommandPath -Dir '$Dir' -Stop" } else { "$PSCommandPath -Stop" }
    Write-Host "Stop one daemon with ``$stopWith -Only beta``, both with ``$stopWith``."
    if ($Empty) {
        $beta = Get-Descriptor 'beta'
        Write-Host ''
        Write-Host "Beta, for the WSS URL route of Add workspace: URL $($beta.url),"
        Write-Host "workspace ID $($beta.workspaceId), pin sha256:$($beta.spkiSha256)."
        Write-Host 'Mint its token secret with:'
        Write-Host ''
        Write-Host "  `$env:SCRYNED_STATE_DIR = '$(Join-Path $Dir 'beta\state')'; `$env:SCRYNED_CONFIG = '$(Join-Path $Dir 'beta\settings.toml')'"
        Write-Host "  & '$scryned' token new --label tui-sandbox"
    }
    exit 0
}

& $scry tui @TuiArgs
$status = $LASTEXITCODE
if (-not $Keep) {
    Stop-Daemon 'alpha'
    Stop-Daemon 'beta'
}
exit $status
