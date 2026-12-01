# Plan 014-tui-mockup

Spec: [014-tui-mockup-spec.md](014-tui-mockup-spec.md).
Status: draft for human review; no phase started. Committing these artifacts does
not approve implementation. Scope is a runnable mockup, not the production TUI.

## Phase 01 - Offline shell and interaction model

Goal: run an isolated Ratatui prototype with predictable layout and commands.

### Tasks
- [ ] Add an independently runnable `scry-tui-mockup` crate and sandbox fixtures.
- [ ] Separate command/identity/layout state from rendering; use an in-process
      fixture controller, not RPC messages or a general service abstraction.
- [ ] Implement the three named layouts, routing, project focus and visible targets.
- [ ] Wire palette, progressive keys, mouse context actions and keyboard equivalents.
- [ ] Exercise movement, composites, resize and compact restoration; persist only
      simple sandbox layout/tab/fixture state for normal restart.

### Acceptance criteria
- Startup needs no daemon; simulated resources are labeled.
- Core routing/focus scenarios have model tests and a documented manual walkthrough.
- Closing a view and changing layouts never create simulated sessions implicitly.

### Out of scope
- Production-crate integration, transport, processes, protocol changes, recovery
  journals and rich document editing.

### Risks / blockers
- Terminal key delivery and mouse support need real-terminal checks.

### Notes
- `app/Cargo.toml:2` includes crates by wildcard; isolate new dependencies and preserve CLI behavior.

## Phase 02 - Visual document and library experiments

Goal: evaluate real visual rendering inside the mockup's split layout.

### Tasks
- [ ] Prototype candidates from the design with representative Markdown, images
      and Mermaid fixtures; record exact packages, licenses and supported output.
- [ ] Render Source/Preview/Diff over a common document identity.
- [ ] Verify clipping, scrolling, resizing, hidden images and error fallbacks.
- [ ] Bound actual renderer inputs/results, execution and concurrency; exercise
      cancellation and oversized input. Do not build a production cache/quota service.
- [ ] Record whether a small hybrid active-line experiment is worthwhile; if not,
      record it as deferred. A full conceal editor is not a completion requirement.
- [ ] Record comparisons and provisional choices in this phase's evidence.

### Acceptance criteria
- Images and representative diagrams are actually viewable, not merely highlighted source.
- Unsupported cases show reasons; source offsets survive render transformations.
- One candidate path is exercised end-to-end; additional candidates receive a
  bounded comparison, not full integrations. Exact versions, licenses, readable
  images/diagrams and limitations are recorded before moving on.

### Out of scope
- Broad Mermaid compatibility guarantees, full WYSIWYG and browser embedding.

### Risks / blockers
- A standalone viewer may not be embeddable; renderer fallback is required.

## Phase 03 - Editing interactions and lifecycle presentation

Goal: evaluate real shared-buffer editing and fixture-driven lifecycle UX.

### Tasks
- [ ] Add shared-buffer Preview comments/replies/checkbox edits and undo.
- [ ] Exercise stale rendered targets and timed external-change fixtures.
- [ ] Present fixed merge examples and explicitly selected merge/save outcomes.
- [ ] Demonstrate scratch Save as, Trash and configuration-reset dialogs using
      canned success/failure/cancel outcomes; retain scratch text only in sandbox state.
- [ ] Show two simulated client viewports over canned terminal screens; select
      free/occupied/changed-size states without implementing ownership arbitration.

### Acceptance criteria
- Source and Preview show the same edits and undo; stale mappings never edit another block.
- Users can inspect pending/failed saves, collisions and reset consequences without
  the prototype contacting services or writing destination/configuration files.
- Passive terminal presentation pads/scrolls and does not emit competing actions.

### Out of scope
- Durable recovery, transactions, Save as identity migration, general merge engine,
  PTY emulation, lease engine and service integration.

### Risks / blockers
- Scripted success can hide integration problems; evidence explicitly labels it simulated.

### Notes
- `specs/013-scryned-spec.md:37` scopes the core to the light profile; this phase does not add editor/recovery infrastructure to it.

