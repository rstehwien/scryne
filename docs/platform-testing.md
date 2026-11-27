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
| Start and connect | The daemon starts; `login` stores the token |
| Launch | `root add` reports the directory present; `new` starts a session; `ls` shows it running and free |
| Type and leave | `scry attach` through pipes shows the prompt; typed `echo` prints `smoke-42`; the shell is in the chosen directory; `Ctrl+]` detaches with exit 0 and releases control |
| Reattach | A command left running finishes while nobody is attached, and a new attach shows its output |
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

## Recording a run

Paste the log's `Host` block and the `RESULT` line into Phase 08's Evidence,
or the whole log when something failed.
