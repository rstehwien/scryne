# Scryne and other agent development environments

Written 2026-11-01; current workflow gap analysis added 2026-11-08.
The current section below supersedes the older feature-status tables where
they differ. The original survey is retained as dated research, not a current
implementation checklist. Actionable follow-ups live in [TODO.md](../TODO.md).

This places Scryne among agent development environments
(ADEs) and compares its plan in detail with
[Orca](https://www.onorca.dev/) ([source](https://github.com/stablyai/orca)),
the closest existing tool, as a gap analysis: what Orca has, where Scryne
plans to match it, and where Scryne goes its own way. Orca's features come from
its README and its documentation site (`docs/site/content/docs/` in its
repository) as of 2026-11-01. These tools ship daily, so this goes stale.

## Current gap analysis: low-friction IDE replacement

The owner's experience of Orca was that it got in the way of creating projects
and getting to work. Scryne's target is a minimal IDE that brings existing CLI
tools together: open existing work, edit, run commands, inspect output and
review changes with few required choices. Agents are one kind of session;
projects also support ordinary shells, research, documents and media work.

This is a documentation/source comparison, not a new hands-on Orca usability
test. Orca's official pages were checked on 2026-11-08. Its worktree model
centers on task creation, a starting ref and a worktree lifecycle, but it also
supports folder workspaces, project groups and a blank-terminal starting option.
It would be inaccurate to say Orca requires an agent or a new worktree for all
work. The inference for Scryne is to make the existing-folder path primary and
keep those extra choices out of that path. [Orca worktrees](https://www.onorca.dev/docs/model/worktrees)

### Current Scryne baseline

The original tables below treated “Built” as Phase 0 only. Since then, specs
003/004/006/007/008 added projects, repository discovery/status, attention,
changed-file navigation and tab/focus management; implementation and Ubuntu
check evidence are in their plans and [TODO's completion record](../TODO.md#completed-work-and-retained-context).
Spec 005 is implemented, with diff-width and real-work validation follow-ups.
Mac checks for 003–008 remain pending; 007/008 still lack formal review.

Source spot checks: [project creation](../app/src/workspace/new_project.rs),
[session targets](../app/src/workspace/new_session.rs),
[workspace/file routing](../app/src/workspace/mod.rs),
[actions/picker](../app/src/actions.rs),
[native images](../app/src/panels/image.rs),
[terminal resume banner](../app/src/panels/terminal/mod.rs), and
[quit behavior](../app/src/workspace/quit.rs). These establish a working base,
not feature parity or fresh platform validation. The app still owns its live
sessions; the daemon/remote architecture is proposed, not implemented.

### Gaps ranked by usefulness to this workflow

“Now” means a recommended backlog priority, not an approved implementation
phase. “Later” means useful but dependent on design or a demonstrated need.

| Area | Orca evidence | Scryne today and remaining gap | Recommendation |
| --- | --- | --- | --- |
| Open a project and start working | Worktree creation exposes project, host, starting ref and agent choices; a blank terminal is supported. [Worktrees](https://www.onorca.dev/docs/model/worktrees) | Projects support files/folders/sessions. Owner reports new projects do not become current in focus mode and a single-folder agent launch still asks for cwd. | **Now:** fix both and audit the ordinary open-folder path. No new project abstraction needed. |
| Find files and switch context | File Quick Open plus a global worktree/tab jump palette. [Navigation](https://www.onorca.dev/docs/model/quick-open) | Panel/command picker exists; unopened-file search and broader project/session navigation are incomplete. Find in files was absent from the design. | **Now:** quick open and project text search, bounded across large multi-repo trees. Text search is an independent IDE need, not inferred from Orca's filename search. |
| Use CLI output directly | Scrollback search, file/URL links and file drops into prompts. [Terminal](https://www.onorca.dev/docs/terminal) | Native terminals/profiles/splits and OSC clipboard writes exist; search and link triggers remain planned. | **Now:** search, clickable file/line links, copy/send paths and selections; fix devbox cwd. |
| Review and ask for revisions | Comments attached to diff lines can be sent to a chosen agent in one batch. [Diff annotation](https://www.onorca.dev/docs/review/annotate-ai-diff) | Diff, changed-file filtering/navigation and deleted-file review exist. Review state/Git actions/Markdown comments remain planned; code-review note handoff is missing. | **Now:** usable diff widths and finish the review loop. **Candidate:** batch notes without a new chat harness. |
| Preview what the agent produced | HTML, Mermaid, PDF, images, audio/video, CSV/TSV and notebooks are documented. [Viewers](https://www.onorca.dev/docs/editing/viewers) | Native Markdown/images exist. HTML/browser, PDF, media and structured-data views are gaps; unsupported binaries still reach a text error. | **Now:** hybrid viewer prototype and external-app fallback, driven by Cybergyre media and web prototypes. |
| Preserve live work | A PTY daemon preserves agents and scrollback across UI quit/crash, subject to daemon/host survival. [Restore](https://www.onorca.dev/docs/model/session-restore) | Layout/conversation resume exists; quit still ends app-owned processes. `scryned` is the owner's future direction. | **Later, high value:** persistent local sessions first; separate reconnect, transcript resume and output restore. |
| Find a past conversation | Browses CLI transcripts and launches supported resume commands. [Session history](https://www.onorca.dev/docs/agents/session-history) | Saved-session resume and Resume/Restart banners for restored, nonrunning agents exist; a historical session browser does not. | **Candidate:** recent sessions under each project, using existing CLI contracts. |
| Make parallel worktrees usable | Shared/copied ignored paths and setup behavior supplement worktree creation. [Worktrees](https://www.onorca.dev/docs/model/worktrees) | Phase 1d remains future; setup dependencies and multi-repo tasks need decisions. | **Later:** optional worktree creation with explicit setup/copy policy. Ordinary work must remain immediate. |
| Remote work | SSH and remote-server execution are documented. [Run anywhere](https://github.com/stablyai/orca#run-anywhere) | Existing devbox launchers work through terminals; remote projects/files/session ownership need `scryned`. | **Later:** one machine-owned protocol for local, SSH and existing containers. |
| Attention | Agent activity appears on terminal tabs and in jump results. [Terminal](https://www.onorca.dev/docs/terminal), [Navigation](https://www.onorca.dev/docs/model/quick-open) | Status/attention and focus behavior have advanced since Phase 0; Inbox integration, notifications and hooks remain. | Finish the existing plan; assess missing signals rather than adding another dashboard. |
| Browser context for agents | Design Mode transfers element context; the Orca CLI can drive browser actions. [Orca features](https://github.com/stablyai/orca#features) | No embedded browser or agent control contract yet. Rendering alone supplies neither. | **Later:** explicit copy/send context first; automation only when a concrete workflow needs it. |
| Larger agent platform | Native chat, orchestration, automations, plugins, mobile and usage/account features. [Orca features](https://github.com/stablyai/orca#features) | Mostly outside Scryne's intended minimal IDE; launch/auth/model behavior remains with the CLIs. | Deliberate exclusions or optional later ideas, not requirements for IDE replacement. |

The recommendation is to prioritize navigation, launch defaults, CLI-to-file
links, review and useful previews. These remove repeated manual work without
adding a mandatory setup workflow. Persistent sessions are a substantial
architectural project worth designing separately. Worktrees can still be a
profile default for coding agents while plain shells, existing checkouts and
research remain direct paths.

### Viewer architecture implications

The [viewer backlog](../TODO.md#file-viewers-browser-and-media) captures the
engine split, format router, isolated webview panels, external open and a
separate agent-facing text/metadata contract. Native images and Markdown already
work and should remain the baseline. The webview's platform restrictions and
the video player's GStreamer/GPUI compatibility need prototypes before promising
coverage. [GPUI Kit WebView](https://gpui-kit.com/versions/v0.8.1/docs/webview/),
[gpui-video-player](https://github.com/cijiugechu/gpui-video-player)

This changes the priority of the older “browser later” recommendation; it does
not settle the backend or amend an approved implementation spec. Likewise, the
older survey's “image viewer gap” is closed, its “restart” idea is partly built,
and daemon/remote work is now an explicit design direction rather than simply
an excluded feature. The source notes below remain useful for ideas, but new
work should be selected from the concept-based TODO.

## Fork or plugin instead of Scryne? (2026-11-09)

After setbacks with the spec 009 browser work, the owner asked whether forking
Orca or writing Orca plugins would get the wanted workflow sooner, since
Electron already solves webviews and media. Orca v1.4.214 (commit `9d0110a9`)
was cloned and its documentation, plugin reference and some source read. Orca
was not built or run, so this is not a usability retest.

**Decision (owner, 2026-11-09):** keep building Scryne on GPUI and continue
with `scryned`. Zed shows an editor, terminals, splits and remote work are
practical in GPUI. The embedded browser is the part without a proven GPUI path;
keep its scope to previews and opening the system browser so it does not
consume the daemon work.

### What Orca offers for the owner's questions

| Question | Orca | Fit |
| --- | --- | --- |
| A project with several repositories | Importing a parent folder of Git repos makes a **project group**; a **folder workspace** sits at the parent level and binds its task source to one repo. Folder workspaces make no checkout and skip `orca.yaml` setup. Worktrees stay per repo. [Worktrees](https://www.onorca.dev/docs/model/worktrees) | Partial. No single worktree for a spec spanning a DTO library, service and client. Behavior with 150+ repos under one parent is unknown |
| Docker | No "attach to my existing devbox" mode. A global per-agent command override (`agentCmdOverrides` in settings) can point an agent at a wrapper. A plugin `agent.launch.before` hook can rewrite every launch's command and environment and knows the workspace. Experimental Cloud VM recipes can start a container per worktree running Orca's server | Possible through the hook. Unverified: whether Orca's agent status hooks reach Orca from inside the container |
| SSH | Imports `~/.ssh/config` through `ssh -G`, checks `known_hosts`, supports jump hosts, uses system OpenSSH for Kerberos and FIDO2 keys. Installs a relay on the host (Linux terminals need build tools for `node-pty`). Remote terminals outlive the app, by default until explicitly ended. Opens SSH worktrees in VS Code Remote-SSH. [SSH](https://www.onorca.dev/docs/ssh) | Strong, but worktree-first: the host is chosen when creating a worktree |
| Terminals running port forwards | A **Ports** tab for SSH worktrees scans the remote's listening ports and forwards them with one click; forwards persist across restarts and reconnects. Arbitrary tunnels can be saved as global or per-project **Quick Commands** that open a terminal tab. [Terminal](https://www.onorca.dev/docs/terminal#quick-commands) | Good. No built-in attention when a tunnel dies |

### What a plugin can and cannot change

Plugins declare an `execution` level (`data`, `declarative`, `sandboxed-ui`,
`trusted-worker`). They can contribute sidebar panels (an isolated frame with
no network), palette commands, keybindings, status bar items, settings, custom
editors for file types, themes and syntaxes. A `trusted-worker` plugin runs in
a separate Node process and can call host methods: list, open and rename
workspaces; create, read and type into terminals; launch agents; open files;
run built-in commands; show notifications. Hooks cover terminal input,
workspace creation, agent launch, prompts, agent tool calls and editor save.
[Plugin authoring](https://github.com/stablyai/orca/blob/main/docs/reference/plugin-authoring.md),
[host API](https://github.com/stablyai/orca/blob/main/docs/reference/plugin-host-api.md),
[manifest](https://github.com/stablyai/orca/blob/main/docs/reference/plugin-manifest.md)

Plugins suit wrappers around Orca's workflow: devbox launch wrapping, tunnel
terminals at startup, notifications, small panels. They cannot change the
layout or pane model, the project and sidebar model, the worktree-first
creation flow that got in the owner's way, or the Markdown preview (so no
blockquote comments added from Preview). Those need a fork.

### Why a fork is costly

The `src/` tree holds about 3.9 million lines of TypeScript, and the last 50
commits on 2026-11-09 landed within about three hours. A fork that changes the
project and layout model would diverge within days, and keeping up would become
the main project. If Orca is ever retried, the cheap test is an hour with: a
plugin whose `agent.launch.before` hook wraps agents in the devbox (checking
status hooks still work), a project group over a few real repositories, and one
tunnel Quick Command.

### What Scryne can take from Orca

Orca is MIT; reuse needs its notice and a check of each file's dependencies.
Ideas worth reading before settling the daemon are collected in
[daemon architecture](daemon-architecture.md#remote-terminals-in-orca-and-zed-2026-11-09):
remote terminal leases with keep-until-reset, `ssh -G` host import, listening
port detection for tunnels and forwards, and a launch hook as the model for a
configured devbox launcher.

## Historical survey (2026-11-01)

The remaining sections preserve the original comparison and its then-current
phase/status labels. They have not all been revalidated against current Orca.

## What an ADE is

An **agentic** or **agent development environment** (ADE) is a workspace built
for running and supervising several coding agents at once. In an AI code
editor such as Cursor, the developer writes code and the AI helps from a side
panel. A CLI agent such as Claude Code works on one task at a time in one
terminal. In an ADE the agents do most of the work, in parallel, and the
developer plans, steers and reviews.

Descriptions of the category name four parts (sources: a Google search summary
on 2026-11-01, citing
[Augment Code](https://www.augmentcode.com/guides/what-is-an-agentic-development-environment)
and [Nimbalyst](https://nimbalyst.com/blog/what-is-an-agentic-development-environment/)):

| Part | What it means | In Scryne |
| --- | --- | --- |
| Isolated workspaces | Each agent gets its own worktree or container, so agents do not overwrite each other | Phase 1d worktree agents; the owner's devbox launcher |
| A control plane | One place showing every agent's state | The Inbox and the Projects panel (Phases 1a and 1b) |
| Task memory outside the chat | The goal and specification live apart from any one session | Specs, questions and plans as Markdown files in the repository |
| Diff review | The human reviews agent output file by file and chooses what to keep | Diff mode, Git review and the Git view (Phases 0b, 2 and 2b) |

The [requirements](requirements.md) describe this way of working without the
name: development through existing agents, with the human writing specs,
reviewing plans and changes, and steering sessions.

### What a vendor guide expects

[AIDEN's guide to ADEs](https://aidenapp.org/agentic-development-environment)
(read 2026-11-02) is marketing for AIDEN, a paid macOS app, but it lists what
it says an ADE must have. It treats the ADE as an agent harness inside a
workspace: a task board, a spec approved before code, a branch per agent,
optional review by a second model, and a pull request at the end. It says
nothing about several repositories in one project or about notifications.

| It expects | In Scryne |
| --- | --- |
| A branch or worktree per agent, never a shared directory | Phase 1d, worktree by default for agents (question 16). Until then the owner manages branches by hand |
| A spec gate no one can skip | Not enforced. The owner's spec workflow runs in the agent; Scryne makes the Markdown easy to read and answer (Phase 2's Preview comments) |
| Local CLIs and the user's own keys | Built: profiles run the owner's own agent CLIs, devbox included |
| One board instead of terminal sprawl | The Projects panel (spec 003) and the Inbox with per-agent status (spec 006, Phase 1b) |
| An editor, terminal, browser and Git view inside, and the CLI's MCP settings | Editor and terminal built; Git view Phase 2b; browser later; MCP settings stay the CLI's own, since Scryne runs the CLI unchanged |

Left out on purpose: analysing the repository before agents run, review by a
second model, and opening a pull request from a card. Those are harness work,
and the owner keeps merges, pushes and pull requests (levels of agent
autonomy, TODO.md). Scryne's difference from it: a project spans repositories,
several projects are open at once, and attention, not a task board, decides
what the owner looks at next.

## How Scryne relates to Orca

Scryne was designed on its own from the owner's workflow. The owner found Orca
on 2026-10-31, after Phase 0 was built, and the term ADE with it: one place to
run many coding agents while still editing files, reviewing diffs and
committing. That is what Scryne set out to be.

The owner's direction (2026-11-01): keep building Scryne, and use Orca as a
source of ideas and of ways to handle known problems. Orca is MIT-licensed, like
Scryne. Scryne stands apart through:

- **Attention first.** One Inbox for everything that needs the owner (agents,
  repositories to review, files changed on disk), with status kept separate from
  unread ([design](design.md) section 2). Orca's attention surfaces are built
  around agents and worktrees.
- **Projects across many repositories.** A project groups folders, agents and
  terminals, and spans repositories; the reference workflow has about 200
  repositories at work, and the owner's `~/src` has over 150. Seeing every
  active project in one window, without opening all of `~/src` in an editor,
  is essential. Orca's unit of work is one repository's worktree, with
  multi-repo project groups added on top.
- **Native performance.** Rust and GPUI instead of Electron: lower memory and
  near-zero idle CPU (measured in the
  [GPUI trial](../prototypes/gpui-trial/docs/results.md)). Costly features such
  as a browser should cost memory only while open.
- **Isolation in levels, chosen by the owner.** Orca launches every agent with
  its full-autonomy flag (`--dangerously-skip-permissions` and equivalents)
  and treats the worktree as the sandbox. Scryne neither adds nor blocks such
  flags: a launch profile says how an agent starts, and living dangerously is
  the user's choice. The levels, from the owner's comment of 2026-11-01:
  1. **Git worktrees**, the minimum for agents editing code safely. Whether a
     human must approve merging that work into another branch, especially the
     default branch, is optional.
  2. **A container** that keeps agents away from credentials on the host. At
     work agents run in Docker and see only what the owner allows, while
     sharing the host's source directory at the same path, so diffs and Git
     review work from the host. Scryne does not manage Docker; it works with
     the app on the host and every agent shell in the container.
  3. **A remote machine over SSH**, later: an SSH project whose files, agents
     and diffs look local to the machine running Scryne.
- **Markdown as the channel to agents.** Comments added from the Preview are
  plain blockquotes saved in the file, readable by any agent. Orca's review
  annotations on Markdown are kept by Orca and tied to source ranges.

## Stack: Orca and Scryne

| | Orca | Scryne |
| --- | --- | --- |
| Desktop | Electron, TypeScript, React, Tailwind, Radix, Zustand | Rust, GPUI Kit 0.8.1 (`gpui-pre`) |
| Editor | Monaco (VS Code's editor) plus a TipTap rich Markdown editor | GPUI Kit editor with tree-sitter; Markdown Source and Preview |
| Terminal | xterm.js with WebGL, `node-pty` | `alacritty_terminal` |
| Background work | Node event loop, a PTY daemon | GPUI's executors (`cx.background_spawn`, `cx.spawn`) and a reader thread per terminal; no tokio in the Linux build |
| Mobile | Expo / React Native companion app | None planned |
| Remote | SSH targets, self-hosted Orca server, cloud VMs, relay in `cloud/` | Agents through the owner's devbox launcher; the app stays on the host |
| Native helpers | Swift, C++, Rust, C# per OS (computer use, notifications, clipboard) | Small per-OS modules in the crate |

## Features: Orca and Scryne

Scryne column: **Built** is in Phase 0 on `phase-0`; a phase name refers to
[design](design.md) section 10; **Not in MVP** is listed there as out of scope;
**Not planned** appears nowhere in the plan. The Gap column is a first reading
for the owner to confirm or change.

### Agents and sessions

| Orca feature | Scryne | Gap |
| --- | --- | --- |
| Runs any CLI agent in a terminal; picker of 30+ known agents | Built: user-defined launch profiles with icons and labels | None. Orca's agent list is a source for starter profiles and resume flags |
| Agent state from OSC titles and its own managed hooks: working, waiting on you, done, blocked, idle | Phase 1a: OSC 7501 and 3008, BEL and watch patterns; Phase 3b: hooks | Matched by plan. Orca relies on hooks; Scryne starts in-band |
| Hook endpoint written to a file and re-read on every hook call, so agents reach Orca after it restarts | Phase 3b: socket and hooks | Borrow the idea: a long-lived PTY must find the current socket |
| Restart chip when an agent exits | Phase 1a shows `exited`; restart is in the state table | Small: a one-click restart on the tab |
| Quit and relaunch: layout, splits, scrollback and focused tab restored | Built: warn on quit, then resume each agent's conversation | Partial: scrollback is not restored |
| A PTY daemon keeps agents running after the app quits or crashes | Not in MVP (no supervisor) | Deliberate for now; revisit if crashes cost work |
| Agent hibernation: stop idle, finished, hidden agents and resume them on return | Not planned | Worth considering at 10–30 agents; Scryne already has the resume flags |
| Agent session history: browse and resume past sessions from each agent's transcripts | Not planned | Gap. Fits the Projects panel |
| Native chat view for some agents, switchable with the terminal | Not planned (a terminal is enough) | Deliberate |
| Account hot-swap and usage and rate-limit tracking for Claude and Codex | Not planned | Gap, low priority |
| Orchestration: runs, tasks, supervised workers, decision gates | Not planned (no new harness) | Deliberate |
| Scheduled automations | Not planned | Out of scope |

### Attention

| Orca feature | Scryne | Gap |
| --- | --- | --- |
| Agent-finished notifications: system, sound, chip | Phase 1a tab badges; Phase 1e desktop notifications | Matched by plan. Orca has custom sounds |
| Header bell with unread across worktrees; mark unread | Phase 1b Inbox; Phase 1a unread | Matched. Scryne separates status from read |
| Agents feed: a threaded, chronological feed with response previews | Phase 1b Inbox (attention only, not a history) | Consider a short preview of the agent's last message in Inbox rows |
| Agent dashboard: kanban of Needs You, Working, Done, Idle, with search and filters | Phase 1b Inbox and Projects panel; Phase 1c second filtered Inbox | Matched in purpose. Orca's columns are a layout to compare |
| Dock badge with the unread count | Phase 1e | Matched by plan |
| Attention from repositories, files changed on disk, tunnels and password prompts | Phases 1a, 2 and the watch patterns | Scryne goes further |

### Worktrees and repositories

| Orca feature | Scryne | Gap |
| --- | --- | --- |
| Worktree per task: create in the background, start-from picker, archive or delete | Phase 1d: start an agent in its own worktree | Partial. Orca is a reference for the lifecycle |
| Shared and copied gitignored paths for new worktrees (`orca.yaml`, `.worktreeinclude`) | Not planned | Gap for Phase 1d: a new worktree lacks `.env` and dependencies |
| Worktree setup hooks (`pnpm install`, `direnv allow`) | Not planned | Gap for Phase 1d |
| Multi-repo project groups and folder workspaces | Built (folders); Phase 1b projects | Scryne's core |
| Sleep a worktree | Not planned | Low priority |
| Repository overview of what needs review across many repositories | Phase 2 | Scryne goes further |

### Review and Git

| Orca feature | Scryne | Gap |
| --- | --- | --- |
| Diff viewer with file tree, scoping and word wrap | Built: Diff mode; Phase 0b: diff in context; Phase 2: review | Matched by plan |
| Annotate AI diff: line comments sent to an agent as one batch | Not planned for code (Markdown comments in Phase 2) | Gap worth considering: send review notes to a chosen agent |
| Attribution: gutter marks on lines an agent wrote | Not planned (requirements say not to label external edits as AI without evidence) | Possible after Phase 3b hooks supply evidence |
| Commit, push, open a PR; per-repo AI commit recipes | Phase 2b: stage, unstage, revert, commit with an editable suggested message; push not in MVP | Partial by design: at work the human commits and opens the PR |
| GitHub PRs, issues and Actions; Linear and Jira | Not initial requirements | Deliberate |

### Editing and files

| Orca feature | Scryne | Gap |
| --- | --- | --- |
| Monaco editor with autosave, multi-cursor, minimap | Built: GPUI Kit editor, syntax highlighting, no language servers | Matched for the stated need |
| Rich Markdown editor: slash menu, tables, `[[` links, table of contents | Source and Preview, no rendered editor | Deliberate. A table of contents in Preview is cheap |
| Review annotations on rendered Markdown | Phase 2: inline comments from the Preview, saved in the file | Matched, done differently |
| Viewers: HTML, Mermaid, PDF, images, CSV, notebooks | Built: Markdown Preview, including its images | Gap for image, PDF and CSV files of their own, low priority |
| File explorer with Git status; drag files and images into an agent prompt | Built: Explorer with Git status (becomes the Projects panel) | Drag into a terminal is a small gap |
| Quick open across worktrees, files, agents and commands | Phase 3f (files in one repository); open-panel picker in the requirements | Partial |

### Terminal

| Orca feature | Scryne | Gap |
| --- | --- | --- |
| Splits, tabs, tab groups, drag to split | Built: groups, tabs and splits in areas | Matched |
| Scrollback search | Phase 3j | Matched by plan |
| Link actions | Phase 3a: path and URL links | Matched by plan |
| OSC 52 clipboard for TUIs | Built: OSC 52 writes reach the clipboard | None for copy; reads not checked |
| Ghostty and Warp theme import | Not planned | Low priority |
| Floating terminal; Quick Commands | Not planned | Low priority |

### Browser and other surfaces

| Orca feature | Scryne | Gap |
| --- | --- | --- |
| Built-in Chromium browser scoped to a worktree, with profiles and viewport emulation | Not an initial requirement; deferred ([decisions](decisions.md)) | Deliberate for now |
| Design mode: click an element to send its HTML, CSS and a screenshot to the agent | Not planned | Depends on the browser decision |
| Browser automation from the CLI (`snapshot`, `click`, `fill`) | Not planned | Agents can drive a browser through their own MCP tools |
| Computer use of desktop apps | Not planned | Out of scope |
| `orca` CLI that agents use to drive Orca | Phase 3b: `scryne` CLI, ingest only | Partial by design |
| Mobile companion and remote servers | Not planned | Out of scope |
| Settings UI | JSONC configuration | Deliberate |
| Telemetry, opt out | None | None |

## Other tools

Checked on GitHub on 2026-11-01: each repository exists, with the language and
licence GitHub reports and its star count that day as a rough measure of use.
Features come from each README and were not tried. Ideas can come from any of
them; code can be reused only from the MIT and Apache-2.0 ones, since Scryne is
MIT.

### Closest to Scryne

| Tool | Stack, licence, stars | Why it matters to Scryne |
| --- | --- | --- |
| [Arbor](https://github.com/penso/arbor) | Rust on GPUI 0.2.2 (Zed's crates.io GPUI); MIT; 837 | The same stack. Repositories, worktrees, terminals, diffs, agent working and waiting dots, and a daemon that keeps sessions across restarts. The first place to look for how a GPUI app solves a problem Scryne has |
| [herdr](https://github.com/herdrdev/herdr) | Rust, a terminal multiplexer and server; Apache-2.0; 47,250 | Every pane marked working, blocked or idle; sessions survive closing the client; agents drive it through a socket and CLI. Runs inside an existing terminal |
| [cmux](https://github.com/manaflow-ai/cmux) | Swift on Ghostty, macOS only; 28,633 | Already the [requirements](requirements.md)' interaction reference: vertical tabs and notifications for agents |

### Tasks next to agents

Several ADEs put a task board beside the agents, the "what do I need to do"
half that attention alone does not cover.

| Tool | Stack, licence, stars | Approach |
| --- | --- | --- |
| [Lanes](https://github.com/lanes-sh/app) | Native macOS app, source not in the repository; 276 | An issue board where each card holds its agent terminals, a worktree and the diff; cards move through Planning, Implementation, Review and Done |
| [kandev](https://github.com/kdlbs/kandev) | Go binary serving a web UI; AGPL-3.0; 1,046 | Kanban and pipeline views with workflows, agent profiles and review gates; "humans stay in control" |
| [Vibe Kanban](https://github.com/BloopAI/vibe-kanban) | Rust server, TypeScript web UI; Apache-2.0; 28,551 | Kanban issues that start agent workspaces; inline diff comments sent to the agent. Its README says it is sunsetting |
| [Kiro](https://kiro.dev/) | Amazon; built on VS Code; proprietary | Spec-driven: a feature description becomes a spec, then agents carry it out step by step. Close to the owner's spec-driven workflow |

### Other desktop ADEs

| Tool | Stack, licence, stars | Notes |
| --- | --- | --- |
| [Emdash](https://github.com/generalaction/emdash) | TypeScript; Apache-2.0; 6,138 | Parallel agents, each task in its own worktree |
| [Paradev](https://github.com/ParadevAI/Paradev) (formerly Superset) | TypeScript; 15,813 | Many agents in parallel with your own subscriptions |
| [Nimbalyst](https://github.com/nimbalyst/nimbalyst) (formerly [Crystal](https://github.com/stravu/crystal)) | TypeScript; MIT; 2,011 | Parallel sessions in worktrees; WYSIWYG Markdown and mockups shared with the agent |
| [Aperant](https://github.com/AndyMik90/Aperant) (formerly Auto Claude) | TypeScript; 14,585 | Describe a goal; agents plan, implement and validate it |
| [Localix](https://github.com/rsaryev/localix) | TypeScript; MIT; 24 | Small; local or remote models linked to the editor, browsers and sandboxes |
| [AIDEN](https://aidenapp.org/) | macOS app; proprietary, paid tiers | Task board, approved spec per task, worktree per agent, optional AI review, pull request from the card; runs the user's Claude Code or Codex CLI |
| [Warp](https://www.warp.dev/) | Proprietary terminal turned ADE | Credited in some write-ups with starting the category; cloud workspace and background agents |

### Terminal tools

[Claude Squad](https://github.com/smtg-ai/claude-squad) (Go, AGPL-3.0, 8,714)
and [agent-deck](https://github.com/asheshgoplani/agent-deck) (Go, MIT, 1,190)
manage many agent sessions from one TUI.

[awesome-ade](https://github.com/kyrolabs/awesome-ade) keeps a longer list by
category, including tmux-native orchestrators, sandboxes, and spec and task
layers.

## Ideas to take to the plan

In rough order of value to Scryne's plan. None is decided.

1. **Hook endpoint file** (Phase 3b): write the socket path to a known file and
   have the hook re-read it on every call, so agents keep reporting after
   Scryne restarts.
2. **Worktree setup** (Phase 1d): shared or copied gitignored paths and a setup
   command, so a new worktree can build.
3. **Send review notes to an agent** (Phase 2 or later): gather comments on a
   diff into one prompt and type it into a chosen agent's terminal on the
   owner's click.
4. **Last-message preview** in Inbox rows (Phase 1b).
5. **Agent session history** under each project, with Resume (after Phase 1b).
6. **Hibernation** of finished, hidden, resumable agents (Phase 3, if memory
   with 20–30 agents calls for it).
7. **Restart** on an exited agent's tab (Phase 1a or 1c).
8. **Read Arbor** before solving a GPUI problem from scratch: its terminal,
   diff and daemon code is MIT and on GPUI. It uses `gpui` 0.2.2, not
   Scryne's `gpui-pre` 0.3.10, so APIs differ and code needs porting.
9. **What's next per project** (after the MVP, if at all): see the
   [requirements](requirements.md). Lanes and kandev show a board; a lighter
   start is reading the open plan's unchecked items into the Projects panel.
10. **Branch on each session row** (after spec 006 tracks the cwd): AIDEN's
    board shows which branch each agent owns. While the owner manages
    branches by hand, the branch beside an agent's row in the Projects panel
    would show at a glance which agents share one.
