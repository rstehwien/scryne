# Questions for 012-scryned-design, first pass

Phase 01 of [the plan](012-scryned-design-plan.md). All nine answers are folded
into [the spec](012-scryned-design-spec.md). Recommendations below remain the
original proposals; the explicit answers and fold outcome determine the result.

## Repo context checked

- [011 questions 01](011-scryned-questions-01.md), Q7–Q10, and
  [questions 02](011-scryned-questions-02.md), Q16–Q19: shared unread/status,
  UI-independent sessions, no silent upgrade, deferred terminal holder and an
  I/O-free client core are retained. They are not asked again.
- [011 final review](011-scryned-final-review.md), T1–T15, and
  [Phase 09](011-scryned-phase-09-review.md): recovery/resource gaps and missing
  owner evidence remain implementation work; documentation does not fix them.

## Must answer

### Lifetime and terminal interaction

Checked `app/crates/scryned/src/daemon.rs`: idle exit counts sessions/connections,
and `exited` removes session state. `app/src/sessions/daemon.rs::take_control`
supports takeover on input. Those choices do not settle the broader ADE policies.

#### Q1 - Should an empty, disconnected workspace daemon exit automatically?

**Recommend:** keep it running until explicitly stopped, including with no
terminals or clients, so project monitoring remains available. Retiring an old
version can still drain and exit; connection helpers start a missing daemon.
**If wrong:** define an idle policy that accounts for projects, watches and
background operations rather than only terminals.

> Decision: accept recommendation.  An empty workspace will take little resources and make the next UI connection easier.

#### Q2 - Must live sessions survive OS sign-out on every native platform?

**Recommend:** guarantee survival of UI exit and transport loss; make OS
sign-out survival an explicitly configured, platform-tested deployment feature.
On-demand startup remains available; unattended startup after boot is opt-in.
Reboot/container shutdown do not preserve live processes.
**If wrong:** mandatory sign-out survival expands installation and supervision
requirements and may require administrative setup.

> Decision: accept recommendation.  I'm fine with making the daemon startup a manual process.  I'd like it to be an (optionally) automatically started service if possible.

#### Q3 - Should typing in a viewer automatically take terminal control?

**Recommend:** require an explicit Take control action while another client
controls the terminal. A free terminal can be acquired on deliberate input;
passive viewing, resizing and reconnect never steal control. Acquisition is
atomic, and uncertain input is never replayed.
**If wrong:** implicit takeover is more seamless but needs rules for accidental
input and two devices repeatedly displacing each other.

> Decision: accept recommendation.  As long as when the last UI disconnects, the terminal is considered free.  First person to type in a terminal wins.  Ownership of a terminal should have a TTL since last typed in before it becomes free.  This app is intended for a single developer controlling their workspaces from different places smoothly.  There shouldn't be times when they are trying to type into the same terminal from multiple places... it would just be wierd to be using your laptop, desktop, and phone all at the same time trying to type into the same terminal.  This makes me think that the TTL before a terminal is free should be pretty short.

#### Q4 - What remains discoverable after a terminal process exits?

**Recommend:** persist exit status and unresolved attention until acknowledged
or explicitly removed. Retain final screen/scrollback for 24 hours within a
workspace-wide disk budget; eviction leaves a visible history-unavailable marker.
No indefinite transcript recording.
**If wrong:** shorter retention loses offline completion context; longer retention
costs storage and retains potentially sensitive terminal output.

> Decision: accept recommendation

### Enrollment and remote access

