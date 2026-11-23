# Product fit and evaluation criteria

Scryne is an agent development environment: the human plans, steers and reviews
work performed by existing tools. Its requirements combine projects, terminals,
Markdown, Git review and attention across independent machines and containers.
The [requirements](requirements.md) define the workflow; this document defines
how to evaluate another product or reusable component against it.

## Product fit

| Need | Evaluation criterion |
| --- | --- |
| Low-friction work | Open an existing checkout, plain directory, file or session-only project without requiring a worktree, issue, task board or agent setup |
| Multiple projects | Present active work without forcing a separate application window per repository |
| Flexible presentation | Mixed documents/terminals in groups and splits; navigate crowded or hidden views |
| Attention | Separate working, needs-input, completed, unread and reviewed; include ordinary tunnels and shells |
| Persistent work | Processes independent of clients; explicit distinction between attach, restart and conversation resume |
| Remote work | Same application semantics across local, SSH, private WSS and containers; explicit workspace/path identity |
| Native platforms | Linux, macOS and native Windows architecture, with demonstrated platform behavior rather than inferred support |
| Editing | Byte-preserving source, preview and diff; explicit saves, protected local recovery and concurrent-writer reconciliation |
| Agent choice | Existing harness authentication and environments; no required model vendor or proprietary agent workflow |
| Resource use | Bounded discovery, streams, previews and background work; no implicit language indexing of hundreds of repositories |

## Reuse criteria

A fork or plugin is useful only if it can preserve these ownership and lifecycle
boundaries. Before selecting a component, check its current license, pinned API,
platform integration and representative workload. A feature list is not evidence
of integration, performance or security. Evaluate cost only for components the
workflow actually needs; keep external applications available for unsupported
assets.

Terminal, layout, diff and daemon implementations can inform tests and design.
Reusing code requires a separate dependency and licensing decision. Product
surveys and prototype measurements are not current runtime guarantees or an
implementation plan. Candidate work remains in [TODO](../TODO.md).
