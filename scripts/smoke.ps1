# Scryne platform smoke test for Windows. See docs/platform-testing.md.
#
#   powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1 [-Manual] [-Keep] <directory with scry.exe and scryned.exe>
#   powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1 -Prereqs [-SshHost user@host,...] [<directory>]
#
# Runs an isolated daemon (its own state, settings and client directories),
# drives a real PowerShell session through `scry`, and writes every command,
# its output, a PASS or FAIL per check, and the daemon log to
# .\scryne-smoke-<time>.log. -Manual adds checks a person makes in an
# interactive `scry attach`. -Keep leaves the scratch directory.
#
# -Prereqs starts no daemon: it checks the Windows manual test's W01
# prerequisites (binaries, by default in $HOME\scryne-bin; Git, Microsoft
# Edit, Claude Code, OpenSSH and an SSH key) and writes
# .\scryne-prereqs-<time>.log, with how to install each one that is
# missing. -SshHost also checks each host's side: the key is accepted, the
# host key is known, and it has ~/scryne-bin/scry, ~/scryne-bin/scryned and
# OpenSSL.

param(
    [Parameter(Position = 0)][string]$Bin,
    [switch]$Manual,
    [switch]$Keep,
    [switch]$Prereqs,
    # A string, not an array: `powershell -File` passes "a,b" as one.
    [string]$SshHost = ''
)

$ErrorActionPreference = 'Continue'
$script:passed = 0
$script:failed = 0

function Say([string]$Text) {
    Write-Host $Text
    Add-Content -LiteralPath $Log -Value $Text -Encoding UTF8
}
function Pass([string]$What) { Say "PASS  $What"; $script:passed++ }
function Fail([string]$What, [string]$Why = '') {
    if ($Why) { Say "FAIL  ${What}: $Why" } else { Say "FAIL  $What" }
    $script:failed++
}
function Section([string]$Title) { Say ''; Say "== $Title" }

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
    $agent = Get-Service ssh-agent -ErrorAction SilentlyContinue
    $agentKeys = 0
    if ($ssh -and $agent -and $agent.Status -eq 'Running') {
        $agentKeys = @(& ssh-add -l 2>$null | Where-Object { $_ -match 'SHA256:' }).Count
    }
    $agentState = if ($agent) { "ssh-agent $($agent.Status.ToString().ToLower()), $agentKeys key(s)" } else { 'no ssh-agent service' }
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
        $check = 'for f in scry scryned; do test -x ~/scryne-bin/$f || echo missing:~/scryne-bin/$f; done; command -v openssl >/dev/null || echo missing:openssl; ~/scryne-bin/scryned version 2>/dev/null; true'
        $text = @(& ssh -o BatchMode=yes -o ConnectTimeout=10 $target $check 2>&1 | ForEach-Object { "$_".Trim() } | Where-Object { $_ })
        $missing = @($text | Where-Object { $_ -like 'missing:*' } | ForEach-Object { $_.Substring(8) })
        if ($missing.Count -eq 0) {
            Pass "$target has scry, scryned and OpenSSL: $(($text | Where-Object { $_ -like 'scryned *' }) -join ' ')"
        } else {
            Fail "$target prerequisites" ("missing " + ($missing -join ', '))
        }
    }

    Say ''
    if ($script:failed -eq 0) { Say "RESULT  PASSED ($($script:passed) checks)" } else { Say "RESULT  FAILED ($($script:failed) of $($script:passed + $script:failed) checks)" }
    Say "Log: $Log"
    if ($script:failed -eq 0) { exit 0 } else { exit 1 }
}

# --- the smoke test ----------------------------------------------------------

if (-not $Bin -or -not (Test-Path $Bin)) {
    Write-Error "usage: smoke.ps1 [-Manual] [-Keep] <directory with scry.exe and scryned.exe>, or smoke.ps1 -Prereqs"
    exit 2
}
$B = (Resolve-Path $Bin).Path
$Scry = Join-Path $B 'scry.exe'
$Scryned = Join-Path $B 'scryned.exe'
if (-not (Test-Path $Scry) -or -not (Test-Path $Scryned)) {
    Write-Error "usage: smoke.ps1 [-Manual] [-Keep] <directory with scry.exe and scryned.exe>"
    exit 2
}
# Daemons this binary was already running. The run stops only those it
# starts, so a daemon of your own from the same directory keeps running.
$Before = @(Get-Process scryned -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $Scryned } | ForEach-Object Id)
# Under the profile directory, not %TEMP%, whose path can be an 8.3 short
# name that differs from the path the daemon reports.
$RunId = [guid]::NewGuid().ToString('N').Substring(0, 8)
$W = Join-Path $env:USERPROFILE "scryne-smoke-$RunId"
New-Item -ItemType Directory -Force (Join-Path $W 'work') | Out-Null
$W = (Get-Item $W).FullName
$Work = Join-Path $W 'work'
$Log = Join-Path (Get-Location).Path ('scryne-smoke-{0}.log' -f (Get-Date -Format 'yyyyMMdd-HHmmss'))

