# Plan 012-scryned-design

Spec: [012-scryned-design-spec.md](012-scryned-design-spec.md).

Status: Phases 01–03 are complete; Phase 03 is ready for human review. All
required verification passes. This plan produces documents; implementation
belongs to a subsequent cycle.

Prose words per phase, excluding tables and fenced code: 237 / 291 / 292.

## Phase 01 - Architecture and design decisions

Goal: establish the headless ADE boundary and resolve the product decisions
needed by the protocol.

### Tasks
- [x] Reconcile architecture, 011 reviews and implementation with the spec;
  identify unresolved decisions and apply workspace/project/window terminology.
- [x] Generate and retain questions 01 with explicit answers and consequences.
- [x] Apply all nine folded decisions to the architecture.
- [x] Rewrite `docs/daemon-architecture.md` as current design with ownership and
  topology diagrams, platform/service boundaries, security and editing/recovery
  sequences. Remove historical proposals and repair incoming links.
- [x] Define hash-first reconnect, concurrent/offline editing, protected drafts
  and bases, bounded preview caches, linked documents/assets and navigation.
- [x] Define open-to-preview, edit and save-to-preview transitions, deletion
  close/restore actions, refresh races,
  last-view TTLs, crash/restoration accounting, Mermaid rendering and manual
  Save/Discard/Cancel closure versus UI shutdown.
- [x] Pass required verification: fmt, Clippy, tests and audit pass.
- [x] Record evidence, remaining risks and the next review gate.

### Acceptance criteria
- Preserve WebSocket/JSON-RPC, the single-developer topology and native Windows;
  no daemon-to-daemon design.
- Every product decision has an explicit answer; distinguish client, daemon
  and host failure.
- Assign authoritative state to one owner; separate local draft recovery,
  authoritative saves and device handoff.
- Preview eviction cannot destroy drafts/bases; equal hashes avoid transfer
  without replacing file identity or conditional-save checks.

### Out of scope
- Runtime/dependency changes, prototype execution, UI selection or migration,
  implementation plans and Phase 02 protocol schemas.

### Risks / blockers
- No remaining verification blocker. Separately authorized dependency maintenance
  resolves RUSTSEC-2026-0592 with `url 2.5.9` and its required
  `form_urlencoded 1.2.3` dependency in `app/Cargo.lock`; no audit exception added.

### Evidence — 2026-11-22

