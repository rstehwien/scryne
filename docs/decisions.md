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
managing attention. No Zed crates are used: "Since we don't need any zed crates
now, we don't need to include it." This keeps a later closed-source option open.

Target platforms: Linux (the home machine, Ubuntu) first, then macOS (the work
machine; a Mac mini at home for testing) as soon as possible: development runs
on Ubuntu and the owner pulls on a Mac to test. Windows is a later test target.

History: Electron was the earlier choice, for component availability and a
consistent rendering engine; the [FlexLayout trial](trials/flexlayout-trial.md)
tested it. GPUI had been set aside because the terminal and editable Markdown
would be more work. The GPUI trial built a working terminal, and the owner
relaxed WYSIWYG Markdown (see below). Tauri was set aside for platform webview
differences. OS-specific PTY, clipboard, filesystem, notification, and
packaging testing is still necessary.

### Design answers (2026-10-30)

The owner answered the [design](design.md)'s questions; its section 13 has the
exact words. In short:

- Only agents started inside Scryne are monitored; the owner will move to
  Scryne fully once the basics work.
- On quit, warn, then resume each agent's conversation on relaunch. This covers
  Claude Code, Codex, Copilot, pi and Antigravity. Agents need not keep running
  while Scryne is closed.
- Uncommitted changes, untracked files and unpushed commits all count as review.
  Gitignored files do not, but an open ignored file that changes on disk still
  gets the tab notice.
- Scryne may offer to edit each agent's settings to install hooks.
- Every terminal and agent has an icon and a label; launch profiles define how
  each starts (`claude`, `devbox claude`, a tunnel script).
- The user picks the folders Scryne opens, possibly several.
- Projects stay undecided. The whole Inbox is always visible; projects, if
  added, group items in a tree rather than filter them.

A second round the same day added:

- Launch profiles are configurable, never hardcoded: any user defines their own
  for a plain terminal, an agent, or a script or program.
- A folder can be closed when it is no longer relevant, just as it can be
  opened.
- Sandbox paths match the host's: the work devbox mounts the Mac's `~/src` at
  `~/src`. The sandbox exists to keep agents away from credentials (which
  supports the existing rule that a failed sandbox launch never falls back to
  the host).
- Antigravity runs as `agy` and resumes with `agy --conversation <id>`.
- Development starts on the Ubuntu machine; the owner pulls on a Mac (a
  personal Mac mini for testing) to test and debug, as soon as possible.
- No macOS CI for now: the owner builds on the Mac mini at each pull.
- For Phase 3 hooks inside devbox, the owner will open Scryne's socket to the
  container; Scryne reminds them, and status still works if they forget.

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

Superseded 2026-10-30: Source plus Preview, with comments added inline from the
Preview under a label such as `Decision:`, `Question:` or `TODO:`, or none. The
owner's main activity in documents is commenting and answering questions; real
edits happen in Source. No rendered editor is planned. Graphical Mermaid editing
is low priority.

Earlier position, kept for history: editable rendered Markdown was central,
especially ordinary inline blockquote comments, tables, and images, and
permanent side-by-side preview was not the desired default.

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
- Agent status from in-band terminal reports first (OSC 7501; cwd and command
  boundaries from OSC 3008 on Ubuntu and Scryne's own shell integration on
  macOS), hooks later; watch patterns stay as a labelled fallback.
- Git review: walk each chosen folder, stop at each valid `.git`, run
  `git status` with porcelain v2, list only repositories with something to
  review; poll Git metadata rather than watch worktrees. Git CLI for status and
  diffs; the owner commits.
- Declarative JSONC configuration, including the user's own launch profiles
  (a first run writes a starter file); scripting later if needed.
- A document/session model whose lifetime does not depend on a mounted panel
  (already in the prototype).

The Electron-era shortlist (FlexLayout, xterm.js, Monaco, Vditor, React tree
libraries) is kept in [research](research.md) and the trial notes for reference.

## Not yet decided

Public/private repository visibility, implementation sequence, persistence
format, crash recovery beyond resume-on-relaunch, exact area configuration
schema, cross-platform packaging, what projects should be, and detailed
review-state semantics remain open.
The owner created the GitHub repository; its visibility was not verified here.

See [research](research.md) and [open questions](open-questions.md).