$env:SCRYNED_STATE_DIR = Join-Path $W 'state'
$env:SCRYNED_CONFIG = Join-Path $W 'settings.jsonc'
$env:SCRYNE_CLIENT_DIR = Join-Path $W 'client'
Remove-Item Env:SCRYNED_RUNTIME_DIR, Env:SCRYNE_CREDENTIAL_STORE -ErrorAction SilentlyContinue
# Its own profile, so its credential entry is not another run's.
$ProfileName = "smoke-$RunId"
$Shell = (Get-Command powershell.exe).Source
$S = ''
$a = $null
$completed = $false

# Runs a program, shows it and its output, keeps the output in $script:out
# and returns whether it exited 0.
function Run([string]$Exe, [string[]]$Arguments) {
    Say ('$ ' + (Split-Path $Exe -Leaf) + ' ' + ($Arguments -join ' '))
    $text = & $Exe @Arguments 2>&1 | ForEach-Object { "$_" }
    $code = $LASTEXITCODE
    $script:out = ($text -join "`n").TrimEnd()
    foreach ($line in $text) { Say "  $line" }
    if ($code -ne 0) { Say "  (exit $code)" }
    return ($code -eq 0)
}
# Field $N (1-based) of the tab-separated line whose first field is $Id.
function Field([string]$Id, [int]$N) {
    foreach ($line in ($script:out -split "`n")) {
        $parts = $line -split "`t"
        if ($parts[0] -eq $Id -and $parts.Count -ge $N) { return $parts[$N - 1] }
    }
    return ''
}

# --- attaching through pipes -------------------------------------------------

function Read-Bare([string]$Path) {
    try {
        $stream = New-Object IO.FileStream($Path, 'Open', 'Read', 'ReadWrite')
        $reader = New-Object IO.StreamReader($stream)
        $text = $reader.ReadToEnd()
        $reader.Close()
    } catch { return '' }
    # Escape sequences and whitespace go, so text wrapped across rows still
    # matches.
    $text = $text -replace "\x1b\[[0-9;?]*[ -/]*[@-~]", '' -replace "\x1b\][^\x07\x1b]*(\x07|\x1b\\)", ''
    return ($text -replace '\s', '')
}
function Start-Attach([string]$Name) {
    $screen = Join-Path $W "$Name.screen"
    Say "`$ scry attach $S   (through pipes; screen in $Name.screen)"
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $Scry
    $info.Arguments = "attach $S"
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
    return @{
        Process = $process
        File    = $file
        Copy    = $process.StandardOutput.BaseStream.CopyToAsync($file)
        Errors  = $process.StandardError.ReadToEndAsync()
        Screen  = $screen
    }
}
function Send-Keys($Attached, [string]$Text, [string]$Shown) {
    Say "  typed: $Shown"
    $bytes = [Text.Encoding]::ASCII.GetBytes($Text)
    try {
        $Attached.Process.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
        $Attached.Process.StandardInput.BaseStream.Flush()
    } catch { Say "  (scry is no longer reading input)" }
}
function Wait-Shows($Attached, [string]$Needle, [int]$Seconds) {
    $wanted = $Needle -replace '\s', ''
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if ((Read-Bare $Attached.Screen).Contains($wanted)) { return $true }
        if ($Attached.Process.HasExited) { break }
        Start-Sleep -Milliseconds 100
    }
    return (Read-Bare $Attached.Screen).Contains($wanted)
}
# Waits for the shell's prompt (PowerShell's starts "PS ").
function Wait-Ready($Attached) {
    if (Wait-Shows $Attached 'PS' 20) { Start-Sleep -Milliseconds 1000; return $true }
    return $false
}
# Ctrl+] detaches; returns scry's exit code.
function Stop-Attach($Attached) {
    Send-Keys $Attached ([string][char]0x1d) 'Ctrl+]'
    if (-not $Attached.Process.WaitForExit(15000)) {
        Say '  (scry did not exit; killing it)'
        $Attached.Process.Kill()
        $Attached.Process.WaitForExit()
    }
    [void]$Attached.Copy.Wait(5000)
    $Attached.File.Close()
    $errors = $Attached.Errors.Result
    if ($errors) { foreach ($line in ($errors.TrimEnd() -split "`n")) { Say "  stderr: $line" } }
    return $Attached.Process.ExitCode
}
function Show-Screen($Attached) {
    $text = Read-Bare $Attached.Screen
    if ($text.Length -gt 300) { $text = $text.Substring($text.Length - 300) }
    Say "  screen text: $text"
}
# The daemons from this binary that the run started.
function Get-Ours {
    return @(Get-Process scryned -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $Scryned -and $Before -notcontains $_.Id })
}

