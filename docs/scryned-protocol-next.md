# Next coordinated protocol contract

This document records accepted target changes beyond the implemented 013 runtime.
The [implemented protocol reference](scryned-protocol.md) remains the source of
executable examples for current testing. All unmodified service, trust, recovery,
revision, stream and operation rules continue to apply. These changes require a
new exact protocol version in a later implementation cycle; none is assigned here.
The Scry TUI prototype runs against the implemented protocol and does not
implement or deploy this contract.

## Exact-version initialization

The WebSocket subprotocol is `scryne.rpc`. Client and daemon each implement one
application protocol version; both major and minor must match exactly, including
after major zero. The next version is assigned when this contract is implemented. There is no supported-version
list, highest-common-version selection, capability list or vendor-extension
negotiation. Product build versions may differ if the protocol version matches.
Change the protocol version when changing its contract and update `scry`, the
Scryne UI and `scryned` together. A mismatch returns `incompatible`; show both
protocol versions and an update instruction, with no automatic downgrade or
daemon replacement. Client-local configuration, scratches and recovery remain
accessible while a workspace cannot connect.

The baseline includes operations, synchronization, workspace services (projects,
roots, profiles, attention, Git reads, search), files, scopes and the
`terminal.screen-v1` encoding. Git writes, stronger snapshot reads and terminal
clipboard operations are deferred to future coordinated protocol revisions,
not optional negotiated extensions. Platform and terminal-emulator limitations
still need explicit handling; they are not application feature negotiation.


The endpoint descriptor replaces `versions: [Version]` with `version: Version`.
`connection.initialize` replaces the version list with a single `version: Version`
and removes `requiredCapabilities` and `optionalCapabilities`. Its result retains
`version` and removes `capabilities`; all other authentication, identity, platform,
state and limit fields remain. Both protocol major and minor must match exactly.
An authenticated mismatch returns `-32002 incompatible`, with `clientVersion`
and `serverVersion` in details, followed by close 1008. Authentication failures
still reveal no workspace inventory.

Unknown fields do not create a compatibility promise; existing strict request
validation and synchronization invalidation for unknown required enums remain.
Client profiles describe implementation responsibilities, not negotiated features.
The `terminal.screen-v1` encoding name is not a capability-list entry.

## Deferred features and consistency

Git remains read-only. Git writes, stronger coherent snapshot reads, terminal
clipboard operations and vendor methods require a defined future coordinated
revision rather than optional capability negotiation. `FileVersion.consistency`
is `checked` in this baseline; no snapshot guarantee is inferred. Checked-read
limitations and concurrent non-cooperating-writer limitations remain unchanged.
`unsupported` describes actual platform/adapter limits, not a missing optional
application capability. Terminal-emulator keyboard/graphics detection and
transport compression remain separate from application compatibility.

## Deliberate resize admission

| Method | Parameters | Result and semantics |
| --- | --- | --- |
| `terminal.resize` (V) | Mutation fields; `attachmentId, expectedGeneration: U64|null, size, pixels?: {width: Count, height: Count}` | `{size: Size, control: Control}`; null conditionally acquires only a free terminal; non-null requires matching generation and this connection as holder; accepted resize renews the five-second lease; `pixels` answers later pixel-size queries |

### Resize admission and passive views

Serialize deliberate resize with expiry, acquisition and takeover on the daemon
clock. With `expectedGeneration: null`, require a free terminal after evaluating
expiry, increment generation and assign this connection. With a generation,
require that it matches and this connection still holds the lease; otherwise
return conflict with current control and leave dimensions unchanged. Validate
readiness and dimensions before acquisition. Successful resize applies dimensions
and sets expiry to five seconds after admission, returning size and control.
Operation deduplication does not repeat the resize or renew its lease.

