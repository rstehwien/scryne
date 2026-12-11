# Scryne's platform rows on Windows: the steps no integration test reaches.
# See docs/platform-testing.md, "The rows scripts".
#
#   powershell -ExecutionPolicy Bypass -File rows.ps1 [-Manual] [-Keep] [-Suite <program> | -SkipSuite] [<bin>]
#   powershell -ExecutionPolicy Bypass -File rows.ps1 -SshHost <user@host> -RemoteScry <path> [-Manual] [-Keep] [<bin>]
#   powershell -ExecutionPolicy Bypass -File rows.ps1 -Restart start|check [<bin>]
#   powershell -ExecutionPolicy Bypass -File rows.ps1 -Prereqs [-SshHost user@host,...] [<bin>]
#
# <bin> holds scry.exe and scryned.exe: $HOME\scryne-bin by default.
#
# First it runs the integration suite against <bin> (SCRYNE_TEST_BIN): from
# a checkout, `cargo test -p scryne-integration-tests`; -Suite names another
# runner, run with no arguments. Then it drives a daemon through `scry` and
# writes every command, its output, a PASS, FAIL or SKIP per check, and the
# result to .\scryne-rows-windows-<route>-<time>.log. With no route, the
# daemon is an isolated one from <bin>, stopped at the end. -SshHost uses
# your daemon on that host (W19, W20): the run touches only what it makes
# and removes it at the end.
#
# -Manual adds the steps a person does, and says what to do in this window
# before each: colour, resizing and Edit in an interactive attach, the agent
# CLI (-Agent, `claude` by default), `scry edit` in Microsoft Edit, and
# closing a tab and a window. -Keep leaves the scratch directories.
#
# -Restart is W18, in two runs around a sign-out or a restart of Windows:
# `start` leaves a daemon running `ping -t` in a session, and `check`, run
# afterwards, records what survived, resumes the session and cleans up.
#
# -Prereqs starts no daemon: it checks W01's prerequisites on this machine
# and, with -SshHost, on each host, and writes .\scryne-prereqs-<time>.log.

param(
    [Parameter(Position = 0)][string]$Bin,
    [switch]$Manual,
    [switch]$Keep,
    # A string, not an array: `powershell -File` passes "a,b" as one.
    [string]$SshHost = '',
    [string]$RemoteScry = '',
    [string]$Agent = 'claude',
    [ValidateSet('', 'start', 'check')][string]$Restart = '',
    [switch]$Prereqs,
    [string]$Suite = '',
    [switch]$SkipSuite
)

$ErrorActionPreference = 'Continue'
$script:passed = 0
$script:failed = 0
$script:skipped = 0
$script:out = ''
$script:code = 0
$completed = $false

function Show-Usage {
    Get-Content $PSCommandPath -TotalCount 7 | Select-Object -Skip 3 | ForEach-Object { $_ -replace '^# ?', '' } | Write-Host
}

# --- logging and checks ------------------------------------------------------

function Say([string]$Text) {
    Write-Host $Text
    Add-Content -LiteralPath $Log -Value $Text -Encoding UTF8
}
function Pass([string]$What) { Say "PASS  $What"; $script:passed++ }
function Fail([string]$What, [string]$Why = '') {
    if ($Why) { Say "FAIL  ${What}: $Why" } else { Say "FAIL  $What" }
    $script:failed++
}
function Skip([string]$What, [string]$Why = '') {
    if ($Why) { Say "SKIP  ${What}: $Why" } else { Say "SKIP  $What" }
    $script:skipped++
}
function Check([string]$What, [bool]$Ok, [string]$Why = '') { if ($Ok) { Pass $What } else { Fail $What $Why } }
function Section([string]$Title) { Say ''; Say "== $Title" }
function Write-Result {
    Say ''
    if (-not $completed) {
        Say "RESULT  INTERRUPTED ($($script:passed) passed, $($script:failed) failed, $($script:skipped) skipped before it stopped)"
    } elseif ($script:failed -eq 0) {
        Say "RESULT  PASSED ($($script:passed) checks, $($script:skipped) skipped)"
    } else {
        Say "RESULT  FAILED ($($script:failed) of $($script:passed + $script:failed) checks, $($script:skipped) skipped)"
    }
    Say "Log: $Log"
}
# A question for the person running the test; the answer is logged.
function Ask([string]$Item) {
    $answer = Read-Host "  $Item passed? [y/n/s=skipped]"
    Add-Content -LiteralPath $Log -Value "  ${Item}: $answer" -Encoding UTF8
    if ($answer -like 'y*') { Pass "manual: $Item" }
    elseif ($answer -like 's*') { Skip "manual: $Item" }
    else { Fail "manual: $Item" }
}
function Wait-Enter([string]$Text) {
    [void](Read-Host "  $Text")
}

# --- W01 prerequisites -------------------------------------------------------

# The first line a program prints for $VersionArgs, and where it is; $null
# when it is not on the path.
function Get-Tool([string]$Name, [string[]]$VersionArgs) {
    $command = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $command) { return $null }
    $first = & $command.Source @VersionArgs 2>&1 | Select-Object -First 1 | ForEach-Object { "$_" }
    return @{ Path = $command.Source; Version = "$first".Trim() }
}
function Test-Tool([string]$What, [string]$Name, [string[]]$VersionArgs, [string]$Install) {
    $tool = Get-Tool $Name $VersionArgs
    if ($tool) { Pass "$What`: $($tool.Version) ($($tool.Path))" } else { Fail $What "``$Name`` not found; install: $Install" }
    return [bool]$tool
}

