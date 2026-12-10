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

## Routes

| Route | Reaches | Trust | Notes on reconnecting |
| --- | --- | --- | --- |
| local | the daemon on this machine, through its socket or named pipe | its owner | reconnects at once, and keeps every row it had |
| wss | a daemon on another machine, through a pinned certificate | the pin | backs off, marking that workspace's rows stale meanwhile |

> **Decision:** Disconnected workspaces keep their rows, marked stale.

- [ ] Review the state names
- [x] Keep refusals manual
