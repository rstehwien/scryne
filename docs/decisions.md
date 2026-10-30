# Decisions and direction

Initial record: 2026-10-30. Distinguish explicit owner decisions from proposed
implementation choices. No implementation plan has been approved.

## Selected by the owner

### Name: Scryne

Repository and intended launcher: `scryne`.

The name evokes scrying and an old bookcase/shrine meaning. The exact dictionary
reference calls it a variant of *scrine*; no more specific etymology is assumed.
The owner reported that the `.com` was offered for sale; purchasing it is not
part of this work.

Reference: [Collins: scryne](https://www.collinsdictionary.com/dictionary/english/scryne).

### License: MIT

The owner considered copyleft, then chose MIT in the spirit of the components
being reused. The project is primarily a useful personal tool and possibly a
public portfolio project. Forks and commercial reuse are accepted under MIT.
The root [LICENSE](../LICENSE) is authoritative.

### Desktop platform: Electron

Electron's footprint is acceptable. Component availability, a consistent web
rendering engine, and cross-platform development outweigh a smaller installer.
VS Code's primary mismatch is layout/workflow, not a general objection to its
runtime. OS-specific PTY, clipboard, filesystem, notification, and packaging
testing is still necessary.

Tauri was considered but its platform webview differences add testing concerns.
GPUI/Rust was considered but terminal and editable Markdown integration would
add substantial work. Rust remains possible for a later backend need; it is
not an initial requirement.

Update: the owner is now trialing GPUI after all, accepting source plus
rendered preview instead of WYSIWYG Markdown, for speed and styling. The
[GPUI trial](trials/gpui-trial.md) is research, not a decision; Electron
remains the earlier choice until the owner compares the two by hand.

### Existing agents and user choice

Run existing harnesses rather than create a new one. Preserve their own login,
subscriptions, models, and tool configuration. Do not require Scryne-specific
API tokens or a preferred commercial model service. Local-model and API-backed
experiments should also be launchable through their chosen harness.

Agent attention and completion monitoring are essential. A custom conversation
UI is optional; a good terminal with lifecycle hooks is sufficient initially.
Kitty graphics support is not a release prerequisite.

### File identity and layout

One open file panel by default. Edit/source, visual Markdown, and diff are modes
of that file panel. Reopening focuses the existing file unless a second view is
explicitly requested.

Use the agreed panel/group/tab terminology, initially based on Dockview,
without tying it to a specific library. Panels must be freely placeable in
tabbed groups, with splits for simultaneous visibility. Named collapsible areas
and file-driven layout configuration are desired application features.

### Markdown and scope

Editable rendered Markdown is central, especially ordinary inline blockquote
comments, tables, and images. Source mode is needed; permanent side-by-side
preview is not the desired default. Graphical Mermaid editing is low priority.

The shared core is agents, Git diffs/commits, documents, and terminal attention.
Work-only Jira/PR tooling and sandbox policy remain external initially.

### Layout licensing follow-up

The owner does not want to pay for Dockview Enterprise. The layout selection
is reopened to evaluate FlexLayout and Dashfoo. MIT remains the project license.
See the [layout comparison](layout-alternatives.md); this is a research update,
not approval to implement either library.

### Component quality and fit

The owner wants best-in-class components that fit the workflow and MIT licensing
model. Evaluate alternatives, required features and paid boundaries, and actual
integration behavior before selecting. The initial stack is a shortlist, not a
completed evaluation. See [selection criteria](component-selection.md).

## Working recommendations, still to validate

- TypeScript/React UI. FlexLayout is now the recommended first layout
  candidate, with Dashfoo as an alternative; neither has been selected. FlexLayout
  has had a first [integration trial](trials/flexlayout-trial.md); Dashfoo has not.
- xterm.js plus node-pty for terminals, with optional WebGL rendering.
- Vditor as the first Markdown editor candidate; acceptance depends on editing
  feel, Markdown preservation, and external-change behavior.
- Monaco for code and diff presentation; it does not provide a full VS Code
  extension host.
- Compare React Arborist and Headless Tree for a virtualized, lazily loaded
  explorer. React Complex Tree and react-vtree remain documented alternatives;
  no tree library has been selected. Arborist and Headless Tree have had a
  first trial on the same lazy fixture.
- Git CLI for status, diffs, staging, and commits.
- Small provider adapters for lifecycle events, plus generic terminal watchers.
- A document/session model whose lifetime does not depend on a mounted panel.

## Not yet decided

Public/private repository visibility, implementation sequence, persistence
format, crash/restart process recovery, exact area configuration schema,
cross-platform packaging, and detailed review-state semantics remain open.
The owner created the GitHub repository; its visibility was not verified here.

See [research](research.md) and [open questions](open-questions.md).