if ($Prereqs) {
    $Log = Join-Path (Get-Location).Path ('scryne-prereqs-{0}.log' -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
    if (-not $Bin) { $Bin = Join-Path $HOME 'scryne-bin' }
    $hosts = @($SshHost -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })

    Section 'W01 prerequisites on this machine'
    $os = Get-CimInstance Win32_OperatingSystem
    Say ('date      ' + (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))
    $osLine = "{0} {1} (build {2}), {3}" -f $os.Caption, $os.Version, $os.BuildNumber, $env:PROCESSOR_ARCHITECTURE
    if ([int]$os.BuildNumber -ge 22000) { Pass "Windows 11: $osLine" } else { Fail 'Windows 11' "$osLine is not Windows 11 (build 22000 or later)" }
    if ($PSVersionTable.PSVersion.Major -eq 5) {
        Pass "Windows PowerShell $($PSVersionTable.PSVersion)"
    } else {
        Fail 'Windows PowerShell 5.1' "this is PowerShell $($PSVersionTable.PSVersion); run the test in powershell.exe"
    }
    if ($env:WT_SESSION) { Pass 'running in Windows Terminal' } else { Fail 'running in Windows Terminal' 'WT_SESSION is not set; open Windows Terminal' }

    foreach ($name in 'scryned.exe', 'scry.exe') {
        $exe = Join-Path $Bin $name
        if (Test-Path $exe) {
            $hash = (Get-FileHash -Algorithm SHA256 $exe).Hash.ToLower()
            Pass "$exe sha256 $hash"
        } else {
            Fail $name "not in $Bin; copy the CI artifact or app\target\release there (Get the binaries)"
        }
    }

    [void](Test-Tool 'Git for Windows' 'git' @('--version') 'winget install --id Git.Git -e')
    [void](Test-Tool 'Microsoft Edit' 'edit' @('--version') 'winget install --id Microsoft.Edit -e')
    if (-not (Get-Command claude -CommandType Application -ErrorAction SilentlyContinue) -and (Test-Path "$HOME\.local\bin\claude.exe")) {
        Fail 'Claude Code' "$HOME\.local\bin\claude.exe is installed but not on the path; open a new window"
    } elseif (Test-Tool 'Claude Code' 'claude' @('--version') 'irm https://claude.ai/install.ps1 | iex, then a new window') {
        Say '      not checked: that it is signed in; run `claude` once'
    }
    $ssh = Test-Tool 'OpenSSH Client' 'ssh' @('-V') 'Settings > System > Optional features > OpenSSH Client'

    # A key in ssh-agent, or a key file (which must then have no passphrase).
    $keys = @(Get-ChildItem (Join-Path $HOME '.ssh') -Filter 'id_*' -ErrorAction SilentlyContinue | Where-Object { $_.Extension -ne '.pub' } | ForEach-Object Name)
    $sshAgent = Get-Service ssh-agent -ErrorAction SilentlyContinue
    $agentKeys = 0
    if ($ssh -and $sshAgent -and $sshAgent.Status -eq 'Running') {
        $agentKeys = @(& ssh-add -l 2>$null | Where-Object { $_ -match 'SHA256:' }).Count
    }
    $agentState = if ($sshAgent) { "ssh-agent $($sshAgent.Status.ToString().ToLower()), $agentKeys key(s)" } else { 'no ssh-agent service' }
    if ($agentKeys -gt 0) {
        Pass "SSH key for W19-W21: $agentState"
    } elseif ($keys.Count -gt 0) {
        Pass "SSH key for W19-W21: $($keys -join ', ') in ~\.ssh ($agentState; a key outside the agent must have no passphrase)"
    } else {
        Fail 'SSH key for W19-W21' "no key in ~\.ssh and $agentState; ssh-keygen -t ed25519, then give the hosts ~\.ssh\id_ed25519.pub"
    }

    if ($hosts.Count -eq 0) {
        Say ''
        Say 'SKIP  the hosts'' side: pass -SshHost dev@ubuntu,dev@mac to check it'
        $script:skipped++
    }
    foreach ($target in $hosts) {
        Section "W01 prerequisites on $target"
        if (-not $ssh) { Fail "ssh $target" 'no OpenSSH Client'; continue }
        # BatchMode: no password or host-key prompt, so either one missing fails.
        $text = & ssh -o BatchMode=yes -o ConnectTimeout=10 $target exit 2>&1 | ForEach-Object { "$_" }
        if ($LASTEXITCODE -ne 0) {
            Fail "ssh $target" (($text -join ' ').Trim() + "; run ssh $target exit once to accept its host key, and check it accepts your key")
            continue
        }
        Pass "ssh $target (key accepted, host key known)"
        # No double quotes: Windows PowerShell drops them from native arguments.
        $probe = 'for f in scry scryned; do test -x ~/scryne-bin/$f || echo missing:~/scryne-bin/$f; done; command -v openssl >/dev/null || echo missing:openssl; ~/scryne-bin/scryned version 2>/dev/null; true'
        $text = @(& ssh -o BatchMode=yes -o ConnectTimeout=10 $target $probe 2>&1 | ForEach-Object { "$_".Trim() } | Where-Object { $_ })
        $missing = @($text | Where-Object { $_ -like 'missing:*' } | ForEach-Object { $_.Substring(8) })
        if ($missing.Count -eq 0) {
            Pass "$target has scry, scryned and OpenSSL: $(($text | Where-Object { $_ -like 'scryned *' }) -join ' ')"
        } else {
            Fail "$target prerequisites" ("missing " + ($missing -join ', '))
        }
    }
    $completed = $true
    Write-Result
    if ($script:failed -eq 0) { exit 0 } else { exit 1 }
}

# --- the binaries and the route ------------------------------------------------

if (-not $Bin) { $Bin = Join-Path $HOME 'scryne-bin' }
if (-not (Test-Path (Join-Path $Bin 'scry.exe')) -or -not (Test-Path (Join-Path $Bin 'scryned.exe'))) {
    Write-Host "no scry.exe and scryned.exe in $Bin"
    Show-Usage
    exit 2
}
if ($SshHost -and -not $RemoteScry) { Write-Host '-SshHost needs -RemoteScry: the path of scry on that host, beside its scryned'; exit 2 }
if ($SshHost -and $Restart) { Write-Host '-Restart runs on the local route only'; exit 2 }
$B = (Resolve-Path $Bin).Path
$Scry = Join-Path $B 'scry.exe'
$Scryned = Join-Path $B 'scryned.exe'
$Route = 'local'
if ($SshHost) { $Route = 'ssh' }
$Local = ($Route -eq 'local')
# Daemons this binary was already running: the run stops only those it starts.
$Before = @(Get-Process scryned -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $Scryned } | ForEach-Object Id)

