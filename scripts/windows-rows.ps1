# Scryne Phase 14 rows on Windows. See docs/platform-testing.md, "The
# Windows row script".
#
#   powershell -ExecutionPolicy Bypass -File scripts\windows-rows.ps1 [-Manual] [-Keep] [<bin>]
#   powershell -ExecutionPolicy Bypass -File scripts\windows-rows.ps1 -SshHost <user@host> -RemoteScry <path> [-Manual] [-Keep] [<bin>]
#   powershell -ExecutionPolicy Bypass -File scripts\windows-rows.ps1 -Restart start|check [<bin>]
#
# <bin> holds scry.exe and scryned.exe: $HOME\scryne-bin by default.
#
# Drives a daemon through `scry` and writes every command, its output, a
# PASS, FAIL or SKIP per check, and the result to
# .\scryne-rows-windows-<route>-<time>.log. With no route, the daemon is an
# isolated one from <bin> (its own state, settings and client directories),
# stopped at the end. -SshHost uses your daemon on that host, as W19 does:
# the run touches only what it makes (a directory under your home there, a
# root, its sessions and its token) and removes them at the end.
#
# -Manual adds the steps a person does, and says what to do in this window
# before each: colour, resizing and Edit in an interactive attach, the agent
# CLI (-Agent, `claude` by default), `scry edit` in Microsoft Edit, and
# closing a tab and a window. -Keep leaves the scratch directories.
#
# -Restart is W18, in two runs around a sign-out or a restart of Windows:
# `start` leaves a daemon running `ping -t` in a session, and `check`, run
# afterwards, records what survived, resumes the session and cleans up.

param(
    [Parameter(Position = 0)][string]$Bin,
    [switch]$Manual,
    [switch]$Keep,
    [string]$SshHost = '',
    [string]$RemoteScry = '',
    [string]$Agent = 'claude',
    [ValidateSet('', 'start', 'check')][string]$Restart = ''
)

$ErrorActionPreference = 'Continue'
$script:passed = 0
$script:failed = 0
$script:skipped = 0
$script:out = ''
$script:code = 0

function Show-Usage {
    Get-Content $PSCommandPath -TotalCount 6 | Select-Object -Skip 3 | ForEach-Object { $_ -replace '^# ?', '' } | Write-Host
}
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
$Me = [Security.Principal.WindowsIdentity]::GetCurrent()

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
function Get-Sha([byte[]]$Bytes) {
    $sha = [Security.Cryptography.SHA256]::Create()
    return ([BitConverter]::ToString($sha.ComputeHash($Bytes)) -replace '-', '').ToLower()
}
function Get-TextBytes([string]$Text) { return (New-Object Text.UTF8Encoding $false).GetBytes($Text) }
function ConvertTo-Argument([string]$Text) {
    if ($Text -eq '' -or $Text -match '[\s"]') { return '"' + ($Text -replace '"', '\"') + '"' }
    return $Text
}
# scry's standard output as bytes, as PowerShell's pipeline would not keep them.
function Get-ScryBytes([string[]]$Arguments) {
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $Scry
    $info.Arguments = ($Arguments | ForEach-Object { ConvertTo-Argument $_ }) -join ' '
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($info)
    $errors = $process.StandardError.ReadToEndAsync()
    $buffer = New-Object IO.MemoryStream
    $process.StandardOutput.BaseStream.CopyTo($buffer)
    $process.WaitForExit()
    [void]$errors.Wait(5000)
    return , $buffer.ToArray()
}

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
function Set-HostText([string]$Path, [string]$Text, [switch]$Append) {
    if ($Local) {
        $bytes = Get-TextBytes $Text
        if ($Append) {
            $stream = [IO.File]::Open($Path, 'Append')
            $stream.Write($bytes, 0, $bytes.Length)
            $stream.Close()
            Say "  host: appended $($bytes.Length) bytes to $Path"
        } else {
            [IO.File]::WriteAllBytes($Path, $bytes)
            Say "  host: wrote $($bytes.Length) bytes to $Path"
        }
        return
    }
    $encoded = [Convert]::ToBase64String((Get-TextBytes $Text))
    $redirect = '>'
    if ($Append) { $redirect = '>>' }
    [void](Invoke-Unix "echo $encoded | base64 -d $redirect '$Path'")
}
function Get-HostText([string]$Path) {
    if ($Local) { return [IO.File]::ReadAllText($Path) }
    # Base64, so the bytes come back exactly.
    $encoded = (Invoke-Unix "base64 < '$Path'") -join ''
    return [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($encoded))
}

