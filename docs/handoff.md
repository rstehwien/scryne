# Scryne handoff

## Current implementation

The Rust workspace is in `app/`. It builds `scryned`, which serves
[protocol 0.2](scryned-protocol.md) over WSS, the I/O-free client core
`scryne-client`, `scryne-protocol`, `scryne-status` and the command-line client
`scry`. Build and run instructions are in [app/README](../app/README.md).
[Spec 013](../specs/013-scryned-spec.md) and its [plan](../specs/013-scryned-plan.md)
record what is implemented, its evidence and the platform runs still awaited.
No desktop client is built on 0.2 yet; the desktop application that used
protocol 0.1 is in the commit tagged `gpui-protocol-0.1-final`.

## Target design

One per-user daemon owns a persistent workspace and all authoritative services
in its environment. Clients own presentation, local editing/undo/merge and
protected recovery, and can connect to several independent daemons. Multiple
clients share a daemon; no daemon federation is required. Linux, macOS and native
Windows have equal architectural standing. WSL remains a Linux deployment.

All routes use the same WSS/JSON-RPC 2.0 contract with explicit authentication,
trust and resource bounds. `scryned token new` mints the first token; authenticated
clients issue, delegate and revoke the rest. Terminal input is a binary stream,
screens are run-encoded, and projects, roots, launch profiles, attention, Git
reads and search are daemon services. Idle daemons persist, terminals have short control
leases, exit metadata outlives bounded history, and unknown operations/input
cannot be blindly replayed. Editing uses conditional daemon saves, hash-first
reconnect, local two-second recovery and bounded isolated previews; the client
editing and preview parts are not implemented yet.

## Acceptance still open

013's acceptance map and the developer's platform runs are in its
[plan](../specs/013-scryned-plan.md#acceptance-map);
[platform testing](platform-testing.md) holds the integration suite, the rows scripts and the results. The
[012 gap register](../specs/012-scryned-design-final-review.md#implementation-differences-and-inherited-debt)
marks each gap 013 closed, and those still waiting on developer evidence.

## Continue work

The Scry TUI prototype, [spec 014](../specs/014-tui-prototype-spec.md), is closed:
it runs the [TUI design](tui-design.md) against live sandbox daemons. Next, toward
daily use of `scry tui`: [016 file operations](../specs/016-file-operations-spec.md) and
draft recovery, then 017–022 (visual design, navigator, arrangement, editing,
protocol 0.3, getting started), as listed in [TODO](../TODO.md). Client editing
and previews follow [client editing](client-editing.md).

[TODO](../TODO.md) owns unfinished product work. Numbered specs and Git retain
decision/implementation history. The developer owns review, commits and delivery.
