# Spec 014-tui-mockup: interactive Ratatui prototype

## Goal

A runnable, offline Ratatui mockup demonstrates the Scry TUI interaction design
and evaluates Markdown, image, diagram and editing components before real-service
integration. Its interface visibly identifies simulated workspaces and sessions.
The deliverable is prototype code with reproducible scenarios and evaluation evidence.

## Scope

The [TUI design](../docs/tui-design.md) supplies interaction intent, not a requirement
to implement every production subsystem. This cycle contains real Ratatui layout,
input dispatch, editable document buffers and renderers, with in-process fixtures
for workspace, session, save and failure state. Its main loop opens no service
connections and requires no credentials, daemon, shell, agent or repository.

Mockup code is isolated from production crates and does not depend on their
transport, synchronization, session or recovery implementations. Existing CLI,
daemon, shared client and protocol behavior remains unchanged. Only prototype
dependencies, fixtures and launch documentation accompany the new crate.

## Real behavior and simulated outcomes

| Real prototype behavior | Fixture-driven presentation only |
| --- | --- |
| Layout, routing, focus, mouse/keyboard, menus and panel identity | Workspace connection, mismatch, attention and session events |
| Shared source buffer, undo, comment/checkbox edits and source mapping | Save success, older-generation success, failure, uncertainty and conflicts |
| Markdown, images, diagrams, clipping, scrolling and bounded render jobs | Terminal output snapshots, ownership, resize acceptance/refusal and exit |
| TOML layout loading and minimal sandbox UI-state persistence | Scratch recovery, Trash, Save as collisions and configuration reset outcomes |

No transport emulator, RPC implementation, PTY, lease engine, recovery journal,
atomic-save adapter, Git mutation or production merge engine exists in this cycle.
Scripted state transitions expose the intended controls and consequences without
claiming service correctness or durability.

## Layout and discovery

1. Named TOML layouts demonstrate documents-centered, agents-centered and shared
   document/terminal tabs. Type routing, remembered placement, manual moves,
   resizing, compact collapse and restoration work independently of keyboard focus.
2. Focus mode starts enabled. Fixtures include multiple workspaces, overlapping
   projects, attention states and a session-only Tunnels project. Responsive
   summaries wrap without changing selection or expanding inactive projects.
3. A common command registry drives searchable palette, progressive menus,
   context menus and shortcut help. Focus and command targets are visibly distinct.
4. Ctrl+K invokes commands everywhere. Root arrows move focus; Enter enables menu
   browsing. Double-prefix sends one literal prefix to a simulated terminal.
   Ctrl+] does not exit the TUI. Mouse and keyboard can move, split and resize views.
5. Outer geometry is shared across projects. Composite tabs retain internal splits
   and an explicit routing role. Layout switches route whole composites to new
   defaults; ordinary restart preserves manual placement and explicitly closed tabs.

## Documents and visual rendering

1. Source and Preview edit one document buffer with shared undo and editing state.
   Comments, replies and checkbox changes are source edits. Rendered edits validate
   generation and source mappings. Temporary tabs become Kept on editing, moving
   or splitting and stay Kept after saving.
2. Deterministic scenarios exercise Following file refresh, protected Editing draft,
   stale rendered targets, concurrent external changes and explicit merge review.
   Scenario controls select save outcomes; merge review uses fixed base/local/remote
   examples and selected outcomes rather than computing general merges.
3. Read-only Diff and Edit in Source here share document identity and navigation
   context. Git fixtures expose only observation and review, never mutation.
4. Preview displays representative images and Mermaid diagrams visually where
   supported. Unsupported content shows useful source/alt text and reasons.
   External assets never fetch automatically. Actual render jobs enforce applicable
   input/output, timeout and concurrency limits; full cache/recovery quotas are not
   implemented by the prototype.
5. Renderer/editor candidates are evaluated against embedding, source mapping,
   shared-buffer integration, license, supported families, terminal compatibility,
   cancellation and resource behavior. The evaluation records observed results,
   exact versions, limitations and reproducible commands rather than assumed support.
6. Hybrid source-on-active-line editing is an optional isolated experiment, not
   required for cycle completion. It does not
   replace Source/Preview or expand required editing beyond comments, replies
   and checkboxes. Rendering preprocessing never rewrites authoritative text.

## Lifetime and local state

1. Minimal sandbox persistence restores layout, open/closed tabs and fixture
   scratch text across ordinary restart. Its reset restores known fixtures.
   No crash durability, migration, recovery quota or protected-store claim is made.
2. Scripted scratch and configuration dialogs demonstrate Save as, destination
   collisions, reset with an affected draft, backup failure and cancellation.
   They never replace an actual destination file or modify production configuration.
3. One session has one view per client scenario. Canned terminal screens demonstrate
   distinct sessions, free/occupied control and passive padding/scrolling. Event
   controls select outcomes; no real input, lease clock or resize RPC is implemented.
4. Following file refresh uses a controllable scenario clock so quiet-time batching,
   continued changes and Editing draft protection can be evaluated interactively.
   Simulated disconnect and mismatch screens keep local prototype documents usable.

## Acceptance

1. A documented command starts the mockup with a deterministic workspace and an
   isolated data directory; reset returns the fixtures to a known state.
2. Replayable scenarios exercise the behaviors above using mouse and keyboard;
   model tests cover routing, focus, identity, source mapping and shared-buffer
   changes. Scripted service outcomes are evaluated as UI scenarios, not conformance tests.
3. The plan records library evaluation results, terminal/platform observations,
   screenshots or captures, and limitations. Unsupported coverage is explicit.
4. The prototype never changes production credentials, daemon settings or workspaces.
   Existing CLI entry points and the runtime protocol remain unchanged.
5. Human evaluation can assess visual readability, file/agent side-by-side work,
   discoverability and resize behavior before service integration is planned.
