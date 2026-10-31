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

### Desktop platform: GPUI (Rust)

Decided 2026-10-30, after the [GPUI trial](trials/gpui-trial.md): "I'll go
with the gpui based tool rather than electron." The owner preferred its look to
the Electron trial's, and it used about a third of the memory with near-zero
idle CPU. The stack is GPUI Kit (`gpui-kit` 0.8.1, on `gpui-pre`, a crates.io
snapshot of Zed's GPUI) with an `alacritty_terminal`-based terminal.

The owner does not want to modify Zed itself: Scryne is a reimagining centred on
managing attention. Zed's GPL crates may be acceptable at first, but a later
closed-source option could rule them out, so their use is a recommendation to
weigh, not a ban. See [design](design.md).

History: Electron was the earlier choice, for component availability and a
consistent rendering engine; the [FlexLayout trial](trials/flexlayout-trial.md)
tested it. GPUI had been set aside because the terminal and editable Markdown
would be more work. The GPUI trial built a working terminal, and the owner
relaxed WYSIWYG Markdown for the trial; editable rendered Markdown is still
wanted (see below). Tauri was set aside for platform webview differences.
OS-specific PTY, clipboard, filesystem, notification, and packaging testing is
still necessary.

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

The [design](design.md) holds the current proposals; these are its headlines.

- Build on the GPUI trial prototype rather than starting over.
- One Inbox panel lists everything that needs the owner: agents, repositories to
  review, and open files changed on disk. Tabs carry distinct indicators for
  needs-you, done/changed, working, and unsaved.
- Agent status from in-band terminal reports first (OSC 7501, OSC 3008 from the
  shell), hooks later; watch patterns stay as a labelled fallback.
- Git review: walk the root, stop at each valid `.git`, run `git status` with
  porcelain v2, list only repositories with something to review; poll Git
  metadata rather than watch worktrees. Git CLI for status and diffs; the owner
  commits.
- Markdown: source editing plus rendered preview now; edits from the preview
  next; a full rendered editor later. No candidate crate is adopted.
- Declarative JSONC configuration; scripting later if needed.
- No Zed crates in the first phases, because nothing planned needs them.
- A document/session model whose lifetime does not depend on a mounted panel
  (already in the prototype).

The Electron-era shortlist (FlexLayout, xterm.js, Monaco, Vditor, React tree
libraries) is kept in [research](research.md) and the trial notes for reference.

## Not yet decided

Public/private repository visibility, implementation sequence, persistence
format, crash/restart process recovery, exact area configuration schema,
cross-platform packaging, and detailed review-state semantics remain open.
The owner created the GitHub repository; its visibility was not verified here.

See [research](research.md) and [open questions](open-questions.md).
