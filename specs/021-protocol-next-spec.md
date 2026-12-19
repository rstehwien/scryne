# Spec 021-protocol-next: protocol 0.3 with detected profiles, Git resolution, host open and resize admission

## Goal

`scryned` and `scry` speak protocol 0.3, which adds what daily use of
`scry tui` needs from the daemon: agents and shells found without
hand-written settings, Git found on the login `PATH`, opening and revealing
files on any workspace's host, deliberate resize admission, folder
completion outside registered roots, an exact protocol-version check with
an update message, and daemon settings in TOML like the client's, edited
from `scry tui` and reloaded when they change. The contract is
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

1. The endpoint descriptor and `connection.initialize` carry one protocol
   `version`. Client and daemon must match its major and minor exactly; the
   programs' own versions are not compared. The daemon reads `version` from
   the initialize params once the token is accepted, and a client reads it
   from the descriptor, before decoding any other field.
2. A mismatch fails with `-32002 incompatible` carrying `clientVersion` and
   `serverVersion`. A client reads a descriptor with `versions`, or a
   `-32602` answer to initialize, as protocol 0.2. `scry` prints both and
   says to install a `scry` and `scryned` that speak the same protocol
   version; `scry tui` shows the same on the workspace's
   band and keeps every other workspace, local configuration and drafts
   usable.

## Settings file

1. The daemon's settings file is `settings.toml` in its configuration
   directory, with the keys and values `docs/scryned-protocol.md` defines;
   profiles are `[profiles.ID]` tables. The daemon reads no other settings
   format. With a `settings.jsonc` and no `settings.toml`, it starts with
   the defaults, converts nothing, and sets the settings error "PATH is
   no longer read; move its settings to settings.toml", PATH being the
   `settings.jsonc` file's path, at line 1, column 1.
2. `docs/scryned-protocol.md` shows every settings example in TOML.
3. The daemon watches its settings file and reloads it within five seconds
   of a change. A valid file is applied and `event.settingsChanged`
   follows. An invalid one leaves the running settings in place, and
   `daemon.settings` reports its error with line and column, which
   `scry tui` shows on the workspace's band.
4. Listeners, allowed origins and `limits` take effect at the next start;
   `daemon.settings` names each such setting that is waiting for it in
   `pendingRestart`.
5. `daemon.settingsFile` returns the file's path, text and revision, and a
   commented example when the file is missing. `daemon.saveSettings` is a
   mutation taking text and an expected revision; it parses the text before
   writing. Invalid text fails `invalid` with line and column, and a stale
   revision fails `conflict`; neither changes the file or the running
   settings. Valid text is written atomically and applied.
6. Edit workspace settings…, in a workspace band's context menu and the
   palette, opens that daemon's settings file as a Source document with
   the draft protection of any file. Save sends `daemon.saveSettings`; a
   failure keeps the draft and shows its reason, with line and column for
   invalid text. Open configuration opens only the client's own files.
7. Copy settings entry and the no-profile dialog of New agent and New
   shell offer Edit workspace settings…; the dialog shows the path
   `daemon.settingsFile` returns.

## Detected launch profiles

1. The daemon detects the agents and shells of its built-in catalog on the
   login `PATH` at start, on settings reload and on `profile.detect`, and
   lists each found one as a profile with `origin: "detected"`. A settings
   profile is listed whether or not its program is found; one with a
   catalog entry's ID replaces that entry whole. `profileDetection` turns
   detection off or excludes IDs.
2. An entry's profile ID is its command. It is detected when that command
   is found and, where the table names one, the command it also requires.
   Detection finds programs by name and never runs them.
3. Each agent entry's `resume*` and `restore` values are the ones its CLI
   documents for resuming a conversation; an agent that documents none has
   none.

   | Agent | Command | Also requires |
   | --- | --- | --- |
   | Claude Code | `claude` | |
   | Codex | `codex` | |
   | Antigravity CLI | `agy` | |
   | GitHub Copilot CLI | `copilot` | |
   | Cursor CLI | `agent` | `cursor-agent` |
   | Amp | `amp` | |
   | Factory Droid | `droid` | |
   | DeepSeek Harness | `dsh` | |
   | Qwen Code | `qwen` | |
   | Kimi Code CLI | `kimi` | |
   | AWS Kiro CLI | `kiro-cli` | |
   | Kilo CLI | `kilo` | |
   | Cline CLI | `cline` | |
   | OpenCode | `opencode` | |
   | Crush | `crush` | |
   | Goose | `goose` | |
   | Hermes Agent | `hermes` | |
   | pi | `pi` | |
   | Aider | `aider` | |

