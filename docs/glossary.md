# Terminology

Use these terms consistently across daemon contracts and client presentation.
The Rust UI's existing `Workspace` type names a window controller; that code
name does not define the product's workspace identity.

| Term | Meaning |
| --- | --- |
| Workspace | The persistent environment managed by one per-user `scryned` on a host or in a container, containing multiple projects. Its identity survives daemon restart independently of process survival. |
| Project | A named grouping of folders, repositories, files, terminal sessions and agent sessions within one workspace. Projects may overlap in their folders. |
| UI window/layout | A client's presentation of one or more workspaces; not a workspace and not an owner of daemon processes. |
| Area | A named collapsible UI region: Left, Right, Bottom or Main. |
| Group | A container of panels with a tab bar and one selected panel; a GPUI Kit tab group. |
| Panel | A movable content view, such as a document, terminal, repository review list or Inbox. The native Browser Preview has its own placement constraints. |
| Tab | The selector for a panel within its group. |
| Preview tab | A replaceable tab until pinned or interacted with; independent of document preview/edit mode. |
| Component | Implementation registered to render a panel or other UI control. |
| View mode | Source, Preview or Diff presentation of a resource; switching presentation does not discard edits. |
| Edit mode | Client document state entered by local changes and retained through undo/equal content until confirmed explicit Save or explicit close/discard. |
| Document | Client-owned shared buffer, base, undo and recovery state, independent of its views. Authoritative saved bytes live in the daemon environment. |
| Terminal session | Daemon-owned process interaction, canonical screen and lifecycle, independent of client visibility. |
| Agent session | An existing agent tool running in its own environment, usually in a terminal, with optional tool conversation identity. |
| Repository | A Git repository or worktree with its own working tree, index, refs and review observations. |
| Attention item | A shared daemon observation needing inspection or action; local document recovery/conflict notices remain client-owned. |
| Notification | Presentation/delivery of an event through a badge, Inbox, sound or desktop alert. |
| Status | Current known condition, independent of acknowledgment or focus. |
| Launch profile | User configuration for a shell, agent or program; execution paths/environment are interpreted in the target environment. |
| Adapter | Integration translating platform I/O or existing tool signals into the common model; not a replacement agent harness. |
| Route | A connection path to a workspace, such as local, SSH, private WSS or container exec; changing route does not create a new workspace. |
| Credential | Individually revocable authentication authority; distinct from installation, instance and terminal control identity. |
| ADE | Agent development environment for planning, steering and reviewing several agents and projects. |

```text
Client window/layout
  Workspace: desktop daemon
    Project: service (folders, repositories, sessions)
    Project: tunnels (sessions)
  Workspace: container daemon
    Project: isolated build (folders, sessions)
  Areas and groups arrange views of these resources
```

Several clients may show the same workspace; one client may show several.
Daemons do not communicate. See the [architecture](daemon-architecture.md) for
ownership and the [desktop design](design.md) for layout behavior.
