# Platform testing

How to get `scryned` and `scry` onto a Mac or a Windows machine and check
that the terminal slice works there: start the daemon, connect, launch,
type, resize, leave, reattach and end. Record each run in
[plan 013, Phase 08](../specs/013-scryned-plan.md#phase-08---native-smoke-gate).

WSL is Linux, not Windows: run the Windows steps in PowerShell or Windows
Terminal.

## Get the binaries

### From CI

Each push runs `.github/workflows/ci.yml` on Ubuntu, macOS and Windows, and
keeps that runner's release binaries as an artifact: `scryne-macos-latest`
(arm64) and `scryne-windows-latest` (x86-64).

```sh
gh run list --workflow ci --limit 5
gh run download <run-id> --name scryne-macos-latest --dir scryne-bin
```

| OS | After download |
| --- | --- |
| macOS | `chmod +x scryne-bin/scry scryne-bin/scryned` and `xattr -d com.apple.quarantine scryne-bin/*` (artifacts are unsigned and lose the executable bit) |
| Windows | `scry.exe` and `scryned.exe` run as downloaded; SmartScreen may ask once |

Keep `scry` and `scryned` in the same directory: `scry` starts the `scryned`
beside it.

### From source

| OS | Prerequisites | Build |
| --- | --- | --- |
| macOS | Xcode Command Line Tools (`xcode-select --install`), Rust stable 1.96 or newer from rustup | `cd app && cargo build --release --bins` |
| Windows | Rust stable 1.96 or newer from rustup with the MSVC toolchain, Visual Studio Build Tools with "Desktop development with C++" | `cd app; cargo build --release --bins` |

The binaries are in `app/target/release`.

## Smoke test

The test uses its own state, settings and client directories, so it does not
touch a daemon or profiles already on the machine. Use one shell for every
step. `B` is the directory holding the binaries; `W` is a scratch directory.
From step 4 on, `scry` means `"$B/scry"` on macOS and `& "$B\scry.exe"` on
Windows.

### 1. Isolate and start

macOS:

```sh
export B=$PWD/scryne-bin W=$HOME/scryne-smoke
mkdir -p "$W/work"
export SCRYNED_STATE_DIR=$W/state SCRYNED_CONFIG=$W/settings.jsonc SCRYNE_CLIENT_DIR=$W/client
"$B/scryned" version
"$B/scryned" start
```

Windows (PowerShell):

```powershell
$B = "$PWD\scryne-bin"; $W = "$HOME\scryne-smoke"
New-Item -ItemType Directory -Force "$W\work" | Out-Null
$env:SCRYNED_STATE_DIR = "$W\state"; $env:SCRYNED_CONFIG = "$W\settings.jsonc"; $env:SCRYNE_CLIENT_DIR = "$W\client"
& "$B\scryned.exe" version
& "$B\scryned.exe" start
```

Expected: the version line, then `scryned started`.

### 2. Connect

macOS: `"$B/scryned" token new --label smoke | tail -1 | "$B/scry" login`

Windows: `(& "$B\scryned.exe" token new --label smoke)[1] | & "$B\scry.exe" login`

Expected: `local` and the workspace ID. The token goes to the Keychain or
Windows Credential Manager; the OS may ask once.

### 3. Register a directory and launch

macOS:

```sh
"$B/scry" root add "$W/work"
cd "$W/work" && "$B/scry" new -- /bin/zsh
"$B/scry" ls
```

Windows:

```powershell
& "$B\scry.exe" root add "$W\work"
Set-Location "$W\work"; & "$B\scry.exe" new '--' powershell.exe -NoLogo
& "$B\scry.exe" ls
```

Expected: the root line ends `present`; `new` prints a session ID; `ls`
shows it `running` and `free`. Call the ID `S`. The quotes around `--` keep
Windows PowerShell from consuming it.

### 4. Type, resize and leave

`scry attach S`. Check each, and note any that fail:

| Check | Expected |
| --- | --- |
| Prompt | The shell's prompt, in `work` |
| Typing | `echo smoke-$((40+2))` (Windows: `echo "smoke-$(40+2)"`) then Enter prints `smoke-42` |
| Colour | `ls -G /` (Windows: `Get-ChildItem C:\`) keeps the shell's colours |
| Full screen | `vim` (Windows: `edit` if installed, else skip) draws and quits with `:q` |
| Resize | Resizing the window redraws at the new size; `tput cols` (Windows: `$Host.UI.RawUI.WindowSize.Width`) prints the new width |
| Leave | `Ctrl+]` returns to the local shell with no error |

### 5. Reattach

Start a long command, leave, look, and come back:

1. `scry attach S`, run `sleep 30; echo back` (Windows: `Start-Sleep 30; echo back`), press `Ctrl+]` at once.
2. `scry ls`: still `running`.
3. Wait 30 seconds, `scry attach S`: the screen shows `back`. `Ctrl+]`.
4. Quit the terminal application altogether, open a new one, repeat the
   step 1 environment lines, and `scry attach S`: the same screen.

### 6. End

```sh
scry ls                           # copy S's revision (second column)
scry end S --rev <revision>
scry ls                           # exited, with a new revision
scry remove S --rev <that revision>
scry daemon inspect
```

Expected: `end` returns once the shell is gone; `ls` shows `exited:…`, then
nothing after `remove`; `inspect` says `running` with `sessions 0`.

### 7. Stop and clean up

There is no stop command yet. macOS: `pkill -f "$B/scryned"`. Windows: end
`scryned.exe` in Task Manager or `Stop-Process -Name scryned`. Then delete
`$W`, and the `local` entry in the Keychain or Credential Manager if wanted.
The daemon log is `$W/state/scryned.log`.

## Recording a run

Add to Phase 08's Evidence:

| Field | Example |
| --- | --- |
| Host | M4 Mac mini, macOS 15.x |
| Build | CI run 1234 artifact, or the commit built from source |
| Result | Passed, or the failing step, what happened, and the log excerpt |
