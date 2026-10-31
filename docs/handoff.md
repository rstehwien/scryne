# Scryne handoff

Updated: 2026-10-30. Start here when continuing in a new project session.

## Actual state

- Repository: `rstehwien/scryne`, cloned at `/home/res/src/scryne`.
- There is no application. An isolated component trial now exists at
  [prototypes/flexlayout-trial](../prototypes/flexlayout-trial/README.md):
  Electron, FlexLayout, xterm.js/node-pty, Monaco, React Arborist, and Headless
  Tree. It has been run headlessly on Linux only. See the
  [trial results](trials/flexlayout-trial.md), which separate observed results
  from documentation claims.
- A second trial repeats those checks in Rust at
  [prototypes/gpui-trial](../prototypes/gpui-trial/README.md): GPUI Kit 0.8.1
  (dock, editor, Markdown preview, diff) on Zed's GPUI, with a custom
  `alacritty_terminal` element and a lazy explorer. Markdown is source plus a
  rendered preview, since the owner relaxed WYSIWYG for this trial. It ran
  headlessly with screenshots, and as a real window on Wayland and X11 for
  footprint measurements; nobody has looked at that window yet. See the
  [GPUI trial results](trials/gpui-trial.md).
- Dashfoo remains documentation research only; it has not been tried.
- After trying it, the owner chose GPUI over Electron (2026-10-30). The
  [design](design.md) proposes how to organize the app around attention: an
  Inbox, agent status, a Git review monitor, tab indicators, and a phased MVP
  built on the prototype. The owner answered its questions in two rounds the
  same day; the design now follows those answers, and the two
  questions left do not block Phase 0.
- The owner's first-run complaints are fixed on `gpui-trial`: one-panel groups
  keep their close button, scrollbars stay visible, and the Diff mode appears
  only when `git diff` finds changes.
- The FlexLayout trial is committed on the local branch `flexlayout-trial`. The
  GPUI trial is on `gpui-trial`, branched from it. Nothing has been pushed or
  merged into `main`.
- MIT license is already present from the owner's initial repository creation.
- No formal implementation spec or plan has been approved. Proposed trials
  below describe the next work, not work already performed.

## Read next

1. [Brainstorm](brainstorm.md): workflows and intended experience.
2. [Decisions](decisions.md): owner choices versus working recommendations.
3. [Glossary](glossary.md): panel, group, area, document, activity, session.
4. [Component selection](component-selection.md): quality and licensing criteria.
5. [Layout comparison](layout-alternatives.md) and [tree comparison](tree-alternatives.md).
6. [Research](research.md) and [open questions](open-questions.md).
7. [FlexLayout trial results](trials/flexlayout-trial.md) and the
   [prototype README](../prototypes/flexlayout-trial/README.md).
8. [GPUI trial results](trials/gpui-trial.md) and the
   [prototype README](../prototypes/gpui-trial/README.md).
9. [Design: attention-first workspace on GPUI](design.md).

## Essential context

Scryne is a cross-platform workspace for existing AI agents, Markdown, Git
reviews, and terminals. Ubuntu and macOS are the owner's primary environments;
Windows matters too. The app is built on GPUI (Rust). There is no intent to build an agent
harness or sell a preferred model service.

The pain is fragmented attention across many VS Code windows, sessions, files,
and repositories. At work, the source directory contains around 200 repos.
The owner rarely needs debugging or language intelligence and does not want
opening that directory to trigger Java/dependency indexing. A bounded Git-status
scan is useful. A centralized workspace should make important changes and
sessions easy to find without forcing every repo into a separate window.

An activity can be research or implementation, with or without a spec. It can
span repositories and many successive agent sessions: drafting, critique,
planning, implementation, and review. Do not enforce one agent/session per spec
or assume one session maps to one repository. Markdown remains the durable
artifact, including ordinary `> Decision:` comments.

Run agent CLIs locally or through existing Docker/devbox entry commands. Host
editing, Git, and port-forward terminals coexist with sandboxed agents; shared
source paths are identical (the work devbox mounts the Mac's `~/src` at `~/src`;
a home sandbox would be set up the same way). Work's curated c4 tooling and restrictions
remain external. The app must not bypass them or silently replace a failed
sandbox launch with host execution. At home the owner permits agent commits on
branches; at work the human does reviews and commits before opening PRs.

Attention includes agent input/completion, terminal password prompts or exits,
tunnel failures, file changes, and Git work requiring review. Prefer explicit
hooks, with configurable terminal watchers as a fallback. Silence is not proof
of completion; an agent turn ending is not proof that an activity is complete.
Agent authentication/subscriptions remain with the native harness.

One file opens once by default. Source, Preview, and diff are modes of that
file panel. Tree/Git/terminal links focus that existing panel. Explicit
additional views are allowed. Comments (`> Decision:`, `> Question:` and so on)
are added inline from the Preview; preserving ordinary text and comments
byte for byte matters.

All panel types can occupy tabbed groups and splits. Named areas can be hidden
and revealed. Crowded-tab navigation, attention badges on hidden areas, and a
searchable panel picker are essential. Keep document/session ownership separate
from the lifecycle of a rendered panel. Initial terminology came from Dockview,
but no framework is required by those words.

## Latest direction

The owner chose GPUI after trying the prototype and wants something usable
quickly, to refine while using it. On each machine they juggle several VS Code
windows and Claude Desktop; the aim is one window that shows everything needing
attention without indexing all of their source folders.

The [design](design.md) is the current proposal, revised after the owner's
answers. Its central pieces:

- an Inbox listing agents that need the owner or are done, repositories with
  something to review, and open files changed on disk;
- agent status from in-band terminal reports, then hooks;
- a Git monitor that stops at each repository and lists only dirty ones;
- distinct tab indicators for needs-you, done/changed, working, and unsaved;
- an icon and label on every terminal and agent, and launch profiles that
  each user defines for terminals, agents and programs;
- folders the owner opens and closes; resume of every agent after quitting;
- Linux first, then the Mac as soon as possible: sessions run on Ubuntu and
  the owner pulls on a Mac to test;
- projects later, as a grouping tree, if the owner wants them.

The Electron-era comparisons (FlexLayout and Dashfoo, tree libraries, Vditor)
remain in the docs for reference; they no longer drive the next work.

## Suggested next implementation work

Follow the design's MVP phases on the `gpui-trial` prototype. Phase 0 makes it
run on real work on Linux, then the Mac: user-defined launch profiles with a
starter file, folders the owner opens and closes, icons and labels, agents launched inside the login shell,
stable session ids, and resume after quitting. Phase 1 adds agent status, tab
indicators, desktop notifications, macOS shell integration, and the Inbox.
Phase 2 adds the Git review monitor, changed-file tracking, and inline
Markdown comments.

Still worth checking by hand: real agent CLIs and TUIs in the GPUI terminal,
the first macOS build, a later Windows build, and the resize redraw both trials
saw (bash repaints a wrapped prompt over output; it is shell behavior, not the
terminal's).

The owner reported repeated VS Code hangs when pasting a **short clone path**.
The cause is unknown; do not explain it as a large-paste problem. Neither trial
reproduced a hang with short repeated pastes.
