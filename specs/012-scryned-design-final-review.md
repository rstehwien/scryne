# Readiness review — 012 scryned design

## Recommendation and scope

The design is sufficient to author a bounded subsequent implementation spec,
pending human review. This is the Phase 03 deliverable, not approval of runtime
012 behavior or completion of 011. No executable, dependency or conformance-suite
change is delivered. No target scenario below has been run.

Reviewed inputs: the working spec, answered questions 01, architecture/protocol,
011 final and Phase 08/09 reviews, relevant runtime modules cited below, project
docs and app README. The same agent performed the document review and edits;
this is not an independent implementation or second-language validation run.

## Requirements traceability

A = [architecture](../docs/daemon-architecture.md); P =
[protocol](../docs/scryned-protocol.md). Section links locate the normative design.
“Covered” means documented, not implemented. Q references are explicit answers in
[questions 01](012-scryned-design-questions-01.md); wire defaults refine accepted
architecture without creating a new product decision.

| Requirement | Document/decision evidence | Acceptance coverage |
| --- | --- | --- |
| R1.1; workspace/project/window definitions | [A workspace model](../docs/daemon-architecture.md#workspace-model-and-clients), glossary; independent daemons and concurrent clients | A01–A02 |
| R1.2 | [A platform responsibilities](../docs/daemon-architecture.md#native-platform-responsibilities); native Windows, independent clients | Platform table, A03–A04 |
| R1.3 | [A authority](../docs/daemon-architecture.md#authority-and-service-boundaries); agents remain existing tools | A01, A15, A22 |
| R1.4 | A authority; I/O-free shared client policy versus adapter/UI effects | A02, A26–A45 |
| R2 deliverables/current documentation | Architecture, protocol, preserved questions, this review; README/glossary/requirements/decisions/design/handoff/TODO reconciled; comparison now evaluation criteria | Document checks below |
| R3.1 | [P layers](../docs/scryned-protocol.md#status-and-normative-scope), JSON-RPC profile, binary layout | A04, A08–A09, A18 |
| R3.2 | [P routes](../docs/scryned-protocol.md#routes-and-trust); Q6 | Platform table, A03–A04, A10 |
| R3.3; enrollment/access table | [A security](../docs/daemon-architecture.md#security-and-credentials), P credentials; Q5 overrides pairing, Q6 private routes | A05–A07 |
| R3.4 | [P identity](../docs/scryned-protocol.md#types-identity-and-evolution), limits; Q3 distinguishes control from credentials | A02, A05, A08, A16–A18 |
| R4.1; lifecycle table | [A lifecycle](../docs/daemon-architecture.md#lifecycle-and-persistence), terminal control; Q1–Q4 | A10, A14–A21 |
| R4.2 | [P saves](../docs/scryned-protocol.md#save-state-machine), [A reconciliation](../docs/daemon-architecture.md#hash-first-reconnect-and-concurrent-editing); Q9 | A23–A30 |
| R4.3 | [P editing recovery](../docs/scryned-protocol.md#client-editing-and-deletion-recovery); Q7 and folded editor direction | A31–A36 |
| R4.4 | P editing recovery, file observations; Q8–Q9 | A24–A30, A34–A36 |
| R4.5 | [P observations](../docs/scryned-protocol.md#observations-reads-and-watches); exact-byte hash, revision/identity and checked-read limits | A23–A25 |
| R4.6 | [P preview budgets](../docs/scryned-protocol.md#confined-read-scopes), protected recovery | A36–A41 |
| R4.7 | P scopes/resources; [A linked content](../docs/client-editing.md#linked-documents-html-and-mermaid) | A37–A38, A42–A44 |
| R4.8 | P client transition table; folded editor direction and spec file interaction table | A27–A33, A39 |
| R4.9 | [A cache lifecycle](../docs/client-editing.md#preview-caches-and-live-refresh), P cache rules | A38–A41 |
| R4.10 | P journal/dead-run accounting, shared references and navigation | A38, A40–A41 |
| R4.11 | P Mermaid families/limits/isolation; A linked content | A44–A45 |
| R4 file interaction table: Save, matching content, close actions | P client transition and save tables | A27–A33 |
| R4 file interaction table: shared views, UI exit, external changes | P client recovery/cache rules | A24, A31–A33, A39–A40 |
| R4 file interaction table: deletion/restore | [A deleted files](../docs/client-editing.md#deleted-files), P create-if-absent | A34–A36 |
| R5 identity/versions | P types/evolution | A02, A08 |
| R5 requests | [P admission/completion](../docs/scryned-protocol.md#admission-completion-and-retention) | A11–A13, A26–A30 |
| R5 synchronization | [P snapshots](../docs/scryned-protocol.md#snapshots-subscriptions-and-shared-services) | A14, A22 |
| R5 terminal lifecycle | [P lifecycle/control](../docs/scryned-protocol.md#lifecycle-and-control) | A15–A17, A20–A21 |
| R5 terminal reconstruction | [P reconstruction](../docs/scryned-protocol.md#reconstruction-and-output) | A18–A19 |
| R5 shared state | P snapshots, revision-based project/metadata/attention mutations | A02, A14, A22 |
| R5 files | P file observations/saves | A23–A36 |
| R5 preview resources | P scopes/resources/caches | A37–A45 |
| R5 streams/resources | [P binary streams](../docs/scryned-protocol.md#binary-streams-and-bounded-scheduling), [limits](../docs/scryned-protocol.md#availability-and-resource-limits) | A09, A12–A13, A18, A36, A41 |
| R5 workspace services | P service family/extension table; daemon ownership | A22, A46 |
| R5 availability | P connection/daemon state machines and native platform table | A03, A10, A20–A21 |
| R5 concrete examples | [P exchanges](../docs/scryned-protocol.md#concrete-exchanges-and-interruption-walkthroughs); success/failure/reconnect/unknown | Document example checks; A04, A08–A19, A23–A30, A34, A37–A40 |
| R6.1 | All R1–R5 rows above and decision disposition below | Covered, no unanswered design question |
| R6.2 | Platform table and behavioral matrix below | Each case has setup/action/observation/component; all not run |
| R6.3 | P field tables, standard/application layering and examples | Static checks pass; A04 remains future independent proof |
| R6.4 | Gap/debt register below, retained versus superseded decisions | No 011/manual check closed |
| R6.5 | Document consistency/link checks; readiness recommendation | Ready to author implementation spec; no code-fix phases here |
| R6.6 | `scry` and independent client validation gate below | A03–A04, A11–A30, A46 precede major UI migration |
| R6.7 | File/preview/conflict matrix | A23–A30, A36–A41 |
| R6.8 | Refresh, navigation, crash/TTL, shared assets and Mermaid cases | A38–A45 |
| R6.9 | Manual closure versus UI exit, uncertain Save and recovery failure | A27–A33, A36 |
| R6.10 | Deletion/restore and equal-byte edit-mode retention | A28, A34–A36 |

## Decision disposition and architecture assessment

| Decision | Disposition in current design |
| --- | --- |
| Q1 | Accepted: idle daemon persists; retirement may drain |
| Q2 | Accepted: manual/on-demand and optional service startup; sign-out is configured/tested, not universal |
| Q3 | Accepted with short expiry: first deliberate input acquires free control, explicit occupied takeover, no ownership after disconnect; five-second lease/generation races in P |
| Q4 | Accepted: durable exit/attention; bounded 24-hour history and unavailable marker |
| Q5 | Explicit override: local bundled `scry` and authenticated clients issue labeled tokens; protected bootstrap, individual/subtree revocation; no unresolved pairing proposal |
| Q6 | Accepted: private verified WSS and optional route adapters, no required desktop helper/public hosting |
| Q7 | Accepted: two-second local checkpoint, visible failures, no silent draft eviction |
| Q8 | Accepted: drafts stay on originating installation; Save/export for handoff |
| Q9 | Accepted: explicit undoable merge preview, overlap resolution, fresh conditional Save |
| Folded editor direction and R4 file table | Confirmed explicit Save returns to preview; undo/equal external content does not; manual Close differs from UI shutdown; deletion restores create-if-absent |

Ownership is coherent: daemon authority for durable workspace/process/files;
shared client policy for reconnect/control/edit/recovery; platform adapters for
I/O/storage/isolation; UI for presentation. Git/search extensions use common
operations, pages and streams rather than a speculative command catalog.
The protocol can be implemented without Rust enum layouts or GPUI concepts.
Resource caps count nested/temporary allocations, not just individual payloads.

Retained 011 guarantees: UI-independent sessions, one user with several clients,
workspace identity, sans-I/O client separation, explicit retirement and no replay
of uncertain input. Superseded decisions: private 0.1 byte framing/socket-only
trust; automatic control attach/reacquisition; ten-minute empty-daemon exit;
exit removal without durable history; shared client/daemon paths; desktop-owned
file/Git/project services. Superseded means target contract changed, not runtime
already replaced. Checked reads and conditional publication explicitly retain the
limits of non-cooperating writers; no cross-host or filesystem transaction is promised.

## Implementation differences and inherited debt

Status markers: `[ ]` open, `[-]` deferred to the named owner, `[x]` resolved with
evidence, `[!]` not pursued with reason. Severity High blocks affected behavior's
runtime acceptance; Medium affects resilience/coverage; Low is maintainability.
“Next daemon implementation cycle” is a work owner, not a new numbered spec or
an approved phased plan. UI/storage work has its own owner below. These
assignments carry 011's proposed work forward; none claims an implementation fix.

| ID | Severity / status | Current evidence and missing target | Owner / acceptance |
| --- | --- | --- | --- |
| G01 | High / [-] | [envelope.rs](../app/crates/scryne-protocol/src/envelope.rs), [message.rs](../app/crates/scryne-protocol/src/message.rs), [version.rs](../app/crates/scryne-protocol/src/version.rs): private framed 0.1, no WSS/JSON-RPC 0.2 contract | Next daemon protocol cycle; A04, A08–A09 |
| G02 | High / [-] | [daemon.rs](../app/crates/scryned/src/daemon.rs) `peer_uid`, [transport link](../app/crates/scryne-transport/src/link.rs): Unix peer trust/stdio, no token issuance, origin or TLS endpoint lifecycle | Next daemon security/route cycle; A03, A05–A07 |
| G03 | High / [-] | [paths.rs](../app/crates/scryne-transport/src/paths.rs) `APP_DIR`, overrides; [projects.rs](../app/src/workspace/projects.rs) `ProjectsFile`: shared scryne paths and UI projects; no separated daemon metadata store | Next daemon storage/services cycle; A01–A02, A22 |
| G04 | High / [-] | [daemon.rs](../app/crates/scryned/src/daemon.rs) `IDLE_EXIT`, `watch_idle`, `exited`: ten-minute exit and session removal; [Sessions::spawn_as](../app/src/sessions/terminal.rs) automatically recreates missing saved sessions; no target durable exit/history or explicit-only restart policy | Next daemon lifecycle cycle; A20–A21 |
| G05 | High / [-] | [session.rs](../app/crates/scryned/src/session.rs) `attach` assigns newest controller; [client](../app/crates/scryne-client/src/lib.rs) `reattach_as`: no five-second generation lease | Next daemon/client control cycle; A15–A17 |
| G06 | High / [-] | [message.rs](../app/crates/scryne-protocol/src/message.rs) requests and [UI pending requests](../app/src/sessions/daemon.rs): no durable operation journal/epoch/outcome lookup or file recovery | Next daemon operations cycle; A11–A13, A26–A30 |
| G07 | High / [-] | [terminal checkpoint](../app/crates/scryned/src/term/checkpoint.rs), [connection queues](../app/crates/scryned/src/conn.rs): escape reconstruction/queue dropping, not portable screen-v1 plus credited bounded staging | Next daemon/client stream cycle; A18–A19 |
| G08 | High / [-] | [Documents](../app/src/documents.rs) `probe_disk`, `save`, `force_save`, `write`: local path/mtime/full-read/direct-write model; no daemon file identity, hash-first reads or no-replace restoration | Next daemon file service and client editing cycle; A23–A30, A34–A35 |
| G09 | High / [-] | [Documents](../app/src/documents.rs) in-memory store; [UI layout](../app/src/workspace/layout.rs), [quit prompt](../app/src/workspace/quit.rs) explicitly discards on quit; inherited `restore.restart-dirty-doc` failure: no two-second protected recovery/edit-mode journal | Client recovery/editing cycle; A27–A36 |
| G10 | High / [-] | [Markdown preview](../app/src/panels/file/preview.rs), [browser local server](../app/src/panels/browser/local.rs), [browser native](../app/src/panels/browser/native.rs): local asset handling, no complete daemon scope/cache TTL/Mermaid isolation contract | Client preview/broker cycle with daemon file services; A37–A45 |
| G11 | Medium / [-] | [scry command entry](../app/crates/scryned/src/scry/main.rs) offers existing terminal protocol only; no second-language 0.2 conformance evidence | CLI/client implementers before major UI migration; A03–A04, A46 |
| I13 | High / [-] | 011 final review; [Unix transport imports](../app/crates/scryne-transport/src/link.rs), [PTY](../app/crates/scryned/src/pty.rs): native Windows build/runtime gap; WSL is insufficient | Native Windows daemon/desktop/CLI implementation; platform table |
| T1 | High / [-] | 011 final review; [Client::tick](../app/crates/scryne-client/src/lib.rs) sends ping without the target missing-reply/handshake deadlines | Next daemon/client availability cycle; A10; replaces former “spec 012” code owner |
| T2 | High / [-] | [Writer::drop_data](../app/crates/scryne-protocol/src/writer.rs), [Conn](../app/crates/scryned/src/conn.rs): slow-link partial-checkpoint loss | Next stream cycle; A18–A19; former 012 owner carried forward |
| T3 | Medium / [-] | [message.rs](../app/crates/scryne-protocol/src/message.rs) `Request::minor`/enum decoding; evolution lacks target unknown-field/resource resync behavior | Next protocol cycle, before compatibility claims; A08 |
| T4 | Medium / [-] | [Daemon::launch_at](../app/src/sessions/daemon.rs) calls `connect_at_launch` synchronously | Client startup cycle; A10, A21 |
| T5 | High / [-] | [daemon.rs](../app/crates/scryned/src/daemon.rs) thread/clone `expect` paths, [start.rs](../app/crates/scryned/src/start.rs): resource exhaustion/SIGTERM handling gap | Next daemon lifecycle/resource cycle; A13, A21 |
| T6 | Medium / [-] | 011 final review: missing ping/handshake timeout and short-probe idle-reset tests | Next availability cycle; A10. Idle-reset assertion is superseded by no idle exit; validate persistent idle and drain instead (A21) |
| T7 | Low / [-] | [UI daemon](../app/src/sessions/daemon.rs), [terminal](../app/src/sessions/terminal.rs), [window](../app/src/workspace/mod.rs), [Projects](../app/src/panels/projects/mod.rs): large mixed modules | Next cycle touching each module; maintain testable authority/adapters |
| T8 | High / [ ] | 011 final review and plan record no macOS daemon runs; socket/PTY/build behavior unverified | Developer/native macOS validation; platform table, A03, A19–A21 |
| T9 | High / [ ] | [011 plan](011-scryned-plan.md) Phase 04/05 unchecked R10 rows: UI kill -9 with Claude, Remote, Logout; arm64 built not run; logind/systemd-run untested | Developer on actual hosts, before 011 acceptance; platform table, A03, A20–A21 |
| T10 | High / [-] | [Session::create](../app/crates/scryned/src/session.rs) `mpsc::channel` input queue is unbounded | Next daemon resource cycle (011 proposed owner retained); A13, A17 |
| T11 | High / [-] | [Screen::begin/feed](../app/src/sessions/daemon.rs) reconstruction resets current terminal before complete checkpoint; repeated-loss gap in 011 review | Next client/stream cycle; A19; former 012 owner carried forward |
| T12 | High / [-] | [client reply handling](../app/crates/scryne-client/src/lib.rs) listing `holders` fallback and [UI launch listing](../app/src/sessions/daemon.rs): oversized listing can lose holder/discovery meaning | Next sync/client cycle; A14; pagination replaces all-sessions payload |
| T13 | High / [-] | [UI create/reply handling](../app/src/sessions/daemon.rs) lost create has no durable operation recovery | Next operations/client cycle; A11 |
| T14 | Medium / [-] | [UI Core::attached](../app/src/sessions/daemon.rs) drops held first-checkpoint input on control loss without target visible disposition | Next client control cycle; A17 |
| T15 | Medium / [-] | [Daemon::serve_stream](../app/crates/scryned/src/daemon.rs) open-count cleanup lacks panic guard, stream counter wraps; [Conn::output](../app/crates/scryned/src/conn.rs) expects registration | Next daemon resource cycle; A13, A18; no idle exit removes one symptom, not leaked state |
| D01 | Low / [-] | [011 Phase 08 optional finding](011-scryned-phase-08-review.md#optional-improvements): inherited allow attributes in UI Inbox/terminal/browser files | Next cycle touching each file; not changed in this documentation phase |
| V01 | High / [ ] | 011 Phase 09 full UI trial: 216/219; two resize-redraw cases and `restore.restart-dirty-doc` remain declared failures; 009/010 owner/native checks remain in their plans | Developer/UI acceptance owners; current suite pass does not close these |

No critical or important design decision remains unanswered. High runtime gaps
above block shipping their corresponding promises, not writing a bounded spec.
No I/C finding previously fixed by 011 is reopened or represented as newly fixed.

## Behavioral acceptance matrix

All rows are **not run** for target 0.2. A later implementation must record
actual builds, host OS/architecture, route, setup, observation and result; a
simulation does not count as native-platform proof. Fault injection should cover
both sides of admission/publication boundaries. The component column assigns
responsibility for the observable behavior, not the human who approves it.

Validate daemon methods first through `scry` plus a second-language client
(e.g. Python or TypeScript using ordinary WebSocket/JSON facilities). A headless
client-policy/storage harness can exercise recovery before the UI exists. GUI,
browser and native-renderer observations then validate those adapters. None of
this selects a new UI framework or creates an implementation phase plan.

### Platform and route coverage

Each row runs A03/A05/A10/A19–A21 where applicable and the relevant service cases.
Browser adapters additionally run A06/A32/A42–A45. All are not run.

| Setup | Operation/interruption | Expected observation | Responsible component |
| --- | --- | --- | --- |
| Native Linux desktop, x86-64 and actual arm64 host | Local `scry`/desktop startup, PTY, client exit, manual/service restart | Native binary execution, same workspace, processes independent of UI; no sign-out promise without configured evidence | Linux daemon/CLI/desktop adapters; developer |
| Native macOS Mac mini and work MacBook | Local startup/bundle, PTY polling, UI quit, launchd/sign-out | Executables installed together, no stale socket/path confusion, accurate live/lost labels and configured sign-out result | macOS adapters; developer |
| Native Windows daemon and Windows desktop/CLI | ConPTY, resize/input, UI kill/job teardown, restart, task/service sign-out | Daemon outside UI kill-on-close job; target terminal fidelity and protected ACL discovery work natively | Windows adapters; developer |
| macOS client → Linux desktop/EC2 over SSH | Verify host, forward WSS, kill SSH helper and reconnect | Helper loss does not stop remote sessions; workspace/pin checked before token; no PTY mangling | SSH adapter/daemon/client |
| Linux client → native Windows daemon and Windows client → Linux | Private WSS or verified SSH; names/case/permissions and disconnect | Same wire/unknown-outcome behavior; daemon-native paths and no client-path substitution | Cross-platform routes/files |
| Host client → Docker and Podman existing container | Explicit container/user, kill exec bridge, stop/recreate container | Bridge loss preserves sessions; container shutdown loses processes; mounted state preserves workspace identity only | Container adapter/deployment |
| Browser and phone on private Tailscale/WSS | Trusted certificate, allowed app Origin, token; desktop helper absent | Full application handshake/heartbeat possible without public hosting/desktop; network access alone insufficient | Browser/native mobile adapters/security |
| Browser using optional route helper | Verify helper and onward endpoint, interrupt helper | Same RPC/operation outcomes; no durable helper-owned sessions, no raw SSH claim for browser | Helper/client adapter |
| Linux WSL daemon; optional WSLg client | Close last wsl.exe and explicitly stop distro | Record actual distro lifecycle; never count it as native Windows proof | WSL deployment; developer |

### Identity, access, operations and terminal services

| ID / setup | Operation/interruption | Expected observations | Responsible component |
| --- | --- | --- | --- |
| A01: two daemons with equal project/path names | One client opens both, closes and reopens each route | Independent workspaces stay distinguishable; no cross-daemon calls/state merging; project membership and layout ownership remain separate | Daemon metadata; client core/UI |
| A02: two installations and two runs on one workspace | Concurrent metadata/attention changes; reconnect via another trusted route; restart daemon | Stable workspace, new incarnation/connection; stale revisions conflict, shared acknowledgments propagate; no control from reused installation ID | Daemon identity/sync; client core |
| A03: bundled local `scry` plus remote CLI on platform table | Bootstrap, issue labeled token, discover/create/list/attach/end; interrupt route; inspect outcome | Services usable without GPUI; correct workspace/authority; helper exit does not own session lifetime; CLI failures expose disposition | CLI/daemon/route adapters |
| A04: independent non-Rust client, protocol reference only | Initialize, sync, create/attach/render fixture, input, stat/read/save, error and reconnect exchanges | Correct JSON-RPC/binary association, U64 precision and screen reconstruction without Rust layouts; compare semantic output with `scry` | Independent client implementer; daemon |
| A05: safe and unsafe endpoint files on each OS | Wrong owner/modes/DACL/reparse, stale descriptor, wrong key/workspace, loopback attacker | Fail closed before secret forwarding; no trust from loopback or stale PID; valid same-user bootstrap works; separate daemon/client overrides | Bootstrap/credential/OS adapters |
| A06: browser origins and private endpoint | Allowed/disallowed/null Origin, absent native Origin, cookies/network identity without token | Only authenticated allowed-browser requests execute; native omission still needs token; secrets absent from URLs/logs/preview storage | Transport/auth; browser adapter |
| A07: tokens A, B and C, with live B connections | Lose issue response; query outcome; revoke B; bootstrap reset | No secret on list/get; revoke lost token before explicit reissue; revoking B closes only B's connections and leaves A and C valid; drafts survive | Credential journal/client store |
| A08: ready and unauthenticated clients | Unsupported version/capability/method/field/enum, malformed JSON, duplicate keys/IDs, batches/notifications | Documented error/close rules; notifications have no side effects/replies; no partial oversized dispatch; unknown required resource data forces resync | Protocol parser/version/client core |
| A09: stream download/upload with reserved credit | Fragment WebSocket messages, wrong offset/direction/flags, duplicate credit, final/hash mismatch | One binary message is one envelope; contiguous offsets; no over-credit sends; provisional bytes never publish on mismatch | Stream engines |
| A10: live session, idle/open sockets and helper | Withhold initialization/pong, black-hole transport, sleep/wake, fail helper | 10 s route/5 s initialize bounds; ping every ≤10 s, missing reply ≤10 s, daemon closes at 30 s; leases expire separately; wake resync; bounded jittered reconnect | Availability/route/client clock |
| A11: `terminal.create`, `credential.issue` or save with durable local operation ID | Drop reply before/after side effect; restart daemon; resend same args within retention, changed args, and a pending operation older than `operationRetentionMs` | Client looks up before any resend; a retained record deduplicates to one effect; changed args return `operationMismatch`; uncertain journal boundary reports unknown; the client never replays an operation whose record may have expired and reconciles actual state instead | Operation journal (daemon); pending-operation records (client core) |
| A12: long operation and full journal/recovery store | Deadline/cancel before admission, during work and after publication; ack blobs then repeat lookup | Accurate none/partial/committed/unknown; cancel not rollback; records ≥24 h, blob ack not dedup eviction; full store refuses before effects | Daemon operations/storage |
| A13: hostile/slow clients, stalled PTY and exhausted OS resources | Hit every advertised queue/session/request/thread/fd/staging/JSON bound; panic a worker | Bounded aggregate memory/storage; explicit limit/io, healthy clients progress; no daemon panic/unbounded input or leaked connection accounting | Daemon admission/platform adapters |
| A14: many rows exceeding one page, concurrent updates | Snapshot pages while updates queue; stale cursor, dropped events, history overflow, failed listing | Atomic complete snapshot then contiguous events; visible stale state/resync; no missing rows, duplicate sessions or inferred free controller from listing failure | Sync journal/client core |
| A15: free terminal, two ready clients | Concurrent deliberate input, passive attach/resize/reconnect | One atomic winner; passive actions do not acquire; occupied input conflicts; explicit Take control with fresh generation required | Terminal daemon/client control |
| A16: held terminal with five-second expiry | Input at deadline, stale resize/release, takeover, last attach/client disconnect, duplicate operation | Expire/increment generation before request check; stale work conflicts; input extends lease, resize/ping/replay does not; disconnect frees | Terminal lease authority |
| A17: first checkpoint pending and bounded queued input | Type beyond 4 KiB client bound, takeover before admission, short PTY write, lose input reply | Visible unsent overflow/control loss; no silent held-input loss; partial delivered count exposed; uncertain bytes never resent; admitted bytes may finish after takeover | Client core/daemon input queue |
| A18: output flood plus stalled viewer | Withhold credit >30 s, block control >10 s; queue checkpoint copies; approach stream-number exhaustion | Cancel stalled stream/close slow client as specified; bounded global memory, fair control/input; fresh checkpoint on gap; close before ID reuse | Stream scheduler/terminal daemon |
| A19: shell, vim, less, Claude/Codex and screen fixture | Attach, resize, alternate screen, Unicode/palette/modes; disconnect twice mid-checkpoint; malformed update/digest | Complete old screen stays visibly stale, input disabled; atomic verified replacement then contiguous updates; unsupported graphics/OSC visible and never execute | Canonical terminal/client renderer |
| A20: sessions with successful/failed exits and attention | Disconnect before exit; reconnect before/after 24 h or 1 GiB eviction; acknowledge/remove | Exit/status/attention discoverable; oldest output evicted with unavailable marker; acknowledgment/removal intentional; no fabricated running process | Daemon persistence/CLI/UI |
| A21: empty daemon and active work | Idle >10 min, UI kill -9, daemon crash/SIGTERM, sign-out, reboot, explicit stop and upgrade/retire; race new work with stop confirmation | Empty daemon persists; UI kill preserves processes; crash/reboot marks lost without auto-respawn; stale stop revision refuses; drain rejects new work; replacement locks only after old exit; sign-out result matches tested deployment | Daemon lifecycle/platform; developer |
| A22: two clients, projects/shared attention and service jobs | Competing metadata/ack revisions, agent filesystem changes, client-free monitoring | Shared state has one authority; stale mutation preserves new observation; no UI needed for monitoring; layout/draft/undo remain client-local | Daemon services/client presentation |

### Files, recovery and previews

| ID / setup | Operation/interruption | Expected observations | Responsible component |
| --- | --- | --- | --- |
| A23: same file bytes with BOM/CRLF/no final newline and alternate encodings | Stat with base digest; equal/mismatched hash; evicted bytes; native casing/raw names | SHA-256 exactly stored bytes; matching retained content avoids download/diff; missing bytes fetch; equality never proves file identity; exact revision binds reads | File service/client cache |
| A24: two clients plus external agent, one client offline with draft | Other client saves, agent edits; reconnect; nonoverlap and overlap merges; edit during merge preview | Compare base hash first; conditional remote fetch; preserve draft/base; explicit undoable Apply merge; stale preview rejected, overlaps resolved; Save still explicit and conditional | Client core/merge UI/file service |
| A25: file changes during hash/range reads or watch registration | Write between chunks, overflow watcher, permission failure, rename/replacement with equal bytes | ≤2 observation attempts/deadline; unstable/conflict invalidates partial assembly; watches are hints; permission/offline not deletion; no identity reassignment from matching hash | File observation/watch/platform adapter |
| A26: saved base, uploaded intended bytes and concurrent writer | Mutate before final check, during publication and immediately after confirmed success; unsupported filesystem | Detected precheck conflict has no effect; safe atomic publication or unsupported; detected interference unknown/partial; checked race limitation disclosed; later write does not undo recorded success | File save/journal |
| A27: current edited generation | Explicit Save succeeds/fails; type newer edits while response pending | Confirmed current generation returns preview and releases ordinary recovery; newer edits retain edit mode/base association; failure stays edited, no close | Client core/storage/UI |
| A28: edit then undo, or agent writes identical draft bytes | Reconnect/hash match; explicit no-op Save | Edit mode and recovery retained before Save; no-op checks identity/revision and exact bytes; only confirmed Save completes transition | Client core/file save |
| A29: saved bytes match after lost save response | Query succeeded, failed, partial, unknown and expired/null outcome across restart | Hash never proves past success; use operation evidence; unknown retains recovery/reconciles; no blind retry/new ID; new explicit action after resolution | Operation client/journal |
| A30: full disk, permission/sharing failure, cancellation | Save/restore fails at each stage, including after publication | No truncation/fallback path; disposition reflects possible effects; protected draft/submitted/base and daemon recovery remain; capacity reserved before effects | Save/storage/platform adapters |
| A31: edited file manual close, with/without net differences | Save, Discard and Cancel; lose close-time Save response; shared second view; edits during save | Only confirmed current Save closes; failure/unknown/newer edits stay open; Discard explicit and never caches draft as saved; Cancel preserves; other view's recovery survives | Client document/close UI |
| A32: continuous typing and unsaved scratch/new file | Orderly UI exit and hard crash just before/after checkpoint; browser storage denied/suspended | Last successful ≤2 s checkpoint recovers draft/base/mode/pending state, including zero-diff edits; no authoritative save; scratch keeps local identity until explicit create; browser limitations visible/export offered | Client recovery/OS/browser storage |
| A33: UI A with dirty local draft, device B on same workspace | Switch devices without save, then save/export explicitly | B sees authoritative saved file only; A's draft recovers locally; explicit handoff gives B saved/exported bytes; simultaneous views on A share one document | Client installation/document model |
| A34: preview and edited file deleted externally | Keep open, close, UI crash, Save and restore | Complete restoration bytes protected across UI shutdown; preview Close releases explicitly; edited close uses Save/Discard/Cancel; restore create-if-absent gives new identity and preview only for current generation | Client deletion recovery/file create |
| A35: deleted file recreated by agent or changed into symlink/reparse target | Restore while recreation races, with equal or different bytes | Atomic no-replace conflicts, never overwrites; recovery retained; missing complete bytes disables restoration with explanation | File/platform/client recovery |
| A36: recovery at 1 GiB quota or failing write/device full | Type continuously, delete open file, transition preview→edit, crash after failed checkpoint | Visible impaired recovery, last committed snapshot/current memory preserved; no draft/base/deletion eviction; Save/export/free-space offered; incomplete restoration explained | Client storage/admission/UI |
| A37: Markdown source with linked doc/image/fragment | Navigate relative link, percent escapes, renamed source, external link, escaping symlink/reparse | Resolve daemon source coordinates, not cache paths; scope checked on every read; correct fragment/history; outside/invalid denied, external navigation explicit | Scope service/broker/navigation |
| A38: large in-limit file and linked assets in history | Back/forward before and after 30 min idle; changed/equal hash; quota-evicted bytes; offline | Reuse retained equal bytes after validation; fetch changed/missing; history locations survive expiry; offline labeled unvalidated/unavailable and missing assets show placeholders | Client cache/navigation |
| A39: preview refresh or Mermaid job in flight | Edit, undo to equal bytes, navigate or receive newer remote version before completion | Captured mode/generation/revision checks prevent late replacement; draft/base protected first; only current preview refresh publishes | Client generation/render policy |
| A40: two views and two live runs share image; saved layout | Close one then last reference; orderly quit/crash; restore before/after TTL; suspend >10 s; corrupt/rollback timestamps | Last reference starts TTL, remaining live view holds resource; journal heartbeat ≤2 s, dead run release uses last heartbeat; restored tab does not pin while absent; conservative expiry never deletes recovery | Cache reference journal/clock |
| A41: many active/idle previews, decoded images and ranged media | Exceed each disk/encoded/decoded/image/fetch/document/history bound | Idle LRU eviction/bypass, load-limit/range/source/export fallback; no unbounded active pinning or hidden HTTP cache; drafts/bases survive; navigation capped separately | Client cache/broker/renderer |
| A42: hostile Markdown HTML and standalone HTML | Scripts/callbacks, forms/popups, external loads, file URLs, command URLs, service workers and credential/storage probes | Passive Markdown; sandboxed standalone scripts only where isolation exists; scoped reads only, no secrets/bridge/network escape; explicit external links | Renderer/broker/platform |
| A43: standalone script loop or platform lacking termination isolation | Stall renderer/watchdog | Terminate after five seconds without watchdog response and show retry/source; unsupported platform uses disclosed passive HTML | Renderer supervisor/platform |
| A44: Mermaid supported families and source updates | Render flowchart/sequence/class/state/ER/Gantt/pie; edit while rendering | Correct current-generation diagram, editable source; strict security, no callbacks/HTML labels/includes/remote loads or weakened directives | Client Mermaid renderer |
| A45: invalid/unsupported/oversized Mermaid | Exceed 64 KiB, 500 nodes/1000 edges, 2 s or 4 MiB output; request >2 workers | Visible error/source fallback; no runaway allocation; output charged to render budget; stale job cancellation | Mermaid worker/admission |
| A46: core Git and search through `scry` and an independent client | Git discovery, status, diff, log and worktrees; name search; text search job with cancel, disconnect and large output | Documented schemas only; common bounded page/stream/operation semantics; no Rust-only methods; cancelled and partial jobs visible; mutating extensions such as `git.write-v1` are accepted with their own spec | Daemon service/CLI/client implementers |

## Documentation findings and validation

| Finding | Severity / status | Resolution / evidence |
| --- | --- | --- |
| C01: workspace/window, quit, Windows and transport contradictions | High / [x] | Glossary/requirements/decisions/design/README/TODO now use daemon workspace, persistent processes, native platform equality and target 0.2; runtime limits are in handoff |
| C02: historical alternatives/research posing as current plan | Medium / [x] | Design becomes current interaction contract; decisions contains current choices; comparison becomes product-fit criteria; TODO contains unfinished work; sequential specs/Git retain history |
| C03: stale status/ownership and missing acceptance contract | High / [x] | Handoff and this review distinguish shipped behavior, inherited checks, target gaps, owners and not-run matrix |
| C04: links/example/schema consistency | Medium / [x] | Local/incoming links, Markdown table code spans and whitespace pass; 48 JSON-RPC objects plus Screen parsed, request/event and nested result shapes checked, three digests and binary fixture verified |

Required Cargo verification on Linux: fmt and Clippy pass; full workspace tests
pass (563 passed, 1 existing slow-client test ignored); audit passes with 23
allowed warnings and no vulnerabilities. Initial sandbox test/socket and audit
lock restrictions were resolved by authorized reruns. These checks verify the
unchanged runtime; no new GUI trial, native-platform or 0.2 conformance result
is claimed. Document checks above and the plan record validation; no unresolved document
link or schema/example inconsistency was found in this pass.

## Human review gate

Review the updated current docs, gap dispositions and acceptance coverage.
No runtime fixes or subsequent implementation plan were added. If accepted,
a checkpoint commit can preserve the reviewed design package before a new cycle.
For an optional separate review, run:

`Review Phase 03 of specs/012-scryned-design-plan.md.`

After accepting the design, request a bounded subsequent implementation spec
using this review's gap register and CLI-first acceptance contract. Spec 011
remains unaccepted until its owner checks are recorded.