Clients send resize only for deliberate user resizing/fit or sizing associated
with fresh input/control acquisition. If expiry races a current user resize,
refresh control and conditionally acquire free control only while that user action
is active. Refusal due to another holder offers Take control and is not queued
for later retry. Passive attach, reconnect, focus, server-size events and hidden
layout adaptation send no resize requests. Each client instance has one view per
session; other clients can observe it. Viewers anchor the canonical screen at the
upper left, pad unused space, and scroll overflow without independent reflow.


Input and accepted deliberate resize renew the lease for five seconds. Explicit
Take control can replace another holder; ordinary resize cannot. Refused desired
sizes may remain local but are never automatically retried when control expires.
The current operation deadline and deduplication rules apply to resize. Resize
responses return the newly observed control alongside size. Passive viewers use
the canonical dimensions, background padding and viewport scrolling.

## Daemon settings file

The daemon settings file is `settings.toml` in the daemon configuration
directory, in place of `settings.jsonc`; `SCRYNED_CONFIG` still overrides it.
Keys and values are unchanged, and profiles are `[profiles.ID]` tables.

The daemon watches its settings file and reloads it within five seconds of a
change, as it does for its credential store. A reload parses and validates the
whole file before applying any of it. A valid file is applied: profiles,
detection, Git resolution, limits, discovery, launch environment and listener
certificate files. Any other change to `listeners`, and any change to
`allowedOrigins`, takes effect at the next start. An invalid file leaves every
running setting in place. Either way `event.settingsChanged` follows, so clients
read the new state.

| Method | Parameters | Result and semantics |
| --- | --- | --- |
| `daemon.settings` (V) | `{}` | Gains `error: SettingsError\|null`, the last reload's failure, cleared by a valid file, and `pendingRestart: [string]`, the settings keys whose file value waits for the next start |
| `daemon.settingsFile` (V) | `{}` | `{path: string, text: string, revision: Revision\|null}`; the file's native path on the daemon's host and its text; when the file is missing, `text` is a commented example and `revision` is null |
| `daemon.saveSettings` (V) | Mutation fields; `text: string, expectedRevision: Revision\|null` | `{revision: Revision}`; null writes only if the file is absent; a stale revision returns `conflict` with the current revision; the text is parsed and validated before writing, and invalid text returns -32602 with `data.details` a `SettingsError`; neither failure changes the file or the running settings; valid text is written atomically, applied as a reload is, and followed by `event.settingsChanged`; deduplicates by operation ID |

`SettingsError` is `{message: string, line: Count, column: Count}`, one-based.
An invalid `daemon.saveSettings` is the one -32602 error that carries `data`
(`kind: "invalid"`, `retry: "never"`). The settings file stays outside every
registered root; clients reach it only through these methods.

## Detected launch profiles

The daemon carries a catalog of known agents and shells. Each entry has an ID,
the program names to look for on each platform, `kind`, `agent`, an `icon` glyph
name and the `resume*` and `restore` values for that agent. Examples are
`claude`, `codex`, `agy`, `aider` and `opencode`; `bash`, `zsh`, `fish`, `nu`,
`pwsh`, `powershell` and `cmd`. The catalog ships with the daemon build.

At start, on settings reload and on `profile.detect`, the daemon looks up each
catalog program with the same login-shell lookup `profile.probe` uses. Lookup is
by name; detection never runs a program. An entry may also require a second
program, as Cursor CLI's `agent` requires `cursor-agent`. Each entry found
becomes a `profile` row with `origin: "detected"`; settings profiles have
`origin: "settings"` and are listed whether or not their program is found. A
settings profile with a catalog entry's ID replaces that entry whole; fields
are never merged. Detection never writes the settings file. The `profile` row
gains `origin: "settings"|"detected"` and `path: string|null`, the program a
detected profile resolved to, and its revision changes when detection changes it.

| Method | Parameters | Result and semantics |
| --- | --- | --- |
| `profile.detect` | `{}` | `{added: [Id], removed: [Id]}`; reruns detection now; rows update through the journal |

