# Scryne workspace

This Rust workspace builds `scryned`, the per-user daemon that serves
[protocol 0.3](../docs/scryned-protocol.md), its client `scry` (the terminal UI
and the command line), and the crates they are built from. The numbered specs
in [specs/](../specs) and [TODO](../TODO.md) say what is built and what comes
next; the [getting-started guide](../docs/getting-started.md) is for using it.
The GPUI desktop client and protocol 0.1 are in the commit tagged
`gpui-protocol-0.1-final`.

## Versions

The protocol has its own `MAJOR.MINOR`, `VERSION` in
`crates/scryne-protocol/src/types.rs`. `scryned`'s version is the protocol's
`MAJOR.MINOR` and a `PATCH` of its own; `scry` has its own version. The library
crates stay at `0.0.0`. `scry --version`, `scry version` and `scryned version`
each print the protocol version too.

## Install

`scripts/install.sh` (Linux, macOS) and `scripts/install.ps1` (Windows), at the
repository root, build `scry` and `scryned` with `cargo build --release` and
install both into `~/.local/bin`, or `--prefix` (`-Prefix`). `--bin` (`-Bin`)
installs programs already built instead. They print the installed versions,
say when the prefix is not on `PATH`, and say what to do about a running daemon
that is older or speaks another protocol.

`scryned service install` starts the daemon at login: a systemd user unit on
Linux and a launchd agent on macOS, each running `scryned serve` and restarting
it on failure, or a Task Scheduler logon task on Windows running `scryned
start`. `scryned service uninstall` removes it and `scryned service status`
reports it. Without one, `scry` starts the local daemon when none answers.

## Crates

| Crate | Holds |
| --- | --- |
| `crates/scryne-protocol` | Protocol 0.3 types, envelopes, frames, `screen-v1` and limits, with no I/O; builds for wasm32. Its tests round-trip every example in the reference and the conformance fixtures |
| `crates/scryne-status` | A session's status from its output and input: OSC reports, watch patterns and the status model |
| `crates/scryned` | The daemon: WSS listener, credentials, operation journal, terminal model, detached launcher and log, `service/` (the login service), and `platform/` adapters (PTY or ConPTY and job objects, protected storage, file publication, detached launch) for Unix and Windows |
| `crates/scryne-client` | The client core every client shares: connection state machine, heartbeat, reconnect backoff, daemons keyed by workspace and pending-operation records, with no I/O; `light.rs` drives a whole light client from host events. Its wasm32 build is a WebAssembly module for JavaScript hosts (`wasm.rs`) |
| `crates/scry` | The client: the terminal UI (`tui/`), the command line and its native host adapter: TLS pinned to the descriptor, profiles, the OS credential store |

`scry` keeps profiles and pending operations in its own `scryne` directories;
`SCRYNE_CLIENT_DIR` (absolute) puts them in one directory instead.
`SCRYNE_CREDENTIAL_STORE=file` keeps secrets in a protected file rather than the
macOS Keychain or Windows Credential Manager, as Linux always does.
`SCRYNED_BIN` names the daemon `scry` starts, by default `scryned` beside it.

## Prerequisites

Rust stable 1.96 or newer, and for the verification in
[AGENTS.md](../AGENTS.md): `cargo-audit`, the `wasm32-unknown-unknown` and
`x86_64-pc-windows-gnu` targets, and MinGW-w64.

## Scripts

| Script | Does |
| --- | --- |
| `scripts/record-terminals.sh` | Records the PTY output the checkpoint fidelity test replays (`crates/scryned/tests/recordings`) |
| `scripts/ptyprobe.py` | Runs a command in a PTY and prints its OSC reports; used by the recorder |
| `scripts/static-build.sh` | Static musl builds of the binaries for x86-64 and arm64 Linux |

`node/` holds two Node clients: the independent TypeScript light client
(`node/light-client`, written from the protocol reference alone) and the Node
host of the WebAssembly core (`node/wasm-host.mjs`).
`integration-tests/tests/conformance.rs` runs them against a real daemon when
Node 24 is on `PATH`; see [platform testing](../docs/platform-testing.md).
