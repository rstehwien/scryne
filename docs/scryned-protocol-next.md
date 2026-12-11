# Next coordinated protocol contract

This document records accepted target changes beyond the implemented 013 runtime.
The [implemented protocol reference](scryned-protocol.md) remains the source of
executable examples for current testing. All unmodified service, trust, recovery,
revision, stream and operation rules continue to apply. Protocol 0.3
(spec 021) implements these changes; each section leaves this document once the
implemented reference holds it.
The Scry TUI prototype runs against the implemented protocol and does not
implement or deploy this contract.

## Deferred features and consistency

Git remains read-only. Git writes, stronger coherent snapshot reads, terminal
clipboard operations and vendor methods require a defined future coordinated
revision rather than optional capability negotiation. `FileVersion.consistency`
is `checked` in this baseline; no snapshot guarantee is inferred. Checked-read
limitations and concurrent non-cooperating-writer limitations remain unchanged.
`unsupported` describes actual platform/adapter limits, not a missing optional
application capability. Terminal-emulator keyboard/graphics detection and
transport compression remain separate from application compatibility.

## Integration acceptance

- The production implementation updates types, descriptors, daemon handlers,
  clients, golden examples, HTML walkthrough and platform tests together.