# Runs a program, shows it and its output, keeps the output in $script:out
# and the exit code in $script:code, and returns whether it exited 0.
function Run([string]$Exe, [string[]]$Arguments) {
    Say ('$ ' + (Split-Path $Exe -Leaf) + ' ' + ($Arguments -join ' '))
    $text = @(& $Exe @Arguments 2>&1 | ForEach-Object { "$_" })
    $script:code = $LASTEXITCODE
    $script:out = ($text -join "`n").TrimEnd()
    foreach ($line in $text) { Say "  $line" }
    if ($script:code -ne 0) { Say "  (exit $($script:code))" }
    return ($script:code -eq 0)
}
# `Scry ls` runs scry.exe through Run. Quote '--': PowerShell drops it.
function Scry { [void](Run $Scry ([string[]]$args)) }
# Field $N (1-based) of the tab-separated line of $script:out whose first
# field is $Id.
function Field([string]$Id, [int]$N) {
    foreach ($line in ($script:out -split "`n")) {
        $parts = $line -split "`t"
        if ($parts[0] -eq $Id -and $parts.Count -ge $N) { return $parts[$N - 1].Trim() }
    }
    return ''
}
# Field $N of line $L of $script:out.
function Nth([int]$L, [int]$N) {
    $lines = @($script:out -split "`n")
    if ($lines.Count -lt $L) { return '' }
    $parts = $lines[$L - 1] -split "`t"
    if ($parts.Count -lt $N) { return '' }
    return $parts[$N - 1].Trim()
}
function Has([string]$Pattern) { return [regex]::IsMatch($script:out, $Pattern, 'Multiline') }
function Wait-Until([int]$Seconds, [scriptblock]$Test) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $Test) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return [bool](& $Test)
}
function Get-TextBytes([string]$Text) { return (New-Object Text.UTF8Encoding $false).GetBytes($Text) }

# The session's field $N in a fresh `scry ls`: 2 revision, 3 state, 4 control.
function Get-SessionField([string]$Id, [int]$N) {
    foreach ($line in @(& $Scry ls 2>$null)) {
        $parts = "$line" -split "`t"
        if ($parts[0] -eq $Id -and $parts.Count -ge $N) { return $parts[$N - 1] }
    }
    return ''
}
function Test-Running([string]$Id) { return ((Get-SessionField $Id 3) -eq 'running') }
function Test-Exited([string]$Id) { return ((Get-SessionField $Id 3) -like 'exited:*') }
function New-Session([string[]]$Command) {
    if (Run $Scry (@('new', '--cwd', $Work, '--label', $Label, '--') + $Command)) {
        $id = ($script:out -split "`n")[-1].Trim()
        $script:Mine += $id
        return $id
    }
    return ''
}

# The daemons from this binary that the run started, and everything they run.
function Get-Ours {
    return @(Get-Process scryned -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $Scryned -and $Before -notcontains $_.Id })
}
function Get-Descendants([int]$Parent) {
    $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue)
    $found = @()
    $queue = @($Parent)
    while ($queue.Count -gt 0) {
        $next = @()
        foreach ($id in $queue) {
            foreach ($child in ($all | Where-Object { $_.ParentProcessId -eq $id })) {
                $found += [int]$child.ProcessId
                $next += [int]$child.ProcessId
            }
        }
        $queue = $next
    }
    return $found
}
function Stop-Ours {
    $daemons = Get-Ours
    foreach ($daemon in $daemons) {
        $children = Get-Descendants $daemon.Id
        Stop-Process -Id $daemon.Id -Force -ErrorAction SilentlyContinue
        foreach ($child in $children) { Stop-Process -Id $child -Force -ErrorAction SilentlyContinue }
    }
    return $daemons.Count
}

