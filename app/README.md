# Scryne workspace

This Rust workspace builds `scryned`, the per-user daemon that serves
[protocol 0.2](../docs/scryned-protocol.md), its command-line client `scry`, and
the crates they are built from. [Spec 013](../specs/013-scryned-spec.md) and its
[plan](../specs/013-scryned-plan.md) say what is being built and in what order.
The GPUI desktop client and protocol 0.1 are in the commit tagged
`gpui-protocol-0.1-final`.

## Crates

| Crate | Holds |
| --- | --- |
| `crates/scryne-protocol` | Protocol 0.2 types, envelopes, frames, `screen-v1` and limits, with no I/O; builds for wasm32. Its tests round-trip every example in the reference and the conformance fixtures |
| `crates/scryne-status` | A session's status from its output and input: OSC reports, watch patterns and the status model |
| `crates/scryned` | The daemon: WSS listener, credentials, operation journal, terminal model, detached launcher and log, and `platform/` adapters (PTY or ConPTY and job objects, protected storage, file publication, detached launch) for Unix and Windows |
| `crates/scryne-client` | The client core every client shares: connection state machine, heartbeat, reconnect backoff, daemons keyed by workspace and pending-operation records, with no I/O; `light.rs` drives a whole light client from host events. Its wasm32 build is a WebAssembly module for JavaScript hosts (`wasm.rs`) |
| `crates/scry` | The command-line client and its native host adapter: TLS pinned to the descriptor, profiles, the OS credential store |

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
