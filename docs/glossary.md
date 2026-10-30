# Terminology

Keep the agreed vocabulary, initially based on Dockview, while the layout
library is reevaluated. Avoid using "pane", "panel", and "area" interchangeably.
FlexLayout and Dashfoo call the tabbed container a **tabset**; Scryne calls it a
**group**. See the [layout terminology mapping](layout-alternatives.md#terminology-mapping).

| Term | Meaning |
| --- | --- |
| Workspace | A saved working environment spanning repositories, sessions, documents, and layout; not necessarily one repository or folder. |
| Area | A proposed named, collapsible region in Scryne containing one or more groups. This is application terminology, not a Dockview primitive. |
| Group | A container for one or more panels, with a tab bar. One panel is selected within a group. Called a tabset in FlexLayout and Dashfoo. |
| Panel | A movable unit of content, such as a document, terminal, repository review list, or attention inbox. |
| Tab | The selector for a panel in its group. |
| Component | The implementation registered to render a panel or another UI control. Not a synonym for a user-visible area. |
| View mode | A presentation of a panel's resource, such as source, visual Markdown, or diff. Switching modes does not normally create another panel. |
| Document | The shared editable state of a file or scratch buffer, independent of its visible panels. |
| Terminal session | A running shell/process interaction and associated state, independent of panel visibility. |
| Agent session | An interaction with an existing agent harness, usually through a terminal, with optional lifecycle metadata and provider session ID. |
| Activity | A proposed optional grouping of related research, design, implementation, or review work, artifacts, repositories, and agent sessions. |
| Repository | A Git repository or relevant worktree with its own working tree, index, refs, and review state. Exact worktree identity needs design. |
| Attention item | A surfaced event or condition that may need human inspection or action. |
| Notification | A delivery/presentation of an event: badge, inbox entry, sound, desktop alert, or panel indicator. |
| Status | The current known condition of a session, document, or repository; independent of whether a notification has been read. |
| Launch profile | Configuration for starting a shell or agent with a command, environment, working directory, and local/sandbox execution context. |
| Adapter | A small integration that translates an existing tool's events or capabilities into Scryne's model; not a replacement harness. |

Typical containment:

```text
Workspace
  Area: work
    Group
      Panel: service-spec.md [Source | Visual | Diff]
      Panel: Service.java [Edit | Diff]
  Area: agents
    Group
      Panel: planning session terminal
      Panel: review session terminal
    Group
      Panel: research session terminal
  Area: utilities
    Group
      Panel: host tunnel terminal
      Panel: test terminal
```

The arrangement is an example, not a fixed set of areas. Any panel type can go
in any group. Splits create additional groups; multiple panels in one group
remain tabbed.

Reference: [Dockview core concepts](https://dockview.dev/docs/core/overview/).
