# 013 scryned design and plan review

Reviewed 2026-11-25 at `34d1109`. Status: revisions recommended; 013 remains
not started. This is a design review, not implementation acceptance.

## Assessment

The architecture can achieve a per-user ADE daemon with simultaneous desktop,
CLI, browser and phone clients. Keep its main boundaries. The daemon owns
processes, the terminal emulator, workspace metadata, attention, Git observation
and filesystem access. Clients own presentation and local editing state. The
I/O-free client core and host adapters are appropriate for native and WebAssembly
consumers. Independent daemons, durable workspace identity, revision checks,
bounded streams and explicit unknown outcomes fit device switching well.

The current package is not yet a sufficiently consistent implementation contract.
Input acknowledgment has a concrete accounting defect; file aliases and light
client persistence need precise contracts; the plan tests platform assumptions
too late and omits some daemon acceptance coverage. These are bounded corrections,
not reasons to replace WebSocket/JSON-RPC or move services back into clients.

012 and the recent commits primarily changed documentation. The executable
remains 011's Unix-oriented protocol 0.1. Neither the existing tests nor the HTML
playground demonstrate 0.2 portability or conformance.

## Must fix before implementing the affected slice

### F1 — High: input credit is not a delivery acknowledgment

- [-] Deferred to Q5 in [questions 06](013-scryned-questions-06.md); contract in plan Phase 02, fixtures in Phase 07. Evidence:
  [protocol](../docs/scryned-protocol.md), lines 458–466, 733–768 and 1217–1252;
  [playground](../docs/scryned-design.html), lines 1365–1399.

`through` is the exclusive offset a sender may send up to. The example grants
65536 initially, before any delivery, then 65537 after delivering one byte.
Lines 739–742 nevertheless call that value the exact delivered prefix. A client
using that rule can classify unacknowledged input as delivered.

Subtracting the initial window fixes only the no-refusal case. Suppose B's byte
at offset 0 is refused because A holds control. B then takes control and sends a
byte at offset 1. Successful bytes no longer form a contiguous delivery prefix.
If refused bytes never replenish credit, repeated refusals eventually exhaust
B's window permanently. If they do replenish credit, credit cannot prove PTY
delivery. The playground increments its input offset on refusal but its
`delivered` counter only on success, reproducing the distinction.

Recommendation: separate receive-window credit from input outcome reporting.
Define acknowledgments of delivered/refused ranges, including short writes,
coalescing, ordering and disconnect uncertainty. Credit returns when input is
consumed or rejected. This needs no request round trip before sending a key.
Add fixtures for refusal → takeover → new input, more than a window of refused
bytes, partial PTY writes, and loss between delivery and acknowledgment.

### F2 — High: save serialization and symlink behavior need native target semantics

- [-] Deferred to Q6 in questions 06; contract in plan Phase 02, tests in Phase 10. Evidence:
  [protocol](../docs/scryned-protocol.md), lines 80–103, 576, 916–918 and 932–948;
  [architecture](../docs/daemon-architecture.md), lines 457–469.

Files are identified and daemon writers serialized by workspace location.
Nested registered roots can address one native path through different
`rootId`/segment pairs. The contract requires canonical locations but does not
define a unique mapping or a common serialization key across these aliases.
Two daemon saves through different aliases could both pass their revision check
before replacing the same target. This is avoidable interference between the
daemon's own writers, distinct from the documented external-writer race.

There is also a read/write ambiguity: a final symlink reads its target's bytes,
but replace publishes at the requested location. An implementation could replace
the link itself with a regular file rather than update its target.

Recommendation: define canonical native destination locking across nested roots
and case aliases. Specify whether replace follows a final link or refuses it;
do not silently replace a link after editing its target. Keep root confinement
checks at opened handles. Test two roots addressing one file, case aliases,
symlink/reparse targets and retargeting during save on each OS.

### F3 — Medium: the light save contract disagrees about durable storage

- [-] Deferred to Q7 in questions 06; spec R2.1 on fold, contract in Phase 02, client in Phase 10. Evidence:
  [spec](013-scryned-spec.md), R2.1;
  [protocol](../docs/scryned-protocol.md), lines 49–53, 371–372 and 942;
  [architecture](../docs/daemon-architecture.md), lines 471–477.

