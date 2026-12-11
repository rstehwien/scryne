# Next coordinated protocol contract

This document records accepted protocol changes that no `scryned` implements
yet. Protocol 0.3 (spec 021) implemented every change it recorded, and each
section left once the [implemented protocol reference](scryned-protocol.md)
held it; the reference also holds the deferred features (Git writes, snapshot
reads, terminal clipboard operations, vendor methods) as reserved for a later
protocol version. This document holds no implemented contract and no accepted
change today.

The next accepted changes are recorded here, each as a section naming the
protocol version that will implement it. Every unmodified service, trust,
recovery, revision, stream and operation rule of the reference continues to
apply to them. When a change ships, its implementation updates the types,
descriptors, daemon handlers, clients, golden examples, HTML walkthrough and
platform tests together, and its section moves to the reference.
