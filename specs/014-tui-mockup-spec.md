# Spec 014-tui-mockup: interactive Ratatui prototype

## Goal

A runnable, offline Ratatui mockup demonstrates the Scry TUI interaction design
and evaluates Markdown, image, diagram and editing components before real-service
integration. Its interface visibly identifies simulated workspaces and sessions.
The deliverable is prototype code with reproducible scenarios and evaluation evidence.

## Scope

The prototype uses [the TUI design](../docs/tui-design.md) for interaction semantics
and [shared client editing](../docs/client-editing.md) for modeled document behavior.
It runs independently of `scry` commands and `scryned`, with deterministic fixtures
and a controllable event clock. It neither contacts daemons nor launches agents,
shells or Git mutations. Persistent prototype data lives in an explicit sandbox.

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
   Simulated saves distinguish current, older, failed and unknown outcomes.
3. Read-only Diff and Edit in Source here share document identity and navigation
   context. Git fixtures expose only observation and review, never mutation.
4. Preview displays representative images and Mermaid diagrams visually where
   supported. Unsupported content shows useful source/alt text and reasons.
   External assets never fetch automatically; rendering uses inherited finite limits.
5. Renderer/editor candidates are evaluated against embedding, source mapping,
   shared-buffer integration, license, supported families, terminal compatibility,
   cancellation and resource behavior. The evaluation records observed results,
   exact versions, limitations and reproducible commands rather than assumed support.
6. Hybrid source-on-active-line editing is an isolated experiment. It does not
   replace Source/Preview or expand required editing beyond comments, replies
   and checkboxes. Rendering preprocessing never rewrites authoritative text.

## Lifetime and local state

1. Scratches survive closing and restart in sandbox storage. Delete uses recoverable
   Trash with no automatic expiry. Save as scenarios cover new paths, explicit
   replacement, already-open destinations, newer edits and uncertain outcomes.
2. Sandbox configuration uses the shared editing model through local storage.
   Save validates/applies settings; external changes require Reload. Reset resolves
   affected drafts before backup/replacement and preserves unrelated data.
3. Terminal fixtures have one view per session per client. Simulated input or
   deliberate resizing acquires free control, renews its lease and refuses occupied
   control. Passive client scenarios pad/scroll without competing for dimensions.
4. Simulation distinguishes exact protocol mismatch, disconnect, unavailable
   resources and stale data. Local documents remain accessible. No fixture claims
   to prove live authentication, process survival, PTY fidelity or transport safety.

## Acceptance

1. A documented command starts the mockup with a deterministic workspace and an
   isolated data directory; reset returns the fixtures to a known state.
2. Replayable scenarios exercise the behaviors above using mouse and keyboard;
   model tests cover routing, identity, generation races and lifetime transitions.
3. The plan records library evaluation results, terminal/platform observations,
   screenshots or captures, and limitations. Unsupported coverage is explicit.
4. The prototype never changes production credentials, daemon settings or workspaces.
   Existing CLI entry points and the runtime protocol remain unchanged.
5. Human evaluation can assess visual readability, file/agent side-by-side work,
   discoverability and resize behavior before service integration is planned.
