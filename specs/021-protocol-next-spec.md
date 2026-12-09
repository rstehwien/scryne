# Spec 021-protocol-next: protocol 0.3 with detected profiles, Git resolution, host open and resize admission

## Goal

`scryned` and `scry` speak protocol 0.3, which adds what daily use of
`scry tui` needs from the daemon: agents and shells found without
hand-written settings, Git found on the login `PATH`, opening and revealing
files on any workspace's host, deliberate resize admission, folder
completion outside registered roots, an exact-version check with an
update message, and daemon settings in TOML like the client's. The contract is
[scryned-protocol-next](../docs/scryned-protocol-next.md); after this cycle
[scryned-protocol](../docs/scryned-protocol.md) holds all of it and the
next-contract document holds nothing implemented.

## Scope

| Part | Delivers |
| --- | --- |
| `scryne-protocol` | 0.3 types for every change below; builds for wasm32 |
| `scryned` | The daemon side of each change |
| `scryne-client`, `scry` | The client side; CLI output for new fields |
| `scry tui` | The user-facing uses listed under each change |
| Conformance | The Node clients and the WebAssembly host speak 0.3 |

## Exact version

1. The endpoint descriptor and `connection.initialize` carry one `version`.
   Client and daemon must match major and minor exactly.
2. A mismatch fails with `-32002 incompatible` and both versions. `scry`
   prints both and says to install matching `scry` and `scryned`;
   `scry tui` shows the same on the workspace's band and keeps every other
   workspace, local configuration and drafts usable.

## Settings file

1. The daemon's settings file is `settings.toml` in its configuration
   directory; keys, values and reload behavior are unchanged, and profiles
   are `[profiles.ID]` tables. The daemon reads no other settings format.
2. `docs/scryned-protocol.md` shows every settings example in TOML.

## Detected launch profiles

1. The daemon detects the agents and shells of its built-in catalog on the
   login `PATH` at start, on settings reload and on `profile.detect`, and
   lists each found one as a profile with `origin: "detected"`. A settings
   profile with the same ID replaces it. `profileDetection` turns detection
   off or excludes IDs.
2. The catalog holds `claude`, `codex`, `gemini`, `aider` and `opencode`
   among agents, and `bash`, `zsh`, `fish`, `nu`, `pwsh`, `powershell` and
   `cmd` among shells, each with its resume values. The detected login
   shell (`$SHELL` on Unix, PowerShell on Windows) has ID `shell`; the
   daemon's default settings define no profiles.
3. `scry tui`'s New agent and New shell list detected and settings profiles
   together, settings first. A profile's context menu offers Copy settings
   entry, which copies its entry for the settings file. A new
   `scry profiles` command lists every profile with its origin.

## Git program

1. The daemon resolves Git once at start and on settings reload: the
   `git.path` setting, else `git` on the login `PATH`, else on its own
   `PATH`. On macOS `/usr/bin/git` counts only when the command-line tools
   are installed. With none, Git requests fail `unsupported` naming the
   places searched.
2. `daemon.settings` reports the resolved path and `git --version`; About in
   `scry tui` and `scry version` show them.

## Host open

1. `host.open` opens a file or folder with its host's default application,
   or shows it selected in the host's file manager, as the next-contract
   document defines, including the executable confirmation and
   `no-desktop`.
2. In `scry tui`, Open in default app and Show in file manager work on every
   workspace through `host.open`; a host with no desktop session disables
   them with that reason. An executable asks for confirmation before
   opening.

## Resize admission

1. `terminal.resize` takes `expectedGeneration` and admits a resize only
   from a free terminal or the current holder, as the next-contract document
   defines.
2. `scry tui` sends a resize only for a deliberate resize, Fit, or input
   typed here. A refused resize offers Take control and is not retried
   later; passive views pad and scroll the canonical screen.

## Folder completion

1. `host.listFolders` with a native path on the daemon's host returns that
   folder's subfolder names, up to a page, for completion. It lists only
   folders the daemon user can read, never files, and registers nothing.
2. Add folder… and New project… in `scry tui` complete typed paths
   anywhere on the host with it.

## Acceptance

1. Daemon tests cover reading and reloading `settings.toml`, a version
   mismatch's error, detection with an
   override, exclusion and a re-detect, Git resolution from each source and
   none, `host.open` through a test opener seam including the executable
   conflict and `no-desktop`, every resize admission case, and
   `host.listFolders` paging and refusal of a file path.
2. End-to-end tests: a mismatched daemon shows both versions on its band
   while another workspace works; New agent lists a detected fixture agent
   with no settings; Show in file manager on a second temporary daemon
   reaches its opener seam; a passive second `scry tui` never resizes.
3. The Node conformance clients and the WebAssembly host pass against 0.3.
4. A test of the real opener runs only when `SCRYNE_TEST_REAL_OPENER=1`,
   which CI sets on its macOS and Windows runners; the Linux desktop check
   stays a By hand row.
