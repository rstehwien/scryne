# Platform testing

How to get `scryned` and `scry` onto a Mac or a Windows machine and check
that the terminal slice works there: start the daemon, connect, launch,
type, resize, leave, reattach and end. Record each smoke run in
[plan 013, Phase 08](../specs/013-scryned-plan.md#phase-08---native-smoke-gate).

[Phase 14](#phase-14-platform-acceptance) below runs the acceptance rows on
the Macs, on Linux arm64 and on Ubuntu, and the Windows manual test; its
results go in [Phase 14 results](#phase-14-results).

WSL is Linux, not Windows: run the Windows steps in PowerShell or Windows
Terminal.

## Get the binaries

### From CI

Each push runs `.github/workflows/ci.yml` on Ubuntu, macOS and Windows, and
keeps that runner's release binaries as an artifact: `scryne-macos-latest`
(arm64), `scryne-windows-latest` (x86-64) and `scryne-ubuntu-latest` (Linux
x86-64). CI builds no Linux arm64 binaries; see [Linux arm64
rows](#linux-arm64-rows).

```sh
gh run list --workflow ci --limit 5
gh run download <run-id> --name scryne-macos-latest --dir scryne-bin
```

| OS | After download |
| --- | --- |
| macOS | `chmod +x scryne-bin/scry scryne-bin/scryned` and `xattr -d com.apple.quarantine scryne-bin/*` (artifacts are unsigned and lose the executable bit) |
| Windows | `scry.exe` and `scryned.exe` run as downloaded; SmartScreen may ask once |
| Linux | `chmod +x scryne-bin/scry scryne-bin/scryned` |

Keep `scry` and `scryned` in the same directory: `scry` starts the `scryned`
beside it.

### From source

| OS | Prerequisites | Build |
| --- | --- | --- |
| macOS | Xcode Command Line Tools (`xcode-select --install`), Rust stable 1.96 or newer from rustup | `cd app && cargo build --release --bins` |
| Windows | Rust stable 1.96 or newer from rustup with the MSVC toolchain, Visual Studio Build Tools with "Desktop development with C++" | `cd app; cargo build --release --bins` |

The binaries are in `app/target/release`.

## Smoke test

`scripts/smoke.sh` (macOS, Linux) and `scripts/smoke.ps1` (Windows) run the
test and write everything to `scryne-smoke-<time>.log` in the current
directory: host and build details, each command and its output, a `PASS` or
`FAIL` per check, and the daemon log. They use their own state, settings and
client directories, so a daemon or profile already on the machine is not
touched, and they log in under a `smoke-<id>` profile whose credential entry they
remove at the end.

Both scripts clean up however they end, Ctrl+C included: they stop the
daemons they started, not ones already running from the same `scryned`, and
remove the credential entry and the scratch directory. An interrupted run ends
with `RESULT  INTERRUPTED`. On Windows a running `scryned.exe` cannot be
replaced, so stop any daemon started from `app\target\release` before
rebuilding.

macOS:

```sh
scripts/smoke.sh --manual scryne-bin
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1 -Manual scryne-bin
```

The session runs the login shell on macOS (`SMOKE_SHELL` picks another) and
Windows PowerShell on Windows. The OS may ask once to allow Keychain or
Credential Manager access.

| Step | Checks |
| --- | --- |
| Start and connect | The daemon starts; `login` stores the token. `smoke.sh` starts it with a pipe on descriptor 9, which must close once `start` returns, and a second `start` must say it is already running |
| Launch | `root add` reports the directory present; `new` starts a session; `ls` shows it running and free |
| Type and leave | `scry attach` through pipes shows the prompt; typed `echo` prints `smoke-42`; the shell is in the chosen directory; `Ctrl+]` detaches with exit 0 and releases control. `smoke.sh` also sends `Ctrl+C` to a running `ping` (a loop where there is no `ping`), and the shell takes the next command |
| Reattach | A command left running finishes while nobody is attached, and a new attach shows its output |
| A client that goes away (`smoke.sh`) | `kill -9` of `scry attach`: within 5 seconds the session is running and free |
| Manual (`--manual`, `-Manual`) | In an interactive `scry attach`: colours, a full-screen program, and resizing. The script asks for each and records the answer |
| End | `end` returns once the shell is gone; `ls` shows it exited; `remove` deletes it; `inspect` shows no sessions |
| Stop | The daemon is stopped |

`--keep` (`-Keep`) leaves the scratch directory, with each attach's raw
screen output, for a closer look at a failure.

## Routes

`scry login` makes a profile for a route; every other command then works
the same over it. `crates/scry/tests/routes.rs` runs each route on Linux
against an unprivileged `sshd` on a free port and rootless Podman.

| Route | On the daemon's side | Login |
| --- | --- | --- |
| SSH | `scry` and `scryned` in one directory; the host in `known_hosts` | `scry login box --ssh dev@box --remote-scry ~/bin/scry` |
| Podman, Docker | `scripts/scryned-container.sh --bin <dir> --publish 127.0.0.1:7701 scryned`, with Linux binaries of the container's architecture in `<dir>` | `scry login box --podman scryned --remote-scry /opt/scryne/scry`, and `--published 127.0.0.1:7701` to skip `exec` |
| Private WSS | A listener with `certificateFile` and `keyFile` (`tailscale cert`); `scryned token new --label <device>` | `scry login node --url wss://<node>:<port>/rpc --workspace <id>`, the secret on stdin; `--ca <pem>` or `--pin <hex>` instead of the system's roots |

SSH and container logins run `scry remote login` once, which reads the
descriptor and mints a token. Later connections run `scry remote bridge`
through `ssh -T` or `exec -i`, unless the profile names a published port.
TLS is checked end to end against the pin read at login. `SCRY_SSH` names
another `ssh` program, as `GIT_SSH` does. `scry login` prints the
workspace ID that `--workspace` asks for.

## Phase 14: platform acceptance

Spec 013 R5.1 needs every 012 matrix row owned by the daemon, a route
adapter or the CLI to pass on Linux x86-64 and arm64 and on macOS; R5.2
needs a written manual test on native Windows. CI runs the automated cells
on `ubuntu-latest`, `macos-latest` and `windows-latest`. What is left runs
on the owner's machines:

| Host | Automated cells | Row script | By hand |
| --- | --- | --- | --- |
| Mac mini | `cargo test --workspace` on the Mac | `scripts/macos-rows.sh`: local, `--ssh` to Ubuntu, `--podman` | Live programs, sleep and wake, reboot, sign-out, launchd |
| MacBook Air (optional) | `cargo test --workspace` on the laptop | `scripts/macos-rows.sh`: local, `--ssh` to Ubuntu | [Laptop sleep](#macbook-air-optional): lid closed, on battery |
| Linux arm64 (Podman on the Mac mini) | `scripts/linux-in-container.sh --test` | `scripts/macos-rows.sh --podman` | Live programs, container recreation |
| Windows | CI | `scripts\windows-rows.ps1`: local, `-SshHost` to Ubuntu, `-Restart` | [The manual test](#windows-manual-test): what the script prompts for, and W20–W22 |
| Ubuntu x86-64 | CI and this machine | — | [Reboot, sign-out and systemd](#ubuntu-reboot-sign-out-and-systemd) |

Write down the commit and the binaries' `sha256` lines (the logs print
them) for every run. A row you do not run is an evidence gap: mark it so in
[the results](#phase-14-results); never leave it blank.

### The row script

`scripts/macos-rows.sh` runs from the Mac against one daemon and writes
`scryne-rows-<route>-<time>.log` in the current directory, with a `PASS`,
`FAIL` or `SKIP` per check and a `RESULT` line, as the smoke scripts do.
The client side is isolated: its own profile directory and a token in a
file there (`SCRYNE_CREDENTIAL_STORE=file`), so the Keychain and your
profiles are not touched.

| Route | Daemon | Run |
| --- | --- | --- |
| local | An isolated daemon from `<bin>`, stopped at the end | `scripts/macos-rows.sh [--manual] <bin>` |
| SSH | Your daemon on the host, started if none runs | `scripts/macos-rows.sh [--manual] --ssh dev@ubuntu --remote-scry /home/dev/scryne-bin/scry <bin>` |
| Podman | `scryned` in an existing container | `scripts/macos-rows.sh [--manual] --podman scryne-arm64 [--published 127.0.0.1:7701] <bin>` |

On the SSH and Podman routes the daemon is yours: the run touches only
what it makes (one directory under your home there, or `--dir`, a root,
its sessions and its token) and removes them at the end. It runs the
host-side steps with `ssh -T -o BatchMode=yes` (`SCRY_SSH` names another
program) or `podman exec`, and never changes `~/.ssh`. Ctrl+C cleans up as
well.

| Section | Rows | Checks | Routes |
| --- | --- | --- | --- |
| 1, 2 | A03, A07 | `scryned start` (local) with a pipe on descriptor 9, which closes once it returns, and a second `start` that says it is already running; login through the route, `version` at protocol 0.2; issue, list (no secret), revoke a second token, and the first still works | all |
| 3 | A05 | State and run directories `0700` and the descriptor `0600`, all yours; a `0644` descriptor (which starts no daemon either), another workspace ID and another key are each refused before anything is sent | modes on all; refusals local only |
| 4, 5 | A03, A19 | `root add`, `new`, `ls`; typing through `scry attach`, the working directory, `Ctrl+]`, output made while detached; red text arrives as an SGR colour; Unicode both ways (`é✓日` printed, and typed bytes reach the shell intact); Up arrow recalls the last command (not in `sh` or `dash`); `Ctrl+C` stops a running `ping` (a loop where there is no `ping`) and the shell takes the next command | all |
| 6 | A03, A10 | `kill -9` of `scry attach`: within 5 seconds the session is running and free. The route helper (`ssh`, `podman`) killed under an attach: exit 1, the session keeps running, a new attach works | client kill on all; helper on SSH, Podman exec |
| 7 | A20, A22 | An OSC 9 notification while nobody is attached reaches `inbox` unread; the notifier keeps running, because where the shell marks commands (OSC 3008, OSC 133) a report from a command that has ended is cleared with it; `read`, a stale revision refused, `report done`, `dismiss`; `Ctrl+C` then stops the notifier | all |
| 8 | A23, A25, A26, A35, A24 aliases, A30 | `stat` of exact CRLF bytes, `ls-files`, `cat`, `get`, `watch` sees another writer, a save over a replaced revision conflicts, `put --rev`, `put --create`, `edit`; a save through a link inside the root writes the target and keeps the link, through a link out of every root is refused, create never follows a dangling link; case aliases name one file on a volume that ignores case (APFS default) and another file where it does not; a save into a read-only directory fails; a `scry edit` whose file changes on the host while the editor is open exits 1 and keeps the host's text; an editor open for 35 seconds, longer than the daemon's ping deadline, still saves | all; read-only check not as root |
| 9 | A46 | `git discover`, `repos`, `status`, `log`, `diff`; `search names` and `search text` | all; git when the host has it |
| 10 (`--manual`) | A19 | In an interactive attach: colour, `vim`, `less`, the agent CLI (`--agent`, `claude` by default), resizing, Unicode; you answer each | all |
| 11 (`--manual`) | A10 | A clock runs in the session while you put the Mac to sleep for at least 60 seconds; within 25 seconds of waking, the attach shows new output or has ended, never hangs; the session still runs and takes typing | all |
| 12 | A03, A20 | `end` returns once the shell is gone, `ls` shows it exited, `remove` | all |
| 13 | A21 | `kill -9` of the daemon: the next command starts one over the stale descriptor, the session is `lost` and nothing restarts it, `resume` starts a new one; `daemon stop` refused at a stale revision and without the running session confirmed, then stops with it; `daemon retire` refuses new sessions, keeps the running one, and exits once it ends | local only |

The script needs `bash` (macOS's 3.2 does), `perl`, `mkfifo` and `pgrep`.
`--keep` leaves the scratch directories. Section 11 asks before it starts;
answer `n` to leave it out of a run.

### The Windows row script

`scripts\windows-rows.ps1` runs most of the [Windows manual
test](#windows-manual-test) from Windows Terminal, in Windows PowerShell
5.1, with the log, `PASS`, `FAIL` and `SKIP` lines and `RESULT` of the
other scripts: `scryne-rows-windows-<route>-<time>.log` in the current
directory. Its login token goes to Credential Manager as
`rows-<id>.scryne`, and the run deletes it.

| Route | Daemon | Run |
| --- | --- | --- |
| local | An isolated daemon from `<bin>`, stopped at the end | `powershell -ExecutionPolicy Bypass -File scripts\windows-rows.ps1 [-Manual] [<bin>]` |
| SSH | Your daemon on the host, as in W19 | `... windows-rows.ps1 [-Manual] -SshHost res@tardis -RemoteScry /home/res/scryne-bin/scry [<bin>]` |
| Restart | An isolated daemon left running across a sign-out or restart | `... windows-rows.ps1 -Restart start`, sign out or restart, then `... -Restart check` |

`<bin>` is `$HOME\scryne-bin` by default. A daemon already running from
`<bin>` is left alone. Over SSH the run touches only what it makes, as
`macos-rows.sh` does, and checks on the host that its token ends revoked.
`-Keep` leaves the scratch directories.

With `-Manual` the script stops before each step a person has to do, says
in this window what to do (in the session, or in another tab or window it
opens), waits for Enter, then checks what it can and asks `y`, `n` or `s`
(skipped) for the rest. Run it in a window you can resize, with `edit` and
`claude` installed. `-Agent` names another agent CLI; over SSH the agent
runs on the host, so it is skipped unless `-Agent` is given.

| Section | Steps | Checks | Routes |
| --- | --- | --- | --- |
| 1, 2 | W03, W04, A07 | `scryned start` returns and one daemon runs; login; the token in Credential Manager; `version` at protocol 0.2; issue, list (no secret) and revoke a second token, and the first still works | both; start local only |
| 3 | W05, A05 | The descriptor's ACL is only you, `(F)`, not inherited; readable by Everyone it is refused and starts no daemon; with the grant removed it works; another workspace ID and another key are refused | local |
| 4 | W06, W19 | `root add` prints `present` and no `\\?\`; over SSH a relative root is refused with exit 2; `new`; `ls` shows it `running` and `free` | both |
| 5 | W07, W19, A19 | Through pipes: typing, the working directory, `uname` over SSH, red as SGR, Unicode out and typed in, Up arrow, Ctrl+C stopping `ping -t` (`ping` on Linux), Ctrl+] with exit 0, then `running` and `free` | both |
| 6 | W09 | Output made while detached is there on reattach | both |
| 7 | W08 | `cmd.exe` prompts in the directory, runs commands, no UNC error; `end` | local |
| 8 | W16, W19 | `scry.exe` ended as Task Manager does: the session keeps running, `free` within 5 seconds; over SSH, the route's `ssh.exe` ended: exit 1 and the session keeps running; a new attach works | both |
| 9 | W14, A20, A22 | An OSC 9 notification with nobody attached is in the inbox, unread, with its text; `read`; a stale revision refused; `clear` sets it idle; Ctrl+C ends the notifier | both |
| 10 | W11, W12, W19, A23–A26, A30, A35 | `stat` of exact CRLF bytes, `ls-files`, `cat`, `get`, `watch` sees another writer, a save over a replaced revision conflicts, `put --rev` written then refused, `put --create`, `scry edit` with a scripted editor; case aliases name one file on NTFS and two on ext4; saves through junctions inside and out of the root; a save into a directory denied to you, and over a file held open without sharing, fails and changes nothing | both; junctions and A30 local |
| 11 | W15, A46 | `git discover`, `repos`, `status`, `log`, `diff`; `search names` and `search text` | both; git when the host has it |
| 12 (`-Manual`) | W07, W10, W13, W11, W16 | In an interactive attach: colour, `edit` in the session (`vim` and `less` over SSH), resizing. The agent CLI: `inbox --all` lists the session while it waits for approval, its screen comes back on reattach, it answers. `scry edit` in Edit left open 40 seconds saves; again, with a line the script appends while Edit is open, it is refused and your copy kept. A tab attached to the session, closed: the session is `free` within 5 seconds | both; the agent over SSH with `-Agent` |
| 13 | W17 | `end` returns once the shell is gone, `ls` shows it exited, `remove` | both |
| 14 | W17, W22 A21 | The daemon ended as Task Manager does: its descriptor is left, the next command starts one, the session is `lost` and `resume` starts it again; `daemon stop` refused at a stale revision and without the session confirmed, then stops; with `-Manual`, closing the window that ran `scryned start` leaves the daemon running; `daemon retire` refuses new sessions and exits once the last one ends | local |

`-Restart start` (W18) starts an isolated daemon with a session running
`ping -t`, records it in `$HOME\scryne-rows-restart.json`, and says what to
do next. `-Restart check`, after a sign-out or a restart, records whether
the daemon survived and the session's state, checks that nothing started
a daemon by itself, requires `lost` after a restart, resumes a lost
session, and removes everything.

Section 9 keeps the notifier running, as an agent waiting for input does:
where the shell marks commands (OSC 133, or the OSC 3008 that systemd's
`/etc/profile.d/80-systemd-osc-context.sh` sends on Ubuntu 26.04), what a
command reported ends when the command does.

### macOS rows

On the Mac mini, with the Mac binaries in `scryne-bin` ([Get the
binaries](#get-the-binaries)) and the repository checked out. First install
the agent CLI if it is not there: Claude Code, `curl -fsSL
https://claude.ai/install.sh | bash`, then `claude` once in a normal
terminal to sign in. `vim` and `less` come with macOS.

**M1. Automated cells on APFS.** `cd app && cargo test --workspace
--no-fail-fast 2>&1 | tee ../scryne-tests-$(date +%Y%m%d-%H%M%S).log`.
Expect every suite `ok`; the SSH route test runs against a throwaway
`sshd`, and the container tests say they are skipped.

**M2. Smoke.** `scripts/smoke.sh --manual scryne-bin`. Expect `RESULT
PASSED`.

**M3–M6. Local rows.** `scripts/macos-rows.sh --manual scryne-bin`.
Expect `RESULT PASSED` with one `SKIP` (no route helper locally), and
section 8 saying the volume ignores case. M3 is sections 1–9 and 12, M4
section 13, M5 section 10 and M6 section 11. For M6, check that the Mac
really slept: `pmset -g log | grep -E 'Entering Sleep|Wake from' | tail -3`
shows a sleep between the start of section 11 and the `awake at` time in
the log.

**M7, M8. Mac → Ubuntu over SSH.** On Ubuntu, put Linux `scry` and
`scryned` together in `~/scryne-bin` (the `scryne-ubuntu-latest` CI
artifact, or `cargo build --release --bins` there). By hand, once: give
the Mac a key Ubuntu accepts (an agent, or a key without a passphrase,
since the 10 s connect bound includes SSH authentication) and accept
Ubuntu's host key with `ssh dev@ubuntu true`. Then `scripts/macos-rows.sh
--manual --ssh dev@ubuntu --remote-scry /home/dev/scryne-bin/scry
scryne-bin`. Expect `RESULT PASSED`, with section 8 saying
`case-sensitive`. M8 is sections 10 and 11: `vim` and `less` on Ubuntu,
and sleep against a daemon that stays awake, which closes the silent
connection after 30 seconds, so the attach has ended with exit 1 and a new
attach works.

**M9. Mac → Podman on the Mac.** [Linux arm64](#linux-arm64-rows) L3 and
L4 are this row.

**M10–M12** use the daemon as installed, with its default directories.
Before each, start one marked session:

```sh
export PATH="$PWD/scryne-bin:$PATH"
scryned start
scryned token new --label a21 | tail -1 | scry login a21   # once
mkdir -p ~/scryne-a21 && scry root add ~/scryne-a21        # once
scry new --cwd ~/scryne-a21 --label a21 -- /bin/sh -c 'while :; do date; sleep 5; done'
scry ls                                                    # a21 running
```

**M10. Reboot.** Apple menu > Restart, and log in. `pgrep -fl 'scryned
serve'` shows no daemon until a client starts one. `scry ls` starts it;
expect the `a21` session `lost`, no process of it (`pgrep -f 'while :; do
date'` finds nothing), and no session started by itself. `scry resume
<id>` starts a new one; end and remove both.

**M11. Sign-out.** With the daemon and a marked session started from
Terminal, Apple menu > Log Out, and log in. Record `pgrep -fl 'scryned
serve'` and the session's state in `scry ls`. Nothing promises survival
here: `lost` with a daemon `scry` restarted, or `running` with the old
daemon, are results to record, not failures; anything else fails.

**M12. launchd user agent.** Stop the daemon (`scry daemon inspect`, then
`scry daemon stop --rev <revision> --session <id>` for each running
session). Then, by hand, install an agent for the binaries' path:

```sh
cat > ~/Library/LaunchAgents/dev.scryne.scryned.plist <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>dev.scryne.scryned</string>
  <key>ProgramArguments</key><array><string>$PWD/scryne-bin/scryned</string><string>serve</string></array>
  <key>RunAtLoad</key><true/>
</dict></plist>
EOF
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.scryne.scryned.plist
launchctl print gui/$(id -u)/dev.scryne.scryned | grep -E 'state|pid'
```

Expect `state = running` and a pid, and `scry ls` answering from it
without starting another daemon (`pgrep -fl 'scryned serve'` shows one,
`serve` without `--detached`). Start a marked session, log out and in, and
record whether launchd started the daemon again at login and the session's
state (the agent belongs to the login session, so `lost` is expected).
Reboot and record the same. Then remove the agent: `launchctl bootout
gui/$(id -u)/dev.scryne.scryned && rm
~/Library/LaunchAgents/dev.scryne.scryned.plist`. When done, end and
remove the marked sessions and `scry root remove` the `~/scryne-a21` root.

**M13. Case-sensitive APFS (optional).** `hdiutil create -size 200m -fs
"Case-sensitive APFS" -volname scryne-cs ~/scryne-cs.dmg && hdiutil attach
~/scryne-cs.dmg`, then `scripts/macos-rows.sh --dir /Volumes/scryne-cs
scryne-bin`. Expect section 8 to say `case-sensitive`. Afterwards
`hdiutil detach /Volumes/scryne-cs && rm ~/scryne-cs.dmg`.

### MacBook Air (optional)

The Air runs the same macOS on the same architecture as the Mac mini, so
most rows would repeat the mini's results. It is worth running for what a
laptop does differently, and 013 does not wait for it: a step not run here
is recorded as an evidence gap.

- **Sleep.** Closing the lid is its own path into sleep. On battery a
  laptop drops into standby after a while, which the mini (`standby 0`)
  never does, and Wi-Fi is off while it sleeps.
- **Slower hardware.** Fewer cores and thermal throttling show up timing
  bounds that the mini meets easily (the 10 s connect, the 25 s wake).
- **A work-managed machine.** Device management, security software or
  Gatekeeper rules may block unsigned binaries, a listening `scryned` or
  Keychain access. Check your employer's rules before running unsigned
  code, and record whatever is blocked as the result.

Set up as for the Mac mini: binaries from the same commit, built there
with `cd app && cargo build --release --bins`, Claude Code installed and
signed in, and an SSH key Ubuntu accepts, as for M7.

**A1. Automated cells.** As M1.

**A2. Smoke.** As M2.

**A3. Local rows, Sleep.** `scripts/macos-rows.sh --manual <bin>`, on AC
power, with section 11 put to sleep from Apple menu > Sleep. This covers
M3–M6 on the laptop. Expect `RESULT PASSED` with one `SKIP`.

**A4. Local rows, lid closed.** Run the rows again on battery. Answer `s`
to each section 10 check, and in section 11 close the lid for at least 30
minutes instead of Sleep. Check with `pmset -g log | grep -E 'Entering
Sleep|Wake from|Standby' | tail -5` that the laptop slept, and record
whether it reached standby.

**A5. Rows to Ubuntu over SSH, lid closed.** As M7 and M8, with section 11
done by closing the lid on battery for at least 30 minutes. Expect the
attach to have ended with exit 1 and a new attach to work. Record whether
it woke on the same Wi-Fi network.

M9–M13 (Podman, reboot, sign-out, launchd, case-sensitive APFS) are not
repeated on the Air: they are recorded as `not run: gap`, covered on the
Mac mini.

### Linux arm64 rows

CI builds no Linux arm64 binaries. On the Mac mini, Podman's machine is
Linux arm64, so the binaries are built, and the tests run, in a container
there. First Podman: `brew install podman`, then `podman machine init
--cpus 6 --memory 8192 --disk-size 60 && podman machine start` (for an
existing machine: `podman machine stop`, `podman machine set --cpus 6
--memory 8192`, start). `podman info --format '{{.Host.Arch}}'` prints
`arm64`.

**L1. Automated cells.** `scripts/linux-in-container.sh --test linux-arm64
2>&1 | tee scryne-arm64-tests-$(date +%Y%m%d-%H%M%S).log`. It copies
`app/` and `docs/` into a `rust:1` container, runs `cargo test --workspace`
and `cargo build --release --bins` as an ordinary user, and puts `scry` and
`scryned` in `linux-arm64/`. Expect `host: Linux ... aarch64` at the top
and every suite `ok`. The image has no `sshd` and no container engine, so
those route tests skip; L3 and L4 cover the routes.

**L2. The daemon.** `scripts/scryned-container.sh --bin linux-arm64
--publish 127.0.0.1:7701 scryne-arm64`, then, for the live programs and
Git, `podman exec scryne-arm64 sh -c 'apt-get update && apt-get install -y
--no-install-recommends git vim less'`. Expect `podman exec scryne-arm64
uname -m` to print `aarch64` and `podman exec scryne-arm64
/opt/scryne/scryned version` its version.

**L3, L5. Rows through the exec bridge.** `scripts/macos-rows.sh --manual
--podman scryne-arm64 scryne-bin`. Expect `RESULT PASSED` with the unsafe
descriptor, read-only directory (the daemon runs as root) and A21 checks
skipped. L5 is section 10: `vim` and `less` run in the container; answer
`s` for the agent unless you installed one there (`apt-get install -y
nodejs npm && npm install -g @anthropic-ai/claude-code`, which then needs
signing in). Answer `n` to the sleep check, which M8 covers.

**L4. Rows through the published port.** `scripts/macos-rows.sh --podman
scryne-arm64 --published 127.0.0.1:7701 scryne-bin`. Expect `RESULT
PASSED`; route loss is skipped (no helper).

**L6. Container recreation**, with a throwaway client directory:

```sh
export SCRYNE_CLIENT_DIR=$(mktemp -d) SCRYNE_CREDENTIAL_STORE=file
scry login arm64 --podman scryne-arm64 --remote-scry /opt/scryne/scry
podman exec scryne-arm64 mkdir -p /root/recreate
scry root add /root/recreate
scry new --cwd /root/recreate -- /bin/sh -c 'while :; do date; sleep 5; done'
podman rm -f scryne-arm64
scripts/scryned-container.sh --bin linux-arm64 --publish 127.0.0.1:7701 scryne-arm64
scry ls
scry root list
```

Expect `scry ls` to answer without logging in again (workspace, token and
key live in the `scryne-arm64-state` volume), the session `lost` (the
container's processes went with it), nothing restarted, and the root
`missing` (the container's own files were not in the volume). Remove the
session and root, then `podman rm -f scryne-arm64 && podman volume rm
scryne-arm64-state`, and remove the `SCRYNE_CLIENT_DIR` directory.

**L7.** Reboot, sign-out and systemd do not apply to a container. Without
a native arm64 Linux host they are evidence gaps for arm64.

If a Linux x86-64 machine has to make the arm64 binaries instead, a cross
build works (`rustup target add aarch64-unknown-linux-gnu`, `sudo apt
install gcc-aarch64-linux-gnu`, then
`CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc cargo
build --release --bins --target aarch64-unknown-linux-gnu`), but it runs
no tests, and the binaries need a C library no newer than the container's
Debian. The in-container build has neither problem.

### Ubuntu: reboot, sign-out and systemd

A21 on Ubuntu x86-64, with the daemon as installed and a marked session as
for M10. First record `loginctl show-user $USER -p Linger` and `busctl
get-property org.freedesktop.login1 /org/freedesktop/login1
org.freedesktop.login1.Manager KillUserProcesses` (Ubuntu's default is `b
false`). `scryned start` warns about logout only when linger is off and
`KillUserProcesses` is on.

**U1. Sign-out without linger.** `scryned start` from a desktop terminal,
the marked session, log out of the desktop and back in. Expect the session
`running` with `KillUserProcesses` off; record it either way.

**U2. systemd scope with linger**, which you turn on by hand (`loginctl
enable-linger`): stop the daemon (`scry daemon inspect`, `scry daemon stop
--rev <revision> --session <id>`), `scryned start`, and check it runs in a
systemd scope: `cat /proc/$(pgrep -f 'scryned serve' | head -1)/cgroup`
names a `run-*.scope` under `user@`. Log out and in; expect the session
`running`. Turn linger off again if it was off.

**U3. Reboot.** Expect the session `lost`, no daemon until a client starts
one, and nothing restarted by itself.

### Windows manual test

Spec R5.2, on native Windows (WSL does not count), in Windows Terminal with
Windows PowerShell 5.1 unless a step says otherwise. Each step lists what to
expect; anything else is a failure to record with what was seen. Use the
same commit as the other hosts.

After W01 and W02, [the row script](#the-windows-row-script) runs W03–W17
and W19 (`-Manual` for the steps a person does, `-SshHost` for W19) and
W18 (`-Restart`); record its logs in the results. The steps below say what
each one checks, and are how to run one by hand.

**W01. Install the prerequisites.**

- Windows 11; record `winver`'s version and build.
- `scry.exe` and `scryned.exe` in `$HOME\scryne-bin`: the
  `scryne-windows-latest` CI artifact, or a source build ([Get the
  binaries](#get-the-binaries)). Then, in each new window:
  `$env:Path = "$HOME\scryne-bin;$env:Path"; $T = "$HOME\scryne-manual"`.
- Git for Windows: `winget install --id Git.Git -e`. The agent CLI and the
  Git steps need it.
- Microsoft Edit, a terminal editor that waits until it is closed:
  `winget install --id Microsoft.Edit -e`. Check `edit --version`.
- The agent CLI, Claude Code: `irm https://claude.ai/install.ps1 | iex`,
  then a new window, `claude --version`, and `claude` once to sign in.
- OpenSSH Client: `Get-WindowsCapability -Online -Name OpenSSH.Client*`
  shows `Installed` (otherwise Settings > System > Optional features). By
  hand, for the SSH steps: a key the Ubuntu and Mac hosts accept, loaded in
  `ssh-agent` or without a passphrase, and each host key accepted once with
  `ssh dev@ubuntu exit` and `ssh dev@mac exit`. On the Mac, turn on Remote
  Login (System Settings > General > Sharing).
- On Ubuntu and the Mac: their own `scry` and `scryned` together in
  `~/scryne-bin`, and OpenSSL for the private WSS certificate (both have
  it).

Then, from the repository in Windows Terminal, check them:
`powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1 -Prereqs
-SshHost dev@ubuntu,dev@mac`. It starts no daemon. It prints a `PASS` or
`FAIL` line for each item above, says how to install anything missing, and
writes `scryne-prereqs-<time>.log` with the full SHA-256 of both binaries
for the results table. Expect `RESULT PASSED`. It cannot check that
`claude` is signed in. Without `-SshHost` it checks only this machine.

**W02. Smoke.** `powershell -ExecutionPolicy Bypass -File
scripts\smoke.ps1 -Manual $HOME\scryne-bin`. Expect `RESULT PASSED`.

**W03. Start the daemon.** `scryned version` prints its version.
`scryned start` prints `scryned started` and returns at once.
`Get-Process scryned` shows one process.

**W04. Connect.** `scryned token new --label windows-manual` prints an ID
and a secret. `scry login win`, and paste the secret at the prompt: it
prints `win`, a tab and the workspace ID. `cmdkey /list:win.scryne` shows
one entry. `scry version` shows `protocol 0.2` and the same workspace.

**W05. Descriptor protection (A05).** `icacls
"$env:LOCALAPPDATA\scryned\run\endpoint.json"` lists only your user, with
`(F)` and no `(I)`. After `icacls <that file> /grant "*S-1-1-0:(R)"`,
`scry ls` fails with exit 1 and `not trusted`; after `icacls <that file>
/remove "*S-1-1-0"`, `scry ls` works again.

**W06. Launch.** `New-Item -ItemType Directory -Force $T\work`. `scry root
add $T\work` prints the path without a `\\?\` prefix and `present`. `$S =
scry new --cwd $T\work '--' powershell.exe -NoLogo` (quote `'--'` so
PowerShell passes it) prints an ID; `scry ls` shows it `running` and `free`.

**W07. Type.** `scry attach $S`. Expect the prompt `PS
C:\Users\<you>\scryne-manual\work>`, and:

- `echo "scryne-$(6*7)"` prints `scryne-42`.
- `Write-Host red -ForegroundColor Red` prints red; Up arrow recalls the
  last command.
- `"héllo ✓ 日本"` prints those characters.
- `ping -t 127.0.0.1`, then Ctrl+C, stops it.
- Resizing the window redraws; `$Host.UI.RawUI.WindowSize` reports the new
  size.
- Ctrl+] returns to your prompt, `$LASTEXITCODE` is 0, and `scry ls` shows
  the session `running` and `free`.

**W08. cmd.exe.** `$C = scry new --cwd $T\work '--' cmd.exe`, `scry
attach $C`: `cd` prints `C:\Users\<you>\scryne-manual\work`, with no UNC
error. Ctrl+], then `scry end $C --rev <revision from scry ls>`.

**W09. Leave and come back.** In `scry attach $S`, type `Start-Sleep 5;
"back-$(1+1)"` and press Ctrl+] at once. After 10 seconds, `scry attach $S`
shows `back-2`.

**W10. Edit and save a file in the session.** In `scry attach $S`: `edit
notes.md` fills the window; type two lines, Ctrl+S saves, resizing the
window redraws, Ctrl+Q quits and the prompt returns intact. `Get-Content
notes.md` prints the two lines.

**W11. `scry edit` and conditional saves.** In your own window:

- `$env:EDITOR = "edit"`; `scry stat $T\work\notes.md` prints the revision,
  length, SHA-256, `text`, media type, encoding and line endings.
- `scry edit $T\work\notes.md` opens Edit on a copy; add a line, Ctrl+S,
  Ctrl+Q. Expect `<revision>` and `written`; `scry cat $T\work\notes.md`
  shows the line.
- `scry edit $T\work\notes.md` again; while Edit is open, in a second
  window `Add-Content $T\work\notes.md agent`; save and quit. Expect exit 1,
  both revisions, the two texts and `kept at <copy>`; the file still ends
  with `agent`.
- `Set-Content -Path $T\three.txt -Value three -NoNewline`; `scry put
  $T\work\notes.md --rev <revision from scry stat> --from $T\three.txt`
  prints `written`; the same command again fails with exit 1 and `it is
  now at`. Use `--from`: Windows PowerShell pipes text to a program with a
  byte-order mark and CRLF, and `put` saves what it is given.
- `scry watch $T\work\notes.md --count 1` prints `watching` and its ID;
  `Add-Content $T\work\notes.md more` in a second window makes it print a
  `changed` or `replaced` line and exit 0.

**W12. NTFS case aliases.** `Set-Content -Path $T\work\ReadMe.md -Value one
-NoNewline` (name the parameters: Windows PowerShell 5.1 binds positional
ones after `-NoNewline` the wrong way round and writes a file named `one`).
`scry stat $T\work\ReadMe.md` gives revision R. `scry locate
$T\work\README.MD` prints `<root>:/ReadMe.md` and R. `scry put
$T\work\readme.md --rev R --from $T\three.txt` prints `written`, and
`Get-ChildItem $T\work -Name` lists only `ReadMe.md` of the three
spellings. `scry put $T\work\README.md --create --from $T\three.txt` fails
with exit 1.

**W13. Run an agent CLI.** In `scry attach $S`: `claude` (if it is not
found, the daemon started before Claude Code was installed: stop it as in
W17 and start it again from a new window). Its interface
draws in the whole window and stays legible while you resize. Ask it to
list the files here; approve the command it asks to run; it answers. While
it waits for your approval, `scry inbox --all` in another window lists the
session; record its status and read columns. Ctrl+] while it is working,
then `scry attach $S`: its screen comes back. `/exit` returns to the
PowerShell prompt.

**W14. Attention.** In `scry attach $S`: `Start-Sleep 2; Write-Host
-NoNewline "$([char]27)]9;win-note$([char]7)"`, then Ctrl+] at once. After
3 seconds `scry inbox` lists `$S` `unread` with message `win-note`. `scry
read $S --rev <revision>` shows it `read`; `scry clear $S --rev <new
revision>` sets it `idle`, and `scry inbox` no longer lists it.

**W15. Git and search (A46).** In `$T\work`: `git init`, `git add
notes.md`, `git -c user.name=w -c user.email=w@example.invalid commit -m
win-commit`, `Add-Content notes.md change`. With the root ID from `scry
root list`: `scry git discover <root>` prints `found 1`; `scry git repos`
lists `$T\work`; with its ID, `scry git status <repo>` shows `notes.md`
modified, `scry git log <repo>` shows `win-commit`, and `scry git diff
<repo> $T\work\notes.md` shows `+change`. `scry search names notes --root
<root>` and `scry search text change --root <root>` find `notes.md`.

**W16. Clients and terminals that go away.** Attach to `$S` in a Windows
Terminal tab and close the tab. From another window, `scry ls` shows `$S`
`running`, and `free` within 5 seconds. Close the window that ran `scryned
start`: `Get-Process scryned` still shows the daemon. End `scry.exe` in Task
Manager during an attach: the session keeps running.

**W17. End and stop.** `scry end $S --rev <revision>` returns; `scry ls`
shows it `exited:<code>`; `scry remove $S --rev <revision>`. `scry daemon
inspect` gives the revision; `scry daemon stop --rev <revision> --session
<id>` for each running session prints `stopped`, and `Get-Process scryned`
finds none.

**W18. Sign-out and restart (A21).** `scryned start`, a session running
`ping -t 127.0.0.1`. Sign out and in: record `Get-Process scryned` and the
session's state in `scry ls` (`lost` with a new daemon is the expected
result for a daemon started from the signed-in session; record either
way). Restart Windows: the session is `lost`, no daemon runs until `scry`
starts one, and nothing restarted by itself. `scry resume <id>` starts a
new session; end and remove both.

**W19. Windows → Ubuntu over SSH.** `ssh dev@ubuntu mkdir -p scryne-win`,
then:

- `scry login ubuntu --ssh dev@ubuntu --remote-scry
  /home/dev/scryne-bin/scry` prints `ubuntu` and the workspace; it is now
  the current profile.
- `scry root add scryne-win` fails with exit 2 (`relative`); `scry root add
  /home/dev/scryne-win` prints `present`. Paths are the daemon's, as typed.
- `$U = scry new --cwd /home/dev/scryne-win '--' /bin/bash -l`; `scry
  attach $U`: `uname -a` says Linux, `vim` draws the whole window and
  resizes, `less /etc/services` scrolls; Ctrl+].
- Route loss: during `scry attach $U`, from another window
  `Get-CimInstance Win32_Process -Filter "Name='ssh.exe'" | Where-Object
  CommandLine -like '*remote bridge*' | ForEach-Object { Stop-Process -Id
  $_.ProcessId }`. The attach ends with exit 1 (`the connection was
  lost`); `scry ls` shows `$U` running; a new attach works.
- Files: `scry put /home/dev/scryne-win/win.txt --create --from
  $T\three.txt` prints `created`; `scry put /home/dev/scryne-win/Win.txt
  --create --from $T\three.txt` prints `created` too (ext4 keeps case);
  `scry ls-files /home/dev/scryne-win` lists both; `scry edit
  /home/dev/scryne-win/win.txt` with Edit saves `written`.
- Clean up: end and remove `$U`, `scry root remove`, `scry token revoke`
  the token labelled `scry ubuntu` in `scry token list`, and `cmdkey
  /delete:ubuntu.scryne`.

**W20. Windows → Mac over SSH.** As W19 with `dev@mac`,
`/Users/dev/scryne-bin/scry`, `/Users/dev/scryne-win` and `/bin/zsh -l`.
`uname -a` says Darwin. The second `--create` (`Win.txt`) fails with exit
1, since APFS ignores case.

**W21. Windows → Ubuntu and Mac over private WSS.** On each host, a
separate daemon with a WSS listener, so your own is not restarted. On
Ubuntu (on the Mac the same, with its name):

```sh
mkdir -m 700 -p ~/scryne-wss/tls && cd ~/scryne-wss/tls
# A Tailscale certificate:  tailscale cert --cert-file node.pem --key-file node.key <node>.<tailnet>.ts.net
# or a throwaway CA, with the name or IP:<address> Windows reaches the host by:
openssl req -x509 -newkey rsa:2048 -nodes -days 7 -subj /CN=scryne-test-ca -keyout ca.key -out ca.pem
openssl req -newkey rsa:2048 -nodes -subj /CN=ubuntu.local -keyout node.key -out node.csr
printf 'subjectAltName=DNS:ubuntu.local\nextendedKeyUsage=serverAuth\n' > node.ext
openssl x509 -req -in node.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 7 -extfile node.ext -out node.pem
chmod 600 node.key ca.key
export PATH=~/scryne-bin:$PATH SCRYNED_STATE_DIR=~/scryne-wss/state SCRYNED_CONFIG=~/scryne-wss/settings.jsonc \
  SCRYNE_CLIENT_DIR=~/scryne-wss/client SCRYNE_CREDENTIAL_STORE=file
printf '{"listeners": [{"address": "127.0.0.1:0"}, {"address": "0.0.0.0:7443", "certificateFile": "%s", "keyFile": "%s"}]}\n' \
  ~/scryne-wss/tls/node.pem ~/scryne-wss/tls/node.key > ~/scryne-wss/settings.jsonc
scryned start
scryned token new --label host | tail -1 | scry login host   # prints host and the workspace ID
scryned token new --label windows                            # an ID, then the secret for Windows
mkdir -p ~/scryne-wss/work
openssl x509 -in node.pem -noout -pubkey | openssl pkey -pubin -outform DER | openssl dgst -sha256 | awk '{print $NF}'   # the pin
```

Let port 7443 in if a firewall is on (`sudo ufw allow 7443/tcp` by hand;
on the Mac, allow `scryned` when asked). On Windows, copy the CA (`scp
dev@ubuntu:scryne-wss/tls/ca.pem $T\ubuntu-ca.pem`), then:

- `scry login ubuntu-wss --url wss://ubuntu.local:7443/rpc --workspace <id>
  --ca $T\ubuntu-ca.pem` (no `--ca` for a Tailscale certificate), and paste
  the secret: it prints `ubuntu-wss` and the workspace.
- Refused, each with exit 1 and no profile made: `--workspace
  wsElsewhere` (`serves workspace <id>`); the throwaway CA's certificate
  without `--ca` (`UnknownIssuer`); the host's IP address in the URL when
  the certificate names only the DNS name (`not valid for name`).
- `scry login ubuntu-pin --url wss://<address>:7443/rpc --workspace <id>
  --pin <hex>` works by address: a pin checks the key, not the name.
- With `scry use ubuntu-wss`: `scry root add /home/dev/scryne-wss/work`,
  `$P = scry new --cwd /home/dev/scryne-wss/work '--' /bin/bash -l`, `scry
  attach $P`, `uname -a`, Ctrl+].
- Route loss: during an attach, turn the network off for 40 seconds. The
  attach ends with exit 1; with the network back, `scry ls` shows `$P`
  running and a new attach works.
- Clean up: end and remove `$P`; `cmdkey /delete:ubuntu-wss.scryne` and
  `cmdkey /delete:ubuntu-pin.scryne`. On the host, with the exports above:
  `scry daemon inspect`, `scry daemon stop --rev <revision>` (with
  `--session` for any running), and `rm -rf ~/scryne-wss`.

Then the same against the Mac (`mac-wss`, `/Users/dev/scryne-wss/work`,
`/bin/zsh -l`).

**W22. Not covered above.** W01–W21 leave these to CI's Windows tests,
which makes them evidence gaps on Windows: saves through links and reparse
points (A35; the link tests are Unix-only), permission and sharing failures
(A30), sleep and wake (A10), `kill` of the daemon and `daemon retire`
(A21), and a Linux client of a Windows daemon (the 012 platform table). Run
any by hand if you can and add a row.

## Recording a run

Smoke runs (Phase 08): paste the log's `Host` block and the `RESULT` line
into Phase 08's Evidence, or the whole log when something failed.

Phase 14: fill in [Phase 14 results](#phase-14-results) below, one table
per host, with the result (`pass`, `fail`, or `not run: gap`) and the
evidence (the log's name and `RESULT` line, or what you saw), and put a
one-line summary per host in Phase 14's Evidence in the plan. Keep failing
logs whole.

## Phase 14 results

Every row not run on a host is an evidence gap (spec R5.2); write `not
run: gap` and list it under the table, never leave it blank.

### Mac mini

Commit: `97d8430` · `scryned` sha256:
`86d261b437121f94a8e94134408be94598f91b48811b7be19b7ccd56ff9f4940` · `scry`
sha256: `8ac8989ad84075fca02a8d82fbb296e394ca2fe2428a2b9fc7de573710a31243`
· macOS: 27.0.1 (26A434), Mac16,10, arm64 · rustc 1.100.0 · local
`cargo build --release --bins`

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| M1 `cargo test --workspace` | Automated cells on APFS | pass | `scryne-tests-20261127-200503.log`: 351 passed, 0 failed. Podman was installed, so the Podman route test ran and passed rather than skipping |
| M2 `smoke.sh --manual` | A03, A19 shell | pass | `scryne-smoke-20261127-200605.log`: `RESULT PASSED (21 checks)` |
| M3 rows local, sections 1–9, 12 | A03, A05, A07, A19, A20, A22–A26, A30, A35, A46 | pass | `scryne-rows-local-20261127-200807.log`: `RESULT PASSED (92 checks, 1 skipped)`; the skip is route loss (no helper locally); section 8 `ignores-case` |
| M4 rows local, section 13 | A21 crash, stop, retire | pass | Same log, every section 13 check passed |
| M5 rows local, section 10 | A19 vim, less, agent, resize | pass | Same log: colour, vim, less, Claude Code, resize, Unicode; `ls /etc` aligned before and after a resize |
| M6 rows local, section 11 | A10 sleep and wake | pass | Same log; `pmset -g log`: Apple menu > Sleep at 20:12:07, power-button wake at 20:28:44, Enter at 20:29:11; all four checks passed |
| M7 rows `--ssh` Ubuntu | A03 Mac → Ubuntu SSH, A10 helper loss, ext4 files, A46 | pass | `scryne-rows-ssh-20261127-212821.log` against `res@archology` (Ubuntu 26.04.1 LTS, Linux 7.0.0-44, x86-64; `scryned` sha256 `edefa43b916e7ee8dd776dd09e7564c5f8a296d31200aad32ef7159954ed298c`, `scry` `665fefb883001180f1e6d8a1faa40e6f11832c60830e2a57ceae8df110e906fc`, built there at `fef8e25`): `RESULT PASSED (69 checks, 2 skipped)`; skips are unsafe descriptors and section 13 (local only); killing `ssh` ended the attach with `the connection was lost` and a new attach worked; section 8 `case-sensitive` |
| M8 rows `--ssh` Ubuntu, sections 10, 11 | A19 over SSH, A10 sleep against an awake daemon | pass | Same log: colour, vim, less, Claude Code, resize, Unicode on archology; `pmset -g log`: Sleep at 21:32:10, power-button wake at 22:13:33, Enter at 22:13:54; the attach had ended with exit 1 (`Ping unanswered`), the session survived and a new attach took typing |
| M9 rows `--podman` (arm64 L3, L4) | A03 Mac → Podman on the Mac | pass | [Linux arm64](#linux-arm64-podman-on-the-mac-mini) L3 and L4 |
| M10 Reboot | A21 | pending | |
| M11 Sign-out | A21 | pending | |
| M12 launchd user agent | A21 | pending | |
| M13 Case-sensitive APFS (optional) | A24 aliases | pending | |

Gaps: none yet; M10–M13 are still to run.

Earlier runs at `e02c20e`, before the tab fix, are kept as evidence:
`scryne-smoke-20261127-115653.log` passed (21 checks);
`scryne-tests-20261127-150311.log` failed one test,
`ending_reaches_every_process_the_session_started` (`killpg` returned
`EPERM`; 25 reruns passed; fixed since, see the plan).
`scryne-rows-local-20261127-120023.log` and
`scryne-rows-local-20261127-121159.log` passed, but the first run's sleep
check had no sleep in `pmset -g log`, and `ls` columns in sessions were
garbled by the tab bug fixed in `97d8430` (seen in the Linux arm64 rows).

### MacBook Air (optional)

Commit: — · `scryned` sha256: — · `scry` sha256: — · macOS: — · managed: —

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| A1 `cargo test --workspace` | Automated cells on slower hardware | | |
| A2 `smoke.sh --manual` | A03, A19 shell | | |
| A3 rows local, Sleep on AC | A03, A05, A07, A10, A19–A26, A30, A35, A46, A21 crash | | |
| A4 rows local, lid closed on battery | A10 laptop sleep, standby | | |
| A5 rows `--ssh` Ubuntu, lid closed on battery | A03, A10 sleep against an awake daemon | | |
| M9–M13 Podman, reboot, sign-out, launchd, case-sensitive APFS | A03, A21, A24 aliases | not run: gap | Covered on the Mac mini; same macOS |

Gaps: M9–M13 by design. A1–A5 are gaps for as long as the Air is not run;
013 can close without them.

### Linux arm64 (Podman on the Mac mini)

Commit: `97d8430` · `scryned` sha256:
`5f4588cf17cd8005000ab41beebdab26e17f80c0294ef9b73e9afd90f3d5dcc8` · `scry`
sha256: `ddad5219c5751aab22250485bef9d8ec2c870549d1c2d7162476787272e8f515`
· image: `rust:1` (rustc 1.100.0), `debian:stable-slim` (Debian 13 trixie) ·
host kernel `Linux 7.2.11-300.fc45.aarch64` (Podman 6.2 machine, rootless)

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| L1 `linux-in-container.sh --test` | Automated cells on Linux arm64 | pass | `scryne-arm64-tests-20261127-182211.log`: `host: Linux ... aarch64`, 354 passed, 0 failed. Its final copy failed because the old daemon container held `scryned` open; `scryne-arm64-build-20261127-182812.log` rebuilt the binaries above |
| L2 Daemon container: `uname -m`, `scryned version` | Native arm64 execution | pass | `aarch64`, `scryned 0.0.0 (build dev)`; `/opt/scryne/scryned` in the container has the sha256 above |
| L3 rows `--podman` | A03, A05 modes, A07, A10 helper loss, A19, A20, A22–A26, A35, A46 | pass | `scryne-rows-podman-20261127-195414.log`: `RESULT PASSED (67 checks, 3 skipped)`; skips: unsafe descriptors and section 13 (local only), read-only directory (root); section 8 `case-sensitive` |
| L4 rows `--podman --published` | A03 published port | pass | `scryne-rows-podman-20261127-200131.log`: `RESULT PASSED (54 checks, 4 skipped)`; L3's skips plus route loss (no helper). Cleanup's revoke of its own token gave exit 3; the host listed it revoked |
| L5 rows `--podman`, section 10 | A19 vim, less; agent optional | pass | L3's log: colour, vim, less (`/var/lib/dpkg/status`: the slim image has no `/etc/services`), Claude Code installed in the container, resize, Unicode; `ls /etc` aligned. Its sleep check passed but slept only about 7 s, so it is not A10 evidence |
| L6 Container recreation | Container row of the 012 platform table | pass | No new login; both sessions `lost`; only `scryned serve` and its init running in the new container; root `missing` |
| L7 Reboot, sign-out, systemd | A21 | not run: gap | No native arm64 Linux host |

Gaps: L7, no native arm64 Linux host.

At `e02c20e`, L1 (`scryne-arm64-tests-20261127-150435.log`) passed 353
tests, and L3 (`scryne-rows-podman-20261127-150940.log`, 67 checks, 3
skipped) found the tab bug: `ls /etc` in section 10 shifted its columns and
kept stale characters. Fixed in `97d8430`.

### Windows

Commit: `c3543d3` · `scryned.exe` sha256:
`eaf08ae5d7569b3f51a031740022d1087772014605ddee2362157b3d0cd315d9` ·
`scry.exe` sha256:
`b1b8fb99e3a84b87a4ecaabef42a13b6e37536e540160cb854e65614229a6886` ·
Windows: 11 Pro 10.0.26200 (build 26200), x86-64, Windows PowerShell
5.1.26100.9444 · rustc 1.100.0 · local `cargo build --release --bins`

Fixed build, for the reruns: `c3543d3` with the Ctrl+C and `scry edit`
fixes (the commit that follows it) · `scryned.exe` sha256:
`0741286b44cc1f4f298b9e5045269c6c9861be0ad7b9b54d9a948c8f539d767b` ·
`scry.exe` sha256:
`4bbeec9bd5d06e1d13f26f7bf4d8fc33988a88bd0d4d2a035e83eaf2f05f8da5`. Its
automated smoke checks pass (`scryne-smoke-20261201-192024.log`: `RESULT
PASSED (18 checks)`); the rows below say which steps ran on it.

| Step | Covers | Result | Evidence |
| --- | --- | --- | --- |
| W01 Prerequisites installed | R5.2 | pass | `scryne-prereqs-20261201-183410.log`: `RESULT PASSED (12 checks)`, in Windows Terminal; Git 2.56.1, Edit 1.2.1, Claude Code 2.1.334, OpenSSH for Windows 9.5p2, a key in `ssh-agent`. Ubuntu host `res@tardis` (Ubuntu 26.04.1 LTS, Linux 7.0.0-44, x86-64) with CI's `scryne-ubuntu-latest` from `c3543d3` (run 46688120888): `scryned` sha256 `377019a4839b8034c6348a4bfd5db0ce0156c861684afa6e2fe270a510fddac2`, `scry` `9de9dfa950fb9bfc0e5c9da6f6b9ce073760b1ef35841e213cf65a2e1042f683`. Claude Code sign-in is not checked by the script |
| W02 `smoke.ps1 -Manual` | Start, connect, launch, type, resize, reattach, end | pass | `scryne-smoke-20261201-125119.log`: `RESULT PASSED (21 checks)`, colour, full screen (`edit`) and resize among them. On the fixed build: `scryne-smoke-20261201-193354.log`, `RESULT PASSED (21 checks)`, the same three manual checks passed |
| W03 Start the daemon | R5.2 | not run: gap | Covered by W02 (`scryne-smoke-20261201-125119.log`) section 1: `scryned version`; `scryned start` returned with `scryned started` |
| W04 Connect | A03, Credential Manager | not run: gap | Covered by W02 section 2: `scry login` stored the token in Credential Manager, `scry version` showed `protocol 0.2` and the workspace, and cleanup removed the entry |
| W05 Descriptor DACL | A05 | pass | `icacls` on `endpoint.json`: only `ARCHOLOGY-W\rsteh:(F)`, no `(I)`. After `/grant "*S-1-1-0:(R)"`, `scry ls` exit 1: `the daemon's descriptor is not trusted: ... is not safe storage: other users can use it`. After `/remove "*S-1-1-0"`, `scry ls` exit 0, session listed |
| W06 Launch | R5.2, A03 | not run: gap | Covered by W02 section 3: `root add` printed the path with no `\\?\` prefix and `present`; `new --cwd`; `ls` showed it `running` and `free` |
| W07 Type | R5.2, A19 shell | fail, then pass on the fixed build | `scryne-42`, Up arrow, `"héllo ✓ 日本"`, colour and resize as expected. Ctrl+C did not stop `ping -t 127.0.0.1`: `scryned start` launches the daemon with `CREATE_NEW_PROCESS_GROUP`, which disables Ctrl+C in it, and session processes inherit that. Fixed (see the plan); on the fixed build Ctrl+C typed in Windows Terminal stopped `ping -t` and the prompt returned |
| W08 cmd.exe | A19 | | |
| W09 Leave and come back | A03 | not run: gap | Covered by W02 section 5: output made while detached (`back-2`) shown on reattach |
| W10 Edit and save in the session | R5.2, A19 | not run: gap | Mostly covered by W02 section 6: `edit` drew full screen and quit, and resizing redrew. Saving from `edit` in a session was not checked; W11 saves with Edit through `scry edit` |
| W11 `scry edit`, `put --rev`, `watch` | R5.2, A24, A25, A26 | | |
| W12 NTFS case aliases | A24, A35 | | |
| W13 Agent CLI (Claude Code) | R5.2, A19 | | |
| W14 Attention | A20, A22 | | |
| W15 Git and search | A46 | | |
| W16 Clients and terminals that go away | A21 UI kill, Windows platform row | | |
| W17 End and stop | A03, A21 stop | not run: gap | Covered by W02 sections 7 and 8: `end` returned once the shell was gone, `ls` showed `exited`, `remove`, `daemon inspect` with no sessions, daemon stopped |
| W18 Sign-out and restart | A21 | | |
| W19 Windows → Ubuntu SSH | R5.2, A03, A10 helper loss | pass; its `scry edit` bug fixed and rerun | Against `res@tardis` (see W01), paths `/home/res/...`. Login printed `ubuntu` and the workspace; `root add scryne-win` exit 2 (`is relative; give a remote daemon absolute paths`), `/home/res/scryne-win` `present`; session `bash -l`: `uname`, `vim`, `less`. Killing the `remote bridge` `ssh.exe` ended the attach with exit 1 (`the connection was lost`); `ls` showed it `running` and a new attach worked. `put --create` of `win.txt` then `Win.txt` both `created`, `ls-files` listed both. A short `scry edit` with Edit saved `written`. Bug: an edit left open more than 30 seconds lost the connection (`scry edit` blocks its runtime, so no pings; the daemon closes after 30 s) and the copy was kept; `ssh.exe` exiting then reset the console to code page 437, so Edit's box drawing turned to `ΓöÇ`; fixed (see the plan). On the fixed build, `scry edit` of `win.txt` left open more than 45 seconds kept clean box drawing and saved `written`, and a local `scry edit` of `$T\work\notes.md` left open as long also saved `written`. End, remove, `root remove`, `token revoke` of the in-use `scry ubuntu` token (exit 0) and `cmdkey /delete` done |
| W20 Windows → Mac SSH | R5.2, A03 | not run: gap | The same Windows client code as W19; the Mac side passed from the Mac mini (M3–M8), APFS case behaviour included |
| W21 Windows → Ubuntu and Mac private WSS | R5.2, A03 | not run: gap | `private_wss_trusts_a_local_ca_or_a_provisioned_pin` (`app/crates/scry/tests/routes.rs`) runs on CI's `windows-latest` against a local daemon: trust by CA file and by pin; another CA, a name the certificate does not cover, the wrong workspace and another key refused; a cut connection followed by a working one. Not covered on Windows: attaching over WSS (that part of the test is Unix-only), WSS across a real network, and losing the network |
| W22 Links, failures, sleep, kill and retire, Linux → Windows | A35, A30, A10, A21, cross-platform row | not run: gap | Unless run by hand |

Gaps: W03, W04, W06, W09 and W17, covered by W02; W10, covered by W02
except saving from `edit` in a session; W20, the same client code as W19;
W21, CA and pin trust covered by Windows CI but not WSS across a network;
W22, see that step.

### Ubuntu x86-64

Commit: — · Ubuntu: — · Linger: — · KillUserProcesses: —

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| U1 Sign-out without linger | A21 | | |
| U2 systemd scope with linger, sign-out | A21 | | |
| U3 Reboot | A21 | | |

Gaps: —
