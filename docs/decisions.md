# Decisions and direction

Initial record: 2026-10-30. This file records the owner's decisions. The
[design](design.md) is the plan; its section 12 has the owner's answers in their
own words.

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

Decided 2026-10-30, after the
[GPUI trial](../prototypes/gpui-trial/docs/results.md): "I'll go with the gpui
based tool rather than electron." The owner preferred its look to
the Electron trial's, and it used about a third of the memory with near-zero
idle CPU. The stack is GPUI Kit (`gpui-kit` 0.8.1, on `gpui-pre`, a crates.io
snapshot of Zed's GPUI) with an `alacritty_terminal`-based terminal.

The owner does not want to modify Zed itself: Scryne is a reimagining centred on
managing attention. No Zed crates are used: "Since we don't need any zed crates
now, we don't need to include it." This keeps a later closed-source option open.

Target platforms: Linux (the home machine, Ubuntu) first, then macOS (the work
machine; a Mac mini at home for testing) as soon as possible: development runs
on Ubuntu and the owner pulls on a Mac to test. Windows is a later test target.

OS-specific PTY, clipboard, filesystem, notification, and packaging testing is
still necessary.

### Design answers (2026-10-30)

The owner answered the [design](design.md)'s questions; its section 12 has the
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
  added, group items in a tree rather than filter them. (Superseded on
  2026-10-31, below.)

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

### Design answers (2026-10-31)

After using the Phase 0 build, the owner made requests and answered the
design's open questions; its section 12 (fourth to ninth rounds) has
the exact words. In short:

- Projects are first class, and "Project" is the UI word. A project groups the
  folders, agents and terminals of one piece of work; several are open at once
  and projects come and go. A folder may be in two projects, and Phase 0's
  folders become the first project.
- Git goes through the git CLI. First the owner runs Git by hand in a terminal
  while Scryne shows the diff in context and which repositories changed; then
  a Git view stages, unstages, reverts and commits. gitoxide (and grit) are
  for later.
- An agent can start in its own Git worktree, so two agents can work in one
  repository.
- The Inbox and the Projects panel are the main dashboard, on the left by
  default. The Projects panel replaces the Explorer: each project with its
  agents, terminals and folders. The Inbox is attention only, so an idle
  terminal is in Projects but not the Inbox. On 2026-11-01: working agents
  are not in the Inbox either; attention resolved from either panel clears
  everywhere; the Inbox sits above Projects, sizes to its rows and minimizes
  to a one-line strip, never to nothing. A Done row stays until the owner
  types in the agent, it starts working again, or they dismiss the row.
- Fewer tabs: preview tabs; X hides a running agent or terminal and never ends
  it, and a session not ended is always found under its project. Editing a
  file in a preview tab makes it an ordinary tab, so a changed file is never
  closed by a click elsewhere (2026-11-01).
- Closing a project never loses anything (2026-11-01): it asks about unsaved
  files, and a closed project stays in the Projects panel, dimmed, while any
  of its sessions runs. A project is fully gone only once its sessions have
  ended and its files are saved or discarded.
- A plain shell can get Inbox rows, and a project with nothing needing the
  owner has no Inbox header (2026-11-01).
- Order of work: diff in context, attention, projects with the Projects panel,
  Inbox and tabs, polish, worktree agents, Git review, the Git view, then the
  rest of the attention work (shell integration for the Mac, desktop
  notifications).

### Existing agents and user choice

Run existing harnesses rather than create a new one. Preserve their own login,
subscriptions, models, and tool configuration. Do not require Scryne-specific
API tokens or a preferred commercial model service. Local-model and API-backed
experiments should also be launchable through their chosen harness.

Agent attention and completion monitoring are essential. A custom conversation
UI is optional; a good terminal with lifecycle hooks is sufficient initially.
Kitty graphics support is not a release prerequisite.

### File identity and layout

One open file panel by default. Source (Edit for code), Preview, and Diff are
modes of that file panel. Reopening focuses the existing file unless a second view is
explicitly requested.

Use the panel/group/tab terminology in the [glossary](glossary.md). Panels must be freely placeable in
tabbed groups, with splits for simultaneous visibility. Named collapsible areas
and file-driven layout configuration are desired application features.

### Markdown and scope

Source plus Preview, with comments added inline from the Preview under a label
such as `Decision:`, `Question:` or `TODO:`, or none. Decided 2026-10-30. The
owner's main activity in documents is commenting and answering questions; real
edits happen in Source. No rendered editor is planned. Graphical Mermaid editing
is low priority.

The shared core is agents, Git diffs/commits, documents, and terminal attention.
Work-only Jira/PR tooling and sandbox policy remain external initially.

### Component quality and fit

The owner wants best-in-class components that fit the workflow and MIT licensing
model. Evaluate alternatives, required features and paid boundaries, and actual
integration behavior before selecting.

### Orca as a reference (2026-11-01)

The owner found [Orca](https://github.com/stablyai/orca), an Electron agent
development environment (ADE), after Phase 0 was built. Scryne was not
designed from it. The owner keeps building Scryne for native performance and a
low memory footprint, with its Inbox and project focus, and uses Orca for ideas
and for ways to handle known problems. The [comparison](comparison.md) lists
Orca's features against Scryne's plan.

### Embedded browser: a right-dock preview (2026-11-09)

On 2026-11-01 the owner deferred an embedded browser, with two constraints:
its cost applies only while a browser is open, and it must not mean testing
the whole UI on every platform's webview. Spec 009 settles it within them
([spec](../specs/009-previews-spec.md), [answers](../specs/009-previews-questions-01.md)):

- `gpui-webview` with the platform engine (WebKitGTK on Linux, WKWebView on
  macOS), behind the `previews` build feature that the bundle and install
  scripts turn on. One reusable Browser Preview panel lives in the right
  dock, outside the ordinary tab groups; HTML source stays in the center.
- Video and audio play in the engine's own `<video>` and `<audio>`, not a
  separate player. macOS does not play `.mkv`, `.flv` or `.ogv` (accepted).
- Saved HTML is served from its project folder by a loopback server inside
  Scryne (a per-run port and root token), so its own media play; pages get
  no bridge into Scryne. Hidden media pause and stay paused.
- Linux runs Scryne as an X11 client (XWayland in a Wayland session),
  because the webview embeds only under X11.
- Engines start with the first preview; only the browser panel needs
  webview testing, through the native probes in `app/scripts/`.

Chromium through `cef-rs`, or driving the owner's own browser over the Chrome
DevTools Protocol, remain the alternatives if the webview cannot meet a need.

## Plan headlines

The [design](design.md) is the plan; these are its headlines.

- Build on the GPUI trial prototype rather than starting over.
- One Inbox panel lists everything that needs the owner: agents, repositories to
  review, and open files changed on disk. Tabs carry distinct indicators for
  needs-you, done/changed, working, and unsaved.
- Agent status from in-band terminal reports first (OSC 7501; cwd and command
  boundaries from OSC 3008 on Ubuntu and Scryne's own shell integration on
  macOS), hooks later; watch patterns stay as a labelled fallback.
- Git review: walk each chosen folder, stop at each valid `.git`, run
  `git status` with porcelain v2, list only repositories with something to
  review; poll Git metadata rather than watch worktrees. Git CLI for status,
  diffs and, from Phase 2b, staging and commits.
- Declarative JSONC configuration, including the user's own launch profiles
  (a first run writes a starter file); scripting later if needed.
- A document/session model whose lifetime does not depend on a mounted panel
  (already in the prototype).

## Not yet decided

Public/private repository visibility, the scope of the phases after Phase 0,
persistence format, crash recovery
beyond resume-on-relaunch, exact area configuration schema, cross-platform
packaging, and detailed review-state semantics remain
open.
The owner created the GitHub repository; its visibility was not verified here.

## Trial records

Trial records and Electron-era research live with each prototype:
[FlexLayout trial](../prototypes/flexlayout-trial/README.md),
[GPUI trial](../prototypes/gpui-trial/README.md).
