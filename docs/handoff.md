# Scryne handoff

## Current implementation

The Rust workspace is in `app/`. It builds `scryned` 0.4, which serves
[protocol 0.4](scryned-protocol.md) over WSS, the I/O-free client core
`scryne-client`, `scryne-protocol`, `scryne-status` and `scry`, the client:
`scry` alone is the terminal UI (`scry tui`), and with a command the
command line. `scripts/install.sh` and `install.ps1` build and install both
programs from a checkout, and `scryned service` starts the daemon at login;
[getting started](getting-started.md) takes a developer from there to agents
on their own projects. Build and run instructions are in
[app/README](../app/README.md). [Spec 013](../specs/013-scryned-spec.md) and
its [plan](../specs/013-scryned-plan.md) record the daemon's implementation,
its evidence and the platform runs still awaited; specs 014–024 record
`scry tui`'s. No desktop client is built on 0.4 yet; the desktop application
that used protocol 0.1 is in the commit tagged `gpui-protocol-0.1-final`.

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
reconnect, local two-second recovery and bounded isolated previews. `scry
tui` implements the client editing parts (specs 016 and 020), and
[spec 023](../specs/023-previews-spec.md)'s previews: data files formatted,
CSV and TSV as tables, and archive listings, PDF pages and media frames made
by the daemon with the tools on its host.

## Acceptance still open

013's acceptance map and the developer's platform runs are in its
[plan](../specs/013-scryned-plan.md#acceptance-map);
[platform testing](platform-testing.md) holds the integration suite, the rows scripts and the results. The
[012 gap register](../specs/012-scryned-design-final-review.md#implementation-differences-and-inherited-debt)
marks each gap 013 closed, and those still waiting on developer evidence.

## Continue work

`scry tui`, first built as the prototype of [spec 014](../specs/014-tui-prototype-spec.md),
runs the [TUI design](tui-design.md) against live daemons. Specs 016–021
(file operations and draft recovery, visual design, navigator, arrangement,
editing, protocol 0.3) are implemented, each with its scenarios in the
[walkthrough](tui-walkthrough.md), and so are 022 (getting started), with
Scenario 17, 023 (previews, protocol 0.4), with Scenario 18, and
[024](../specs/024-markdown-spec.md) (Markdown edited while it stays formatted),
with Scenarios 6.1 and 15.2. Next is
the developer's hand testing on their own machines, then daily use, as listed in [TODO](../TODO.md). Editing and previews follow
[client editing](client-editing.md).

[TODO](../TODO.md) owns unfinished product work. Numbered specs and Git retain
decision/implementation history. The developer owns review, commits and delivery.