# A PowerShell command that gives a new window this run's environment, for
# -EncodedCommand (Windows Terminal reads `;` in its own command line).
function Get-EncodedCommand([string]$Command) {
    $setup = @()
    foreach ($name in 'SCRYNED_STATE_DIR', 'SCRYNED_CONFIG', 'SCRYNE_CLIENT_DIR') {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ($value) { $setup += "`$env:$name = '$($value -replace "'", "''")'" }
        else { $setup += "Remove-Item Env:$name -ErrorAction SilentlyContinue" }
    }
    $setup += 'Remove-Item Env:SCRYNED_RUNTIME_DIR, Env:SCRYNE_CREDENTIAL_STORE, Env:SCRYNED_BIN, Env:SCRYNE_SESSION_ID -ErrorAction SilentlyContinue'
    $text = ($setup -join '; ') + '; ' + $Command
    return [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($text))
}
# Opens a new Windows Terminal tab (or a window) running $Command.
function Open-Tab([string]$Command) {
    $encoded = Get-EncodedCommand $Command
    $wt = Get-Command wt.exe -ErrorAction SilentlyContinue
    if ($env:WT_SESSION -and $wt) {
        & $wt.Source -w 0 nt powershell.exe -NoExit -EncodedCommand $encoded
        return 'tab'
    }
    Start-Process powershell.exe -ArgumentList '-NoExit', '-EncodedCommand', $encoded | Out-Null
    return 'window'
}

# --- the daemon's host -------------------------------------------------------

# A shell script run by `sh` on the SSH host. Base64, so no quoting or line
# ending is changed on the way.
function Invoke-Unix([string]$Script) {
    Say ('  host$ ' + ($Script -split "`n")[0])
    $encoded = [Convert]::ToBase64String((Get-TextBytes ($Script -replace "`r", '')))
    $text = @(& ssh -T -o BatchMode=yes $SshHost "echo $encoded | base64 -d | sh" 2>&1 | ForEach-Object { "$_" })
    $script:hostCode = $LASTEXITCODE
    return $text
}
# A path on the daemon's host, below the run's directory there.
function Get-HostPath([string]$Relative) {
    if ($Local) { return (Join-Path $D ($Relative -replace '/', '\')) }
    return "$D/$Relative"
}
# Writes exactly $Text (UTF-8) to a file on the daemon's host, as another
# program would.
function Set-HostText([string]$Path, [string]$Text) {
    if ($Local) {
        $bytes = Get-TextBytes $Text
        [IO.File]::WriteAllBytes($Path, $bytes)
        Say "  host: wrote $($bytes.Length) bytes to $Path"
        return
    }
    $encoded = [Convert]::ToBase64String((Get-TextBytes $Text))
    [void](Invoke-Unix "echo $encoded | base64 -d > '$Path'")
}
function Get-HostText([string]$Path) {
    if ($Local) { return [IO.File]::ReadAllText($Path) }
    # Base64, so the bytes come back exactly.
    $encoded = (Invoke-Unix "base64 < '$Path'") -join ''
    return [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($encoded))
}

# --- attaching through pipes ---------------------------------------------------

function Read-Screen([string]$Path) {
    try {
        $stream = New-Object IO.FileStream($Path, 'Open', 'Read', 'ReadWrite')
        $reader = New-Object IO.StreamReader($stream, (New-Object Text.UTF8Encoding $false))
        $text = $reader.ReadToEnd()
        $reader.Close()
        return $text
    } catch { return '' }
}
# The screen without escape sequences or whitespace, so text wrapped across
# rows still matches.
function Read-Bare([string]$Path) {
    $text = Read-Screen $Path
    $text = $text -replace "\x1b\[[0-9;?]*[ -/]*[@-~]", '' -replace "\x1b\][^\x07\x1b]*(\x07|\x1b\\)", ''
    return ($text -replace '\s', '')
}
function Start-Attach([string]$Session, [string]$Name) {
    $screen = Join-Path $W "$Name.screen"
    Say "`$ scry attach $Session   (through pipes; screen in $Name.screen)"
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $Scry
    $info.Arguments = "attach $Session"
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    # Process.Start writes the console input encoding's preamble to the
    # redirected stdin at once, and a UTF-8 console (code page 65001) has
    # one: the shell would see a byte order mark before the first keystroke.
    $encoding = [Console]::InputEncoding
    try { [Console]::InputEncoding = New-Object Text.UTF8Encoding $false } catch { }
    try { $process = [Diagnostics.Process]::Start($info) }
    finally { try { [Console]::InputEncoding = $encoding } catch { } }
    # Unbuffered, and readable while it is written.
    $file = New-Object IO.FileStream($screen, 'Create', 'Write', 'ReadWrite', 1)
    $script:a = @{
        Process = $process
        File    = $file
        Copy    = $process.StandardOutput.BaseStream.CopyToAsync($file)
        Errors  = $process.StandardError.ReadToEndAsync()
        Screen  = $screen
    }
    return $script:a
}
function Send-Keys($Attached, [string]$Text, [string]$Shown) {
    Say "  typed: $Shown"
    $bytes = Get-TextBytes $Text
    try {
        $Attached.Process.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
        $Attached.Process.StandardInput.BaseStream.Flush()
    } catch { Say '  (scry is no longer reading input)' }
}
# Types a line and Enter.
function Send-Line($Attached, [string]$Line) { Send-Keys $Attached "$Line`r" $Line }
function Test-Shows($Attached, [string]$Needle) { return (Read-Bare $Attached.Screen).Contains(($Needle -replace '\s', '')) }
function Wait-Shows($Attached, [string]$Needle, [int]$Seconds) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if (Test-Shows $Attached $Needle) { return $true }
        if ($Attached.Process.HasExited) { break }
        Start-Sleep -Milliseconds 100
    }
    return (Test-Shows $Attached $Needle)
}
# Waits for the shell's prompt: PowerShell's starts "PS ", a Unix shell's is
# anything at all.
function Wait-Ready($Attached) {
    if ($Local) {
        if (Wait-Shows $Attached 'PS' 20) { Start-Sleep -Milliseconds 1000; return $true }
        return $false
    }
    $ok = Wait-Until 20 { (Read-Bare $Attached.Screen).Length -gt 0 -or $Attached.Process.HasExited }
    Start-Sleep -Milliseconds 1500
    return ($ok -and -not $Attached.Process.HasExited)
}
function Close-Attach($Attached) {
    [void]$Attached.Copy.Wait(5000)
    $Attached.File.Close()
    $errors = $Attached.Errors.Result
    if ($errors) { foreach ($line in ($errors.TrimEnd() -split "`n")) { Say "  stderr: $line" } }
    $script:a = $null
    return $Attached.Process.ExitCode
}
# Ctrl+] detaches; returns scry's exit code.
function Stop-Attach($Attached) {
    Send-Keys $Attached ([string][char]0x1d) 'Ctrl+]'
    if (-not $Attached.Process.WaitForExit(15000)) {
        Say '  (scry did not exit; killing it)'
        $Attached.Process.Kill()
        $Attached.Process.WaitForExit()
    }
    return (Close-Attach $Attached)
}
function Show-Screen($Attached) {
    $text = Read-Bare $Attached.Screen
    if ($text.Length -gt 300) { $text = $text.Substring($text.Length - 300) }
    Say "  screen text: $text"
}

function Write-HostInfo {
    $os = Get-CimInstance Win32_OperatingSystem
    Say ('date      ' + (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))
    Say ("os        {0} {1} (build {2}), {3}" -f $os.Caption, $os.Version, $os.BuildNumber, $env:PROCESSOR_ARCHITECTURE)
    Say ("powershell {0}" -f $PSVersionTable.PSVersion)
    Say "terminal  $(if ($env:WT_SESSION) { 'Windows Terminal' } else { 'not Windows Terminal' })"
    Say "route     $Route$(if ($SshHost) { " $SshHost ($RemoteScry)" })"
    Say "binaries  $B"
    foreach ($exe in $Scryned, $Scry) {
        $hash = (Get-FileHash -Algorithm SHA256 $exe).Hash.ToLower()
        Say ("sha256    {0} {1}" -f (Split-Path $exe -Leaf), $hash)
    }
    Say "scratch   $W"
    Say "log       $Log"
}

# The isolated daemon's environment, in $W.
function Set-RunEnvironment {
    if ($Local) {
        $env:SCRYNED_STATE_DIR = Join-Path $W 'state'
        $env:SCRYNED_CONFIG = Join-Path $W 'settings.toml'
    } else {
        Remove-Item Env:SCRYNED_STATE_DIR, Env:SCRYNED_CONFIG -ErrorAction SilentlyContinue
    }
    $env:SCRYNE_CLIENT_DIR = Join-Path $W 'client'
    Remove-Item Env:SCRYNED_RUNTIME_DIR, Env:SCRYNE_CREDENTIAL_STORE, Env:SCRYNED_BIN, Env:SCRYNE_SESSION_ID, Env:VISUAL -ErrorAction SilentlyContinue
}
# Logs in to the local daemon with a new token; the token goes to
# Credential Manager as <profile>.scryne.
function Connect-Local([string]$ProfileName) {
    Say "`$ (scryned token new --label $ProfileName)[1] | scry login $ProfileName"
    $secret = (& $Scryned token new --label $ProfileName)[1]
    $text = @($secret | & $Scry login $ProfileName 2>&1 | ForEach-Object { "$_" })
    $script:code = $LASTEXITCODE
    $script:out = ($text -join "`n")
    foreach ($line in $text) { Say "  $line" }
}

# --- W18: sign-out and restart ----------------------------------------------

if ($Restart) {
    $W = Join-Path $env:USERPROFILE 'scryne-rows-restart'
    $Work = Join-Path $W 'work'
    $D = $W
    $Label = 'rows-restart'
    $Saved = Join-Path $env:USERPROFILE 'scryne-rows-restart.json'
    $Log = Join-Path (Get-Location).Path ('scryne-rows-restart-{0}-{1}.log' -f $Restart, (Get-Date -Format 'yyyyMMdd-HHmmss'))
    $script:Mine = @()
    $boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
    if ($Restart -eq 'start') {
        if (Test-Path $Saved) { Write-Host "$Saved is from an earlier start; run -Restart check first"; exit 2 }
        New-Item -ItemType Directory -Force $Work | Out-Null
        Set-RunEnvironment
        try {
            Section 'W18 before: a daemon with a running session'
            Write-HostInfo
            if ((Run $Scryned @('start')) -and (Has 'scryned started')) { Pass 'daemon starts' } else { Fail 'daemon starts' }
            Connect-Local $Label
            Scry root add $Work
            $S = New-Session @('ping.exe', '-t', '127.0.0.1')
            Check "session $S runs ping -t" (Test-Running $S)
            $daemon = @(Get-Ours | ForEach-Object Id)
            $descriptor = Get-Content (Join-Path $env:SCRYNED_STATE_DIR 'run\endpoint.json') -Raw | ConvertFrom-Json
            Say "  daemon $($daemon -join ', '), incarnation $($descriptor.incarnation), booted $boot"
            @{ session = $S; daemon = $daemon; incarnation = $descriptor.incarnation; boot = $boot.ToString('o'); bin = $B } |
                ConvertTo-Json | Set-Content -Path $Saved -Encoding UTF8
            Say ''
            Say 'Now sign out and in, or restart Windows. Then, in Windows Terminal, from this directory:'
            Say "  powershell -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Restart check `"$B`""
            Say 'Run start and check once for a sign-out and once for a restart.'
            $completed = $true
        } finally {
            # As rows.sh's abandon_start: a start that did not finish leaves
            # no daemon, folder, credential or saved state, so the next start
            # can run.
            if (-not $completed) {
                Say ''
                Say '== Interrupted'
                Section 'Clean up'
                $stopped = Stop-Ours
                cmdkey "/delete:$Label.scryne" *> $null
                Remove-Item -Recurse -Force $W -ErrorAction SilentlyContinue
                Remove-Item -Force $Saved -ErrorAction SilentlyContinue
                Say "  stopped $stopped daemon(s) this run started and removed $W"
            }
            Write-Result
        }
        exit ([int]($script:failed -ne 0))
    }
    if (-not (Test-Path $Saved)) { Write-Host "no ${Saved}: run -Restart start first"; exit 2 }
    $state = Get-Content $Saved -Raw | ConvertFrom-Json
    Set-RunEnvironment
    $S = $state.session
    $script:Mine = @($S)
    try {
        Section 'W18 after'
        Write-HostInfo
        # LastBootUpTime moves by a second or so between reads.
        $restarted = ([Math]::Abs(($boot - [datetime]$state.boot).TotalSeconds) -gt 60)
        if ($restarted) { Say "  Windows restarted: booted $boot, $($state.boot) before" } else { Say "  the same boot ($boot): a sign-out, or neither" }
        $alive = @($state.daemon | Where-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $Scryned } })
        Say "  the daemon from before ($($state.daemon -join ', ')): $(if ($alive.Count) { 'running' } else { 'gone' })"
        $descriptorPath = Join-Path $env:SCRYNED_STATE_DIR 'run\endpoint.json'
        $incarnation = ''
        if (Test-Path $descriptorPath) { $incarnation = (Get-Content $descriptorPath -Raw | ConvertFrom-Json).incarnation }
        $untouched = ($alive.Count -gt 0 -or -not $incarnation -or $incarnation -eq $state.incarnation)
        Check 'nothing started a daemon for this state by itself' $untouched "the descriptor is a new incarnation, $incarnation"
        if ($restarted) { Check 'after a restart, the daemon from before is gone' ($alive.Count -eq 0) }
        Scry ls
        $was = Field $S 3
        Say "  the session after the $(if ($restarted) { 'restart' } else { 'sign-out' }): $was, with $(if ($alive.Count) { 'the same daemon' } else { 'a new daemon' })"
        if ($restarted) { Check 'after a restart the session is lost' ($was -eq 'lost') }
        else { Check 'after a sign-out the session is lost or still running' ($was -eq 'lost' -or $was -eq 'running') }
        if ($was -eq 'lost') {
            Scry resume $S
            $S2 = Nth 1 1
            $script:Mine += $S2
            Check 'resume starts a new session from the lost one' (Test-Running $S2)
        }
        $completed = $true
    } finally {
        Section 'Clean up'
        foreach ($s in $script:Mine) {
            if (Test-Running $s) { Scry end $s --rev (Get-SessionField $s 2) --force }
            if (Get-SessionField $s 1) { Scry remove $s --rev (Get-SessionField $s 2) }
        }
        $stopped = Stop-Ours
        Say "  stopped $stopped daemon(s) this run started"
        cmdkey "/delete:$Label.scryne" *> $null
        if ($LASTEXITCODE -eq 0) { Say "  removed the Credential Manager entry $Label.scryne" }
        Remove-Item -Recurse -Force $W -ErrorAction SilentlyContinue
        Remove-Item -Force $Saved -ErrorAction SilentlyContinue
        Write-Result
    }
    exit ([int]($script:failed -ne 0))
}

# --- the rows ------------------------------------------------------------------

# Under the profile directory, not %TEMP%, whose path can be an 8.3 short
# name that differs from the path the daemon reports.
$RunId = [guid]::NewGuid().ToString('N').Substring(0, 8)
$W = Join-Path $env:USERPROFILE "scryne-rows-$RunId"
New-Item -ItemType Directory -Force $W | Out-Null
$W = (Get-Item $W).FullName
$Log = Join-Path (Get-Location).Path ('scryne-rows-windows-{0}-{1}.log' -f $Route, (Get-Date -Format 'yyyyMMdd-HHmmss'))
Set-RunEnvironment
$ProfileName = "rows-$RunId"
$Label = "rows-$RunId"
$script:Mine = @()
$script:a = $null
$D = ''
$Root = ''
$Work = ''
$S = ''
$job = $null

try {
    Section 'Host'
    Write-HostInfo

    Section '1. The integration suite'
    # The same binaries as the rows: every check a test reaches runs there.
    $app = Join-Path $PSScriptRoot '..\..'
    Say "SCRYNE_TEST_REQUIRE=$env:SCRYNE_TEST_REQUIRE"
    $runner = $null
    if ($SkipSuite) {
        Skip 'the integration suite' '-SkipSuite'
    } elseif ($Suite) {
        $runner = { & $Suite }
        Say "`$ `$env:SCRYNE_TEST_BIN = '$B'; $Suite"
    } elseif ((Test-Path (Join-Path $app 'Cargo.toml')) -and (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $app = (Resolve-Path $app).Path
        $runner = { & cargo test --manifest-path (Join-Path $app 'Cargo.toml') -p scryne-integration-tests --no-fail-fast }
        Say "`$ `$env:SCRYNE_TEST_BIN = '$B'; cargo test -p scryne-integration-tests --no-fail-fast   (in $app)"
    } else {
        Fail 'the integration suite' 'no runner: run this from a checkout with cargo on the path, or name one with -Suite'
    }
    if ($runner) {
        $env:SCRYNE_TEST_BIN = $B
        $suiteCode = 1
        try {
            & $runner 2>&1 | ForEach-Object { Say "  $_" }
            $suiteCode = $LASTEXITCODE
        } finally { Remove-Item Env:SCRYNE_TEST_BIN -ErrorAction SilentlyContinue }
        Check "the integration suite passes against $B" ($suiteCode -eq 0) "exit $suiteCode"
    }

    Section '2. Start and connect (W03, W04, W19)'
    if ($Local) {
        if ((Run $Scryned @('start')) -and (Has 'scryned started')) { Pass 'scryned start prints scryned started and returns' } else { Fail 'daemon starts' }
        Check 'one daemon runs' ((Get-Ours).Count -eq 1) "$((Get-Ours).Count) found"
        Connect-Local $ProfileName
    } else {
        Scry login $ProfileName --ssh $SshHost --remote-scry $RemoteScry --label $Label
    }
    $Workspace = Field $ProfileName 2
    if ($Workspace) { Pass "login: workspace $Workspace" } else { Fail 'login'; throw 'no login' }
    $listed = @(cmdkey "/list:$ProfileName.scryne" 2>&1 | ForEach-Object { "$_" })
    foreach ($line in $listed) { if ($line.Trim()) { Say "  $($line.Trim())" } }
    Check 'the token is in Credential Manager' (($listed -join ' ') -match [regex]::Escape("$ProfileName.scryne"))
    Scry version
    Check 'version: protocol 0.3 from scry' ((Field 'scry' 3) -eq 'protocol 0.3')
    Check 'version: protocol 0.3 from the daemon, the same workspace' ("$(Field 'scryned' 3) $(Field 'scryned' 4)" -eq "protocol 0.3 workspace $Workspace")

    Section '3. A session on the daemon''s host (W06, W07, W19)'
    if ($Local) {
        $D = $W
        New-Item -ItemType Directory -Force (Join-Path $D 'work') | Out-Null
    } else {
        $D = ((Invoke-Unix "mkdir -p ~/scryne-rows-$RunId/work && cd ~/scryne-rows-$RunId && pwd -P") | Select-Object -Last 1).Trim()
        Say "  directory on $SshHost`: $D"
    }
    $Work = Get-HostPath 'work'
    Scry root add $Work
    if ($script:code -eq 0 -and (Nth 1 4) -eq 'present') {
        $Root = Nth 1 1
        Pass 'root add reports the directory present'
    } else {
        Fail 'root add'
        throw 'no root'
    }
    if ($Local) {
        $S = New-Session @((Get-Command powershell.exe).Source, '-NoLogo', '-NoProfile')
    } else {
        $bash = ((Invoke-Unix 'command -v bash || echo /bin/sh') | Select-Object -Last 1).Trim()
        $S = New-Session @($bash, '-l')
    }
    Check "new session $S" ([bool]$S)
    Scry ls
    Check 'ls shows it running and free' ((Field $S 3) -eq 'running' -and (Field $S 4) -eq 'free')
    $a = Start-Attach $S 'attach-1'
    if (Wait-Ready $a) { Pass 'attach shows the prompt' } else { Fail 'attach shows the prompt'; Show-Screen $a }
    if ($Local) { Send-Line $a 'echo "rows-$(6*7)"' } else { Send-Line $a 'echo rows-$((6*7))' }
    if (Wait-Shows $a 'rows-42' 10) { Pass 'typed input runs: rows-42' } else { Fail 'typed input runs'; Show-Screen $a }
    if (-not $Local) {
        $system = ((Invoke-Unix 'uname -s') | Select-Object -Last 1).Trim()
        Send-Line $a 'echo os=$(uname -s)'
        Check "the session runs on the daemon's host: $system" (Wait-Shows $a "os=$system" 10)
    }
    Check 'Ctrl+] detaches with exit 0' ((Stop-Attach $a) -eq 0)

    if (-not $Local) {
        Section '4. Lose the route under an attach (W19)'
        $a = Start-Attach $S 'attach-2'
        [void](Wait-Ready $a)
        $helper = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($a.Process.Id)" | Where-Object { $_.Name -eq 'ssh.exe' })
        if ($helper.Count -gt 0) {
            Say "  ending the route helper ssh.exe ($($helper[0].ProcessId))"
            Stop-Process -Id $helper[0].ProcessId -Force
            if (-not $a.Process.WaitForExit(15000)) { $a.Process.Kill(); $a.Process.WaitForExit() }
            Check 'the attach ends with exit 1 when its route is cut' ((Close-Attach $a) -eq 1)
            Check 'the session keeps running' (Test-Running $S)
            $a = Start-Attach $S 'attach-3'
            [void](Wait-Ready $a)
            Send-Line $a 'echo again-$((4+4))'
            if (Wait-Shows $a 'again-8' 10) { Pass 'a new attach works' } else { Fail 'a new attach works'; Show-Screen $a }
            [void](Stop-Attach $a)
        } else {
            Fail 'route loss' 'no ssh.exe under scry attach'
            [void](Stop-Attach $a)
        }

        Section '5. Case on the daemon''s volume (W19 ext4, W20 APFS)'
        Set-HostText (Get-HostPath 'work/ReadMe.md') 'one'
        $ignoresCase = ((Invoke-Unix "test -e '$(Get-HostPath 'work/README.MD')' && echo ignores-case || echo case-sensitive") -join '') -match 'ignores-case'
        Say "  the volume holding $Work $(if ($ignoresCase) { 'ignores case' } else { 'is case-sensitive' })"
        $three = Join-Path $W 'three.txt'
        [IO.File]::WriteAllBytes($three, (Get-TextBytes "three`n"))
        Scry put (Get-HostPath 'work/Readme.md') --create --from $three
        if ($ignoresCase) {
            Check 'create through an alias of an existing file is refused' ($script:code -eq 1)
        } else {
            Check 'on a case-sensitive volume another spelling is another file: created' ((Nth 1 2) -eq 'created')
            Scry ls-files $Work
            Check 'ls-files lists both' ((Has '\bReadMe\.md') -and (Has '\bReadme\.md'))
        }
    }

    if ($Manual) {
        Section '6. Manual: an interactive attach (W02, W07, W10, W19)'
        Say '  The session opens in this window. Try each, then press Ctrl+] to come back:'
        if ($Local) {
            # Windows PowerShell does not colour Get-ChildItem's output.
            Say '    colour      Write-Host red -ForegroundColor Red; Write-Host blue -BackgroundColor Blue'
            Say '                shows red text and a blue background, and typed commands are highlighted'
            Say '    edit        edit notes.md fills the window; type two lines, Ctrl+S saves, resizing the'
            Say '                window redraws, Ctrl+Q quits and the prompt returns intact; Get-Content notes.md'
            Say '                shows the lines'
            Say '    resize      resizing the window at the prompt redraws; $Host.UI.RawUI.WindowSize agrees'
        } else {
            Say '    colour      ls --color / keeps the colours'
            Say '    vim         vim notes.md draws the whole window and redraws when resized; :wq saves'
            Say '    less        less /etc/services scrolls with space and b; q restores the screen'
            Say '    resize      resizing the window at the prompt redraws; tput cols agrees'
        }
        Wait-Enter 'Press Enter to attach.'
        & $Scry attach $S
        Say "  scry attach exited $LASTEXITCODE"
        if ($Local) { $items = 'colour', 'edit', 'resize' } else { $items = 'colour', 'vim', 'less', 'resize' }
        foreach ($item in $items) { Ask $item }

        Section '6a. Manual: the agent CLI (W13)'
        if (-not $Local -and -not $PSBoundParameters.ContainsKey('Agent')) {
            Skip 'the agent' "pass -Agent <command> to run one on $SshHost"
        } else {
            Say "  In the session, run $Agent and ask it to list the files here. When it asks you"
            Say '  to approve a command, do not answer: press Ctrl+] to come back here.'
            Wait-Enter 'Press Enter to attach.'
            & $Scry attach $S
            Say "  scry attach exited $LASTEXITCODE"
            Scry inbox --all
            if (Field $S 1) {
                Pass "inbox --all lists the session while the agent waits: status $(Field $S 3), $(Field $S 4)"
            } else {
                Fail 'inbox --all lists the session while the agent waits'
            }
            Say "  Next: its screen should come back as you left it. Approve the command, wait for the"
            Say "  answer, resize the window while it works, then quit it (/exit) and press Ctrl+]."
            Wait-Enter 'Press Enter to attach again.'
            & $Scry attach $S
            Say "  scry attach exited $LASTEXITCODE"
            foreach ($item in 'agent: the whole window, legible while resized', 'agent: its screen came back on reattach', 'agent: it answered after the approval', 'agent: quitting returned to the prompt') { Ask $item }
        }

        Section '6b. Manual: scry edit in Microsoft Edit (W11)'
        if (Get-Command edit -CommandType Application -ErrorAction SilentlyContinue) {
            $F = Get-HostPath 'work/notes.md'
            Set-HostText $F "one`ntwo`n"
            $env:VISUAL = 'edit'
            Say "  Edit opens on a copy of $F. Add a line, then leave Edit open for at least"
            Say '  40 seconds: the daemon closes a connection it hears nothing from after 30.'
            Say '  Then Ctrl+S, Ctrl+Q.'
            Wait-Enter 'Press Enter to open Edit.'
            Scry stat $F
            $rev0 = Nth 1 1
            $clock = [Diagnostics.Stopwatch]::StartNew()
            & $Scry edit $F
            $editCode = $LASTEXITCODE
            $seconds = [int]$clock.Elapsed.TotalSeconds
            Scry stat $F
            Check "a scry edit left open $seconds s saves (exit $editCode)" ($editCode -eq 0 -and (Nth 1 1) -ne $rev0 -and $seconds -ge 35) $(if ($seconds -lt 35) { 'Edit was not open 35 seconds' })
            Ask 'Edit drew cleanly, borders and all, until it quit'

            Say '  Edit opens again. About 3 seconds after it does, this script appends "agent" to'
            Say '  the file, as an agent would. Then add a line of your own, Ctrl+S, Ctrl+Q:'
            Say '  scry should refuse the save, print both revisions and keep your copy.'
            Wait-Enter 'Press Enter to open Edit.'
            $job = Start-Job -ArgumentList $F, $SshHost, (Get-Date) -ScriptBlock {
                param($Path, $Target, $Since)
                $deadline = (Get-Date).AddMinutes(5)
                while ((Get-Date) -lt $deadline) {
                    if (Get-Process edit -ErrorAction SilentlyContinue | Where-Object { $_.StartTime -gt $Since }) {
                        Start-Sleep 3
                        if ($Target) { & ssh -T -o BatchMode=yes $Target "echo agent >> '$Path'" }
                        else { [IO.File]::AppendAllText($Path, "agent`n") }
                        return "appended agent at $(Get-Date -Format T)"
                    }
                    Start-Sleep -Milliseconds 300
                }
                return 'Edit never opened'
            }
            & $Scry edit $F
            $editCode = $LASTEXITCODE
            $wrote = Receive-Job $job -Wait -AutoRemoveJob
            $job = $null
            Say "  scry edit exited $editCode; the agent job: $wrote"
            Check 'a save over the agent''s change is refused with exit 1' ($editCode -eq 1)
            Check 'and the file still ends with the agent''s line' ((Get-HostText $F) -match "agent\r?\n?$")
            Ask 'it printed both revisions, the two texts and kept at <copy>'
            Remove-Item Env:VISUAL
        } else {
            Skip 'scry edit in Edit' 'no edit on the path: winget install --id Microsoft.Edit -e'
        }

        Section '6c. Manual: a tab that closes (W16)'
        $opened = Open-Tab "& '$Scry' attach $S"
        Say "  A new $opened shows the session. Close that $opened (its X, or Ctrl+Shift+W in"
        Say '  Windows Terminal), not this one.'
        Wait-Enter "Press Enter once the $opened is closed."
        Check 'the session keeps running, free within 5 s' (Wait-Until 5 { (Get-SessionField $S 3) -eq 'running' -and (Get-SessionField $S 4) -eq 'free' })
    }

    Section '7. End and remove (W17)'
    Scry end $S --rev (Get-SessionField $S 2)
    Check 'end returns once the shell is gone' ($script:code -eq 0)
    Check 'ls shows it exited' (Test-Exited $S)
    Scry remove $S --rev (Get-SessionField $S 2)
    Check 'remove' ($script:code -eq 0)
    Scry ls
    Check 'ls no longer lists it' ($script:code -eq 0 -and -not (Field $S 1))

    if ($Manual -and $Local) {
        Section '8. Manual: the window that started the daemon closes (W16, W17)'
        Scry daemon inspect
        Scry daemon stop --rev (Field revision 2)
        $null = Wait-Until 10 { (Get-Ours).Count -eq 0 }
        Say '  A new window starts the daemon with scryned start, as you would.'
        [void](Open-Tab "& '$Scryned' start")
        if (Wait-Until 20 { (Get-Ours).Count -eq 1 }) {
            $daemon = (Get-Ours)[0].Id
            Say "  scryned $daemon is running. Close the window or tab that started it (not this one)."
            Wait-Enter 'Press Enter once it is closed.'
            Check 'closing the window that ran scryned start leaves the daemon running' ([bool](Get-Process -Id $daemon -ErrorAction SilentlyContinue))
        } else {
            Fail 'scryned start in a new window' 'no daemon appeared within 20 s'
        }
    }
    $completed = $true
} finally {
    if (-not $completed) { Say ''; Say '== Interrupted' }
    Section 'Clean up'
    if ($script:a -and -not $script:a.Process.HasExited) {
        try { $script:a.Process.Kill(); $script:a.File.Close() } catch { }
    }
    if ($job) { Remove-Job $job -Force -ErrorAction SilentlyContinue }
    Remove-Item Env:VISUAL -ErrorAction SilentlyContinue
    if (-not $Local) {
        # The daemon is yours: end and remove only what this run made.
        foreach ($s in $script:Mine) {
            if (-not $s -or -not (Get-SessionField $s 1)) { continue }
            if (Test-Running $s) { Scry end $s --rev (Get-SessionField $s 2) --force }
            Scry remove $s --rev (Get-SessionField $s 2)
        }
        if ($Root) {
            Scry root list
            if (Field $Root 2) { Scry root remove $Root --rev (Field $Root 2) }
        }
        # Last: this run's token, which the connection revoking it uses.
        Scry token list
        $token = ''
        foreach ($line in ($script:out -split "`n")) {
            $parts = $line -split "`t"
            if ($parts.Count -ge 5 -and $parts[2] -eq $Label -and $parts[4] -eq 'live') { $token = $parts[0] }
        }
        if ($token) {
            Scry token revoke $token
            $remoteScryned = ($RemoteScry -replace '/[^/]*$', '') + '/scryned'
            if ($RemoteScry -notmatch '/') { $remoteScryned = 'scryned' }
            $listed = (Invoke-Unix "'$remoteScryned' token list") -join "`n"
            if ($listed -match "(?m)^$token\t.*\trevoked") { Say "  $SshHost lists token $token revoked" }
            else { Fail "this run's token is revoked" "run ``scryned token revoke $token`` on $SshHost" }
        }
        if ($D -and -not $Keep) { [void](Invoke-Unix "chmod -R u+w '$D' 2>/dev/null; rm -rf '$D'") }
        elseif ($D) { Say "  kept $D on $SshHost" }
    } else {
        $stopped = Stop-Ours
        Start-Sleep 1
        if ((Get-Ours).Count -eq 0) { Say "  stopped $stopped daemon(s) this run started" } else { Fail 'daemon stopped' "$((Get-Ours).Count) left" }
        if ($Before.Count -gt 0) { Say "  left running: scryned $($Before -join ', '), which was running before the test" }
    }
    cmdkey "/delete:$ProfileName.scryne" *> $null
    if ($LASTEXITCODE -eq 0) { Say "  removed the Credential Manager entry $ProfileName.scryne" }
    if ($Local) {
        $daemonLog = Join-Path $env:SCRYNED_STATE_DIR 'scryned.log'
        Say ''
        Say "-- daemon log ($daemonLog), last 40 lines"
        if (Test-Path $daemonLog) { foreach ($line in (Get-Content $daemonLog -Tail 40)) { Say "  $line" } }
    }
    if ($Keep) { Say "  kept $W" } else { Remove-Item -Recurse -Force $W -ErrorAction SilentlyContinue }
    Write-Result
}
if ($script:failed -eq 0 -and $completed) { exit 0 } else { exit 1 }