| Settings key | Value |
| --- | --- |
| `profileDetection` | `{enabled?: boolean, exclude?: [Id]}`; default enabled with no exclusions; excluded IDs produce no detected row |

Clients offer a detected profile's full settings entry as copyable TOML, with its
resolved path, so a user can pin or edit it in the settings file. A wrong
detection is corrected there: `profileDetection.exclude` removes it, and a
settings profile with its ID replaces it.

## Agent sessions

A session is an agent exactly when its launch profile is marked as one; a launch
by `argv` is a shell. `terminal.create` loses its optional `agent: boolean`
parameter, and `terminal.startAgent` is removed with no replacement: an agent
starts from an agent profile through `terminal.create` or `terminal.resume`.

## Git program

| Settings key | Value |
| --- | --- |
| `git` | `{path?: string}`; an absolute path to the Git program; default unset |

At start and on settings reload the daemon resolves Git once: the `git.path`
setting; otherwise `git` (`git.exe` on Windows) on the captured login
environment's `PATH`; otherwise on the daemon's own `PATH`. On macOS
`/usr/bin/git` counts only when `xcode-select -p` succeeds, so a daemon never
raises the command-line tools installation dialog. A configured path that is not
an executable file is a settings error. Every Git run uses the resolved absolute
path. With none resolved, Git requests return `unsupported` naming the places
searched.

`daemon.settings` gains `git: {path: string, version: string}|null`, the
resolved program and its `git --version` output, for About and diagnostics.

## Host open

| Method | Parameters | Result and semantics |
| --- | --- | --- |
| `host.open` | Mutation fields; `location: Location, mode: "default"\|"show", allowExecutable: boolean` | `{}` once the host's opener accepted the request; `default` opens the file or folder with the host's default application; `show` opens the host's file manager with the item selected; deduplicates by operation ID |

The daemon runs `open`/`open -R` on macOS, `ShellExecute` or
`explorer /select,` on Windows, and `xdg-open` or the freedesktop
`FileManager1.ShowItems` call elsewhere, with its captured login environment plus
the desktop session's display variables. Without a desktop session for the daemon
user it returns `unsupported` with reason `no-desktop`. In `default` mode, when
`allowExecutable` is false and the item is of a type the host executes (a Unix
file with an execute bit, a macOS `.app` or `.command`, a Linux `.desktop` entry,
a Windows `PATHEXT` extension, shortcut or installer), the daemon opens nothing
and returns `conflict` with reason `executable`; the client confirms and repeats
the request with `allowExecutable: true`. `show` never executes the item.

## Integration acceptance

- Initialization rejects mismatched versions without downgrading; local recovery
  and configuration remain usable.
- A deliberate resize acquires free control after idle expiry and updates both
  size and control atomically; occupied control is untouched by refusal.
- Old-generation requests after takeover cannot resize the terminal.
- A duplicate resize operation returns its stored outcome without renewing a lease.
- An idle client receiving a server-size update never resizes it back.
- Detection adds a row for each catalog program found, a settings profile with
  the same ID replaces it, and the settings file is unchanged.
- `terminal.create` with an `agent` field and `terminal.startAgent` are refused
  as unknown.
- With `git.path` unset and Git only on the login `PATH`, Git reads succeed and
  `daemon.settings` reports that path and version.
- `host.open` on an executable without `allowExecutable` opens nothing; without
  a desktop session it returns `no-desktop`.
- A valid settings file changed on disk is applied within five seconds and
  `event.settingsChanged` follows; an invalid one leaves running settings in
  place and `daemon.settings` reports its line and column; a changed listener
  appears in `pendingRestart`.
- `daemon.saveSettings` with invalid text or a stale revision leaves the file
  and running settings unchanged; valid text is written and applied.
- The production implementation updates types, descriptors, daemon handlers,
  clients, golden examples, HTML walkthrough and platform tests together.
