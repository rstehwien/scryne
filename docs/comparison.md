# Scryne and other agent development environments

Written 2026-11-01. This places Scryne among agent development environments
(ADEs) and compares its plan in detail with
[Orca](https://www.onorca.dev/) ([source](https://github.com/stablyai/orca)),
the closest existing tool, as a gap analysis: what Orca has, where Scryne
plans to match it, and where Scryne goes its own way. Orca's features come from
its README and its documentation site (`docs/site/content/docs/` in its
repository) as of 2026-11-01. These tools ship daily, so this goes stale.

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
