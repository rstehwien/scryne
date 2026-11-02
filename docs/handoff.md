# Scryne handoff

Updated: 2026-11-01. Start here when continuing in a new project session.

## Actual state

- Repository: `rstehwien/scryne`, cloned at `/home/res/src/scryne`.
- The application is in `app/` (crate `scryne`): Phase 0 is built on branch
  `phase-0` (specs 001 and 002), merged into `main` and pushed on
  2026-11-01. Two component trials live under
  `prototypes/`:
  - The Electron trial:
    [prototypes/flexlayout-trial](../prototypes/flexlayout-trial/README.md) and
    its [results](../prototypes/flexlayout-trial/docs/results.md).
  - The GPUI trial, the base for the application:
    [prototypes/gpui-trial](../prototypes/gpui-trial/README.md) and its
    [results](../prototypes/gpui-trial/docs/results.md).
- After trying it, the owner chose GPUI over Electron (2026-10-30). The
  [design](design.md) sets out how to organize the app around attention: an
  Inbox, agent status, a Git review monitor, tab indicators, and a phased MVP
  built on the prototype. The owner answered its questions in several rounds;
  after using the Phase 0 build they decided on projects, Git through the CLI
  and worktree agents, a Projects panel in place of the Explorer, an Inbox for
  attention only, fewer tabs, and the order of work (2026-10-31). On
  2026-11-01 they answered the sixth round's proposals: closing a project
  never loses a running session or an unsaved file; editing a file ends its
  preview tab; a plain shell can get Inbox rows; a project with nothing
  needing the owner has no Inbox header; a session with no tab gets a marker.
  They then decided that working agents are not in the Inbox, that attention
  resolved from either panel clears everywhere, and that the Inbox sits above
  Projects, sizes to its rows and minimizes to a one-line strip. A Done row stays
  until the owner types in the agent, it works again, or they dismiss it. Two
  design questions are open (section 13): keeping a tunnel quiet in the
  Inbox, and whether a project can be empty. The owner's working list is in
  [TODO.md](../TODO.md).
- The owner's first-run complaints are fixed on `gpui-trial`: one-panel groups
  keep their close button, scrollbars stay visible, and the Diff mode appears
  only when `git diff` finds changes.
- The FlexLayout trial is committed on the local branch `flexlayout-trial`. The
  GPUI trial is on `gpui-trial`, branched from it, and is merged into `main`
  and pushed (5ae9a4e). `phase-0`, with the design rounds and the ADE
  analysis, was merged into `main` and pushed on 2026-11-01.
- MIT license is already present from the owner's initial repository creation.
- The design's MVP phases are the plan. Phase 0 is done and passed the
  owner's first Mac pull (2026-11-02). Next is the work-ready path (design
  section 10): spec 003 (projects lite), spec 004 (status on collapsed
  repository rows), spec 005 (diff in context) and spec 006 (attention).
  After that, daily use at work picks the order.
- The docs were reorganized on 2026-10-31: `docs/` holds only the requirements,
  decisions, glossary, design and this handoff. Trial records and Electron-era
  research moved under `prototypes/*/docs/`.

## Read next

1. [Workflow and requirements](requirements.md): workflows and intended experience.
2. [Decisions](decisions.md): the owner's choices.
3. [Glossary](glossary.md): panel, group, area, document, project, session.
4. [Design: attention-first workspace on GPUI](design.md): the plan and its phases.
5. The [GPUI prototype README](../prototypes/gpui-trial/README.md): the trial
   that Phase 0 was built from in `app/`.
6. [Scryne and other ADEs](comparison.md): what an ADE is, other tools, and
   a gap analysis against Orca.

Trial records and Electron-era research are in each prototype's docs folder:
[prototypes/flexlayout-trial/docs](../prototypes/flexlayout-trial/docs/) and
[prototypes/gpui-trial/docs](../prototypes/gpui-trial/docs/).

## Essential context

Scryne is a cross-platform workspace for existing AI agents, Markdown, Git
reviews, and terminals. Ubuntu and macOS are the owner's primary environments,
Ubuntu first; Windows is a later test target. The app is built on GPUI (Rust).
There is no intent to build an agent harness or sell a preferred model service.

The pain is fragmented attention across many VS Code windows, sessions, files,
and repositories. At work, the source directory contains around 200 repos.
The owner rarely needs debugging or language intelligence and does not want
opening that directory to trigger Java/dependency indexing. A bounded Git-status
scan is useful. A centralized workspace should make important changes and
sessions easy to find without forcing every repo into a separate window.

A piece of work can be research or implementation, with or without a spec. It can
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
of completion; an agent turn ending is not proof that the work is complete.
Agent authentication/subscriptions remain with the native harness.

One file opens once by default. Source, Preview, and diff are modes of that
file panel. Tree/Git/terminal links focus that existing panel. Explicit
additional views are allowed. Comments (`> Decision:`, `> Question:` and so on)
are added inline from the Preview; preserving ordinary text and comments
byte for byte matters.

All panel types can occupy tabbed groups and splits. Named areas can be hidden
and revealed. Crowded-tab navigation, attention badges on hidden areas, and a
searchable panel picker are essential. Keep document/session ownership separate
from the lifecycle of a rendered panel.

## Latest direction

The owner chose GPUI after trying the prototype and wants something usable
quickly, to refine while using it. On each machine they juggle several VS Code
windows and Claude Desktop; the aim is one window that shows everything needing
attention without indexing all of their source folders.

The [design](design.md) is the plan, revised after the owner's answers. Its central pieces:

- an Inbox, grouped by project, listing only what needs the owner: agents
  that need them or are done, repositories with something to review, and open
  files changed on disk; it sits above the Projects panel and minimizes to a
  one-line strip;
- agent status from in-band terminal reports, then hooks;
- a Git monitor that stops at each repository and lists only dirty ones;
- distinct tab indicators for needs-you, done/changed, working, and unsaved;
- an icon and label on every terminal and agent, and launch profiles that
  each user defines for terminals, agents and programs;
- folders the owner opens and closes; resume of every agent after quitting;
- Linux first, then the Mac as soon as possible: sessions run on Ubuntu and
  the owner pulls on a Mac to test;
- projects as first-class groups of folders, agents and terminals, shown in a
  Projects panel beside an attention-only Inbox (decided 2026-10-31).

## Suggested next implementation work

Follow the design's MVP phases. Phase 0 is built in `app/`. Next, the
work-ready path: spec 003, projects lite; spec 004, status on collapsed
repository rows; spec 005, diff in context (Phase 0b); spec 006, agent status
and attention (Phase 1a). Then the rest of projects with the Projects
panel, the Inbox and tabs (1b), polish (1c), worktree agents (1d), Git
review (2), the Git view (2b), and the rest of the attention work (1e).

Still worth checking by hand: real agent CLIs and TUIs in the GPUI terminal,
the first macOS build, a later Windows build, and the resize redraw both trials
saw (bash repaints a wrapped prompt over output; it is shell behavior, not the
terminal's).

The owner reported repeated VS Code hangs when pasting a **short clone path**.
The cause is unknown; do not explain it as a large-paste problem. Neither trial
reproduced a hang with short repeated pastes.