4. The catalog's shells are `bash`, `zsh`, `fish`, `nu`, `pwsh`,
   `powershell` and `cmd`. The login shell (`$SHELL` on Unix, PowerShell on
   Windows) is listed once, with ID `shell`. The daemon's default settings
   define no profiles.
5. An agent the catalog lacks is added as a settings profile marked as an
   agent.
6. `scry tui`'s New agent and New shell list detected and settings profiles
   together, settings first. A profile's context menu offers Copy settings
   entry, which copies its full entry for the settings file. A new
   `scry profiles` command lists every profile with its origin. Both show a
   detected profile's resolved program path.

## Agent sessions

1. A session is an agent exactly when its launch profile is marked as one;
   a launch by `argv` is a shell. `terminal.create` takes no `agent` flag,
   protocol 0.3 has no `terminal.startAgent`, and `scryne-status` has no
   `start_agent`.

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
   workspace, this machine's included, through `host.open`; `scry tui` opens
   nothing itself. A host with no desktop session disables them with that
   reason. An executable asks for confirmation before opening.

## Resize admission

1. `terminal.resize` takes `expectedGeneration` and admits a resize only
   from a free terminal or the current holder, as the next-contract document
   defines.
2. `scry tui` sends a resize only for a deliberate resize, Fit, or input
   typed here. A refused resize shows `Sized by another client · Take
   control` in the status line and is not retried later; passive views pad
   and scroll the canonical screen.

## Folder completion

1. `host.listFolders` is a query taking `nativePath` (at most 32768 bytes;
   absolute, or led by `~` as `root.add` takes it) and Page fields. It
   returns a Page with `total` of `{name: Name, hidden: boolean}` in name
   order: the subfolders the daemon user can read, a link to a folder
   counted as a folder. It lists no file and registers no root.
2. A path that is a file fails `notFound` with `reason: "notAFolder"`, a
   missing one `notFound` with `reason: "missing"`, and an unreadable
   folder `permissionDenied`.
3. Add folder… and New project… in `scry tui` complete typed paths
   anywhere on the host with it.

## Attention

1. A project row shows one badge per need, the most pressing first, each
   counting only its own sessions (`? 1 ✗ 1 ● 1`), then `± N` and `◌`. A
   read completion counts for none.
2. After a restart, a lost session's attention row that was `working` or
   `needs*` becomes `unknown`, read, with source `exit`, no message and a
   new revision; `since` is kept. `done`, `error`, `exited` and `idle` are
   kept, unread or not. The session's row reads `○ lost`, and Attention
   lists nothing for it.

## Acceptance

1. Daemon tests cover reading `settings.toml`; a watched change to a valid
   file applied with `event.settingsChanged`, and to an invalid one keeping
   the running settings and reporting line and column; a changed listener
   and changed limits named as waiting for the next start; a leftover
   `settings.jsonc` reported; `daemon.settingsFile` on a missing file;
   `daemon.saveSettings` refusing invalid text and a stale revision with
   the file unchanged, and applying valid text; a version mismatch's
   error, detection by command and Cursor CLI's second command, a settings
   profile listed with its program missing, an override, exclusion and a
   re-detect, `terminal.create` refusing an `agent` field, Git resolution
   from each source and none, `host.open` through a test opener seam
   including the executable conflict and `no-desktop`, every resize
   admission case, `host.listFolders` paging and refusal of a file path,
   and a lost session's attention after a restart. Client tests cover
   reading 0.2 and a project row's badges.
2. End-to-end tests: a mismatched daemon shows both versions on its band
   while another workspace works; New agent lists a detected fixture agent
   with no settings; Show in file manager on a second temporary daemon
   reaches its opener seam; a passive second `scry tui` never resizes;
   Edit workspace settings… on a second temporary daemon saves a new
   settings profile that New agent then lists, an invalid save keeps the
   draft and shows the line and column, and an invalid file written
   outside `scry tui` shows its error on the band.
3. The Node conformance clients and the WebAssembly host pass against 0.3.
4. A test of the real opener, Show in file manager and Open of a `.txt`
   file, runs only when `SCRYNE_TEST_REAL_OPENER=1`,
   which CI sets on its macOS and Windows runners; the Linux desktop check
   stays a By hand row.
