# Next coordinated protocol contract

This document records accepted target changes beyond the implemented 013 runtime.
The [implemented protocol reference](scryned-protocol.md) remains the source of
executable examples for current testing. All unmodified service, trust, recovery,
revision, stream and operation rules continue to apply. These changes require a
new exact protocol version in a later implementation cycle; none is assigned here.
The offline TUI mockup does not implement or deploy this contract.

## Exact-version initialization

The WebSocket subprotocol is `scryne.rpc`. Client and daemon each implement one
application protocol version; both major and minor must match exactly, including
after major zero. The next version is assigned when this contract is implemented. There is no supported-version
list, highest-common-version selection, capability list or vendor-extension
negotiation. Product build versions may differ if the protocol version matches.
Change the protocol version when changing its contract and update `scry`, the
Scryne UI and `scryned` together. A mismatch returns `incompatible`; show both
protocol versions and an update instruction, with no automatic downgrade or
daemon replacement. Client-local configuration, scratches and recovery remain
accessible while a workspace cannot connect.

The baseline includes operations, synchronization, workspace services (projects,
roots, profiles, attention, Git reads, search), files, scopes and the
`terminal.screen-v1` encoding. Git writes, stronger snapshot reads and terminal
clipboard operations are deferred to future coordinated protocol revisions,
not optional negotiated extensions. Platform and terminal-emulator limitations
still need explicit handling; they are not application feature negotiation.


The endpoint descriptor replaces `versions: [Version]` with `version: Version`.
`connection.initialize` replaces the version list with a single `version: Version`
and removes `requiredCapabilities` and `optionalCapabilities`. Its result retains
`version` and removes `capabilities`; all other authentication, identity, platform,
state and limit fields remain. Both protocol major and minor must match exactly.
An authenticated mismatch returns `-32002 incompatible`, with `clientVersion`
and `serverVersion` in details, followed by close 1008. Authentication failures
still reveal no workspace inventory.

Unknown fields do not create a compatibility promise; existing strict request
validation and synchronization invalidation for unknown required enums remain.
Client profiles describe implementation responsibilities, not negotiated features.
The `terminal.screen-v1` encoding name is not a capability-list entry.

## Deferred features and consistency

Git remains read-only. Git writes, stronger coherent snapshot reads, terminal
clipboard operations and vendor methods require a defined future coordinated
revision rather than optional capability negotiation. `FileVersion.consistency`
is `checked` in this baseline; no snapshot guarantee is inferred. Checked-read
limitations and concurrent non-cooperating-writer limitations remain unchanged.
`unsupported` describes actual platform/adapter limits, not a missing optional
application capability. Terminal-emulator keyboard/graphics detection and
transport compression remain separate from application compatibility.

## Deliberate resize admission

| Method | Parameters | Result and semantics |
| --- | --- | --- |
| `terminal.resize` (V) | Mutation fields; `attachmentId, expectedGeneration: U64|null, size, pixels?: {width: Count, height: Count}` | `{size: Size, control: Control}`; null conditionally acquires only a free terminal; non-null requires matching generation and this connection as holder; accepted resize renews the five-second lease; `pixels` answers later pixel-size queries |

### Resize admission and passive views

Serialize deliberate resize with expiry, acquisition and takeover on the daemon
clock. With `expectedGeneration: null`, require a free terminal after evaluating
expiry, increment generation and assign this connection. With a generation,
require that it matches and this connection still holds the lease; otherwise
return conflict with current control and leave dimensions unchanged. Validate
readiness and dimensions before acquisition. Successful resize applies dimensions
and sets expiry to five seconds after admission, returning size and control.
Operation deduplication does not repeat the resize or renew its lease.

Clients send resize only for deliberate user resizing/fit or sizing associated
with fresh input/control acquisition. If expiry races a current user resize,
refresh control and conditionally acquire free control only while that user action
is active. Refusal due to another holder offers Take control and is not queued
for later retry. Passive attach, reconnect, focus, server-size events and hidden
layout adaptation send no resize requests. Each client instance has one view per
session; other clients can observe it. Viewers anchor the canonical screen at the
upper left, pad unused space, and scroll overflow without independent reflow.


Input and accepted deliberate resize renew the lease for five seconds. Explicit
Take control can replace another holder; ordinary resize cannot. Refused desired
sizes may remain local but are never automatically retried when control expires.
The current operation deadline and deduplication rules apply to resize. Resize
responses return the newly observed control alongside size. Passive viewers use
the canonical dimensions, background padding and viewport scrolling.

## Integration acceptance

- Initialization rejects mismatched versions without downgrading; local recovery
  and configuration remain usable.
- A deliberate resize acquires free control after idle expiry and updates both
  size and control atomically; occupied control is untouched by refusal.
- Old-generation requests after takeover cannot resize the terminal.
- A duplicate resize operation returns its stored outcome without renewing a lease.
- An idle client receiving a server-size update never resizes it back.
- The production implementation updates types, descriptors, daemon handlers,
  clients, golden examples, HTML walkthrough and platform tests together.
