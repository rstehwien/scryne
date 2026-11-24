# Scryne handoff

## Current implementation

The Rust workspace is in `app/`. It contains the GPUI desktop application,
`scryne-status`, `scryne-protocol`, the I/O-free `scryne-client`,
`scryne-transport`, `scryned`, `scry` and daemon test support. Build/run/probe
instructions are in [app/README](../app/README.md).

| Area | Present behavior and evidence | Remaining acceptance |
| --- | --- | --- |
| Desktop foundation | Profiles, layout/state restore, folders/projects, source/preview/diff and terminal UI; [001](../specs/001-foundation-plan.md), [002](../specs/002-workspace-plan.md), [003](../specs/003-projects-plan.md) | Native-platform follow-up checks remain; early Mac foundation evidence is not daemon/preview acceptance |
| Git and file navigation | Repository discovery/status, diff in context, changed-file navigation and deleted-file diff; [004](../specs/004-repo-status-plan.md), [005](../specs/005-diff-plan.md), [007](../specs/007-changes-plan.md) | Real-work diff use/column widths; formal 007 review and Mac checks |
| Attention and tabs | Shared daemon session status, tab badges, project focus/pins, Inbox and project indicators; [006](../specs/006-attention-plan.md), [008](../specs/008-tabs-plan.md), [010](../specs/010-inbox-plan.md) | Formal 008 review; 010 owner/Mac checks remain |
| Native previews | File routing, images, external opener, optional right-dock WebKit preview, local HTML/media and loopback file server; [009](../specs/009-previews-plan.md) | Mac, real opener/media/interaction checks and owner decisions remain in TODO |
| Terminal daemon | Local UI sessions run in `scryned`; Unix socket and command byte-stream routes, versioned 0.1 wire, terminal checkpoints and `scry`; [011](../specs/011-scryned-plan.md) | Owner R10 checks and inherited debt remain; full 012 services are absent |
| Headless ADE design | [Architecture](daemon-architecture.md), [target 0.2 protocol](scryned-protocol.md), [client editing](client-editing.md), [readiness/acceptance review](../specs/012-scryned-design-final-review.md) and [second opinion](../specs/012-scryned-design-second-opinion.md) | Documentation only; subsequent runtime implementation required |

The current GUI connects its terminal service locally. Projects, file buffers,
file I/O, tree/Git services and previews still use desktop-owned code. Native
Windows daemon/client support is a target, not a build/run claim. Daemon paths
currently share `scryne` state/overrides with the client; target `scryned`
configuration/state separation has not been implemented. The current quit prompt
can discard unsaved documents, and missing saved sessions can restart automatically;
012's protected recovery and explicit-only restart are target changes.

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
reconnect, local two-second recovery and bounded isolated previews. These are
012 targets, not features delivered by its documentation changes.

## Acceptance still open

Spec 011 is not complete. Its [final review](../specs/011-scryned-final-review.md)
keeps T9 open: real `kill -9` recovery with Claude Code, SSH/container Remote,
Logout, actual arm64 execution, and the Linux logind/systemd-run deployment path.
T8 covers the missing macOS daemon runs; I13 covers Windows portability.
[012's gap register](../specs/012-scryned-design-final-review.md#implementation-differences-and-inherited-debt)
accounts for every T1–T15 item without closing it by documentation.

The inherited full UI trial result is 216/219 in 011 Phase 09, with declared
failures `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and
`restore.restart-dirty-doc`. That is prior evidence, not a new trial run.
A passing Cargo suite does not replace those manual/native checks or validate 0.2.

## Continue work

Review [012 Phase 03](../specs/012-scryned-design-plan.md#phase-03---consistency-and-readiness-review),
its [readiness review](../specs/012-scryned-design-final-review.md) and the
[second opinion](../specs/012-scryned-design-second-opinion.md) whose findings the
architecture and protocol now reflect. After acceptance, author the implementation
spec as a vertical slice (transport, tokens, operations, sync, terminals) against
the current tree, then project/root/attention services, then files and previews.
Validate daemon services through `scry` and an independent second-language client
before a major desktop migration. The acceptance matrix defines observations,
not a phased code-fix plan or completed conformance run.

[TODO](../TODO.md) owns unfinished product work. Numbered specs and Git retain
decision/implementation history. The developer owns review, commits and delivery.
