# Plan 014-tui-mockup

Spec: [014-tui-mockup-spec.md](014-tui-mockup-spec.md).
Status: draft for human review; no phase started. Committing these artifacts does
not approve implementation. Scope is a runnable mockup, not the production TUI.

## Phase 01 - Offline shell and interaction model

Goal: run an isolated Ratatui prototype with predictable layout and commands.

### Tasks
- [ ] Add an independently runnable `scry-tui-mockup` crate and sandbox fixtures.
- [ ] Separate command/identity/layout state from rendering and fixture effects.
- [ ] Implement the three named layouts, routing, project focus and visible targets.
- [ ] Wire palette, progressive keys, mouse context actions and keyboard equivalents.
- [ ] Exercise movement, composites, resize, compact restoration and persistence.

### Acceptance criteria
- Startup needs no daemon; simulated resources are labeled.
- Core routing/focus scenarios have model tests and a documented manual walkthrough.
- Closing a view and changing layouts never create simulated sessions implicitly.

### Out of scope
- Real transport, processes, protocol changes and rich document editing.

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
- [ ] Enforce shared rendering budgets; exercise cancellation and oversized input.
- [ ] Experiment with hybrid active-line source without making it mandatory.
- [ ] Record comparisons and provisional choices in this phase's evidence.

### Acceptance criteria
- Images and representative diagrams are actually viewable, not merely highlighted source.
- Unsupported cases show reasons; source offsets survive render transformations.
- Dependency choices are supported by evidence and remain reviewable.

### Out of scope
- Broad Mermaid compatibility guarantees, full WYSIWYG and browser embedding.

### Risks / blockers
- A standalone viewer may not be embeddable; renderer fallback is required.

## Phase 03 - Editing and simulated lifecycle scenarios

Goal: demonstrate document safety and client switching without a live service.

### Tasks
- [ ] Add shared-buffer Preview comments/replies/checkbox edits and undo.
- [ ] Inject timed external changes and save outcomes using a controllable clock.
- [ ] Exercise merge review and stale-target rejection without draft overwrite.
- [ ] Add sandbox scratch recovery, Save as collisions, configuration editing/reset.
- [ ] Simulate two clients' terminal ownership, free resize and passive viewport fitting.
- [ ] Add failure scenarios for checkpoint, backup, write and uncertain operation outcomes.

### Acceptance criteria
- Source/Preview share a buffer; newer edits survive older save confirmation.
- Restart recovers sandbox drafts/scratches; reset cannot overwrite unresolved drafts.
- Passive terminal views never emit competing resize requests.

### Out of scope
- Production durability claims, filesystem adapter hardening and daemon integration.

### Risks / blockers
- Fixture behavior can diverge from runtime; distinguish modeled semantics from verified service behavior.

### Notes
- `specs/013-scryned-spec.md:37` scopes the core to the light profile; full editor/recovery support is not assumed available.

## Phase 04 - Evaluation and handoff

Goal: make the mockup useful for human design review and a later integration cycle.

### Tasks
- [ ] Document launch/reset commands and reproducible interaction scenarios.
- [ ] Capture desktop/laptop-sized layouts and supported text/graphics terminal results.
- [ ] Run behavioral tests and repository checks; record actual platform evidence.
- [ ] Record usability findings, selected/rejected libraries and remaining limitations here.
- [ ] Identify concrete integration prerequisites without implementing them.

### Acceptance criteria
- Another session can launch and evaluate the mockup without this chat.
- Human review can accept or revise interaction and rendering choices.
- Missing platform observations remain explicitly incomplete.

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
  `git worktree add ../scryne-tui-mockup -b tui-mockup <checkpoint-commit>`.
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
