# Plan 012-scryned-design

Spec: [012-scryned-design-spec.md](012-scryned-design-spec.md).

Status: Phase 01 partially implemented; questions 01 are folded into the spec.
Architecture completion and the audit failure below remain. Phases 02–03 are
unstarted. This plan produces documents.
The subsequent implementation cycle is authored from the accepted design.

## Phase 01 - Architecture and design decisions

Goal: establish the headless ADE boundary and resolve the product decisions
needed by the protocol.

### Tasks
- [x] Reconcile the existing architecture, 011 reviews, and current implementation
  with the spec's established direction; identify only unresolved decisions.
- [x] Apply R1's workspace/project/window terminology when reconciling older
  documents; the spec's explicit direction takes precedence over their conflicting
  definitions. Use repository artifacts rather than requiring this conversation.
- [x] Generate `012-scryned-design-questions-01.md` with recommendations and their
  consequences. Cover lifecycle, terminal takeover, shared attention, security
  enrollment, client recovery caches and device switching where not settled.
- [-] Apply the answered decisions to the architecture; all nine answers are
  folded into the spec. Retain numbered question sets as clarification history.
- [-] Rewrite `docs/daemon-architecture.md` as current design only, including
  ownership and topology diagrams, platform responsibilities, service boundaries,
  the threat model, and file-editing/recovery sequences. Remove historical
  commentary, research archives and superseded proposals; repair incoming links.
  History remains in sequential specs and Git, not an appendix in `docs/`.
- [ ] Define hash-first reconnect, concurrent/offline editing, bounded disposable
  preview caches, protected drafts/bases, linked documents/assets and navigation.
  Separate preview/edited mode from dirty state; cover live refresh, last-view
  idle TTLs, UI shutdown/crash, restored views and client-side Mermaid rendering.
  Specify manual Save/Discard/Cancel closure, failed-save retention and local
  recovery across UI shutdown, including clean edited-file state.
- [x] Record phase evidence and unresolved items in this plan.

### Acceptance criteria
- Established WebSocket/JSON-RPC, single-developer topology and native Windows
  decisions are preserved; no daemon-to-daemon design is introduced.
- Each product decision has an explicit answer; persistence guarantees distinguish
  client failure from daemon and host failure.
- The architecture assigns each authoritative state to one owner and separates
  local unsaved-draft recovery from authoritative saves and device handoff.
- Preview eviction cannot destroy edits or merge bases; equal hashes avoid
  transfer without substituting for file identity or save concurrency checks.

### Out of scope
- Runtime code, prototype execution, UI selection or migration, implementation plans.

### Risks / blockers
- Product decisions may require multiple question rounds; unanswered items remain
  open. Pause for answers before dependent documentation is treated as settled.

### Evidence — 2026-11-22

| Item | Evidence / status |
| --- | --- |
| Reconnaissance | 011 spec, questions 01–03, final and Phase 09 reviews; architecture, glossary and design; daemon/session/client/transport code and `documents.rs` |
| Settled architecture | [Current sections](../docs/daemon-architecture.md#current-design-scope): topology, authority, security boundary, persistence and editing diagrams; historical material still awaits removal under the revised requirements |
| Decisions retained | 011 Q7: deferred terminal holder; Q9: shared status/unread; Q16: no silent replacement; Q19: I/O-free client core |
| Questions | [Questions 01](012-scryned-design-questions-01.md): all nine answered and folded. Q3 adds ownership expiry; Q5 replaces pairing with labeled token issuance. The technical bootstrap question is answered with platform sources; no unanswered question carried forward |
| Prior document checks | Local file links, whitespace and question numbering passed; questions 887 prose words. History preservation is superseded by the cleanup requirement below |
| Verification | fmt, strict Clippy and workspace tests pass; the 60-second test remains ignored; audit fails on `url 2.5.8`, RUSTSEC-2026-0592 (patched in 2.5.9), plus 23 allowed warnings |
| Audit owner | Repository dependency maintenance, outside this documentation-only phase; no dependency or audit exception changed |
| Completion | Phase not complete: architecture fold/cleanup and passing required verification remain; no runtime behavior changed |
| Requirement revision | Current-design-only docs; hash-first reconnect; concurrent/offline editors; finite preview TTLs and quotas; linked Markdown/images, navigation and defined HTML scope |
| Preview lifecycle revision | First edit promotes preview to edited; connected clean previews refresh; idle TTL starts on last-view release including shutdown; restoration revalidates retained bytes. Crash accounting, cache budgets and rendering limits remain design work; Mermaid renders in the client |
| Fold checks | Local links, whitespace and requirement lengths pass; spec 1,292 → 1,309 prose words, questions 1,450, phases 359/331/315, within hard ceilings. Growth adds explicit manual-close/recovery requirements; policy answers replace open wording |
| Handoff | Resume Phase 01: remove historical architecture material and obsolete question markers; implement settled lifecycle, terminal expiry, tokens, merge and cache rules in the design. Select bootstrap mechanism and finite protocol limits without reopening accepted product choices |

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
- [ ] Define digest bytes/algorithm, revision binding, conditional fetch and save,
  unstable-read handling and offline reconciliation. Specify preview resolution,
  resource isolation, TTLs, quotas, revalidation and draft/base protection.
  Define last-view/resource references, crash accounting and restoration; keep
  preview/edited UI state and Mermaid rendering outside daemon authority.
- [ ] Walk through normal, competing-client and interrupted operations using
  concrete messages; route new product decisions through the next questions file.
- [ ] Record phase evidence and unresolved items in this plan.

### Acceptance criteria
- Every R5 row has a contract; terminal and editing examples cover success,
  failure, reconnect and unknown outcomes.
- A client implementer needs no Rust internals or UI-specific conventions.
- Limits include checkpoint and input storage, and have defined overflow behavior.
- File examples include matching hashes, offline competing edits and writes during
  reads/saves; previews cover relative links/assets, cache expiry and editing.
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
- [ ] Remove historical context, superseded alternatives and research archives
  from project docs; keep current requirements and repair links without retaining
  obsolete anchor sections. Sequential specs and Git retain history.
- [ ] Create `012-scryned-design-final-review.md` with requirements traceability,
  answered-decision references and evidence-backed implementation differences.
- [ ] Account for unresolved 011 findings and owner checks without marking them
  fixed or passed; give each remaining gap a severity, status and owner.
- [ ] Define behavioral acceptance scenarios for native platforms, mixed-OS
  routes, multiple clients/daemons, `scry`, a second-language client, failures and
  limits, with daemon validation preceding a major UI migration.
  Include offline editors/agents, hash reconciliation, linked previews/assets,
  navigation, TTL/quota eviction and protected draft/base recovery.
  Cover refresh/edit races, large-file back/forward reuse, shutdown/crash and
  restoration across TTL expiry, shared assets and Mermaid rendering/fallback.
  Distinguish manual Save/Discard/Cancel closure from UI exit, failed close-time
  saves and recovery of edited files.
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
- Older documents mix historical proposals with current direction; removal must
  retain valid requirements and repair links without copying obsolete material
  into another document.

## Review gate

Review the folded [spec](012-scryned-design-spec.md) and the recorded
[answers](012-scryned-design-questions-01.md), then run:

`Use the human-gated-spec-driven-ai-development skill to implement-next-phase for specs/012-scryned-design-plan.md. Resume Phase 01 from the folded decisions.`

Do not advance to Phase 02 until Phase 01's acceptance criteria and required
verification pass.