| Item | Evidence / status |
| --- | --- |
| Inputs | Working spec, folded questions 01, prior architecture, 011 final/Phase 09 reviews, incoming documentation links and existing file/transport boundaries |
| Q1–Q2: lifetime | [Lifecycle](../docs/daemon-architecture.md#lifecycle-and-persistence): persistent idle daemon; manual/on-demand and optional service startup; platform-specific sign-out limits |
| Q3–Q4: terminals | [Control](../docs/daemon-architecture.md#terminal-control-and-reattachment): five-second input-idle lease, explicit occupied takeover, disconnect release, uncertainty handling; 24-hour exited history with 1 GiB budget and eviction marker |
| Q5–Q6: access | [Security](../docs/daemon-architecture.md#security-and-credentials) and [routes](../docs/daemon-architecture.md#connections-and-endpoint-discovery): protected same-user bootstrap over pinned loopback WSS; labeled tokens, individual/subtree revocation and private browser/phone access |
| Q7–Q9: editing | [Recovery](../docs/daemon-architecture.md#editor-mode-and-local-recovery) and [reconciliation](../docs/daemon-architecture.md#hash-first-reconnect-and-concurrent-editing): two-second checkpoints, originating-client drafts and explicit undoable merge |
| Editor revision | Spec 1,286 → 1,298 prose words; deletion and equality acceptance cases cover explicit restore/Save and retained recovery. User clarification: confirmed explicit save returns to preview; undo and matching external content retain edit mode and recovery until Save or close/discard. [Deleted files](../docs/daemon-architecture.md#deleted-files) offer Close or Save and restore, with protected restoration bytes, create-if-absent and newer-edit/uncertain-outcome handling |
| File boundaries | Exact-byte SHA-256, distinct identity/revision/hash, conditional I/O, uncertain saves, deletion/rename/replacement, direct-writer race limits and refresh generation checks |
| Preview boundaries | [Caches](../docs/daemon-architecture.md#preview-caches-and-live-refresh): 30-minute idle TTL, 512 MiB disposable disk, separate 1 GiB recovery budget, active/render bounds, shared references and conservative crash accounting |
| Rendering | [Resources](../docs/daemon-architecture.md#linked-documents-html-and-mermaid): workspace-relative resolution, navigation, scoped HTML, isolated Mermaid with finite input/layout/render limits and visible fallback |
| Diagrams | Topology and ownership diagrams; terminal reattachment, concurrent-save and UI recovery sequences |
| Link repair | Narrow edits in `TODO.md`, `docs/requirements.md` and `docs/comparison.md`; six references to removed anchors repaired. Broad consistency cleanup remains Phase 03 |
| Document validation | Changed-file local links and all incoming architecture anchors pass; whitespace passes. Manual requirement/decision walkthrough; no runtime tests added for prose |
| Required verification | Rerun after the dependency update: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --features trial -- -D warnings` and `cargo test --workspace --features trial` pass; 563 tests passed, 1 existing slow-client test ignored. `cargo audit` passes: no vulnerabilities, 23 allowed warnings |
| Inherited acceptance | No 011 finding or owner/platform check is closed by this documentation; no new runtime or real-machine acceptance claimed |
| Completion | Phase 01 complete, pending human review; documentation tasks and all required verification pass. No unanswered product question; no Phase 02–03 work started |
| Handoff | Review the architecture, technical defaults and dependency update; after accepting Phase 01, proceed to Phase 02 |

## Phase 02 - Normative application protocol

Goal: define an implementable, language-independent WebSocket/JSON-RPC contract
from the accepted architecture.

### Tasks
- [x] Create `docs/scryned-protocol.md`, citing primary standards and separating
  standard behavior from Scryne-specific rules.
- [x] Specify connection establishment, authentication, discovery and route
  adapters for native and browser clients; document deployment and trust boundaries.
- [x] Define schemas/field tables, IDs, versions, capabilities, JSON-RPC profile,
  binary streams, errors, deadlines, operation outcomes and resource budgets.
- [x] Specify terminal control, checkpoints, input, lifecycle and synchronization
  as state machines with explicit recovery rules.
- [x] Specify file reads/watches/saves, conflict handling and cache recovery;
  define shared service patterns for projects, Git, search, attention and previews.
- [x] Define digest bytes/algorithm, revision binding, conditional fetch and save,
  unstable-read handling and offline reconciliation. Specify preview resolution,
  resource isolation, TTLs, quotas, revalidation and draft/base protection.
  Define last-view/resource references, crash accounting and restoration; keep
  preview/edited UI state and Mermaid rendering outside daemon authority.
- [x] Walk through normal, competing-client and interrupted operations using
  concrete messages; route new product decisions through the next questions file.
- [x] Record phase evidence and unresolved items in this plan.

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

### Evidence — 2026-11-22

| Item | Evidence / status |
| --- | --- |
| Inputs | Working spec, accepted architecture, answered questions 01, 011 review findings, current protocol envelope/version/message types and file panel ownership |
| Deliverable | [scryned protocol](../docs/scryned-protocol.md): target 0.2, language-independent field tables, binary layout, state machines, limits and R5 contract index; architecture links to the reference |
| Standards | Primary WebSocket, JSON-RPC, JSON, BCP 14, SHA-256, base encoding, URI and browser standards checked; standard envelopes distinguished from application rules |
| Identity/security | Protected discovery, route/native/browser boundaries, first-message authentication, versions/capabilities, labeled token issuance, lost-secret recovery and individual/subtree revocation |
| Requests/sync | Durable operation admission and outcomes, expiring admission epochs preventing replay after dedup expiry, cancellation/deadlines, snapshot pagination and missing-history resync |
| Terminals | Five-second control lease and generation races; bounded input and uncertain delivery; portable screen/checkpoint schema, binary fixture, ordered updates and repeated interruption recovery |
| Files | Exact-byte digests, identity/revision binding, conditional ranges/saves, bounded unstable-read retries, explicit no-op saves, competing/offline edits, deletion restoration and direct-writer race limits |
| Previews | Scoped relative resolution, isolated broker reads, shared-resource TTLs, crash/reference accounting, quota/expiry behavior and protected editing/deletion recovery; Mermaid remains client-owned |
| Examples | Authentication/refusal, malformed/unknown methods, batches, sync gap, lost create, terminal takeover/checkpoint/input, hash equality, read/save races, unknown save, restore and linked resources |
| Document validation | 48 JSON-RPC objects and one complete Screen parsed; request/result shapes checked against field tables; three digests, checkpoint length and binary header verified; local links/anchors and whitespace checked; R5 and architecture walkthrough completed |
| Required verification | fmt and Clippy pass. Full workspace tests pass: 563 passed, 1 existing slow-client test ignored. Audit passes with 23 allowed warnings. Initial sandbox blocked local sockets/process operations and advisory-db locking; authorized reruns passed |
| Decisions / boundaries | No new product decision or unanswered question; wire defaults and screen representation implement accepted architecture. No executable behavior changed, conformance suite added, 011 finding closed or real-machine acceptance claimed |
| Follow-up review | Escaped 27 union pipes; all 248 table code spans render intact. Document checks and all four required Cargo checks pass again (563 tests passed, 1 ignored; 23 allowed audit warnings). Client `scryne` and daemon `scryned` settings/state have separate namespaces and overrides; discovery stays in protected daemon state across sign-out. Current runtime still shares `scryne` paths; migration remains subsequent implementation work |
| Handoff | Review wire contracts and examples; Phase 03 owns package-wide consistency, implementation-gap dispositions and the behavioral acceptance matrix |

## Phase 03 - Consistency and readiness review

Goal: leave a coherent design package and a finite acceptance contract for the
subsequent implementation cycle.

### Tasks
- [x] Reconcile affected terminology and direction in `docs/glossary.md`,
  `docs/requirements.md`, `docs/decisions.md`, `docs/design.md`, `docs/handoff.md`,
  `README.md` and `TODO.md`; distinguish target design from shipped behavior.
- [x] Remove historical context, superseded alternatives and research archives
  from project docs; keep current requirements and repair links without retaining
  obsolete anchor sections. Sequential specs and Git retain history.
- [x] Create `012-scryned-design-final-review.md` with requirements traceability,
  answered-decision references and evidence-backed implementation differences.
- [x] Account for unresolved 011 findings and owner checks without marking them
  fixed or passed; give each remaining gap a severity, status and owner.
- [x] Define behavioral acceptance scenarios for native platforms, mixed-OS
  routes, multiple clients/daemons, `scry`, a second-language client, failures and
  limits, with daemon validation preceding a major UI migration.
  Include offline editors/agents, hash reconciliation, linked previews/assets,
  navigation, TTL/quota eviction and protected draft/base recovery.
  Cover refresh/edit races, large-file back/forward reuse, shutdown/crash and
  restoration across TTL expiry, shared assets and Mermaid rendering/fallback.
  Distinguish manual Save/Discard/Cancel closure from UI exit, failed close-time
  saves, explicit save-to-preview transitions after undo or identical external
  writes, deleted-file close/restore and recovery of unsaved files.
- [x] Check document links, schema/example consistency and every R1–R6 criterion;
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
- No design or verification blocker remains. Runtime/platform gaps and 011 owner
  checks remain open in the readiness review; documentation cannot close them.

### Evidence — 2026-11-22

| Item | Evidence / status |
| --- | --- |
| Inputs | Working spec/answered questions, architecture/protocol, 011 final and Phase 08/09 reviews, relevant protocol/transport/daemon/UI/file/preview modules, current project docs and app README |
| Current docs | Reconciled README, glossary, requirements, decisions, desktop design, handoff and TODO. Removed historical design rounds, alternative/research archives and obsolete phase plans; current requirements and unresolved backlog remain. Comparison now defines evaluation criteria; app README distinguishes current runtime from target |
| Runtime distinctions | Current 0.1 framing/Unix trust, shared paths, automatic missing-session recreation and discard-on-quit remain explicitly identified; no executable/dependency file changed |
| Deliverable | [Readiness review](012-scryned-design-final-review.md): every R1–R6 requirement and R5 contract mapped, Q1–Q9 dispositions, retained/superseded guarantees, 11 target gaps and all inherited I13/T1–T15 plus Phase 08 optional debt/manual checks with severity, status and owner |
| Acceptance matrix | 46 behavioral cases plus 9 native-platform/route setups; setup, interruption, observable outcomes and responsible component. Every target case is not run; daemon/CLI and independent second-language validation precede major UI migration |
| Document verification | Local links and incoming references to changed docs pass; table code spans/whitespace pass. 48 JSON-RPC objects and one complete Screen parse; 24 valid request/event shapes, intentional invalid/unknown examples and nested result shapes checked; three digests, checkpoint length/palette and binary header verified |
| Required verification | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --features trial -- -D warnings`, `cargo test --workspace --features trial` and `cargo audit` pass. 563 tests passed, 1 existing slow-client test ignored; audit has 23 allowed warnings, no vulnerabilities. Sandbox socket/audit-lock restrictions resolved with authorized reruns |
| Boundaries | Documentation-only: no red/green runtime tests, real-machine acceptance, new conformance suite, second-language implementation or subsequent implementation spec/plan. No 011 finding or owner check closed |
| Completion | Phase 03 complete, pending human review; design sufficient to author a bounded next implementation spec. Remaining product options outside 012 stay in TODO |

## Review gate

Review the [readiness review](012-scryned-design-final-review.md), current project
docs and Phase 03 evidence. All required verification passes. For an optional
separate review, run:

`Review Phase 03 of specs/012-scryned-design-plan.md.`

After accepting the package, an optional checkpoint commit preserves it. Then
request a bounded implementation spec from the gap register and acceptance
matrix. That is a new cycle; 011 owner checks remain open.