# --- attaching through pipes (as smoke.ps1) ---------------------------------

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
    # No byte order mark before the first keystroke (see smoke.ps1).
    $encoding = [Console]::InputEncoding
    try { [Console]::InputEncoding = New-Object Text.UTF8Encoding $false } catch { }
    try { $process = [Diagnostics.Process]::Start($info) }
    finally { try { [Console]::InputEncoding = $encoding } catch { } }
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
# How many different texts on the screen match $Pattern. ConPTY repaints
# the whole screen, so the same output can be in the stream many times.
function Get-Distinct($Attached, [string]$Pattern) {
    return @([regex]::Matches((Read-Bare $Attached.Screen), $Pattern) | ForEach-Object Value | Sort-Object -Unique).Count
}
# Waits for the shell's prompt: PowerShell's starts "PS ", cmd's ends ">",
# a Unix shell's is anything at all.
function Wait-Ready($Attached, [string]$Prompt = '') {
    if (-not $Prompt) {
        if ($Local) { $Prompt = 'PS' }
        else {
            $ok = Wait-Until 20 { (Read-Bare $Attached.Screen).Length -gt 0 -or $Attached.Process.HasExited }
            Start-Sleep -Milliseconds 1500
            return ($ok -and -not $Attached.Process.HasExited)
        }
    }
    if (Wait-Shows $Attached $Prompt 20) { Start-Sleep -Milliseconds 1000; return $true }
    return $false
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
        $env:SCRYNED_CONFIG = Join-Path $W 'settings.jsonc'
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
        Say "  powershell -ExecutionPolicy Bypass -File scripts\windows-rows.ps1 -Restart check $B"
        Say 'Run start and check once for a sign-out and once for a restart.'
        Say '(The daemon keeps this window''s output open while it runs: do not pipe start''s output.)'
        Say ''
        if ($script:failed -eq 0) { Say "RESULT  PASSED ($($script:passed) checks)" } else { Say "RESULT  FAILED ($($script:failed) of $($script:passed + $script:failed) checks)" }
        Say "Log: $Log"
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
        Say ''
        if (-not $completed) { Say "RESULT  INTERRUPTED ($($script:passed) passed, $($script:failed) failed before it stopped)" }
        elseif ($script:failed -eq 0) { Say "RESULT  PASSED ($($script:passed) checks)" }
        else { Say "RESULT  FAILED ($($script:failed) of $($script:passed + $script:failed) checks)" }
        Say "Log: $Log"
    }
    exit ([int]($script:failed -ne 0))
}

# --- the run -----------------------------------------------------------------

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
$completed = $false

# What to type, by the shell in the session.
if ($Local) {
    $K = @{
        Echo    = 'echo "rows-$(6*7)"'
        Cwd     = '"cwd=" + (Get-Location).Path'
        Again   = 'echo "again-$(4+4)"'
        Colour  = 'Write-Host rows-red -ForegroundColor Red'
        Unicode = '"u-$([char]0xe9) $([char]0x2713) $([char]0x65e5)$([char]0x672c)"'
        Typed   = '([int[]][char[]]"' + [char]0xe9 + [char]0x2713 + [char]0x65e5 + '") -join "-"'
        TypedIs = '233-10003-26085'
        Up      = '"up-" + [guid]::NewGuid().ToString("N").Substring(0, 8)'
        UpIs    = 'up-[0-9a-f]{8}'
        Forever = 'ping -t 127.0.0.1'
        Running = 'TTL='
        After   = 'echo "after-$(3+4)"'
        Back    = 'Start-Sleep 3; echo "back-$(1+1)"'
        Notify  = 'Start-Sleep 2; Write-Host -NoNewline "$([char]27)]9;rows-note$([char]7)"; Start-Sleep 600'
        Ready   = 'echo "ready-$(5+5)"'
    }
} else {
    $K = @{
        Echo    = 'echo rows-$((6*7))'
        Cwd     = 'echo cwd=$PWD'
        Again   = 'echo again-$((4+4))'
        Colour  = "printf '\033[31mrows-red\033[0m\n'"
        Unicode = "printf 'u-\303\251 \342\234\223 \346\227\245\346\234\254\n'"
        Typed   = "printf %s '" + [char]0xe9 + [char]0x2713 + [char]0x65e5 + "' | od -An -tx1 | tr -d ' \n'; echo"
        TypedIs = 'c3a9e29c93e697a5'
        Up      = 'echo up-$RANDOM$RANDOM'
        UpIs    = 'up-[0-9]+'
        Forever = 'ping 127.0.0.1'
        Running = 'icmp_seq'
        After   = 'echo after-$((3+4))'
        Back    = 'sleep 3; echo back-$((1+1))'
        Notify  = "sleep 2; printf '\033]9;rows-note\007'; sleep 600"
        Ready   = 'echo ready-$((5+5))'
    }
}
$UnicodeShown = 'u-' + [char]0xe9 + [char]0x2713 + [char]0x65e5 + [char]0x672c

