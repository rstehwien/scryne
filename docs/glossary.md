# Terminology

Keep this vocabulary. Avoid using "pane", "panel", and "area" interchangeably.
In gpui-kit 0.8.1 terms: an **area** is a dock (Left, Right or Bottom) or the
center (Main); a **group** is a gpui-kit tab group; a **panel** is a
`ScrynePanel`. See [design](design.md) section 6.

| Term | Meaning |
| --- | --- |
| Workspace | A saved working environment spanning repositories, sessions, documents, and layout; not necessarily one repository or folder. |
| Area | A named, collapsible region in Scryne containing one or more groups: a dock (Left, Right, Bottom) or the center (Main). |
| Group | A container for one or more panels, with a tab bar. One panel is selected within a group. A gpui-kit tab group. |
| Panel | A movable unit of content, such as a document, terminal, repository review list, or attention inbox. A `ScrynePanel`. |
| Tab | The selector for a panel in its group. |
| Component | The implementation registered to render a panel or another UI control. Not a synonym for a user-visible area. |
| View mode | A presentation of a panel's resource, such as Source, Preview, or Diff. Switching modes does not normally create another panel. |
| Document | The shared editable state of a file or scratch buffer, independent of its visible panels. |
| Terminal session | A running shell/process interaction and associated state, independent of panel visibility. |
| Agent session | An interaction with an existing agent harness, usually through a terminal, with optional lifecycle metadata and provider session ID. |
| Project | A named piece of work: zero or more folders, and the agents and terminals started in it. Several are open at once; a project groups items in a tree and never filters them. See [design](design.md) section 1. |
| Repository | A Git repository or relevant worktree with its own working tree, index, refs, and review state. Keys and worktree handling are in [design](design.md) section 1. |
| Attention item | A surfaced event or condition that may need human inspection or action. |
| Notification | A delivery/presentation of an event: badge, inbox entry, sound, desktop alert, or panel indicator. |
| Status | The current known condition of a session, document, or repository; independent of whether a notification has been read. |
| Launch profile | Configuration for starting a shell or agent with a command, environment, working directory, and local/sandbox execution context. |
| Adapter | A small integration that translates an existing tool's events or capabilities into Scryne's model; not a replacement harness. |
| ADE | Agent (or agentic) development environment: a workspace for running and supervising several coding agents at once, while the human plans, steers and reviews. Scryne is one. See [comparison](comparison.md). |

Typical containment:

```text
Workspace
  Area: Left
    Group
      Panel: Inbox
    Group
      Panel: Projects
  Area: Main
    Group (agents)
      Panel: planning session terminal
      Panel: review session terminal
    Group (work)
      Panel: service-spec.md [Source | Preview | Diff]
      Panel: Service.java [Edit | Diff]
  Area: Bottom (Utilities)
    Group
      Panel: host tunnel terminal
      Panel: test terminal
```

The arrangement is an example, not a fixed set of areas. Any panel type can go
in any group. Splits create additional groups; multiple panels in one group
remain tabbed.