## Phase 04 - Evaluation and handoff

Goal: make the mockup useful for human design review and a later integration cycle.

### Tasks
- [ ] Document launch/reset commands and reproducible interaction scenarios.
- [ ] Capture desktop/laptop-sized layouts and supported text/graphics terminal results.
- [ ] Run behavioral tests and repository checks; record actual platform evidence.
- [ ] Record usability findings, selected/rejected libraries and remaining limitations here.
- [ ] Record integration prerequisites as findings only; do not create a real-service
      phase or modify production code to make the mockup more realistic.

### Acceptance criteria
- Another session can launch and evaluate the mockup without this chat.
- Human review can accept or revise interaction and rendering choices.
- Each implemented phase has a repeatable human walkthrough and observed results.
- Missing platform observations remain explicitly incomplete; prototype evidence
  does not claim production durability or 013 Windows acceptance.

### Out of scope
- Real-service integration, Git writes and declaring 013 Windows acceptance complete.

### Risks / blockers
- Graphics and keyboard behavior vary by terminal; Windows evidence requires an actual Windows run.

## Continuation and parallel-work boundary

- The developer is finishing 013 platform testing, especially Windows. Its plan,
  results and runtime are not changed by this prototype cycle.
- 014 identifies the next prototype cycle; overlap with 013 acceptance is an explicit
  exception to serial numbering, not evidence that 014 redefines 013 test acceptance.
- Current design docs describe newer target behavior than the 013 runtime. In
  particular, initialization and resize admission need a later coordinated change.
  Do not fix those as part of mockup work or reinterpret historical 013 evidence.
- `app/crates/scryne-protocol/src/methods.rs:137` still has version/capability lists.
- `app/crates/scry/src/terminal.rs:1` is standalone attach, not a full-screen TUI.
- Start a worktree from the documentation checkpoint when implementation is approved:
  `git worktree add ../scryne-tui-mockup -b tui-mockup <reviewed-checkpoint>`;
  use a commit containing this scope review, not only the original f9aa60b draft.
  Keep 013 testing in its current checkout; reconcile any later fixes deliberately.
- No worktree, project move, or implementation is performed by artifact preparation.
- Next prompt after review: “Use the human-gated-spec-driven-ai-development skill
  to implement-next-phase for specs/014-tui-mockup-plan.md in the mockup worktree.”

## Preparation evidence

- Read the TUI design, architecture/client policy, 013 spec and plan, workspace
  manifest, CLI terminal implementation and protocol initialization types.
- Design findings are resolved in `docs/tui-design.md`; scope here deliberately
  exercises them through fixtures before service integration.
- Documentation checks, formatting, native Clippy and WASM builds pass. Windows
  cross-target checks cannot run here without the target; cargo-audit is absent.
- The protocol golden test consumes `docs/scryned-protocol.md`. Future changes
  live in `docs/scryned-protocol-next.md` so 013 acceptance remains executable.
  The first verification caught this mismatch; after the reference split,
  `cargo test --workspace` passes. No runtime/test code changed.

## Pre-implementation scope review

- Revised: Phase 03 previously required scratch recovery, save collisions and local
  reset machinery despite its mockup label. These now use interactive scripted
  outcomes; only layout/tab/fixture-text persistence is real.
- Revised: production service dependencies, full quota services, general merges
  and protocol/lease simulation are excluded explicitly. Renderer bounds and
  shared-buffer/source-mapping behavior remain real because evaluation needs them.
- Revised: hybrid editing is optional; broad library integrations are not a gate.
- Recon: workspace membership, CLI dependencies and 013 scope confirm a separate
  prototype crate is the bounded integration point. No production refactor is needed.
- No unresolved product question blocks this mockup. Review the narrowed spec/plan
  before implementation; all phase tasks remain unstarted.
- Validation of this review is documentation-only: word budgets, local links,
  whitespace and scope consistency. Preparation evidence above belongs to the
  earlier documentation checkpoint, not a runtime change in this review.
