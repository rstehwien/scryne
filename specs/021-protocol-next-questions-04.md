# 021-protocol-next questions 04

Raised while planning. Implementation goes ahead with each recommendation as
a draft. None is folded into the spec until you answer.

## A mismatch with a daemon of another shape

Checked: `specs/021-protocol-next-spec.md` Exact version 2 (line 31: a
mismatch fails with `-32002 incompatible` and both protocol versions);
`app/crates/scryned/src/server/dispatch.rs` line 63 (`connection.initialize`
is decoded strictly, unknown fields refused, before the version is
compared); `scryne-protocol` `InitializeParams` (0.2 requires `versions`,
`requiredCapabilities` and `optionalCapabilities`) and `Descriptor`
(`versions`); `scryne-client` `connection.rs` (`Lost::Refused`).

1. What does a 0.3 client see from a daemon whose `connection.initialize`
   has another shape, a 0.2 daemon today or a later one tomorrow?

   A 0.2 daemon refuses a 0.3 initialize as `-32602` (a missing `versions`)
   before it compares anything, and a 0.3 client cannot read a 0.2
   descriptor's `versions`. Neither gives both versions.

   **Recommendation:** from 0.3 on, the daemon reads `version` out of the
   initialize params first and answers a mismatch with `-32002` and
   `clientVersion` and `serverVersion` before decoding the rest strictly,
   and the descriptor's `version` is read before its other fields; that
   keeps every later mismatch reportable. For the older shape only, a 0.3
   client treats a descriptor with `versions` and a `-32602` to initialize
   as protocol 0.2 and says so with the same update instruction. If
   wrong: a 0.2 daemon shows as a refused initialize with no versions, and
   a future shape change could do the same to 0.3.

   **Draft in use:** Phase 01.

   > Decision: accept recommendation

## Limits on reload

Checked: `specs/021-protocol-next-spec.md` Settings file 4 (line 49:
listeners and allowed origins wait for the next start);
`docs/scryned-protocol-next.md` line 100 (a reload applies limits too);
`app/crates/scryned/src/server/mod.rs` lines 193–210 (`limits` is copied
into `Files`, `Hub`, `Memory`, `Git` and the checkpoint budget at start);
`dispatch.rs` (`connection.initialize` gives each client the limits once,
and no event updates them).

2. Does a changed `limits` table apply on reload?

   **Recommendation:** no; `limits` waits for the next start like
   `listeners` and `allowedOrigins`, and `daemon.settings` names it in
   `pendingRestart`. Every holder took its own copy at start, a lowered
   limit below current use has no rule, and connected clients keep the
   limits initialize gave them. If wrong: every holder takes a shared,
   swappable limit, lowered limits need a rule for what is already over,
   and clients need an event or a reconnect to learn the new limits.

   **Draft in use:** Phase 03.

   > Decision: accept recommendation

## The shape of `host.listFolders`

Checked: `specs/021-protocol-next-spec.md` Folder completion 1 (line 158)
and Acceptance 1 (line 177: paging, refusal of a file path);
`docs/scryned-protocol-next.md` (no `host.listFolders` text);
`docs/scryned-protocol.md` `file.list` (Page fields, `total`) and
`root.add` (`nativePath`, a leading `~` is the daemon user's home);
`scryned` `names::home_expanded`.

3. What are `host.listFolders`'s parameters and result?

   **Recommendation:** `host.listFolders` (V), a query: `nativePath:
   string` (at most 32768 bytes; absolute, or `~`-led as `root.add` takes
   it) plus Page fields. Result: a Page of `{name: Name, hidden: boolean}`
   in name order with `total`, only folders the daemon user can read, and
   a link to a folder counted as a folder. A path that is a file, or
   missing, returns `notFound` with `reason: "notAFolder"` or
   `"missing"`; an unreadable folder returns `permissionDenied`. It
   registers no root and lists no file. If wrong: name the fields to
   change; the client completes by name only and needs nothing else.

   **Draft in use:** Phase 08.

   > Decision: accept recommendation

## A leftover settings.jsonc

Checked: `specs/021-protocol-next-spec.md` (does not mention
`settings.jsonc`); `scryned/src/settings.rs` after Phase 02. A daemon on a
machine that still has `settings.jsonc` and no `settings.toml` starts with
the defaults and says nothing, so custom profiles disappear without a
word.

4. What does a daemon do when it finds `settings.jsonc` and no
   `settings.toml`?

   **Recommendation:** start with the defaults and set the settings
   `error` to "settings.jsonc is no longer read; move its settings to
   settings.toml" at line 1, column 1. The workspace's band then shows it,
   as it shows any settings error. Nothing is converted automatically.
   If wrong: the daemon converts the file once into `settings.toml` and
   renames the old one.

   **Draft in use:** Phase 04.

   > Decision: accept recommendation

## A project row's counts

Checked: `specs/018-navigator-spec.md` line 21 (a project row's badges:
"attention count with the top attention glyph"); the 021 plan, Phase 12
(a project row's `?` count includes only sessions that need input; atlas
read `? 2` with one agent needing input and one done);
`scry` `tui/navigator.rs` `badges` and `tui/summary.rs` `Summary` (input,
error and unread completions are counted apart already).

5. What does a project row show when its sessions need different things?

   **Recommendation:** one badge per need, each counting only its own
   sessions, the most pressing first: `? 1 ✗ 1 ● 1`, then `± N` and `◌`.
   A read completion counts for none, as before. One need alone reads as
   the mockup draws it (`? 1`, `● 1`). If wrong: only the top need's
   badge is shown, counting its own sessions alone (`? 1`), and the rest
   wait until it is answered.

   **Draft in use:** Phase 12.

   > Decision: accept recommendation

## A lost session's attention

Checked: `docs/scryned-protocol.md` Attention (rows persist across a
restart with their read and dismissed state; statuses include `unknown`);
`scryned` `workspace.rs` `Workspace::open` and `restarted` (a session the
last daemon ran is `lost`; its stored attention row was kept as it was,
so an agent that had asked a question still read `needsInput`, and
`scry tui` showed `? input` for it); `scryned/tests/attention.rs` (a
lost session's row that was `unknown` stays `unknown`).

6. What does a lost session's attention row say after a restart?

   **Recommendation:** what the process was doing or waiting for went with
   it: `working` and `needs*` become `unknown`, read, with source `exit`
   and no message, under a new revision. `done`, `error`, `exited` and
   `idle` describe what happened and are kept, unread or not. `since` is
   kept, since when the process was lost is not known. The session's row
   then reads `○ lost`, and Attention lists nothing for it. If wrong: the
   row becomes `exited`, unread, so Attention lists the loss until it is
   dismissed, and the row and panel need a word for a lost completion.

   **Draft in use:** Phase 12.

   > Decision: accept recommendation