Checked `app/crates/scryne-transport/src/{paths,route,link}.rs`: existing UID/socket
trust and command routes provide no WebSocket enrollment contract.
[RFC 6455](https://www.rfc-editor.org/rfc/rfc6455.html) separates origin handling
from authentication; [Tailscale access control](https://tailscale.com/docs/features/access-control)
does not decide which clients this ADE should enroll.

#### Q5 - How should a new device or browser become an authorized client?

**Recommend:** bootstrap native clients through existing same-user local or
authenticated SSH/container access. Enroll browser/other clients through a
short-lived, single-use pairing secret issued by `scry` or an authorized UI.
Each installation gets a separately revocable credential; repeat connections
need no approval. Network membership alone does not enroll clients.
**If wrong:** manual long-lived credential distribution is simpler initially but
makes individual-device revocation and browser setup less convenient.

> Decision: `scry` should be relatively small and can be included in any `scryned` install.  `scry` can be used to create an authentication token for the `scryned` running locally as that user's rootless daemon.  That authentication token can be given to one of the other clients to connect remotely (or locally).  Once a client is authenticated, it can create an access token for another client.  `scryned` can track all of its generated authentication tokens (which should have a label) and revoke them.  This does mean the `scry` running locally as the same user as `scryned` is a potential attack vector... but honestly your machine is already compromised at the apoint.  Maybe `scry` and `scryned` use IPC locally for this one specific task even to authorize itself for the rest of the connection.  

> Question: Does this seem reasonably safe and implementable across the different host environments (linux, mac, windows, with wsl and docker just another flavor of linux)?

#### Q6 - Should browser/phone access require an always-running desktop helper?

**Recommend:** no. Offer a deliberately configured private WSS endpoint with
verified TLS and daemon authentication, usable over Tailscale or another private
route. Default installs remain loopback-only; SSH/container adapters also expose
the same protocol. A new endpoint does not imply public hosting or a relay service.
**If wrong:** requiring a helper reduces endpoint setup but ties mobile access to
another machine's availability.

> Decision: accept recommendation.  the phone use is ralatively low priority for me and I don't want to have to implement enough security to make a public daemon.  The phone can use tailscale, ssh (the client might even natively have ssh), or something similar to provide a secure connection.  For all other intents and purposes the phone client will just be another client.  Any client should be able to use ssh, tailscale, etc to connect to to scryned and that client handles the UI as normal.

### Local drafts and simultaneous editing

Checked `app/src/documents.rs`: base bytes and disk-conflict detection exist,
but not durable draft recovery or a three-way merge workflow. The architecture's
editing section leaves retention and device handoff open.

#### Q7 - What local draft recovery guarantee should clients provide?

**Recommend:** checkpoint dirty buffers and merge bases at least every two seconds
while editing, including continuous typing. Show recovery-write failures; retain
unsaved drafts until saved or explicitly discarded, subject to a visible quota
that never silently evicts them. Browser clients disclose unavailable durable
storage and offer export.
**If wrong:** shorter intervals increase writes; weaker persistence increases loss.
Browser persistence is not always granted ([storage documentation](https://developer.mozilla.org/en-US/docs/Web/API/StorageManager/persist)).

> Decision: accept recommendation

#### Q8 - Should unsaved drafts automatically follow the developer to another device?

**Recommend:** no automatic draft synchronization. Saved files and daemon state
follow the workspace; drafts recover on their originating client. Switching
devices requires saving or explicit export. A second client edits its own buffer
against the current saved revision.
**If wrong:** remote draft storage introduces synchronization, conflict and
retention behavior beyond local crash recovery.

> Decision: accept recommendation. As mentioned before this is intended to allow a single user to work on different machines/clients and not coordinate the work of multiple users.  If you were editing a file on machine X and then went to machine Y, I at least, don't expect my edits on X to be on Y.  If I had not finished work and for some reason couldn't save and rely on git to manage diffs, I'd just live with having to merge changes. If you are using git, there is no real reason not to just save the file before moving to another machine.

#### Q9 - Should a nonconflicting external edit automatically merge into a dirty buffer?

**Recommend:** compute the three-way merge and offer Apply merge with a preview;
preserve the existing draft until accepted. Clean buffers reload automatically.
Overlapping edits require resolution; accepted merges still require Save and a
fresh revision check. Apply merge remains undoable.
**If wrong:** automatic merging is faster but changes text while the developer
is typing; always-manual comparison requires more interaction.

> Decision: accept recommendation

## Fold outcome

| Answers | Disposition |
| --- | --- |
| Q1, Q2, Q4, Q6–Q9 | Accepted; manual/optional service startup, private phone routes and originating-device draft recovery clarified |
| Q3 | Accepted with short input-idle ownership expiry and release when no UIs remain; protocol work assigns the finite timeout and resolves expiry races |
| Q5 | Overrides pairing recommendation: bundled local `scry` and authenticated clients issue labeled, individually revocable client tokens |
| Additional editor direction | Manual dirty-file closure offers Save/Discard/Cancel; successful save or explicit discard returns the file to preview caching. UI closure preserves edited files through local autosave; explicit Save updates the workspace |

Q5 technical response: this model is implementable within the stated same-user
trust boundary. A protected bootstrap credential can retain WebSocket/JSON-RPC;
separate local IPC is optional. Windows supports [file access controls](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights).
If IPC is selected, use platform peer checks and explicit permissions:
[Linux credentials](https://man7.org/linux/man-pages/man7/unix.7.html) and
[Windows pipe security](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights).
Loopback reachability is insufficient. Phase 01 specifies bootstrap protection;
Phase 02 specifies credential issuance, storage and revocation behavior.

No unanswered question is carried forward. The architecture rewrite remains
Phase 01 work; the existing implementation is not evidence of this token model.

After reviewing the folded spec, run:

`Use the human-gated-spec-driven-ai-development skill to implement-next-phase for specs/012-scryned-design-plan.md. Resume Phase 01 from the folded decisions.`