try {
    Section 'Host'
    Write-HostInfo

    Section '1. Start and connect (W03, W04)'
    if ($Local) {
        [void](Run $Scryned @('version'))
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
    Check 'version: protocol 0.2, the same workspace' (Has "protocol 0\.2.*workspace $Workspace")

    Section '2. Tokens (A03, A07)'
    Scry token issue --label "$Label-extra"
    if ($script:code -eq 0) {
        $extra = Nth 1 1
        $secret = Nth 2 1
        Pass 'token issue prints an ID and a secret once'
        Scry token list
        Check 'token list shows it live, never its secret' ((Field $extra 5) -eq 'live' -and -not $script:out.Contains($secret))
        Scry token revoke $extra
        Check 'token revoke' ($script:code -eq 0)
        Scry token list
        Check 'the revoked token is listed revoked' ((Field $extra 5) -eq 'revoked')
        Check "this run's own token still works" ($script:code -eq 0)
    } else {
        Fail 'token issue'
    }

    Section '3. Endpoint descriptor (W05, A05)'
    if ($Local) {
        $desc = Join-Path $env:SCRYNED_STATE_DIR 'run\endpoint.json'
        [void](Run 'icacls' @($desc))
        $aces = @(($script:out -replace [regex]::Escape($desc), '') -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ -match ':\(' })
        Check "the descriptor's ACL is only $($Me.Name), (F), not inherited" ($aces.Count -eq 1 -and $aces[0] -eq "$($Me.Name):(F)") ($aces -join '; ')
        $count = (Get-Ours).Count
        [void](Run 'icacls' @($desc, '/grant', '*S-1-1-0:(R)'))
        Scry ls
        Check 'a descriptor Everyone can read is refused, and starts no daemon' ($script:code -eq 1 -and (Has 'not trusted') -and (Get-Ours).Count -eq $count)
        [void](Run 'icacls' @($desc, '/remove', '*S-1-1-0'))
        Scry ls
        Check 'with the grant removed it works again' ($script:code -eq 0)
        $good = [IO.File]::ReadAllText($desc)
        # WriteAllText truncates the file, so its ACL stays.
        [IO.File]::WriteAllText($desc, ($good -replace '"workspaceId":"[^"]*"', '"workspaceId":"wOther"'))
        Scry token list
        Check 'another workspace in the descriptor: refused, nothing sent' ($script:code -eq 1 -and (Has 'nothing was sent'))
        [IO.File]::WriteAllText($desc, ($good -replace '"spkiSha256":"[^"]*"', ('"spkiSha256":"' + (Get-Sha (Get-TextBytes 'x')) + '"')))
        Scry token list
        Check 'another key in the descriptor: refused at TLS' ($script:code -eq 1 -and (Has 'TLS'))
        [IO.File]::WriteAllText($desc, $good)
        Scry token list
        Check 'the restored descriptor works' ($script:code -eq 0)
    } else {
        Skip 'the descriptor' 'its modes on Unix are checked by macos-rows.sh'
    }

    Section '4. Register a directory and launch (W06, W19)'
    if ($Local) {
        $D = $W
        New-Item -ItemType Directory -Force (Join-Path $D 'work'), (Join-Path $D 'outside') | Out-Null
    } else {
        $D = ((Invoke-Unix "mkdir -p ~/scryne-rows-$RunId/work ~/scryne-rows-$RunId/outside && cd ~/scryne-rows-$RunId && pwd -P") | Select-Object -Last 1).Trim()
        Say "  directory on $SshHost`: $D"
        Scry root add "scryne-rows-$RunId/work"
        Check 'a relative root is refused with exit 2' ($script:code -eq 2 -and (Has 'relative'))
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
    if ($Local) { Check 'root add prints the path without \\?\' (-not $script:out.Contains('\\?\')) }
    if ($Local) {
        $S = New-Session @((Get-Command powershell.exe).Source, '-NoLogo', '-NoProfile')
    } else {
        $bash = ((Invoke-Unix 'command -v bash || echo /bin/sh') | Select-Object -Last 1).Trim()
        $S = New-Session @($bash, '-l')
    }
    Check "new session $S" ([bool]$S)
    Scry ls
    Check 'ls shows it running and free' ((Field $S 3) -eq 'running' -and (Field $S 4) -eq 'free')

    Section '5. Type (W07, W19, A19)'
    $a = Start-Attach $S 'attach-1'
    if (Wait-Ready $a) { Pass 'attach shows the prompt' } else { Fail 'attach shows the prompt'; Show-Screen $a }
    Send-Line $a $K.Echo
    if (Wait-Shows $a 'rows-42' 10) { Pass 'typed input runs: rows-42' } else { Fail 'typed input runs'; Show-Screen $a }
    Send-Line $a $K.Cwd
    if (Wait-Shows $a "cwd=$Work" 10) { Pass 'the shell runs in the chosen directory' } else { Fail 'the shell runs in the chosen directory'; Show-Screen $a }
    if (-not $Local) {
        Send-Line $a 'uname -s'
        Check 'uname -s names the host system' (Wait-Shows $a ((Invoke-Unix 'uname -s') | Select-Object -Last 1).Trim() 10)
    }
    Send-Line $a $K.Colour
    $null = Wait-Shows $a 'rows-red' 10
    # Red as SGR 31 or 91, or as 256-colour 1 or 9, which ConPTY sends.
    Check 'colour reaches the screen as SGR red' ((Read-Screen $a.Screen) -match "\x1b\[(?:[0-9;]*;)?(?:31|91|38;5;1|38;5;9)mrows-red")
    Send-Line $a $K.Unicode
    if (Wait-Shows $a $UnicodeShown 10) { Pass 'Unicode output: an accented letter, a check mark and CJK' } else { Fail 'Unicode output'; Show-Screen $a }
    Send-Line $a $K.Typed
    if (Wait-Shows $a $K.TypedIs 10) { Pass "Unicode input reaches the shell intact: $($K.TypedIs)" } else { Fail 'Unicode input'; Show-Screen $a }
    # The command prints a new random value each time it runs.
    Send-Line $a $K.Up
    $null = Wait-Until 10 { (Get-Distinct $a $K.UpIs) -ge 1 }
    $once = Get-Distinct $a $K.UpIs
    Send-Keys $a "$([char]27)[A" 'Up arrow'
    Start-Sleep -Milliseconds 700
    Send-Keys $a "`r" 'Enter'
    $null = Wait-Until 10 { (Get-Distinct $a $K.UpIs) -gt $once }
    Check 'Up arrow recalls the last command, which runs again' ($once -eq 1 -and (Get-Distinct $a $K.UpIs) -eq 2) "$once value(s), then $(Get-Distinct $a $K.UpIs)"
    Send-Line $a $K.Forever
    if (Wait-Shows $a $K.Running 15) {
        Pass "$($K.Forever) runs"
        Send-Keys $a ([string][char]3) 'Ctrl+C'
        Start-Sleep -Milliseconds 1000
        Send-Line $a $K.After
        if (Wait-Shows $a 'after-7' 10) { Pass 'Ctrl+C stops it and the shell takes the next command' } else { Fail 'Ctrl+C stops it' 'the next command never ran'; Show-Screen $a }
    } else {
        Fail "$($K.Forever) runs" "never saw $($K.Running)"
        Show-Screen $a
    }
    Check 'Ctrl+] detaches with exit 0' ((Stop-Attach $a) -eq 0)
    Scry ls
    Check 'still running, control released' ((Field $S 3) -eq 'running' -and (Field $S 4) -eq 'free')

    Section '6. Leave and come back (W09)'
    $a = Start-Attach $S 'attach-2'
    [void](Wait-Ready $a)
    Send-Line $a $K.Back
    Start-Sleep -Milliseconds 500
    [void](Stop-Attach $a)
    Check 'running while nobody is attached' (Test-Running $S)
    Say '  waiting 5 seconds'
    Start-Sleep 5
    $a = Start-Attach $S 'attach-3'
    if (Wait-Shows $a 'back-2' 15) { Pass 'reattach shows output made while away: back-2' } else { Fail 'reattach shows output made while away'; Show-Screen $a }
    [void](Stop-Attach $a)

    Section '7. cmd.exe (W08)'
    if ($Local) {
        $C = New-Session @('cmd.exe')
        $a = Start-Attach $C 'attach-cmd'
        if (Wait-Shows $a "$Work>" 20) { Pass 'cmd.exe prompts in the chosen directory' } else { Fail 'cmd.exe prompts in the chosen directory'; Show-Screen $a }
        Send-Line $a 'cd'
        Send-Line $a 'echo cmd-%PROCESSOR_ARCHITECTURE%'
        if (Wait-Shows $a "cmd-$env:PROCESSOR_ARCHITECTURE" 10) { Pass 'cmd.exe runs typed commands' } else { Fail 'cmd.exe runs typed commands'; Show-Screen $a }
        Check 'no UNC path error' (-not (Read-Bare $a.Screen).Contains('UNC'))
        [void](Stop-Attach $a)
        Scry end $C --rev (Get-SessionField $C 2)
        Check 'end the cmd.exe session' ($script:code -eq 0 -and (Test-Exited $C))
        Scry remove $C --rev (Get-SessionField $C 2)
    } else {
        Skip 'cmd.exe' 'Windows daemons only'
    }

    Section '8. Clients that go away (W16, W19 route loss)'
    $a = Start-Attach $S 'attach-4'
    [void](Wait-Ready $a)
    if ($Local) {
        Say "  ending scry.exe ($($a.Process.Id)) as Task Manager would"
        $a.Process.Kill()
        $a.Process.WaitForExit()
        [void](Close-Attach $a)
        Check 'the session keeps running, free within 5 s' (Wait-Until 5 { (Get-SessionField $S 3) -eq 'running' -and (Get-SessionField $S 4) -eq 'free' })
    } else {
        $helper = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($a.Process.Id)" | Where-Object { $_.Name -eq 'ssh.exe' })
        if ($helper.Count -gt 0) {
            Say "  ending the route helper ssh.exe ($($helper[0].ProcessId))"
            Stop-Process -Id $helper[0].ProcessId -Force
            if (-not $a.Process.WaitForExit(15000)) { $a.Process.Kill(); $a.Process.WaitForExit() }
            Check 'the attach ends with exit 1 when its route is cut' ((Close-Attach $a) -eq 1)
            Check 'the session keeps running' (Test-Running $S)
        } else {
            Fail 'route loss' 'no ssh.exe under scry attach'
            [void](Stop-Attach $a)
        }
    }
    $a = Start-Attach $S 'attach-5'
    [void](Wait-Ready $a)
    Send-Line $a $K.Again
    if (Wait-Shows $a 'again-8' 10) { Pass 'a new attach works' } else { Fail 'a new attach works'; Show-Screen $a }
    [void](Stop-Attach $a)

    Section '9. Attention (W14, A20, A22)'
    # The notifier keeps running, as an agent waiting for input does: where
    # the shell marks commands (OSC 133, or the OSC 3008 that systemd's
    # /etc/profile.d script sends), what a command reported ends with it.
    $a = Start-Attach $S 'attach-6'
    [void](Wait-Ready $a)
    Send-Line $a $K.Notify
    Start-Sleep -Milliseconds 300
    [void](Stop-Attach $a)
    Start-Sleep 4
    Scry inbox
    Check 'an OSC 9 notification with nobody attached is in the inbox, unread' ((Field $S 4) -eq 'unread' -and (Field $S 7) -eq 'rows-note')
    $rev = Field $S 2
    Scry read $S --rev $rev
    Check 'read marks it read' ((Nth 1 4) -eq 'read')
    Scry read $S --rev $rev
    Check 'a revision no longer current is refused' ($script:code -eq 1)
    Scry inbox --all
    Scry clear $S --rev (Field $S 2)
    Check 'clear sets it idle' ((Nth 1 3) -eq 'idle')
    Scry inbox
    Check 'the inbox no longer lists it' (-not (Field $S 1))
    $a = Start-Attach $S 'attach-7'
    $null = Wait-Until 10 { (Read-Bare $a.Screen).Length -gt 0 }
    Send-Keys $a ([string][char]3) 'Ctrl+C'
    Start-Sleep -Milliseconds 1000
    Send-Line $a $K.Ready
    Check 'Ctrl+C ends the notifier' (Wait-Shows $a 'ready-10' 10)
    [void](Stop-Attach $a)

    Section "10. Files on the daemon's host (W11, W12, W19, A23-A26, A30, A35)"
    $F = Get-HostPath 'work/notes.md'
    Set-HostText $F "one`r`ntwo`r`n"
    $want = Get-Sha (Get-TextBytes "one`r`ntwo`r`n")
    Scry stat $F --sha256 $want
    Check 'stat: 10 bytes, CRLF, the exact SHA-256 matches' ("$(Nth 1 2) $(Nth 1 7) $(Nth 2 1)" -eq '10 crlf matches')
    Scry ls-files $Work
    Check 'ls-files lists it' (Has 'notes\.md')
    Check 'cat gives the exact bytes' ((Get-Sha (Get-ScryBytes @('cat', $F))) -eq $want)
    Scry get $F (Join-Path $W 'copy.md')
    Check 'get saves the exact bytes' ((Get-Sha ([IO.File]::ReadAllBytes((Join-Path $W 'copy.md')))) -eq $want)

    $watchOut = Join-Path $W 'watch.out'
    Say "`$ scry watch $F --count 1   (in the background)"
    $watcher = Start-Process -FilePath $Scry -ArgumentList @('watch', (ConvertTo-Argument $F), '--count', '1') -NoNewWindow -PassThru -RedirectStandardOutput $watchOut -RedirectStandardError (Join-Path $W 'watch.err')
    if (Wait-Until 10 { (Get-Content $watchOut -Raw -ErrorAction SilentlyContinue) -match '(?m)^watching' }) {
        Set-HostText $F "agent`n" -Append
        if (-not $watcher.WaitForExit(10000)) { $watcher.Kill() }
        foreach ($line in (Get-Content $watchOut)) { Say "  $line" }
        Check 'watch reports a change by another program and exits' ((Get-Content $watchOut -Raw) -match '(?m)^(changed|replaced)')
    } else {
        $watcher.Kill()
        Fail 'watch starts'
    }

    $mine = Join-Path $W 'mine.txt'
    $three = Join-Path $W 'three.txt'
    [IO.File]::WriteAllBytes($mine, (Get-TextBytes "mine`n"))
    [IO.File]::WriteAllBytes($three, (Get-TextBytes "three`n"))
    Scry stat $F
    $beforeRev = Nth 1 1
    Set-HostText $F "agent wrote`n"
    Scry put $F --rev $beforeRev --from $mine
    Check 'a save over a revision another writer replaced conflicts' ($script:code -eq 1 -and (Has 'it is now at'))
    Check "and leaves the other writer's bytes" ((Get-HostText $F) -eq "agent wrote`n")
    Scry stat $F
    $current = Nth 1 1
    Scry put $F --rev $current --from $three
    Check 'a save over the current revision is written' ((Nth 1 2) -eq 'written')
    Scry put $F --rev $current --from $three
    Check 'the same save again is refused: it is now at another revision' ($script:code -eq 1 -and (Has 'it is now at'))
    Scry put $F --create --from $mine
    Check 'create over an existing file is refused' ($script:code -eq 1)
    Scry put (Get-HostPath 'work/new.md') --create --from $mine
    Check 'create of an absent file' ((Nth 1 2) -eq 'created')
    $editor = Join-Path $W 'append.cmd'
    [IO.File]::WriteAllText($editor, "@echo off`r`necho edited>> %1`r`n")
    $env:VISUAL = $editor
    Scry edit $F
    Remove-Item Env:VISUAL
    Check 'edit saves the edited copy at the revision it read' ((Nth 1 2) -eq 'written' -and (Get-HostText $F) -eq "three`nedited`r`n")

    # Case aliases: one file on a volume that ignores case (NTFS, APFS),
    # another file on one that does not (ext4).
    Set-HostText (Get-HostPath 'work/ReadMe.md') 'one'
    if ($Local) { $ignoresCase = Test-Path (Get-HostPath 'work/README.MD') }
    else { $ignoresCase = ((Invoke-Unix "test -e '$(Get-HostPath 'work/README.MD')' && echo ignores-case || echo case-sensitive") -join '') -match 'ignores-case' }
    Say "  the volume holding $Work $(if ($ignoresCase) { 'ignores case' } else { 'is case-sensitive' })"
    if ($ignoresCase) {
        Scry stat (Get-HostPath 'work/ReadMe.md')
        $spelled = Nth 1 1
        Scry locate (Get-HostPath 'work/README.MD')
        Check "an alias locates the volume's own spelling at the same revision" ((Nth 1 1) -eq "${Root}:/ReadMe.md" -and (Nth 1 2) -eq $spelled)
        Scry put (Get-HostPath 'work/readme.md') --rev $spelled --from $three
        Check 'a save through an alias is written' ((Nth 1 2) -eq 'written')
        if ($Local) { $names = @(Get-ChildItem $Work -Name | Where-Object { $_ -ieq 'readme.md' }) }
        else { $names = @(Invoke-Unix "ls '$Work' | grep -i '^readme\.md$'") }
        Check "to the one file, keeping its spelling: $($names -join ' ')" (($names -join ' ') -ceq 'ReadMe.md')
        Scry put (Get-HostPath 'work/README.md') --create --from $mine
        Check 'create through an alias of an existing file is refused' ($script:code -eq 1)
    } else {
        Scry put (Get-HostPath 'work/Readme.md') --create --from $three
        Check 'on a case-sensitive volume another spelling is another file: created' ((Nth 1 2) -eq 'created')
        Scry ls-files $Work
        Check 'ls-files lists both' ((Has '\bReadMe\.md') -and (Has '\bReadme\.md'))
    }

    if ($Local) {
        # Junctions: reparse points any user can make.
        $sub = Get-HostPath 'work/sub'
        New-Item -ItemType Directory -Force $sub | Out-Null
        Set-HostText (Join-Path $sub 'real.md') 'real'
        Set-HostText (Get-HostPath 'outside/secret.md') 'secret'
        New-Item -ItemType Junction -Path (Get-HostPath 'work/in-link') -Target $sub | Out-Null
        New-Item -ItemType Junction -Path (Get-HostPath 'work/out-link') -Target (Get-HostPath 'outside') | Out-Null
        Say '  host: junctions work\in-link -> work\sub and work\out-link -> outside'
        $real2 = Join-Path $W 'real2.txt'
        [IO.File]::WriteAllBytes($real2, (Get-TextBytes 'real 2'))
        Scry stat (Get-HostPath 'work/in-link/real.md')
        Scry put (Get-HostPath 'work/in-link/real.md') --rev (Nth 1 1) --from $real2
        Check 'a save through a junction inside the root writes its target' ((Nth 1 2) -eq 'written' -and (Get-HostText (Join-Path $sub 'real.md')) -eq 'real 2')
        Check 'and keeps the junction' ((Get-Item (Get-HostPath 'work/in-link')).LinkType -eq 'Junction')
        Scry stat (Get-HostPath 'work/out-link/secret.md')
        $outRev = Nth 1 1
        if (-not $outRev -or $script:code -ne 0) { $outRev = 'rvNone' }
        Scry put (Get-HostPath 'work/out-link/secret.md') --rev $outRev --from $mine
        Check 'a save through a junction out of every root is refused' ($script:code -ne 0)
        Check 'and the outside file is untouched' ((Get-HostText (Get-HostPath 'outside/secret.md')) -eq 'secret')
        Scry put (Get-HostPath 'work/out-link/new.md') --create --from $mine
        Check 'create through a junction out of every root is refused' ($script:code -ne 0 -and -not (Test-Path (Get-HostPath 'outside/new.md')))

        # A30: a directory this user may not write, and a file held open.
        $locked = Get-HostPath 'work/locked'
        New-Item -ItemType Directory -Force $locked | Out-Null
        $sid = $Me.User.Value
        [void](Run 'icacls' @($locked, '/deny', "*${sid}:(W)"))
        Scry put (Join-Path $locked 'new.md') --create --from $mine
        Check 'a save into a directory this user may not write fails' ($script:code -eq 1)
        [void](Run 'icacls' @($locked, '/remove:d', "*$sid"))
        Check 'and leaves nothing behind' (@(Get-ChildItem -Force $locked).Count -eq 0)
        $held = Get-HostPath 'work/held.md'
        Set-HostText $held 'held'
        Scry stat $held
        $heldRev = Nth 1 1
        Say '  host: opening held.md with no sharing'
        $holder = [IO.File]::Open($held, 'Open', 'ReadWrite', 'None')
        try {
            Scry put $held --rev $heldRev --from $mine
            $heldCode = $script:code
        } finally { $holder.Close() }
        Check 'a save over a file another program holds open without sharing fails' ($heldCode -eq 1)
        Check 'and the file keeps its bytes' ((Get-HostText $held) -eq 'held')
    } else {
        Skip 'links and permissions' 'macos-rows.sh --ssh covers them on Unix'
    }

    Section '11. Git and search (W15, A46)'
    $notes = Get-HostPath 'work/notes.md'
    $gitHere = $false
    if ($Local) {
        if (Get-Command git -ErrorAction SilentlyContinue) {
            $gitHere = $true
            [void](Run 'git' @('-C', $Work, 'init', '-q'))
            [void](Run 'git' @('-C', $Work, 'add', 'notes.md'))
            [void](Run 'git' @('-C', $Work, '-c', 'user.name=rows', '-c', 'user.email=rows@example.invalid', '-c', 'core.autocrlf=false', 'commit', '-q', '-m', 'rows-commit'))
        }
    } else {
        $gitHere = ((Invoke-Unix 'command -v git >/dev/null && echo has-git') -join '') -match 'has-git'
        if ($gitHere) {
            [void](Invoke-Unix "cd '$Work' && git init -q && git add notes.md && git -c user.name=rows -c user.email=rows@example.invalid commit -q -m rows-commit")
        }
    }
    if ($gitHere) {
        Set-HostText $notes "change`n" -Append
        Scry git discover $Root
        Check 'discover finds the repository' ((Field found 2) -eq '1')
        Scry git repos
        $repo = ''
        foreach ($line in ($script:out -split "`n")) {
            $parts = $line -split "`t"
            if ($parts.Count -ge 3 -and $parts[2].Trim() -ieq $Work) { $repo = $parts[0] }
        }
        Check 'repos lists it' ([bool]$repo)
        Scry git status $repo
        Check 'status shows notes.md modified' (Has 'modified.*notes\.md')
        Scry git log $repo
        Check 'log shows the commit' (Has 'rows-commit')
        Scry git diff $repo $notes
        Check 'diff shows the added line' (Has '^\+change')
    } else {
        Skip 'git' "no git on the daemon's host"
    }
    Scry search names notes --root $Root
    Check 'name search finds notes.md' (Has 'notes\.md')
    Scry search text edited --root $Root
    Check 'text search finds the line' (Has 'notes\.md:2:1:edited')

    if ($Manual) {
        Section '12. Manual: an interactive attach (W07, W10, W19)'
        Say '  The session opens in this window. Try each, then press Ctrl+] to come back:'
        if ($Local) {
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

        Section '12a. Manual: the agent CLI (W13)'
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

        Section '12b. Manual: scry edit in Microsoft Edit (W11)'
        if (Get-Command edit -CommandType Application -ErrorAction SilentlyContinue) {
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

        Section '12c. Manual: a tab that closes (W16)'
        $opened = Open-Tab "& '$Scry' attach $S"
        Say "  A new $opened shows the session. Close that $opened (its X, or Ctrl+Shift+W in"
        Say '  Windows Terminal), not this one.'
        Wait-Enter "Press Enter once the $opened is closed."
        Check 'the session keeps running, free within 5 s' (Wait-Until 5 { (Get-SessionField $S 3) -eq 'running' -and (Get-SessionField $S 4) -eq 'free' })
    }

    Section '13. End and remove (W17, A03, A20)'
    Scry end $S --rev (Get-SessionField $S 2)
    Check 'end returns once the shell is gone' ($script:code -eq 0)
    Check 'ls shows it exited' (Test-Exited $S)
    Scry remove $S --rev (Get-SessionField $S 2)
    Check 'remove' ($script:code -eq 0)
    Scry ls
    Check 'ls no longer lists it' ($script:code -eq 0 -and -not (Field $S 1))

    if ($Local) {
        Section '14. Crash, stop and retire (W17, W22 A21)'
        $S = New-Session @('ping.exe', '-n', '600', '127.0.0.1')
        $daemon = (Get-Ours)[0].Id
        $children = Get-Descendants $daemon
        Say "  ending scryned ($daemon) as Task Manager would"
        Stop-Process -Id $daemon -Force
        foreach ($child in $children) { Stop-Process -Id $child -Force -ErrorAction SilentlyContinue }
        $null = Wait-Until 5 { -not (Get-Process -Id $daemon -ErrorAction SilentlyContinue) }
        $descriptor = Join-Path $env:SCRYNED_STATE_DIR 'run\endpoint.json'
        Check 'the ended daemon leaves its descriptor behind' (Test-Path $descriptor)
        Scry ls
        Check 'the next command starts a daemon over the stale descriptor' ($script:code -eq 0)
        Check 'the session is lost, not running again' ((Field $S 3) -eq 'lost')
        Check 'one daemon runs' ((Get-Ours).Count -eq 1)
        Scry resume $S
        $S2 = Nth 1 1
        $script:Mine += $S2
        Check 'resume starts a new session from the lost one' (Test-Running $S2)
        Scry daemon inspect
        $rev = Field revision 2
        Scry daemon stop --rev rvStale --session $S2
        Check 'stop at a revision not observed is refused' ($script:code -eq 1)
        Scry daemon stop --rev $rev
        Check 'stop without confirming the running session is refused' ($script:code -eq 1)
        Check 'and the session still runs' (Test-Running $S2)
        $daemon = (Get-Ours)[0].Id
        Scry daemon stop --rev $rev --session $S2
        Check 'stop with the session confirmed' (Has '^stopped')
        Check 'the daemon exits' (Wait-Until 10 { -not (Get-Process -Id $daemon -ErrorAction SilentlyContinue) })
        Check 'and removes its descriptor' (-not (Test-Path $descriptor))

        if ($Manual) {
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
        $S3 = New-Session @('ping.exe', '-n', '600', '127.0.0.1')
        Check 'a session on the next daemon' (Test-Running $S3)
        $daemon = (Get-Ours)[0].Id
        Scry daemon inspect
        Scry daemon retire --rev (Field revision 2)
        Check 'retire' ($script:code -eq 0)
        Scry new --cwd $Work '--' cmd.exe
        Check 'a retiring daemon refuses new sessions' ($script:code -eq 1)
        Check 'and keeps the running one' (Test-Running $S3)
        Check 'the daemon still runs while the session does' ([bool](Get-Process -Id $daemon -ErrorAction SilentlyContinue))
        Scry end $S3 --rev (Get-SessionField $S3 2)
        Check 'end works while retiring' ($script:code -eq 0)
        Check 'the daemon exits once nothing runs' (Wait-Until 15 { -not (Get-Process -Id $daemon -ErrorAction SilentlyContinue) })
    } else {
        Skip 'crash, stop and retire' "only on the local route; the daemon on $SshHost is yours"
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
if ($script:failed -eq 0 -and $completed) { exit 0 } else { exit 1 }