# --- the run ---------------------------------------------------------------

# The cleanup is in `finally`, so a failure or Ctrl+C still stops the daemon
# and removes the credential entry and the scratch directory.
try {
    Section 'Host'
    $os = Get-CimInstance Win32_OperatingSystem
    Say ('date      ' + (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))
    Say ("os        {0} {1} (build {2}), {3}" -f $os.Caption, $os.Version, $os.BuildNumber, $env:PROCESSOR_ARCHITECTURE)
    Say ("powershell {0}" -f $PSVersionTable.PSVersion)
    Say "shell     $Shell"
    Say "binaries  $B"
    foreach ($exe in $Scryned, $Scry) {
        $hash = (Get-FileHash -Algorithm SHA256 $exe).Hash.Substring(0, 16).ToLower()
        Say ("sha256    {0} {1}" -f (Split-Path $exe -Leaf), $hash)
    }
    Say "scratch   $W"
    Say "log       $Log"

    Section '1. Start the daemon'
    [void](Run $Scryned @('version'))
    if ((Run $Scryned @('start')) -and $script:out -match 'scryned started') { Pass 'daemon starts' } else { Fail 'daemon starts' }

    Section '2. Connect'
    Say "`$ (scryned token new --label smoke)[1] | scry login $ProfileName"
    $secret = (& $Scryned token new --label smoke)[1]
    $text = $secret | & $Scry login $ProfileName 2>&1 | ForEach-Object { "$_" }
    $script:out = ($text -join "`n")
    foreach ($line in $text) { Say "  $line" }
    if ($script:out -match "^$ProfileName`t") { Pass 'login (token stored in Credential Manager)' } else { Fail 'login' }
    [void](Run $Scry @('version'))

    Section '3. Register a directory and launch'
    if ((Run $Scry @('root', 'add', $Work)) -and $script:out -match 'present$') { Pass 'root add' } else { Fail 'root add' }
    if (Run $Scry @('new', '--cwd', $Work, '--', $Shell, '-NoLogo', '-NoProfile')) {
        $S = ($script:out -split "`n")[-1].Trim()
        Pass "new session $S"
    } else {
        Fail 'new session'
    }
    [void](Run $Scry @('ls'))
    if ((Field $S 3) -eq 'running' -and (Field $S 4) -eq 'free') { Pass 'ls shows it running and free' } else { Fail 'ls shows it running and free' }

    Section '4. Type and leave'
    $a = Start-Attach 'attach-1'
    if (Wait-Ready $a) { Pass 'attach shows the PowerShell prompt' } else { Fail 'attach shows the PowerShell prompt'; Show-Screen $a }
    Send-Keys $a "echo `"smoke-`$(40+2)`"`r" 'echo "smoke-$(40+2)"'
    if (Wait-Shows $a 'smoke-42' 10) { Pass 'typed input runs: smoke-42' } else { Fail 'typed input runs' 'smoke-42 not seen'; Show-Screen $a }
    Send-Keys $a "(Get-Location).Path`r" '(Get-Location).Path'
    if (Wait-Shows $a $Work 10) { Pass 'the shell runs in the chosen directory' } else { Fail 'the shell runs in the chosen directory'; Show-Screen $a }
    if ((Stop-Attach $a) -eq 0) { Pass 'Ctrl+] detaches with exit 0' } else { Fail 'Ctrl+] detaches with exit 0' }
    [void](Run $Scry @('ls'))
    if ((Field $S 3) -eq 'running' -and (Field $S 4) -eq 'free') { Pass 'still running, control released' } else { Fail 'still running, control released' }

    Section '5. Leave a command running and come back'
    $a = Start-Attach 'attach-2'
    [void](Wait-Ready $a)
    Send-Keys $a "Start-Sleep 3; echo `"back-`$(1+1)`"`r" 'Start-Sleep 3; echo "back-$(1+1)"'
    Start-Sleep -Milliseconds 500
    [void](Stop-Attach $a)
    [void](Run $Scry @('ls'))
    if ((Field $S 3) -eq 'running') { Pass 'running while nobody is attached' } else { Fail 'running while nobody is attached' }
    Say '  waiting 5 seconds'
    Start-Sleep 5
    $a = Start-Attach 'attach-3'
    if (Wait-Shows $a 'back-2' 15) { Pass 'reattach shows output made while away: back-2' } else { Fail 'reattach shows output made while away'; Show-Screen $a }
    [void](Stop-Attach $a)

    if ($Manual) {
        Section '6. Manual checks'
        Say '  The session opens in this window. Check, then press Ctrl+] to come back:'
        # Windows PowerShell does not colour Get-ChildItem's output.
        Say '    colour       Write-Host red -ForegroundColor Red; Write-Host blue -BackgroundColor Blue'
        Say '                 shows red text and a blue background, and typed commands are highlighted'
        Say '    full screen  edit (if installed) draws and quits'
        Say '    resize       resizing the window redraws; $Host.UI.RawUI.WindowSize.Width prints the new width'
        [void](Read-Host '  Press Enter to attach')
        & $Scry attach $S
        Say "  scry attach exited $LASTEXITCODE"
        foreach ($check in 'colour', 'full screen', 'resize') {
            $answer = Read-Host "  $check passed? [y/n/s=skipped]"
            Add-Content -LiteralPath $Log -Value "  ${check}: $answer" -Encoding UTF8
            if ($answer -like 'y*') { Pass "manual: $check" }
            elseif ($answer -like 's*') { Say "SKIP  manual: $check" }
            else { Fail "manual: $check" }
        }
    }

    Section '7. End and remove'
    [void](Run $Scry @('ls'))
    if (Run $Scry @('end', $S, '--rev', (Field $S 2))) { Pass 'end returns once the shell is gone' } else { Fail 'end' }
    [void](Run $Scry @('ls'))
    if ((Field $S 3) -like 'exited:*') { Pass 'ls shows it exited' } else { Fail 'ls shows it exited' }
    if (Run $Scry @('remove', $S, '--rev', (Field $S 2))) { Pass 'remove' } else { Fail 'remove' }
    # A failed ls lists nothing too.
    if ((Run $Scry @('ls')) -and -not (Field $S 1)) { Pass 'ls no longer lists it' } else { Fail 'ls no longer lists it' }
    [void](Run $Scry @('daemon', 'inspect'))
    if ($script:out -match "(?m)^state`trunning" -and $script:out -match "(?m)^sessions`t0") {
        Pass 'inspect: running with no sessions'
    } else {
        Fail 'inspect: running with no sessions'
    }
    $completed = $true
} finally {
    if (-not $completed) { Say ''; Say '== Interrupted' }
    Section '8. Stop and clean up'
    if ($a -and -not $a.Process.HasExited) {
        try { $a.Process.Kill(); $a.File.Close() } catch { }
    }
    $daemons = Get-Ours
    $daemons | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep 1
    $left = Get-Ours
    if ($daemons.Count -gt 0 -and $left.Count -eq 0) { Pass 'daemon stopped' } else { Fail 'daemon stopped' "$($daemons.Count) found, $($left.Count) left" }
    if ($Before.Count -gt 0) { Say "  left running: scryned $($Before -join ', '), which was running before the test" }
    cmdkey "/delete:$ProfileName.scryne" *> $null
    if ($LASTEXITCODE -eq 0) { Say "  removed the Credential Manager entry $ProfileName.scryne" }
    Say ''
    $daemonLog = Join-Path $env:SCRYNED_STATE_DIR 'scryned.log'
    Say "-- daemon log ($daemonLog), last 60 lines"
    if (Test-Path $daemonLog) { foreach ($line in (Get-Content $daemonLog -Tail 60)) { Say "  $line" } }
    if ($Keep) { Say "  kept $W" } else { Remove-Item -Recurse -Force $W -ErrorAction SilentlyContinue }

    Say ''
    if (-not $completed) {
        Say "RESULT  INTERRUPTED ($($script:passed) passed, $($script:failed) failed before it stopped)"
    } elseif ($script:failed -eq 0) {
        Say "RESULT  PASSED ($($script:passed) checks)"
    } else {
        Say "RESULT  FAILED ($($script:failed) of $($script:passed + $script:failed) checks)"
    }
    Say "Log: $Log"
}
if ($script:failed -eq 0) { exit 0 } else { exit 1 }
