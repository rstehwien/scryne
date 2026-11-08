# Scryne to-do

Written 2026-11-01, at the end of a design session. For a new session, start
with [docs/handoff.md](docs/handoff.md); this list is what to pick up.

## State when this was written

- Phase 0 is built (specs 001 and 002) on branch `phase-0`. That branch,
  with the design sessions of 2026-10-31 and 2026-11-01 and the ADE analysis
  (`docs/comparison.md`), was merged into `main` and pushed on 2026-11-01.
  Pushing was allowed that once; the standing rule is still that the owner
  pushes.
- The owner's first Mac pull passed on 2026-11-02 (66b525b, merged into
  `phase-0`): the window, `devbox claude` and `devbox copilot` profiles,
  rename, Cmd+K and quit-and-restore work. Next is the work-ready path below.

## Decide

- [x] **Question 11: keeping a tunnel quiet in the Inbox** (design section 13).
  The recommendation covers `monitor`, exits, and a watch rule `until` for the
  Okta prompt. Answer it before reviewing spec 006, since accepting it adds
  `until` to spec 006 R2.4. Have the tunnel script's real lines ready: what it
  prints before opening the browser for Okta, and once signed in.
- [x] **Question 12: can a project be empty?** (section 13). The
  recommendation is no: a project always holds a folder or a session. While
  answering, settle the [requirements](docs/requirements.md) line "Allow
  ungrouped sessions and later association with a project": under the
  recommendation every session belongs to a project.
- [ ] **The context rail** on the right (section 6, the right-dock bullet,
  marked [proposal]; Phase 2b, about one more day): the focused session's
  cwd, branch, worktree and repository changes. Accept, change or drop it.
- [ ] **ADE ideas** in [docs/comparison.md](docs/comparison.md), "Ideas to
  take to the plan": choose which go into the design and which phase. None is
  decided yet. The planned new session is for this and the comparison.
- [ ] **Question 16: worktrees by default** (design section 13). The owner's
  direction (2026-11-01): AI work branches by default and likely gets a
  worktree, research needs none, folders outside Git and two agents in one
  place get warnings. The recommendation: agent profiles default to a new
  worktree, `"worktree": false` for research profiles, **git init** offered
  outside Git. Worktrees across a project's repositories wait for the Kepler
  research below.
- [ ] **Question 17: workspace folders after projects, and one Scryne**
  (design section 13). Folders belong only to projects from Phase 1b; state
  stays in the XDG and Application Support directories; a second launch hands
  its folders to the running Scryne and exits (Phase 1c).
- [ ] **Proposals waiting on the owner** (end of design section 13): P1–P14
  in one list by phase. Mark only the ones to change, if the recommendation
  that unmarked ones are accepted at their spec's review stands.
- [ ] **Fold questions 11 and 12** into the design: 11 during spec 006's
  review (its "If accepted" list), 12 with the Phase 1b spec. The owner's
  answer to 12 adds that a project's folder may be just a file.
- [ ] **Levels of agent autonomy** (owner, 2026-11-01; design section 12,
  tenth round; [requirements](docs/requirements.md)). Separate from isolation
  levels: what an agent may do on its own (commit, merge, push) and where a
  human gate sits. Home: agents implement whole specs and commit on a branch,
  maybe push later. Work: agents could commit too, with the human guarding a
  squashed merge, the push, and the hand-made PR to the default branch.
  Decide how a profile or project states its level, and what Scryne shows or
  guards at each gate. Decide it together with worktrees by default (above).
- [ ] **The embedded browser**, later ([decisions](docs/decisions.md),
  "Embedded browser: later"): `wry`, `cef-rs`, or driving the owner's browser
  through the Chrome DevTools Protocol.

## Research

- [ ] **Agentic software factories and agentic development security.** A
  Google search went off the rails; start fresh. What the terms mean and who
  uses them, how the security side works (sandboxing agent actions, policy
  that intercepts tool calls, reviewing code agents write), and what bears on
  Scryne's levels of isolation. Write the result under
  `prototypes/` or as a new section of `docs/comparison.md`, as the docs rule
  allows. Prompt: `Use the deep-research skill to research agentic software
  factories and agentic development security, and how they relate to Scryne
  (docs/comparison.md, docs/requirements.md "Host and sandbox coexistence")`.
