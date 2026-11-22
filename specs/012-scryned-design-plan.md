# Plan 012-scryned-design

Spec: [012-scryned-design-spec.md](012-scryned-design-spec.md).

Status: proposed for review; no phase has started. This plan produces documents.
The subsequent implementation cycle is authored from the accepted design.

## Phase 01 - Architecture and design decisions

Goal: establish the headless ADE boundary and resolve the product decisions
needed by the protocol.

### Tasks
- [ ] Reconcile the existing architecture, 011 reviews, and current implementation
  with the spec's established direction; identify only unresolved decisions.
- [ ] Apply R1's workspace/project/window terminology when reconciling older
  documents; the spec's explicit direction takes precedence over their conflicting
  definitions. Use repository artifacts rather than requiring this conversation.
- [ ] Generate `012-scryned-design-questions-01.md` with recommendations and their
  consequences. Cover lifecycle, terminal takeover, shared attention, security
  enrollment, client recovery caches and device switching where not settled.
- [ ] Obtain explicit answers and fold them into the architecture; retain each
  numbered question set and repeat clarification for unresolved decisions.
- [ ] Rewrite the normative sections of `docs/daemon-architecture.md`, including
  ownership and topology diagrams, platform responsibilities, service boundaries,
  the threat model, and file-editing/recovery sequences. Preserve useful research
  separately from current requirements.
- [ ] Record phase evidence and unresolved items in this plan.

### Acceptance criteria
- Established WebSocket/JSON-RPC, single-developer topology and native Windows
  decisions are preserved; no daemon-to-daemon design is introduced.
- Each product decision has an explicit answer; persistence guarantees distinguish
  client failure from daemon and host failure.
- The architecture assigns each authoritative state to one owner and separates
  local unsaved-draft recovery from authoritative saves and device handoff.

### Out of scope
- Runtime code, prototype execution, UI selection or migration, implementation plans.

### Risks / blockers
- Product decisions may require multiple question rounds; unanswered items remain
  open. Pause for answers before dependent documentation is treated as settled.

### Notes
- The old architecture calls Windows a later transport target
  (`docs/daemon-architecture.md:143`); this cycle replaces that direction.

## Phase 02 - Normative application protocol

Goal: define an implementable, language-independent WebSocket/JSON-RPC contract
from the accepted architecture.

### Tasks
- [ ] Create `docs/scryned-protocol.md`, citing primary standards and separating
  standard behavior from Scryne-specific rules.
- [ ] Specify connection establishment, authentication, discovery and route
  adapters for native and browser clients; document deployment and trust boundaries.
- [ ] Define schemas/field tables, IDs, versions, capabilities, JSON-RPC profile,
  binary streams, errors, deadlines, operation outcomes and resource budgets.
- [ ] Specify terminal control, checkpoints, input, lifecycle and synchronization
  as state machines with explicit recovery rules.
- [ ] Specify file reads/watches/saves, conflict handling and cache recovery;
  define shared service patterns for projects, Git, search, attention and previews.
- [ ] Walk through normal, competing-client and interrupted operations using
  concrete messages; route new product decisions through the next questions file.
- [ ] Record phase evidence and unresolved items in this plan.

### Acceptance criteria
- Every R5 row has a contract; terminal and editing examples cover success,
  failure, reconnect and unknown outcomes.
- A client implementer needs no Rust internals or UI-specific conventions.
- Limits include checkpoint and input storage, and have defined overflow behavior.
- Decisions requiring user judgment are answered before this phase is complete.

### Out of scope
- A full catalog of future service commands, generated SDKs, executable conformance
  tests, benchmark runs, code changes and implementation phasing.

### Risks / blockers
- Standards do not define Scryne's recovery or stream multiplexing semantics.
- Direct agent writes limit filesystem concurrency guarantees; examples must not
  imply an atomic compare-and-swap the chosen platform cannot provide.

## Phase 03 - Consistency and readiness review

Goal: leave a coherent design package and a finite acceptance contract for the
subsequent implementation cycle.

### Tasks
- [ ] Reconcile affected terminology and direction in `docs/glossary.md`,
  `docs/requirements.md`, `docs/decisions.md`, `docs/design.md`, `docs/handoff.md`,
  `README.md` and `TODO.md`; distinguish target design from shipped behavior.
- [ ] Create `012-scryned-design-final-review.md` with requirements traceability,
  answered-decision references and evidence-backed implementation differences.
- [ ] Account for unresolved 011 findings and owner checks without marking them
  fixed or passed; give each remaining gap a severity, status and owner.
- [ ] Define behavioral acceptance scenarios for native platforms, mixed-OS
  routes, multiple clients/daemons, `scry`, a second-language client, failures and
  limits, with daemon validation preceding a major UI migration.
- [ ] Check document links, schema/example consistency and every R1–R6 criterion;
  record readiness and remaining blockers in the review and this plan.

### Acceptance criteria
- Architecture and protocol agree, including security and persistence boundaries.
- The matrix defines observable success/failure for each scenario without claiming
  those scenarios have run.
- No unresolved decision prevents authoring a bounded implementation spec.
- Review findings have dispositions; documentation does not claim 011 is complete.

### Out of scope
- Authoring or implementing the next spec, real-machine acceptance runs, and
  opportunistic fixes to 011.

### Risks / blockers
- Older documents mix historical proposals with current direction; reconciliation
  must preserve history without leaving contradictory normative instructions.

## Review gate

Review this spec and plan before starting Phase 01. An optional checkpoint commit
can preserve the agreed documentation scope. To start:

`Use the human-gated-spec-driven-ai-development skill to implement-next-phase for specs/012-scryned-design-plan.md. This is documentation work; surface unresolved design decisions in its numbered questions artifacts.`

When a questions artifact is produced, answer it and invoke `fold-questions`
for that exact artifact. Acceptance of this plan does not preapprove any answer.
