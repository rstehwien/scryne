# Design notes

## Sequence

```mermaid
sequenceDiagram
    participant Scry
    participant scryned
    Scry->>scryned: initialize
    scryned-->>Scry: ready
    Scry->>scryned: state.subscribe
    scryned-->>Scry: snapshot
```

## States

```mermaid
stateDiagram-v2
    [*] --> Connecting
    Connecting --> Connected
    Connecting --> Refused
    Connected --> Disconnected
    Disconnected --> Connecting
```

> **Decision:** Disconnected workspaces keep their rows, marked stale.

- [ ] Review the state names
- [x] Keep refusals manual