- [ ] **Kepler and tasks across repositories.** GitKraken's
  [Kepler](https://gitkraken.com/blog/introducing-kepler-the-delivery-engine-for-agent-driven-development)
  treats a task, not a repository, as the unit: one task holds branches in
  several repositories (say a DTO library, a server and a client). Scryne's
  projects already span repositories, but a Phase 1d worktree is one
  repository per agent. One question to answer: should **In a new worktree**
  be able to make worktrees in several of a project's repositories on one
  branch name, and where does the agent's cwd sit then? Kepler is closed
  source and free to try; read its pages and watch a video or two, about an
  hour, before Phase 1d, not before. The owner's idea (2026-11-01): New
  project… could make a worktree in each Git repository it picks, so the
  project is the task. Question 16 has the open part. Search notes in
  `tmp/spec-driven-ADE.md` (untracked).
- [ ] **Remote Scryne: drive one machine's Scryne from another** (owner,
  2026-11-03; future work, not planned). The owner works on the Ubuntu
  machine over remote desktop from the personal and work Macs, and remote
  desktop draws badly and sometimes repeats typed characters. The goal is that
  Scryne on the Mac connects to the Scryne on the Ubuntu machine, and that
  machine's projects show in the Projects list beside the local ones. They
  work exactly as if local (files, sessions, agents, diffs, Git status) and
  their sessions keep running there. They disappear from the list on
  disconnect and come back on reconnect. SSH to a machine without a GUI should
  work the same way. This points to a Scryne agent (a daemon) that owns
  projects, sessions and file watching, with the window as a client of it.
  Locally the window may be a client of a local agent too, so that local and
  remote are one code path. The owner's framing (2026-11-03): a
  **workspace** is a machine running the Scryne agent. The window connects to
  one or more workspaces, the local one included, and each workspace's agent
  manages its own projects. The window would then hold only its own layout.
  Today "workspace" names the window (`Workspace`) and the projects file
  (`workspace.json`), so taking the word for this means renaming those.
  Decided by the owner (2026-11-03): the agent survives disconnects. Each
  machine has one agent, and every window reconnects to it and resumes where
  it was, the way `emacsclient` resumes a running `emacs --daemon`. Only the
  machine going down loses the sessions. The agent is a separate process
  locally too, so closing the window never closes sessions; it should feel
  like `emacsclient`, not `emacs`. The first window starts the agent if none
  is running. Stopping the agent is easy but deliberate: a command in the
  window and on the command line, which says which sessions it will end.

  The owner's machines, each one a workspace:

  | Machine | Role | Drives |
  | --- | --- | --- |
  | Ubuntu desktop | most development | itself |
  | Personal Mac mini | other things; reaches Ubuntu by remote desktop today | itself, Ubuntu |
  | Work Mac laptop | work projects | itself, Ubuntu, work EC2 instances, its devbox container |
  | Work EC2 instances | development work has talked about, headless | (driven from the work Mac) |
  | devbox container on the work Mac | sandboxed development | (driven from the work Mac) |

  A workspace's paths are its own. The window never assumes that a path in a
  container or on another machine exists on its own machine. An agent inside
  the devbox container would make that container's sessions start in its own
  directories, which is the devbox follow-up below, solved in general.
  Things to settle:
  - the protocol: one protocol over any byte stream, with each transport only
    opening the stream:

    | Transport | For | Stream |
    | --- | --- | --- |
    | local | the window's own machine | a Unix socket (a named pipe on Windows) |
    | Docker | the devbox container | `docker exec -i` into the container, the agent on stdin and stdout (Zed's dev containers run its server this way) |
    | SSH | EC2 instances, the Ubuntu desktop from a Mac | `ssh host scryne-agent --stdio`, or a socket forwarded over SSH |

    Also how a client authenticates beyond what SSH and Docker already give;
    and how the agent binary gets onto a machine and is kept at the window's
    version (Zed uploads its server on connect);
  - containers: Zed reads the project's `.devcontainer/devcontainer.json`,
    builds and starts the container with the devcontainer CLI, then runs its
    server inside over `docker exec`. The work devbox already makes and runs
    its container, so Scryne attaching to a running container comes first;
    starting containers from `devcontainer.json` can wait;
  - what moves into the agent (the `Sessions` global and the shared listing,
    watching and Git status per directory) and what stays in the window;
  - how a remote project is marked and named when two machines hold the same
    path;
  - how it fits question 17's single Scryne.

  References: Zed's remote development, VS Code Remote-SSH, Orca's SSH targets
  and Arbor's remote daemon ([comparison](docs/comparison.md)). Research
  before any spec.

## Experiment

- [ ] **Sub-agents and background tasks.** How does Claude Code behave while a
  sub-agent or background task runs? Claude Desktop sometimes shows it under
  the main agent and sometimes shows nothing while the prompt is back. Check
  what OSC 7501 reports then (`working`, `idle` or `done`) in a Scryne
  terminal, and whether a Done row would appear too early. The design's hook
  table keeps a session `working` while `background_tasks` is non-empty, but
  only from Phase 3; the 7501 path has no such signal.
- [ ] Phase 0's probe facts (section 13): each agent's `--help` on the Mac,
  whether `agy` accepts a conversation id at launch, and whether OSC 7501
  passes through devbox.

## Build, in order (design section 10, The work-ready path)

The goal is to move to Scryne at work after about 3–4 days. Each spec is
written when its turn comes, against the code as it stands.

A spec's by-hand checks close it when they pass on either machine: Ubuntu
(`scripts/linux-check.sh`) or the Mac (`scripts/mac-check.sh`). The other
machine's run waits for its next pull, under its own follow-ups below, and
never holds a commit, a push or the next spec.

- [x] **Spec 003, projects lite** (part of Phase 1b). Built 2026-11-03 on
  `phase-0` (`specs/003-projects-plan.md`, every phase done); the owner
  tried it on Ubuntu. Not yet tried on the Mac.
- [x] **Spec 004, status on repository rows** (P12's dot and counts, plus
  repository discovery, part of Phase 2, about 1.5 days). Built and
  reviewed (`specs/004-repo-status-final-review.md`, phase 05 fixed its
  findings); checked on Ubuntu with `scripts/linux-check.sh` on 2026-11-07.
- [ ] **Spec 005, diff in context** (Phase 0b, about half a day, lightweight).
  Built 2026-11-03 on `phase-0` (`specs/005-diff-plan.md`, its one phase
  done); the owner has looked at it, and has not yet used it on real work.
  Follow-up: the Side by side columns are too wide (gpui-kit halves the
  wider of the longest line and the panel).
- [x] **Spec 006, attention** (Phase 1a, about 2 days). Built and
  reviewed (`specs/006-attention-final-review.md`); checked on Ubuntu with
  `scripts/linux-check.sh` ("Agent status") on 2026-11-07. Still to do:
  tick Phase 1a's acceptance in `docs/design.md` for what passed.
- [x] **Spec 007, changed files** (part of Phase 2, about 1–2 days). Built
  2026-11-07 (`specs/007-changes-plan.md`, four phases, evidence in each):
  a Changed only toggle in the Projects panel, a Diff-only view for deleted
  files, and Next and Previous file across a project. Checked on Ubuntu
  with `scripts/linux-check.sh` ("Changed files") on 2026-11-07; no formal
  review.
- [x] **Spec 008, tab management** (part of Phase 1b, about 2–3 days).
  Built 2026-11-07 (`specs/008-tabs-plan.md`, three phases, evidence in
  each): preview tabs, focus mode with pins, a tab menu with bulk close, and
  only unsaved files asking on close. Checked on Ubuntu with
  `scripts/linux-check.sh` ("Tabs") on 2026-11-07; no formal review.
  When the Inbox lists rows, a click on one makes its project current (spec
  008 R4.3 and R4.6); focus mode never filters the Inbox.
- [ ] Then use Scryne at work and let daily pain pick the order. The default
  is the rest of Phase 1b (6–7 days less projects lite), 1c, 1d, 2, 2b and 1e.

## Mac follow-ups (first Mac pull, 2026-11-02)

- [ ] **Next Mac pull: run `scripts/mac-check.sh`.** It covers specs 003 to
  008, checked so far only on Ubuntu. A failure goes on this list as a Mac
  follow-up; it reopens no spec.

- [ ] **devbox opens Claude in its own directory.** A new `devbox claude`
  session is given a host directory, but Claude starts in devbox's default
  directory, so the owner types `/cd` every time. The host directory never
  reaches the container. Find out what devbox accepts (a flag, an
  environment variable, a working-directory mapping) and pass the session's
  directory through the profile. Hits every work session; worth doing early.
- [ ] **A file can still open beside the Explorer.** `center_target_group`
  now picks only center groups holding a terminal or file, but with none,
  `place()` falls back to the region's first group, which may be the
  Explorer's. Make a new center group instead.
- [ ] **Cmd+B with the Explorer moved right:** confirm whether it was in the
  right dock or a split of the center area.
- [ ] **Shift+drag to copy past Claude's mouse capture:** the owner has not
  confirmed it works on the Mac; it is a bug if it does not.
- [ ] **Terminal tooltip shows the launch directory**, not the current one.
  Following the shell's cwd comes with spec 006 (OSC 7 and 3008); a devbox
  session still cannot report its cwd from inside the container.
- A `block v0.1.6` future-incompatibility warning comes from a dependency;
  nothing to do now.

## Ubuntu follow-ups (first `scripts/linux-check.sh`, 2026-11-03)

- [ ] **The last tab of a dock cannot be dragged out.** The bottom area's
  only shell cannot be dragged to the center. gpui-base forbids it so a dock
  never empties by drag (`TabGroup::draggable` is
  `!is_locked && !is_last_panel` in `gpui-base` `dock/tab_group.rs`).
  `DockArea::move_panel` has no such rule. Add Move to Center / Left / Right /
  Bottom to a tab's right-click menu and the palette, collapsing the emptied
  dock, or ask upstream for the drag.
- [ ] **A default area for each kind of panel.** The areas are center, left,
  right and bottom (the bottom one is Utilities). Profiles already choose
  theirs (`"area"` in `settings.jsonc`: the starter puts terminals at the
  bottom and agents in the center). Files always open in the center, and the
  Projects panel and Inbox go left only through Reset layout. Add the same
  setting for files, Projects and the Inbox, and have Reset layout follow it.
- [x] **Tree expansion is restored** (2026-11-03): the layout saves the
  collapsed projects and each item's expanded folders when they change, and a
  relaunch restores them (`projects.expansion` in the trial).
- [x] **The window's size and state are restored** (2026-11-03): saved in
  `layout.json` when they change, and the next launch opens with them
  (`projects.window-size`). On Wayland only the size and maximized state
  come back; the compositor chooses the place.
- [x] **Images open in an image tab** (2026-11-03): PNG, JPEG, GIF, WebP,
  SVG, BMP, TIFF, ICO and PNM, scaled down to fit, read again when the tab
  is shown after the file changed (`files.image`). Other binary files still
  fail with "not UTF-8 text".
- [ ] **R2.9's link reveal has no trigger.** `Workspace::reveal_path` works
  and the trial checks it, but terminals have no clickable links yet and a
  Markdown preview link opens the file without revealing it.

## Ideas for later (owner, 2026-11-04)

Not designed yet. Each needs a design pass before it gets a spec.

- **`scryned`, a rootless daemon.** It keeps sessions alive and does the
  monitoring; the `scryne` UI does all the presentation. A workspace is the
  set of projects on one machine or container that a `scryned` manages,
  reached locally, over SSH, or in a Docker or Podman container; one UI can
  open several workspaces. A UI connects, subscribes to notifications, and
  tells `scryned` which files and folders it is looking at. File editing
  stays local: `scryned` hands the UI a local path and handles whether the
  file is really local or a downloaded copy. Containers are not a concern
  yet. Open: how to stream terminal I/O; how to stay snappy; several UIs on
  one `scryned`. Touches design section 3 (quitting, and the supervisor
  listed under Not in the MVP) and open question 3 (agents and quitting).
- **Focus mode** is now part of spec 008, tab management.
- **Find in files** could use ripgrep's crates (`grep-searcher`,
  `grep-regex`, and `ignore` for the walk). Nothing in the design plans a
  text search yet.

## Not to forget

- The resize redraw both trials saw is bash behaviour, not the terminal's.
- [RepoSwarm](https://github.com/reposwarm) (open source) crawls many
  repositories into one set of Markdown architecture notes agents can read.
  Not for Scryne: a separate line of inquiry for understanding the work
  architecture without cloning every repository; needs a security review of
  what it exposes first.
- The VS Code hang on pasting a short clone path is still unexplained; do not
  treat it as a large-paste problem.