The light profile says it needs no recovery store and unsaved text may be lost
when it stops. The save state machine requires durable local operation identity,
base and submitted bytes before transmission. R2 also requires durable pending
operations. An independent phone/browser implementation cannot determine which
requirement applies when persistent storage is absent or refused.

Recommendation: distinguish ongoing editor recovery from a small pending-save
journal. Light clients need no autosaved draft/merge/cache system, but explicitly
submitted mutations retain their ID and necessary submitted bytes through an
adapter until reconciled. State the behavior when that storage is unavailable.
Test a killed client after submission and storage failure before transmission.

### F4 — High: phase acceptance depends on services scheduled later

- [x] Fixed in the plan revision: operations land with credentials (Phase 05), roots/projects/profiles before terminals (Phases 06, 07), each phase enforces its own limits, synthetic sync rows do not count as later evidence. Evidence:
  [plan](013-scryned-plan.md), Phases 03–06;
  [protocol](../docs/scryned-protocol.md), lines 269–278 and 538–539.

Phase 03 promises credential mutations and A07's lost-issuance reconciliation,
but durable operations arrive in Phase 04. Phase 04 promises A02's concurrent
metadata/attention behavior and A11's create/save uncertainty while explicitly
excluding services. Phase 05 launches from roots/profiles and requires initial
project/root/session/attention synchronization, while those services arrive in
Phase 06. Literal completion would require implementing future work early or
weakening the stated evidence.

Recommendation: introduce the minimal durable operation mechanism before
credential mutations; provide basic roots/projects/profiles before terminal
creation; split acceptance rows into cases introduced by each slice. A framework
test with synthetic rows is useful but must not count as the later service's
end-to-end test. Enforce resource budgets when each allocator/service is added;
Phase 10 should stress and integrate them rather than retrofit all limits.

### F5 — High: portability is treated as a late port

- [-] Deferred to Q2 in questions 06; adapters in plan Phase 04, native smoke gate in Phase 08, container independence in Phase 12. Evidence:
  [plan](013-scryned-plan.md), Phases 03–10 and 11;
  [PTY implementation](../app/crates/scryned/src/pty.rs), lines 7–55;
  [daemon manifest](../app/crates/scryned/Cargo.toml).

The spec gives all three operating systems equal standing, but the plan completes
eight service slices on Linux before implementing Windows adapters. Existing PTY
code exposes Unix file descriptors, `pre_exec`, `setsid` and `poll`; preserving it
without first establishing the adapter boundary risks carrying those assumptions
into new services and tests. Windows ConPTY uses different process setup and
synchronous channels with explicit deadlock concerns. This affects scheduling and
shutdown, not just platform-specific imports.
[Microsoft ConPTY documentation](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session).

Recommendation: establish process/PTY, protected storage, filesystem and launcher
interfaces in the first runnable slice. Run a native Windows and macOS
connect → launch → input → resize → client exit → reattach → end smoke test
before building the remaining services. Extend the platform matrix per slice;
retain Phase 11 for comprehensive acceptance. Test a container daemon launched
independently of its exec bridge and persistence with mounted state. Missing
native runners should remain an explicit evidence gap, not a portability pass.

### F6 — High: the plan does not prove the browser or shared WASM client path

- [-] Deferred to Q9 in questions 06; WASM Node host in plan Phase 15, certificate deployment in Phase 12; real browser and phone to the client spec. Evidence:
  [spec](013-scryned-spec.md), R2.3–4 and R5.2;
  [plan](013-scryned-plan.md), Phases 02, 03, 09 and 12;
  [protocol](../docs/scryned-protocol.md), lines 174–211 and 245–258.

A WASM build proves target compatibility, not a usable JavaScript interface,
effect/storage adapter or packaged module. An independent Node client is valuable
wire validation, but does not exercise that Rust core or actual browser behavior.
The existing [WASM test](../app/crates/scryne-client/tests/wasm.rs) is a build test.

