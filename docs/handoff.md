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
- No component or platform has been selected as a result of either trial.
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

## Essential context

Scryne is a cross-platform workspace for existing AI agents, Markdown, Git
reviews, and terminals. Ubuntu and macOS are the owner's primary environments;
Windows matters too. Electron is accepted. There is no intent to build an agent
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
source paths are often identical. Work's curated c4 tooling and restrictions
remain external. The app must not bypass them or silently replace a failed
sandbox launch with host execution. At home the owner permits agent commits on
branches; at work the human does reviews and commits before opening PRs.

Attention includes agent input/completion, terminal password prompts or exits,
tunnel failures, file changes, and Git work requiring review. Prefer explicit
hooks, with configurable terminal watchers as a fallback. Silence is not proof
of completion; an agent turn ending is not proof that an activity is complete.
Agent authentication/subscriptions remain with the native harness.

One file opens once by default. Source, rendered editable Markdown, and diff
are modes of that file panel. Tree/Git/terminal links focus that existing panel.
Explicit additional views are allowed. Markdown editing must not require a
permanent side-by-side preview, and preserving ordinary text/comments matters.

All panel types can occupy tabbed groups and splits. Named areas can be hidden
and revealed. Crowded-tab navigation, attention badges on hidden areas, and a
searchable panel picker are essential. Keep document/session ownership separate
from the lifecycle of a rendered panel. Initial terminology came from Dockview,
but no framework is required by those words.

## Latest research direction

The owner rejects paying for Dockview Enterprise. FlexLayout is the first layout
candidate, Dashfoo the alternative. No final library selection has occurred.

The owner asked to compare React Complex Tree and react-vtree with Arborist.
Research adds RCT's official successor, Headless Tree. The proposed tree trial
compares Arborist's complete widget with Headless Tree's async loading and
composable rendering. All four projects identify MIT licenses; exact installed
packages and add-ons still need verification.

Every component should earn its place through fit, license review, and practical
testing. Do not represent the initial stack shortlist as an exhaustive evaluation.

## Suggested next implementation work

The first component trial is built: Electron, FlexLayout, a real PTY/xterm
terminal, unsaved Monaco content, moves, splits, a collapsible multi-group area,
crowded tabs, layout restore, and Arborist versus Headless Tree on one lazy
200-repository fixture. Remaining trial work, still without PR/Jira
integrations or a custom agent chat UI:

1. The owner tries `npm start` by hand; the automated runs say nothing about feel.
2. Visible-window runs on macOS (and Windows if available).
3. Real agent CLIs and full-screen TUIs through layout changes. The trial found
   that resizes trigger shell redraws that can erase output above a long prompt,
   and that byte-log replay is not a faithful screen restore.
4. Vditor in the same lifecycle checks; Dashfoo if still of interest.

The owner reported repeated VS Code hangs when pasting a **short clone path**.
The cause is unknown; do not explain it as a large-paste problem or an established
Electron defect. The first trial included short repeated pastes and did not
reproduce a hang; physical-keyboard paste in a visible window remains untested.