The browser route requires a trusted certificate, whereas the daemon's concrete
listener setup generates a self-signed one. The documents mention local trust and
Tailscale, but the plan supplies no tested certificate provisioning/configuration
and renewal path. The standard browser API supplies neither arbitrary TLS pins
nor native route control.
[WebSockets API](https://websockets.spec.whatwg.org/#the-websocket-interface).

Recommendation: retain independent TypeScript conformance and add a separate
minimal JavaScript host of the actual Rust WASM core. Exercise a real browser
with a trusted private WSS endpoint, allowed Origin, two simultaneous clients,
binary screens/input, save conflict, disconnect and storage rejection. Specify
one supported certificate deployment end to end. If using a terminating proxy,
include its onward verification: Tailscale Serve's documented self-signed backend
example uses `https+insecure`, which conflicts with this design's no-disabled-
verification rule unless the deployment uses another supported trust arrangement.
[Tailscale Serve documentation](https://tailscale.com/docs/reference/tailscale-cli/serve).

Browser/phone suspension must be an expected disconnect followed by fresh sync,
not a promise of uninterrupted background heartbeats. Browsers may suspend or
discard pages; the 30-second timeout is safe but cannot provide background phone
notifications. Define the initial phone experience as foreground monitoring and
interaction; background push is separate future scope if desired.
[Page Lifecycle documentation](https://developer.chrome.com/docs/web-platform/page-lifecycle-api).

### F7 — High: inherited acceptance rows no longer match the contract or scope

- [-] Plan acceptance map scopes each row by phase and by automated or developer-run cells; A11 and A46 rewrites in plan Phase 02; platform table in the Phase 15 gate. Evidence:
  [plan](013-scryned-plan.md), lines 5–8 and Phase 07;
  [012 matrix](012-scryned-design-final-review.md#behavioral-acceptance-matrix),
  A11, A24, A28, A34, A37 and A46.

The plan assigns all A36–A45 to 014, although A37 tests daemon scope resolution
and symlink/reparse confinement, expressly implemented in Phase 07. Other mixed
rows contain daemon conditional-save/create behavior alongside deferred UI work.
R5 requires those daemon portions, so excluding whole rows leaves a coverage hole.

A11 still specifies an expired admission epoch and says an expired unknown
operation never re-executes. The current protocol explicitly has no epoch and
admits an expired ID as new work; clients prevent replay. A46 still expects a
mutating extension job although 013 excludes `git.write-v1`. Passing the matrix
literally would test different semantics or introduce excluded scope.

Recommendation: give each applicable subcase a component, phase, platform and
pass criterion. Include daemon scope tests in 013 and defer only renderer work.
Rewrite A11 around client no-replay and retained-record deduplication. Separate
core Git/search checks from future write-extension acceptance. Keep the platform
table, not just numbered rows, in the completion gate.

## Should fix while revising the contract

### F8 — Medium: ranged reads repeat whole-file hashing

- [-] Deferred to Q8 in questions 06; contract in plan Phase 02, measurement in Phase 10. Evidence:
  [protocol](../docs/scryned-protocol.md), lines 896–910 and limits table.

Each range validates a whole-file revision using a fresh observation, and cached
observations are explicitly insufficient. Reading an allowed 1 GiB file in 4 MiB
chunks therefore implies 256 whole-file observations: roughly 256 GiB of logical
read/hash work, in addition to stat. That is a poor foundation for download and
later ranged media reads, even if the OS cache reduces physical disk I/O.

Recommendation: specify a bounded read handle over one staged observed version,
or another explicit consistency strategy that avoids whole-file work per range.
Do not claim a coherent filesystem snapshot unless one exists. Benchmark total
bytes hashed, latency and memory at the configured maximum and while agents
modify the file. The 16 MiB save limit is an intentional current boundary; larger
downloads do not imply larger uploads/saves.

### F9 — Medium: remaining schema and boundedness details need closure

- [-] Plan Phase 02 (all six corrections), fixtures in Phase 03. Evidence:
  [protocol](../docs/scryned-protocol.md), lines 317–327, 414, 564, 568–570,
  579–584, 636 and 1079;
  [plan](013-scryned-plan.md), line 103.

Concrete corrections before generating Rust types and independent fixtures:

| Gap | Required correction |
| --- | --- |
| Session row says `projectId: Id`, but orphan/create/move permit null | Make the row nullable and exercise orphaned sessions in sync fixtures |
| Plan says `operation.acknowledge`; wire says `operation.ack` | Use one method name throughout |
| `WatchRule` refers to today's desktop entries; status/until semantics are not self-contained | Define enums, bounds, regex dialect and matching/reset behavior in the contract |
| Focus is per attachment; attention suppression is per session | Define aggregation across clients and cleanup on disconnect, with a two-client test |
| Lifetime request-ID uniqueness needs retained history | Bound that history or define an explicit connection rollover; account its memory |
| Credit/finish/focus/ping bypass the request rate limit | Bound total control-message work; repeated duplicate credit can consume CPU without increasing any window |

These need concrete tests alongside happy-path JSON fixtures. The protocol should
be implementable without consulting removed GPUI code.

## Scope and design choices to retain

Full-authority, independently revocable tokens match the accepted single-developer
model. A light client is a smaller feature set, not a security role. No reason
was found to reintroduce token lineage, multiple protocol dialects, a separate
agent orchestration framework or client-owned authoritative workspace state.

Simultaneous viewing plus one input controller is appropriate; it is not shared
terminal co-typing. Multiple daemons remain independent, not a replicated
workspace. Client exit preserves sessions; daemon crash, host reboot, container
shutdown and daemon replacement do not promise live PTY continuity. These limits
are explicitly documented and reasonable for this scope.

The architecture enables desktop and CLI clients on all three OSes and light
browser/phone clients. 013 itself delivers the daemon/core/CLI foundation, not
the finished desktop, browser or phone applications. Native platform evidence
and minimal browser/WASM integration should precede those larger UI investments.

## Spec and plan hygiene

Spec prose: 473 whitespace-delimited words after stripping tables, fenced blocks,
Markdown markers and link destinations; longest numbered requirement: 43 words;
four links; no bold prose. It is below the 1,000-word budget and 1,500 ceiling,
with no material history/process-state violation.

Using the same counting convention, phase prose counts are
133 / 109 / 141 / 77 / 110 / 80 / 84 / 45 / 70 / 42 / 67 / 67.
All are below budget. The plan's published counts use a different convention or
are stale. Several phases omit explicit out-of-scope/risk sections. Budget is not
the obstacle; dependencies and acceptance traceability are. Move the opening
repository inventory into brief notes on the phases that need it when revising.

## Validation and repository context

Read: 013 spec/plan and questions 01–05; 012 architecture, protocol, client editing
references, second opinion and acceptance/debt review; HTML design/playground;
011 debt and relevant PTY, terminal model, transport/client/WASM-test/manifests;
recent commit history, AGENTS.md and workspace configuration. Reviewed the design
changes in `7a9cf6b` and `34d1109` against the earlier 012 design commits.

| Check on current Linux tree | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo clippy --workspace --all-targets --features trial -- -D warnings` | Pass |
| `cargo test --workspace --features trial` | Pass: 563 tests, 1 existing ignored test |
| `cargo audit` | Fail: `cookie 0.18.2`, RUSTSEC-2026-0594; 23 allowed warnings |
| 0.2 conformance, native Windows/macOS, browser/mobile | Not run; target implementation does not exist |

Initial sandbox tests could not create sockets; the authorized unrestricted
rerun passed. Audit needed access to its database lock, then completed and found
the advisory. Its suggested patched version is `cookie >=0.18.3`. No
`app/.cargo/audit.toml` exception exists. These results supersede the earlier
review's green audit statement for the current date; they do not establish
exploitability in Scryne.

- [-] V1 — Required verification blocker. Owner: plan Phase 01; `cookie` arrives only through `lb-wry` (GPUI), so removing GPUI clears it.
  Resolve RUSTSEC-2026-0594 by updating/removing the dependency or recording a
  justified exception as AGENTS.md permits. This review changes no dependencies
  and does not declare a code change or implementation phase complete.

Only this review artifact is added. The spec, plan, normative documents and code
remain unchanged, preserving their existing decisions for the revision pass.

## Recommended next action

Revise the affected contracts and phase order before implementation. These
findings primarily require technical corrections, not another broad product
questionnaire. Bring a specific unresolved product choice back only if resolving
one would change an accepted decision, especially the light client's save
persistence promise.

Suggested next prompt:

> Revise specs/013-scryned-spec.md, specs/013-scryned-plan.md and the referenced
> design documents to address specs/013-scryned-design-review.md. Preserve the
> accepted product decisions, reconcile the acceptance matrix, and do not begin
> implementation.
