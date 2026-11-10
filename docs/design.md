# Scryne design: attention-first workspace on GPUI

Date: 2026-10-30. Prototype: `prototypes/gpui-trial` on branch `gpui-trial` at `d3086e9`. The trial's results are in [GPUI trial results](../prototypes/gpui-trial/docs/results.md), and how this design was reached is in [GPUI design process](../prototypes/gpui-trial/docs/design-process.md).

This is Scryne's plan. The owner's decisions are listed under Status and recorded in their own words in section 12. Everything else, including the scope of the phases after Phase 0, is a recommendation that the owner can change. Phase 0 is built (specs 001 and 002, branch `phase-0`); the owner's first Mac pull passed (2026-11-02). Next comes the work-ready path (section 10): spec 003 (projects lite), spec 004 (status on collapsed repository rows), spec 005 (diff in context, Phase 0b) and spec 006 (attention, Phase 1a); after that the owner uses Scryne at work and daily pain picks the order. Question 11 is folded into spec 006, and question 12 is answered and waits to be folded in with Phase 1b; questions 16 and 17 are open, and the proposals that wait on the owner are listed at the end of section 13.

## Status

### Decided by the owner

- **Platform: GPUI.** In the owner's words: "I'll go with the gpui based tool rather than electron." Scryne is built on gpui-kit =0.8.1, which pins gpui-pre =0.3.10.
- **Platforms: Linux and macOS.** The home machine is Ubuntu; the work machine is a Mac, and there is also a Mac at home. Windows is a later test target (a home machine exists), so core code stays portable. Sections 3 and 10.
- **Markdown:** Source plus Preview, with **inline comments added from the Preview** under a label such as `Decision:`, `Question:` or `TODO:`, or none. Real edits happen in Source. No rendered editor is planned. Section 7.
- **Only agents started inside Scryne are monitored.** The owner will switch to Scryne fully once the basics work. Section 2.
- **Quitting:** warn, then resume each agent's conversation on relaunch. This covers Claude Code, Codex, Copilot, pi and Antigravity, not just Claude. Section 3.
- **Review counting:** uncommitted changes, untracked files and unpushed commits all count. Gitignored files do not, but an open ignored file that changes on disk still gets the tab notice. Section 4.
- **Hook installation:** Scryne may offer to edit each agent's settings file, showing the diff first. Section 3.
- **No Zed crates.** None is needed now. Section 8.
- **Projects are first class** (2026-10-31), and "Project" is the UI word. In the owner's words, a project "contains a collection (0 or more of each) of folders, agents, terminals, etc.", and projects "come and go as new ones arise and old ones finish". Closing a project never loses a running session or an unsaved file (2026-11-01). Section 1.
- **Git through the git CLI** (2026-10-31). First the owner runs Git by hand in a terminal while Scryne shows the diff in context (Phase 0b) and which repositories changed (Phase 2). Then a Git view stages, reverts and commits (Phase 2b). gitoxide is for later. Section 4.
- **An agent can start in its own Git worktree** (2026-10-31), so two agents can work in one repository. Section 3.
- **Every terminal and agent shows an icon and a label**, and launch profiles define how a session starts (`claude`, `devbox claude`, `tunnel-bastion.sh`). **Profiles are configurable, not hardcoded**: any user defines their own for a plain terminal, an agent, or a script or program. Section 3.
- **The owner picks the folders** Scryne opens, possibly several, and **closes** one when it is no longer relevant. Nothing assumes `~/src`. Section 1.
- **Sandbox paths match the host's.** The work devbox mounts the Mac's `~/src` at `~/src`, so no path mapping is needed. Section 3.
- **Antigravity** runs as `agy` and resumes with `agy --conversation <id>`. Section 3.
- **The Inbox and the Projects panel are the main dashboard**, on the left by default (2026-10-31). The Projects panel replaces the Explorer. The Inbox is attention only: "if you don't need attention you aren't there", so an idle terminal is in Projects but not the Inbox. A plain shell can get Inbox rows, and a project with nothing needing the owner has no Inbox header: "the inbox should only be for things that need human input" (2026-11-01). Working agents are not in the Inbox, and attention resolved from either panel clears everywhere. The Inbox sits above Projects, sizes to its rows and minimizes to a one-line strip, never to nothing (2026-11-01). Sections 2 and 6.
- **Fewer tabs** (2026-10-31). Preview tabs for files, diffs, the Git view and sessions; X hides a running agent or terminal and never ends it, and a session not ended is always found under its project. Editing a file takes it out of the preview tab, so a changed file is never closed by a click elsewhere (2026-11-01). Section 6.
- **Order of work** (2026-10-31): diff in context (0b), agent status and attention (1a), projects (1b), polish (1c), worktree agents (1d), Git review (2), the Git view (2b), then the rest of the attention work (1e: shell integration for the Mac, desktop notifications, counts in the window title). Section 10.
- **Ubuntu first, the Mac as soon as possible.** Sessions run on the Ubuntu machine; the owner pulls on a Mac, the personal Mac mini for testing, to test and debug. Section 10.

### What the owner asked for

| Need | Owner's words | Where it is handled |
| --- | --- | --- |
| Speed | "something ready quickly so I can start using it and refine it as I go" | Section 10: small phases, each usable daily |
| Attention | "I need to see everything that needs attention in one place and make it clear when looking at individual panels that a tab need attention or had some change" | Sections 2 and 5: one Inbox panel and tab indicators |
| Identity | "I imagine a sea of terminals without any identifier being confusing." | Section 3: profiles, icons and labels |
| Own profiles | "it needs to be configurable as I (or another user) adds their own shells for just a terminal, running an agent, or running a script/program" | Section 3: profiles are user data |
| Folders | "we should let the user pick the directory, maybe multiple directories"; "should be able to close one when no longer relevant" | Section 1: workspace folders |
| Projects | "I work on multiple projects at a time and those projects involve one or more repos (could even be all repos at work with ~/src), one or more agents, and one or more terminal windows" | Section 1: first class; grouping, never hiding; built in Phase 1b |
| Configuration | "gpui-shell from the kit might let us do wezterm like customizations with code. But I'm also good with declarative json config." | Section 9 |

### Recommendations in this document

None of these is decided, and each is cheap to reverse. Every threshold, key binding and module name below is a proposal until built.

- **Model.** Stable keys, derived attention, grouping through `group_path`: by repository now, by project and then repository once projects are built (section 1).
- **One Inbox panel** for everything that needs the owner: agents, repositories to review, and open files changed on disk.
- **OSC 7501 is the main agent status source.** The shell supplies the cwd and command boundaries: OSC 3008 on Ubuntu, and Scryne's own shell integration (OSC 7 and 133) on macOS. Hooks add detail later. Watch patterns stay, labelled as weak.
- **Git:** discovery stops at a valid `.git`; status uses porcelain v2; refresh by polling, not inotify.
- **Configuration:** declarative JSONC.

### Evidence labels

| Label | Meaning |
| --- | --- |
| [read] | Read in the prototype at `d3086e9` or in the cargo registry sources while writing or reviewing this document |
| [measured] | Measured in this round's Git research on this machine. Fixture numbers are warm cache on tmpfs |
| [ran] | Observed by running a tool on this machine, in research or review |
| [docs] | Vendor documentation, as reported in research |
| [unverified] | Nobody has checked it, including inferences |
| [proposal] | A design choice that has not been built |
| [estimate] | Agent-assisted working days, not measured |

What was read and run behind these labels is listed in [What was checked for this document](../prototypes/gpui-trial/docs/design-process.md#what-was-checked-for-this-document).

## 1. Organizing model

### Stored objects

| Object | Stable key | Owner | Today |
| --- | --- | --- | --- |
| Workspace folder (root) | canonical path the owner picked | app state, `workspace.json` | the single command-line argument [read: `main.rs`] |
| Repo | `repo:<canonical worktree path>` | new `Repos` global | partly: `panels/explorer/git.rs::GitState` tracks listed repos [read] |
| Terminal session | `terminal:<uuid>`, plus its profile, label and icon | `Sessions` global | `terminal:<n>`, where `n` restarts from 0 each run [read: `Sessions::next_id`] |
| Document | `file:<abs path>` | `Documents` global | yes [read: `documents.rs`] |
| Panel | the key of the object it shows | dock | yes. `ScrynePanel::key()` is also the attention key [read: `panels/mod.rs`] |

**Session identity changes in Phase 0.** `next_id` starts at 0 each run and is only raised to the largest restored id [read: `sessions/terminal.rs`]. After a layout reset, `terminal:3` is a different session from yesterday's, so read marks and agent conversation ids would attach to the wrong one. Give each session a random UUID, persist it in the layout, and use it for `SCRYNE_SESSION_ID` and read marks. The agent's conversation id is stored beside it, separately (section 3). Do it before anything is persisted, to avoid a migration.

### Workspace folders

The owner picks which folders Scryne opens, possibly several; nothing assumes `~/src`. Phase 0 built this; from Phase 1b these folders belong to projects (Projects, below).

- **First run** with no saved folders shows an empty Explorer with an **Open folder…** button, which uses GPUI's native folder picker (`App::prompt_for_paths` [read: gpui-pre `app.rs`]). The picker allows several folders at once.
- **Open folder…** (also Add folder) and **Close folder** live in the Explorer's header, its context menu on a top-level node, and the command palette. The list persists in `workspace.json` (app state, beside `layout.json`). A folder passed on the command line is added for that run only. Open folders never nest: choosing a folder inside an open one reveals it in the Explorer, and choosing one that holds open folders replaces them. Projects drop this rule: from spec 003 any folder may be in any project, nested or not, and Scryne keeps one listing, watch and Git status per directory behind them.
- **Close folder** takes a folder out of the workspace when it is no longer relevant. Nothing on disk changes. Its Explorer node goes and Git discovery stops walking it. Repositories found only by walking it leave the Inbox and `repos.json`; one still holding an open tab or session stays until that tab closes. If open files or sessions are under it, a prompt lists them and offers **Close folder only** (the default: tabs stay open, and their rows group under "No repo" or their own repository) or **Close folder and its tabs**. The second goes through the usual unsaved-file and running-agent warnings.
- **Open recent** lists closed folders, newest first, from `workspace.json`. Reopening one brings back its review marks: `review.json` is keyed by repository path, and entries untouched for 90 days are pruned.
- The **Explorer** shows each folder as a top-level node. **Git discovery** (section 4) walks each folder.
- **A session's cwd is its own business.** A new session starts in the folder or repository selected in the Explorer (from Phase 1b, the Projects panel), or in the focused session's cwd; after that the shell or agent moves wherever it likes, and Scryne follows the reported cwd. A session's cwd does not have to be inside a workspace folder; such a session groups under "No repo" or its own repository.

**Singleton keys.** The Explorer is keyed `explorer:<root>`, and `LayoutFile` stores one `root` and drops a layout saved for another [read]. With several folders: one Explorer keyed `explorer`, each folder a top-level node; a layout file not keyed by folder; Inbox instances keyed `inbox` and `inbox:<filter-name>`.

### Derived objects

These are computed, not stored:

- **Agent.** A session started from an agent profile, or one that has sent an OSC 7501 report, until it returns to the shell (section 2, Session states); a later report makes it one again. It is a role a session has while a program runs in it.
- **Attention row.** Computed from the status of a session, repository or document, plus its read mark. Only read marks and review fingerprints are stored, so a lost or duplicated event cannot leave a stale *read* state. A lost *status* event is caught by the stale timeout, the shell's command-end report (OSC 3008 `end` or OSC 133 `D`), or process exit.
- **Review.** A repository's `git status` plus per-file viewed fingerprints.

```text
Folder ──discovers──▶ Repo ◀──cwd inside── Session   (follows the live cwd)
                       ▲
                       └──path inside── Document
Project ──holds──▶ { Folder, Session started in it }   (a group in a tree; hides nothing)
```

### Projects

The owner works on several projects at once. Each has "one or more repos (could even be all repos at work with ~/src), one or more agents, and one or more terminal windows", and projects "come and go as new ones arise and old ones finish" (section 12, fourth round).

Projects are first class (decided 2026-10-31). In the owner's words: "A project contains a collection (0 or more of each) of folders, agents, terminals, etc." (section 12, fifth round).

- **A project** is a name plus zero or more folders (one repository, several, or all of `~/src`), and the agents and terminals started in it. Several projects can be open at once, and every open project is always visible; opening one never hides another. A folder may be in several projects, and may hold or sit inside another project's folder (owner, 2026-11-02: "don't tell me how I can work"); its repositories then show under each. The first time Scryne starts with projects (Phase 1b), Phase 0's open folders become the folders of one project, named after the first of those folders.
- **A session belongs to the project it was started in** (decided 2026-10-31). New session puts the new session in the project of the row selected in the Projects panel. If no row is selected, it uses the focused session's project. If no session has focus either, it uses the first project. The New session picker shows the chosen project so the owner can change it. An agent typed by hand belongs to its terminal's project. The tab tooltip names the project, and **Move to project…** in the tab menu moves a session.
- **New project…** asks for a name and folders. Whether a project may hold nothing at all is question 12 (section 13).
- **Close project** never loses anything (owner, 2026-11-01: "anything with running sessions should stay or things would just get lost"). It asks Save, Discard or Cancel for each of the project's unsaved files; Cancel keeps the project open. It closes the project's saved files and exited sessions. Running agents and terminals keep running unless the owner ends them (End session). While any of them still runs, the closed project stays in the Projects panel, dimmed and marked closed, with just those sessions under it. It leaves the panel when the last one ends or is moved to another project, or comes back in full through Open recent. So a project is fully gone only once its sessions have ended and its files are saved or discarded. **Open recent** lists closed projects as well as closed folders; `workspace.json` holds both. One window layout holds every project's tabs. A separate layout per project waits until the owner asks for it, because it first needs a short experiment with several `DockArea`s (gpui-kit's dock) in one window.
- **The Projects panel** replaces the Explorer and shows each project with its sessions and folders (section 6). Open folder… becomes Add folder… on a project (Workspace folders, above). Projects are built in Phase 1b (section 10).

These rules keep grouping cheap to change [proposal]:

1. Cross-references use the stable keys above, never entity handles.
2. Grouping goes through one function, `group_path(key) -> Vec<GroupLabel>`, which returns a path in a tree: `[repo]` now, `[project, repo]` once projects exist. Sessions outside any repository group under "No repo". Every grouped view (the Inbox's Group by repo toggle, Repos to review) renders that path as nested, collapsible headers, so adding a level later changes no view.
3. Counts are always for everything. Nothing narrows what the Inbox shows by project; a collapsed project header still shows its counts. Focus mode (spec 008) narrows tabs only, so a project out of focus still reports in the Inbox, and choosing its row makes it the current project (owner, 2026-11-07).

The UI says "project", the owner's word, and the [glossary](glossary.md)'s Project entry follows this section. "Workspace" stays the code's name for the whole window.

### Startup with about 200 repositories and 10 agents

1. The layout and workspace folders are restored from the state directory (section 9; today `./layout.json` or `$SCRYNE_LAYOUT` [read]).
2. Sessions start fresh. Each agent session is relaunched with its profile's resume command, so the conversation continues (section 3). Profiles with no resume command come back as a shell in the same cwd, labelled "agent not running · Restart".
3. Discovery takes about 2 ms warm on the 200-repo fixture; budget about 0.1 ms per directory on a cold disk [measured, one data point].
4. A pooled `git status` sweep takes about 50 ms wall time warm for 202 repos [measured].
5. The Inbox lists only repositories that need review, with a footer such as `187 clean · 1 slow`. The Projects panel lists only each folder's top level; nothing else is walked or indexed.

## 2. Attention monitor

### Status vs read

Following the [glossary](glossary.md), **status** is the current condition and changes only when evidence arrives. **Unread** means "changed while you weren't looking". **Viewing clears unread. It never resolves a status:** focusing a blocked agent does not answer it.

The prototype does not separate these. `TerminalPanel::set_active` and the focus observers call `clear_attention`, which removes the whole entry [read: `panels/terminal/mod.rs`]. A watch-pattern "needs input" disappears as soon as its tab is shown.

**Scope (decided).** Only sessions started inside Scryne are monitored. Agents in VS Code, Claude Desktop or another terminal are not shown; hook snippets are guarded by `SCRYNE_SESSION_ID` and the socket needs a per-session token. The owner will move to Scryne fully once the basics work, so the Inbox becomes complete then.

### Session states

The vocabulary is OSC 7501's plus Scryne's own states.

| State | Meaning | Entered by (strongest first) | Left when | Attention |
| --- | --- | --- | --- | --- |
| `unknown` | Alive, no report yet | spawn | any report | none; its Projects panel row shows "output 3s ago" |
| `working` | Running a turn or tool; optional progress | 7501 `working`; hook `UserPromptSubmit`/`PostToolUse` | another report; exit; 7501 `clear`; OSC 3008 `end`; OSC 133 `A` | none. From Phase 1e, after 30 min with no refresh: `working (stale?)` |
| `needs-permission` | Waiting for approval | 7501 `blocked:kind=permission`; hook `PermissionRequest` or `Notification permission_prompt` | another report from the same or a stronger source; exit | **amber** |
| `needs-input` | Asked the owner something | 7501 `blocked:kind=question`; hook `elicitation_dialog`/`agent_needs_input`; watch pattern | another report. From a pattern: also when Enter is typed | **amber** |
| `needs-auth` | Login or password needed | 7501 `blocked:kind=auth`; pattern with `state: needs-auth` | as needs-input | **amber** |
| `done` | Finished a turn; waits for the owner's next prompt | 7501 `done`; hook `Stop`; 7501 `idle` directly after `working` (labelled "inferred") | typing in the panel; a new `working`; dismissing its Inbox row (to `idle`, source `manual`) | **green**: a filled check while unread, an outlined check once read. Its Inbox row stays until one of those happens (owner, 2026-11-01) |
| `error` | Failed and stopped | 7501 `error`; hook `StopFailure` | typing; a new `working` | **red** |
| `idle` | At rest, nothing unseen | 7501 `idle`; hook `SessionStart` | any report | none |
| `exited` | The PTY child exited | `TermEvent::ChildExit` [read] | restart or close | code 0: unread until seen. Non-zero or signal: **red**, except SIGINT, SIGTERM or SIGHUP after the owner typed in the panel (Ctrl+C), which count as a normal exit |

- **`idle` after `working` as done** covers agents that never send `done`. Which one Claude Code sends at the end of a turn has not been observed; only its idle handshake has [ran].
- **"The agent exited back to the shell"** is the shell's command-end report for the command that ran the agent (OSC 3008 `end=` on Ubuntu, OSC 133 `D` from Scryne's shell integration on macOS), or 7501 `state=clear` (Claude sends it on `/exit` [ran]; Codex per its source [read, per research]). The session returns to `unknown`, not `exited`, because the shell is alive. This needs agents launched inside a shell (section 3).
- **BEL and OSC 9/777/99 are notifications, not states.** They set unread and a message. If an agent's status is still `unknown`, they set `done (inferred)`; in a plain shell they only set unread. `OSC 9;4;…` is progress.

### Signal precedence

From the agents research, strongest first: hook or socket report (Phase 3); OSC 7501; OSC 9/777/99; BEL; watch pattern; heuristics (opt-in, non-agent terminals only, always labelled). OSC 3008 is not a status source; it supplies cwd and command boundaries.

A stronger source holds the status until it changes it, the process exits, or 30 minutes pass; weaker sources can still set unread. **Every status carries its `source`**, shown in the tooltip and status bar ("Needs permission · Claude Code via OSC 7501"). **Dedupe:** at most one unread bump per (session, state, kind) per 30 s.

### When unread clears

- After the panel has had keyboard focus in the active window for **1 s** (setting: `focus`, `visible` or `explicit`), or at once on typing. The delay stops Ctrl+Shift+A from marking items read as it passes. A session that reaches `done` while focused is never unread.
- Space on a row. On a Done row, Space also dismisses it: the session goes to `idle` with source `manual` and leaves the Inbox. **Dismiss all done** in the Inbox header does that for every Done row.
- **Clear status** sets a stuck status to `idle` with source `manual`, because hooks can miss `SessionEnd` (Paradev has the same action [docs]).

### The Inbox panel

Panel type `scryne.inbox`. **The Inbox is attention management** (owner's decision, 2026-10-31: "if you don't need attention you aren't there is good. So an idle terminal is in the projects but not the inbox"). A session has a row only while it needs the owner, is `done` and the owner has not yet typed in it or dismissed its row, or has exited and not yet been looked at. Working is not attention (owner, 2026-11-01: "The inbox should be for "needs human attention" not for "actively working""): a working agent shows its grey ring in the Projects panel and on its tab, and enters the Inbox when it finishes or asks something. Idle agents, agents whose Done row was cleared by typing or dismissal, exited sessions already seen, and idle plain shells are not in the Inbox. Every session not yet ended is in the Projects panel under its project (section 6).

**By project.** The Inbox is a tree. Each project is a header with its name and amber and green counts. Under it come the project's agents that have a row, one line each; then its terminals that have a row; then **Repos to review (N)** and **Changed files (N)**, one count line each until expanded. The table says which states give a row and how rows sort within the agents and within the terminals:

| Group | Contents | Order within the group |
| --- | --- | --- |
| **Needs you** | needs-*, error, abnormal exits; repositories in conflict or mid-operation (Phase 2); open documents in disk conflict or deleted | **Oldest first, append only.** A row moves only when its group changes; re-sorting waits while the pointer is over the list |
| **Done** | `done`, read or not, until the owner types in it, it reports `working` or `blocked`, or the owner dismisses the row; exited-0-unread | oldest first |
| **Repos to review** (Phase 2) | section 4 | priority, then repos with an agent in them, then most recent change |
| **Changed files** (Phase 2) | open documents changed on disk while unseen | oldest first |

- **Plain shells.** A plain shell or program can get Inbox rows (owner, section 12, seventh round), but an idle one has none: "an idle terminal is in the projects but not the inbox" (sixth round). The owner wants a row when a tunnel exits, asks for the bastion login, or wants to open the browser for Okta sign-in, and none for its log lines. Which events give a row, Needs you or Done, what `monitor: true` adds, and how a prompt answered in the browser clears, are question 11 (section 13), with a recommendation.
- **Headers** sort by each project's most urgent row: projects with a needs-you row first, the one that has waited longest at the top; then projects with a done row, the same way; then the rest by name. A header moves only when that changes, and not while the pointer is over the list. A project with no rows has no header (owner: "the inbox should only be for things that need human input"); it is still in the Projects panel (section 6).
- The owner can collapse a header, which then shows its counts and most urgent badge; nothing collapses or expands by itself. With one project the header is hidden.
- **Agents always get their own row.** Every agent that needs the owner or is done (read or not) has its own one-line Inbox row, never merged with others. Every agent, in the Inbox or not, also has a row under its project in the Projects panel.
- **One state, wherever it shows** (owner, 2026-11-01: "if I deal with something that needs my attention from the inbox or the project panel it takes me to the same place and the "needs attention" is resolved in the inbox from each path"). Attention belongs to the session, not to a row: its status and unread (Session states, above; spec 006 R2 and R4) drive its Inbox row, its Projects panel row, its tab badge and the title-bar counts alike. A click on either panel's row goes to the same place, the session's tab or the preview tab. A row leaves when its session's state does, whichever panel the owner came from: a needs-you row when the status changes (spec 006 R2.1), which for an agent is its next 7501 report, Enter for a watch-pattern status (R2.4), typing or a new `working` for `error`, and restart or close for an abnormal exit; a Done row when the owner types in the session, it reports `working` or `blocked`, or the owner dismisses the row. Reading it (1 s of keyboard focus, R4.2) only clears its bold title.
- **An agent typed by hand is an agent** (owner's request, section 12, fourth round). A session counts as an agent when it was started from an agent profile, or once it has sent an OSC 7501 report since its shell last started a command. So `claude` typed into a plain terminal gets the 7501 `app=` icon, an Inbox row while it needs the owner or is done (read or not), and a place in the quit prompt. It stops counting when the agent exits back to the shell (section 2, Session states) [proposal].
- **Starting agents from the Inbox** (owner's request) [proposal]. The header has a **New session** button, which opens the New session picker (section 3). When no project has a row, the Inbox lists the agent profiles as one-click rows that start in the default directory. Each agent row's context menu has **New session here**, which lists the profiles and starts the chosen one in that row's cwd.
- **Group by repo**, a toggle off by default, nests rows within each project under collapsible repository headers from `group_path` (section 1).
- **Rows** are one line, about 24 px, so `uniform_list` works (Phase 0's Explorer uses it for 5,000 rows [read]): status glyph, the session's icon and label (section 3), repository, detail (tool name, or the first line of the last message), time in state. Times update every 30 s.
- **Width.** The left dock is 340 px since Phase 0 [read: `workspace/mod.rs::LEFT_DOCK_WIDTH`], and a full repository row needs roughly 500 px [unverified]. Agent badges truncate to glyphs first, then the branch, then the time. The tooltip has the full text. The Inbox's height follows its rows, and it minimizes to a strip (section 6).
- **Keys:** ↑/↓ or j/k, Enter jumps, Space marks read (and dismisses a Done row), →/← expand and collapse, `/` filters, Esc goes back. Phase 1c adds 1–9 (nth Needs-you row), `m` (mute), `r` (restart; asks first unless the session has exited) and `x` (dismiss).
- **Several instances** (Phase 1c), each with a filter, for example "Repos to review" alone in the bottom area.

### Other surfaces

| Surface | Phase | Content |
| --- | --- | --- |
| Tab indicators | 1a | Section 5 |
| Overflow chevron and collapsed areas | 1e | The highest-priority hidden glyph plus counts. Extends `Workspace::hidden_attention` and `chrome.rs::dock_toggle` [read] |
| Title bar | 1a | An amber "needs you" count and a green "done" count, replacing today's single count [read: `chrome.rs::title_bar`]. Clicking runs Next attention |
| Window title | 1e | `Scryne (2)` through `Window::set_window_title` [read: gpui-pre `window.rs`]. Ubuntu's dock shows icons, not titles, so this mostly helps Alt+Tab. A dock count badge would help more: on Ubuntu through Unity LauncherEntry D-Bus, on macOS through `NSDockTile`'s badge label. gpui-pre 0.3.10 exposes neither [read: no badge API in `gpui-pre` or `gpui-pre-macos`], so either needs a small platform call; later |
| Status bar | 1e | The focused session's status, detail and source |
| Desktop notification | 1e | Only while the Scryne window is unfocused. needs-* and error on by default, done off. Uses GPUI's `App::show_system_notification` with tags, so several within 10 s merge into "3 agents need you"; `on_system_notification_response` focuses the session [read: gpui-pre `app.rs`; the Linux backend uses notify_rust over D-Bus; the macOS backend implements it too]. **On macOS, notifications work only from an app bundle:** without a bundle identifier, as under `cargo run`, they are disabled with a log line; inside one, permission is requested through `UNUserNotificationCenter` on first use [read: gpui-pre-macos `system_notifications.rs`]. Whether a click raises the window on Wayland is [unverified] |
| In-app toast | 3 | Only for sessions not on screen; at most 2; auto-dismissed after 6 s; never takes focus |
| Sound | 3 | Off by default |

Do not rely on urgency hints: `Window::request_attention` is a no-op on Wayland [read: gpui-pre-linux], and the owner's session is Wayland [ran]. Scryne never steals focus, reorders tabs, or opens a collapsed area by itself (rules in [requirements](requirements.md)).

### Keyboard flow

All bindings are configurable. Ctrl+Shift chords work everywhere, including inside terminals [read: `actions.rs`]. The prototype already binds Ctrl+Shift+K, B, A, T, Q and W [read: `workspace/mod.rs::init`].

**On macOS** Ctrl becomes Cmd. Built-in bindings keep the prototype's `primary!` macro, which writes `cmd-` on macOS and `ctrl-` elsewhere [read: `workspace/mod.rs`]; on macOS it already binds Cmd+K, B, Q and W without Shift, and Cmd+Shift+A and T. `KeyBinding::new` does not resolve GPUI's `secondary-` modifier, and would panic on it; only `KeyBinding::load(.., cx)` does [read: gpui-pre `keymap/binding.rs`, `platform/keystroke.rs`]. So bindings from config are loaded with `KeyBinding::load`, and config writes them as `secondary-shift-a`. Cmd chords never reach a terminal program, which leaves Ctrl+letter free for the shell and agents there. The table below writes the Linux form.

| Key | Action | Phase |
| --- | --- | --- |
| Ctrl+Shift+A | **Next attention**, in a new order: needs-* oldest first, then error, then done (unread first) or exited-0-unread, then changed files. Reveals the area and focuses the panel; a session with no tab opens in the preview tab (section 6, from Phase 1b). Never changes a status | 1a |
| Ctrl+Shift+I | Focus the Inbox, revealing its area and bringing it back from its strip if minimized (section 6). Pressed again, return to the previous panel | 1b |
| Ctrl+Shift+E | Focus the Explorer; from Phase 1b, which replaces the Explorer with the Projects panel, focus the Projects panel, bringing it back in its last place if hidden with X (section 6). Ctrl+Shift+B toggles the area that holds it (section 6) | 0 |
| Ctrl+Shift+N | New session: pick a profile, then a repository or directory | 0 |
| Ctrl+Shift+Alt+A | **Back** to where you were before the last jump (20-entry history) | 1c |

**Checked on the home machine** [ran: `gsettings`]: IBus Unicode entry is Ctrl+Shift+U, so Scryne avoids it. IBus emoji uses Super+period and Super+semicolon, so Ctrl+Shift+E is free. GNOME's workspace switch is Super+Home; no Ctrl+Alt+digit binding exists. On macOS, Quit and Close stay Cmd+Q and Cmd+W as in the prototype; Cmd+Shift+Q is the system Log Out shortcut and must never be bound. Phase 0 checks the remaining Cmd+Shift forms against the system's Cmd+Shift+3, 4 and 5 (screenshots) and Cmd+Shift+/ (Help).

**Working loop.** The amber count appears. Ctrl+Shift+A goes to the oldest blocked agent. Answer it, and press again. When the amber count reaches 0, the same key walks the done agents.

**With 10–30 agents** the Inbox re-renders at most 10 times per second, and OSC parsing runs in the existing reader thread with no polling. Phase 1c tests 20–30 scripted sessions.

## 3. Agent integration

### What the terminal sees today [read]

- `WatchReader::read` in `sessions/terminal.rs` tees each PTY read into a `LineWatcher` before alacritty parses it, but only when the session has watch patterns. `LineWatcher` recognises OSC strings only to skip them.
- `vte` 0.15 passes OSC 7501, 9, 99, 777, 133, 7 and 3008 to `unhandled`, so none reaches the app.
- Focus reports are never sent, although alacritty tracks mode 1004 (`TermMode::FOCUS_IN_OUT`).
- `ShellSpec.program` *replaces* the shell. A login shell is used only when `program` is unset and `args` is empty (`spawn_with_id`).
- alacritty's `tty::Options.env` can only add variables. The child inherits Scryne's whole environment (alacritty_terminal 0.26 `tty/unix.rs`).

### Agents in scope

The owner uses **Claude Code, Codex, Copilot, pi and Antigravity**. By the owner's account, all except Copilot support OSC 7501, and the owner thinks Copilot can be used through pi. Only Claude Code (2.1.314) and Codex (0.166.0) are installed on the home machine [ran: `command -v`], so everything below about Copilot, pi and Antigravity is [unverified] until Phase 0 runs each one's `--help` on the work Mac. Antigravity's terminal command is `agy` (owner's answer).

**Native CLIs, the harness's own login.** Scryne runs each agent's separately installed native CLI in a terminal and adds only small attention adapters (OSC 7501, hooks). Authentication is the harness's responsibility; Scryne never logs in on an agent's behalf. A configured subscription-based profile must never silently turn into an API-billed profile.

### Launch profiles, icons and labels (Phase 0)

A sea of identical terminals is the problem the owner named. Two separate things solve it:

**A launch profile says how a session starts.** It is a named entry in the user's config: what to run, an icon, a default label, where it opens, and how it resumes. Examples: `claude` runs Claude on this machine; `claude-devbox` runs `devbox claude`, the Claude in the owner's work Docker sandbox; `tunnel` runs `tunnel-bastion.sh` straight away. New session (Ctrl+Shift+N) asks for a profile, then a directory.

**Profiles are the user's data, never code** (owner's request: "Make sure the launch profile isn't hardcoded"). Outside the starter-file template, a JSONC data file (`assets/starter-settings.jsonc`, embedded with `include_str!`), Scryne's code names no profile and no agent command. Any user can add, change or delete profiles in `settings.jsonc`, and the New session picker lists them in file order:

| Kind | What it runs | Fields |
| --- | --- | --- |
| **Terminal** | just a shell | no `command` or `program`; optional `shell`, `monitor`, `watch` |
| **Agent** | a command typed into the shell, watched as an agent | `command`, `agent: true`, optional `shell`, `resume`, `resume_fallback`, `resume_latest`, `resume_pick`, `restore` |
| **Program** | a script or program, typed into the shell (`command`) or replacing it (`program`) | `command` (optional `shell`, `monitor`) or `program`, optional `watch`; `monitor` with `program` is rejected, since it has no prompt |

Every kind also takes `icon`, `label`, `color`, `area` and `shift_enter`.

- **`shell`** picks the shell: `$SHELL` by default, or any program with arguments (`["fish", "-l"]`, `nu`, `bash`). Scryne's shell integration covers zsh and bash. For those two, recognised by the program's basename, Scryne builds the arguments itself (section 3, Shell integration on macOS); user arguments other than `-l` and `-i` are appended, and bash's `-l` is emulated by the rcfile. Other shells get the user's arguments as given and run without integration; their cwd comes from process info (Phase 2) until they report OSC 7 themselves. A profile with `program` has no shell, so `shell` there is rejected on load.
- **First run** with no `settings.jsonc` writes a commented starter file and never touches it again. It holds a `terminal` profile plus one agent profile for each of `claude`, `codex`, `copilot`, `pi` and `agy` that the login shell finds on PATH. The templates come from section 3's resume table and are ordinary config the user can edit or delete.
- **Editing.** The New session picker ends with **Edit profiles…**, which opens `settings.jsonc` in a Scryne file panel. On save from Scryne, or on **Reload settings**, the new profiles apply to new sessions; running sessions keep the profile they started with. Watching the file for outside edits is Phase 3g. Scryne never rewrites the file: a profile editor UI would have to rewrite it and preserve the user's comments, which is not worth it yet.
- **`default_profile`** names the profile for New terminal (Ctrl+Shift+T); it defaults to the first Terminal-kind profile in file order. With none, or with no valid config, New terminal opens a nameless built-in `$SHELL` session. That fallback is not a profile: it has no command, icon or label of its own.
- **What is code:** knowledge of agent *formats*, not of profiles. That covers the hook parsers (`scryne hook claude`, `codex`, …, Phase 3), the bundled icon glyphs, and the map from a 7501 `app=` name to a glyph. A profile picks any icon by name or SVG path, whatever it runs.

**Every session has an icon and a label**, shown on its tab, its Projects panel row, its Inbox row while it has one, the status bar and notifications. The profile only supplies defaults:

| Field | Taken from, first match wins |
| --- | --- |
| **Icon** | the session's own setting; the profile's `icon`; the agent reported by OSC 7501 `app=` (`claude`, `codex`, …); a generic terminal icon |
| **Label** | a name the owner typed (Rename: double-click the tab, F2, or the tab menu); the title the program sets (OSC 0/2, already captured as `osc_title` [read: `sessions/terminal.rs`]; Claude sets it to the session's name or topic [unverified]); the 7501 `title` field; the profile's `label`; the command's name |

- A typed name is pinned; the program can no longer replace it. Clearing it returns to the automatic label.
- The tab shows the icon and the label, truncated; the tooltip adds the profile and cwd. Two sessions with the same label get the repository appended, then a number.
- **Icons** are bundled monochrome glyphs for the known agents plus a few generic ones (terminal, server, tunnel, database). `icon` also takes a path to the owner's own SVG. Scryne does not ship other companies' logos.
- Optional per-profile `color` tints the icon, so for example everything in the devbox sandbox can be orange.
- The icon, label and profile persist with the session in the layout.

### Launching agents (Phase 0)

**Run agent profiles inside the owner's shell**, not as the PTY child. With `program: "claude"` as the child, there is no shell to return to when Claude exits, no cwd or command reports from the shell, and, when Scryne starts from the GNOME launcher or the macOS Dock, possibly no PATH entries from the shell's startup files, where `claude` and `codex` often live. On macOS this is certain for apps started from Finder or the Dock, which get launchd's minimal PATH [docs: standard macOS behaviour].

Proposal: spawn the owner's shell as a login, interactive shell (for bash, the `--rcfile` form below, which sources the login files itself), wait for the first prompt (an OSC 3008 `type=shell` or OSC 133 `A` report is the readiness signal from Phase 1e; 3008 is parsed from Phase 1a, but until Phase 1e Scryne waits for 1 s of quiet, as in Phase 0), then write the profile's `command` line to the PTY. If that proves fragile, use `$SHELL -l -i -c '<cmd>; exec $SHELL -l -i'`. Profiles keep `program` for things that should replace the shell.

**Launchers** such as `devbox claude` work the same way, since the command is just typed into the shell. OSC 7501 should pass through the container's PTY [unverified; checked in the Phase 0 devbox probe], including Scryne's reply to the `7501;?` query. The shell integration below does not run inside a container.

**Paths inside the sandbox are the host's** (owner's answer, section 12): the work devbox mounts the Mac's `~/src` at `~/src`, and a home sandbox would be set up the same way. So paths an agent reports are used as they are, and the MVP has no path mapping. It would come back only for a Windows host (an Ubuntu Docker sandbox, or WSL), where the owner expects mounts to differ; that setup is undecided.

**The sandbox exists to keep the agent away from credentials and tools** that could do damage at work (owner's answer). That supports two rules:
- **A failed sandbox launch never falls back to the host** (owner rule; [requirements](requirements.md), Host and sandbox coexistence). If `devbox claude` exits non-zero, the session shows the error and stays in the host shell; Scryne does not retry with plain `claude`.
- **Scryne mounts nothing into the container by itself.** Scryne's environment variables (`SCRYNE_SESSION_ID` and the rest) cross in only if devbox forwards them. Inside devbox, status comes from in-band OSC 7501, which needs neither.
- **Hooks inside devbox** (Phase 3; owner's decision: "I can open the socket"). The owner opens the ingest-only socket to the container themself. The hook installer, offered for a profile whose command starts with a launcher such as `devbox`, ends with a reminder listing what the container needs: the socket mounted, `SCRYNE_SESSION_ID` forwarded, and a Linux build of the `scryne` CLI on its PATH (the host's Mac binary will not run there). Two cautions [unverified]: Docker Desktop on macOS runs containers in a VM, and bind-mounting a host Unix socket across it is known to be unreliable, so the socket may need a forwarder; and a forgotten mount must not look like a broken agent (below).
- **If the socket is forgotten**, the agent still reports [proposal]. 7501 status needs no socket. Claude's hooks fall back to `terminalSequence`, which Claude writes through its own terminal output, so they still arrive in-band; other agents fall back to `/dev/tty`, best effort. What is lost is only what has no in-band path, such as Codex's conversation id for exact resume. Scryne notices when a session gets 7501 reports but no hook events for a profile whose hooks are installed, and shows a one-line hint on that session: "hooks not reaching Scryne: is the socket open in the container?"

### An agent in its own worktree (Phase 1d, decided 2026-10-31)

The owner has kept to one agent per repository, and once had to put a fix "on the back burner because an agent was already working on what I needed to fix" (section 12, fourth round). A Git worktree gives a second agent its own checkout and branch of the same repository.

- **New session** and **New session here** have an **In a new worktree** choice; Scryne makes a worktree only when the owner picks it. The owner names the worktree (the picker fills in a default the owner can edit) [proposal], and Scryne runs `git worktree add -b scryne/<name> <repo>/.worktrees/<name>` from the repository's current HEAD, adds `.worktrees/` to that repository's `.git/info/exclude` (local, never committed), and starts the session there. The worktree lives under the repository, not in Scryne's state directory, because the work devbox mounts only `~/src`.
- An optional `worktree_setup` setting, on a profile or a project, names a script that Scryne runs in the new worktree before it starts the session, for example to copy `.env` files and install dependencies.
- The session's tab, its Projects panel row and any Inbox row show the worktree's name and branch. Its review rows sit under the main repository (section 4, Rows).
- **Ending the session** (End session, section 6) asks whether to keep the worktree or remove it. Removal runs `git worktree remove` without `--force`, so Git refuses while the worktree has changes, and the branch is kept. Merging the branch back is the owner's job, in a terminal.
- When New session starts an agent in a repository where another agent is already `working`, the picker suggests the worktree option.
- Scryne lists the worktrees it made, per repository, so none is forgotten: the main repository's row has **Worktrees…**, which lists each with its branch and whether it has changes, and offers Remove [proposal]. Worktrees have two other costs, whichever tool makes them: each worktree needs its dependencies installed again (a Rust `target/` can take gigabytes; `worktree_setup` can run the install), and dev-server ports can clash between agents.
- Claude Code (`claude --worktree <name>`, in `.claude/worktrees/`) and the Codex app make their own worktrees, and a profile can use those ([Claude Code](https://code.claude.com/docs/en/worktrees.md), [Codex](https://learn.chatgpt.com/docs/environments/git-worktrees.md)). Scryne's option works the same for every agent, devbox included.

### Shell integration on macOS

Ubuntu's bash reports cwd and command boundaries by itself through OSC 3008 (Layer 1, item 5). macOS's default shell, zsh, does not: Apple's `/etc/zshrc_Apple_Terminal` sends OSC 7 only inside Terminal.app [unverified]. So Scryne ships a small **shell integration** for zsh and bash, as VS Code, Ghostty and WezTerm do [docs]: it emits OSC 7 (`file://host/cwd`) on every prompt and OSC 133 `A`/`C`/`D;<exit>` around each command [proposal].

- **zsh, VS Code style:** zsh rereads `$ZDOTDIR` before each startup file, so restoring it early would skip Scryne's hooks, and shipping only `.zshenv` and `.zshrc` would skip the owner's `~/.zprofile`, where Homebrew's installer puts `brew shellenv` (PATH again). So Scryne saves the owner's `ZDOTDIR` in `SCRYNE_USER_ZDOTDIR` (or marks it unset), starts `zsh -l -i` with `ZDOTDIR` on its own directory, and ships `.zshenv`, `.zprofile`, `.zshrc` and `.zlogin`. Each sources the owner's counterpart from the saved directory (default `$HOME`). `.zshrc` adds the hooks with `add-zsh-hook precmd/preexec`, and re-appends them on the first `precmd` so they run after Oh My Zsh or Powerlevel10k. `ZDOTDIR` is restored (or unset) at the end of `.zlogin`, or of `.zshrc` for a non-login shell.
- **bash:** bash ignores `--rcfile` in a login shell, so Scryne starts `bash --rcfile <scryne>/bash-integration.sh -i` without `-l`. The script does what a login shell would: it sources `/etc/profile` (which also keeps Ubuntu's OSC 3008 script running), then the first of `~/.bash_profile`, `~/.bash_login` or `~/.profile` that exists, then adds its hooks. Prompt-time marks (`A`, and `D` with the exit code) go in `PROMPT_COMMAND`. The command-start mark `C` comes from `PS0` on bash 4.4 and newer, and from a `DEBUG` trap (as bash-preexec does) on macOS's `/bin/bash` 3.2, which has no `PS0`.
- **Always injected; the script decides.** Whether the shell will send OSC 3008 is known only after the first prompt, too late to choose how to start it. So the bash script skips its own marks when Ubuntu's `__systemd_osc_context_*` functions are defined, and Scryne prefers 3008 when both arrive. `terminal.shell_integration: false` turns it off.
- Both scripts are in Phase 1e, since "the agent exited back to the shell" and the live cwd depend on them on the Mac.

**Environment:**

- Add `SCRYNE_SESSION_ID=<uuid>`, `TERM_PROGRAM_VERSION` and `SCRYNE_PROTOCOL=1` through `tty::Options.env`.
- Removal cannot go through alacritty, so scrub Scryne's own environment first thing in `main`, before any thread starts (`std::env::remove_var` is `unsafe` in edition 2024, which the crate uses [read]).
- Scrub only when Scryne was started with `CLAUDECODE` set, that is, from a Claude Code terminal. Strip a named list, never a wildcard, which would also strip settings the owner sets on purpose. Minimum: `CLAUDECODE`, `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_CODE_DISABLE_TERMINAL_TITLE` (the last turns off Claude's status reporting [ran]). A Claude Code session here exports about 30 `CLAUDE_*` names, including its own session id [ran: `env`]. Inherited, `CLAUDE_CODE_CHILD_SESSION` turns off the child's transcript saving, so `--resume` would find nothing [ran: Phase 0 probe]. The default list (`config::DEFAULT_SCRUB`) is the 30 names the session or its desktop host sets: its identity, its login and its SDK switches. With them gone the child starts cleanly and reports over 7501 [ran]. Settings an owner may set, such as `CLAUDE_EFFORT`, `ANTHROPIC_*` and `MCP_*`, stay.
- Never fake `TERM_PROGRAM=ghostty` (as cmux does) or `VTE_VERSION`.

**Shift+Enter** sends CR today [read: `keys.rs`], so multi-line prompts do not work. Add a per-profile `shift_enter` byte sequence, defaulting to `ESC CR`, which many TUIs read as Alt+Enter [unverified]. Zed sends LF [read in research]. Phase 0 tests both with Claude and Codex.

### Layer 1: in-band (no setup)

Phase 1a builds items 1–3, 5 and 8, and OSC 7 from item 6; items 4 and 7 and OSC 133 wait for Phase 1e.

1. **Always-on OSC capture.** Split `LineWatcher` into an always-present escape scanner, which buffers OSC payloads up to 4 KiB across read boundaries, and the optional line matcher. Payloads go to a new `sessions/osc.rs`.
2. **Answer the 7501 query.** On `7501;?`, send `ESC ] 7501 ; ? ESC \` as `Msg::Input` through the same `EventLoopSender` alacritty uses for its own replies. `WatchReader` needs a clone of `pty_slot`.
   - **Ordering, checked by reading** [read: alacritty `event_loop.rs`; prototype `sessions/terminal.rs`]: `pty_slot` is set before `event_loop.spawn()`. The loop calls `pty.reader().read()` before `parser.advance()`. The DA1 reply to the following `CSI c` is produced inside `advance` and goes through the same channel, and `drain_recv_channel` writes `Msg::Input` in FIFO order. So a reply queued inside `read()` is written before the DA1 reply.
   - Claude Code reports status only when this reply beats DA1 [ran]. **Not yet run inside Scryne**; it is the first Phase 1a check.
3. **Parse 7501 reports:** `key=value` pairs separated by `:`. `state` required; `app` at most 32 bytes; `msg` and `title` base64. Discard the whole report on any violation or on control characters in decoded text. At most 256 records per session, keyed by `id`; show the most urgent (blocked > error > done > working > idle).
4. **OSC 9 / 777 / 99** (Phase 1e) become notifications. Exclude ConEmu `9;<digit>;` forms; `9;4` is progress. Reserve the OSC 777 title `scryne` for structured JSON from Scryne's hooks.
5. **OSC 3008.** Ubuntu 26.04's `/etc/profile.d/80-systemd-osc-context.sh` makes bash emit, on every prompt and command, `3008;start=<id>;type=shell|command;…;cwd=<PWD>` and `3008;end=<id>;exit=…;status=N[;signal=SIGx]` [read the script; ran a login shell in review]. This gives the live cwd, command start and end with exit status, and the "agent returned to the shell" signal, with no setup and no `/proc`.
6. **OSC 7 and 133** are parsed everywhere. On the Ubuntu machine they do not fire by themselves: `vte-2.91.sh` emits them only when `VTE_VERSION` is set [ran in review]. On macOS they come from Scryne's shell integration (above). Fallback for cwd: the foreground process from `tcgetpgrp`, then `/proc/<pid>/cwd` on Linux or `proc_pidinfo(PROC_PIDVNODEPATHINFO)` on macOS (Phase 2).
7. **Focus reports** (Phase 1e). When mode 1004 is set, write `CSI I` / `CSI O` on panel focus changes and window activation. Claude Code and Codex both enable it [ran]; Codex's default notification condition, `unfocused`, depends on it [docs].
8. **In-band reports are display only.** Anything printed to the PTY can forge them (`cat` of a hostile file). No button ever writes to the PTY because of a report; there is no Approve button. Strip control characters, cap `msg` at 200 characters, and attribute reports to the session, not to a named agent.

**Coverage with no setup:**

- Claude Code 2.1.295 or newer [docs]. 2.1.314, in `ptyprobe.py` on Linux [ran: Phase 0 probe]: it sends `7501;?` within 0.6 s and reports `idle` right after the reply; a prompt gives `working` (a `msg` follows a few seconds in), a completed turn `done`, and a permission request `state=blocked:…:kind=permission` with `msg` "approve Bash: …" 3.5 s after the prompt. Denying with Esc goes straight to `idle`, with no `done`. `/exit`, and "No, exit" in the trust dialog, send `clear`. Claude also sends XTVERSION (`CSI > 0 q`), which may go unanswered.
- Codex 0.166.0 [ran: Phase 0 probe] reports without asking: no `7501;?` query. It reports `idle`, then `working` and `idle` again within 2 s of starting, before any prompt, so an "inferred done" from `idle` after `working` must not fire then. A prompt gives `working` then `done`. Its `blocked` was not seen: with a Codex app-server daemon running, the commands ran without asking, even under `-s read-only -a on-request`.
- pi and Antigravity: the owner reports 7501 support [unverified here]. Copilot: no 7501, so BEL, patterns and later hooks, or run it through pi.
- The PTY is the transport, so this should also work over SSH and in containers such as devbox [unverified for devbox].
- **Not inside tmux.** Claude Code inside tmux asks tmux, not the outer terminal [docs]. The owner chose warn-and-resume over keeping agents alive, so tmux is not planned.

### Layer 2: `scryne` CLI, socket and hooks (Phase 3)

```text
scryne status <idle|working|blocked|done|error|clear> [--kind permission|question|auth] [--app N] [--msg T]
scryne notify --title T --body B
scryne hook <claude|codex|codex-notify|copilot|auto>   # reads hook JSON on stdin; exits 0
```

**Output rule.** `scryne hook` prints nothing, except that for Claude it may print one JSON object whose only key is `terminalSequence`. Anything else on stdout could be read by the agent as a decision.

**Transport order.** For Claude: the socket, then `terminalSequence` (Claude writes it through its own output path [docs]), then `/dev/tty`. For other agents: the socket, then `/dev/tty`, labelled best effort, because a hook writing to `/dev/tty` can land inside the TUI's own escape sequences [unverified]. Otherwise exit 0 silently.

**Socket:** `$XDG_RUNTIME_DIR/scryne/<instance>.sock` on Linux, `$TMPDIR/scryne/<instance>.sock` on macOS (per-user, and kept under macOS's 104-byte `sun_path` limit); directory 0700, socket 0600; peer uid checked with `getpeereid()`, which works on both; per-session token; newline-delimited JSON, at most 16 KiB. **Ingest only:** no send, screen-read or run methods. Ingestion must not become an execution channel.

**Installing hooks** (decided: offer it for Claude Code, Codex and the other agents): never silent. "Install integration" shows the diff of the agent's settings file and asks first. One action removes it and restores the file byte for byte. Install at user level only: Copilot also reads a repository's `.claude/settings.json` [docs], so repository content could bring hooks with it. Hooks add the tool name on a permission request and the last assistant message.

### Snippets (offered by the installer in Phase 3)

Every command is guarded, so it does nothing outside Scryne. **Claude Code, `~/.claude/settings.json`** (merged into an existing `hooks` object):

```json
{
  "hooks": {
    "SessionStart":      [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "UserPromptSubmit":  [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "PermissionRequest": [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "PostToolUse":       [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "Notification":      [{ "matcher": "permission_prompt|elicitation_dialog|agent_needs_input",
                            "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "Stop":              [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "StopFailure":       [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }],
    "SessionEnd":        [{ "hooks": [{ "type": "command", "command": "[ -n \"$SCRYNE_SESSION_ID\" ] && scryne hook claude || true", "timeout": 5 }] }]
  }
}
```

| Claude Code event | Scryne state |
| --- | --- |
| `SessionStart` | idle; records `session_id` and `transcript_path` |
| `UserPromptSubmit`, `PostToolUse` | working |
| `PermissionRequest` | needs-permission with the tool name. Fires at once [docs] |
| `Notification` `permission_prompt` | needs-permission. Arrives about 6 s after the prompt [docs] |
| `Notification` `elicitation_dialog`, `agent_needs_input` | needs-input |
| `Stop` | done; stays working if `background_tasks` is non-empty |
| `StopFailure` | error |
| `SessionEnd` | clear |

**Codex, `~/.codex/config.toml`**, needed only on versions without 7501:

```toml
notify = ["sh", "-c", "[ -n \"$SCRYNE_SESSION_ID\" ] && exec scryne hook codex-notify \"$1\" || true", "scryne-notify"]

[tui]
notifications = ["agent-turn-complete", "approval-requested", "async-question"]
notification_method = "osc9"          # "auto" picks BEL in a terminal it does not recognise
notification_condition = "unfocused"  # works once Scryne sends focus reports (Phase 1e)
```

**Codex hooks, `~/.codex/hooks.json`.** Same file shape and guarded command as Claude's, with `scryne hook codex`, but different events [docs]: `SessionStart`, `UserPromptSubmit`, `PermissionRequest`, `PostToolUse`, `Stop`, `Interrupt` and `SessionEnd`. Codex has no `Notification` or `StopFailure`. `SessionEnd` and `Interrupt` time out at 1 s (maximum 3 s), so give them `"timeout": 1`. Codex asks the owner to trust changed hooks once.

Snippets for pi, Copilot and Antigravity are added in Phase 3 once their settings files and payload shapes are checked on the work Mac; they are [unverified] today. The installer handles each agent the same way: a diff first, then one-click removal.

### Quitting and resuming (Phase 0, no hooks)

**Decided:** warn on quit, then resume each agent's conversation when Scryne starts again. Agents do not keep running while Scryne is closed.

- **Quit prompt** lists running agent sessions as well as unsaved documents, with each session's icon and label. In Phase 0, "running" means started from an agent profile and not known to have exited, since Scryne cannot yet see the shell's prompt return. From Phase 1a the prompt adds each session's status and calls out one that is working or needs the owner, and it also lists agents typed by hand (section 2).
- **An agent-profile session whose agent had already exited back to the shell at quit** shows its "agent not running" banner on relaunch instead of resuming (from Phase 1a, when Scryne can see that) [proposal].
- **An agent typed by hand** has no profile, so nothing says how to resume it, and its conversation id is unknown before hooks. On relaunch, Scryne looks for an agent profile whose icon matches the agent the session reported (its OSC 7501 `app=` name, such as `claude`). If one matches, the tab comes back as a shell with the "agent not running" banner; the banner's Resume button runs that profile's `resume_pick`. It never resumes by itself, because two such tabs in one cwd would open the same latest conversation. With no matching profile it restores as a plain shell [proposal].
- **Each profile carries two command templates**, `command` and `resume`. `{agent_session}` expands to the agent's conversation id as Scryne knows it, and `{cwd}` to the last known cwd. `{session}` is Scryne's own session UUID, used for read marks and `SCRYNE_SESSION_ID`, never as a conversation id: one Scryne session can hold several conversations over its life (a restart, Claude's `/clear`).
- **Where `{agent_session}` comes from.** This is generic, not per agent. If a profile's `command` contains `{agent_session}`, Scryne makes a fresh UUID at each launch and substitutes it, so it knows the id before the agent starts; Claude's `--session-id` works this way. Otherwise only a hook can report the id (Phase 3). For Claude, the `SessionStart` hook's `session_id` then replaces the launch UUID, which follows `/clear` and `/resume` inside the tab.
- **`restore`** is `"resume"` (the default when `resume` is set), `"ask"` or `"shell"`. On relaunch, `"resume"` runs the resume command in a fresh shell in the session's last known cwd (in Phase 0, its start directory; the live cwd arrives in Phase 1a). `"ask"` shows a "Resume" button, and `"shell"` gives a plain shell.
- **`resume_fallback`** runs if the resume command fails (for Claude, `claude --continue`, the most recent conversation in that cwd). In Phase 0 Scryne types one line, `<resume> || <resume_fallback>`, which bash, zsh and fish accept (another shell, such as nu, gets the resume alone, with no fallback); a non-zero exit after real use, such as quitting with Ctrl+C, also triggers it. From Phase 1e, bash and zsh report when each command ends (through Ubuntu's OSC 3008 or Scryne's shell integration), so Scryne no longer types the `||` line: the fallback runs only if the resume exits within 10 s. Other shells, such as fish, keep the Phase 0 `||` line. If the resume needs `{agent_session}` and no id is known, the fallback runs directly; with no fallback, the session restores as `"ask"`. A fallback that opens the latest conversation could, in theory, open the same one in two tabs, but only after both tabs' exact-id resumes fail; Phase 0 accepts that.
- **`resume_pick`** is the command the Resume button runs. It defaults to `resume` when every placeholder in it can be filled, and otherwise to `command`, a fresh start. For Codex it is `codex resume`, the cwd-filtered picker.
- **`resume_latest: true`** marks a resume command that reopens the most recent conversation in the cwd rather than a named one, such as `codex resume --last`. Only one session per cwd and profile may use it on relaunch, the most recently focused (Phase 0) or most recently active (Phase 1e on); the rest restore as `"ask"` (below).

| Agent | Launch | Resume | Evidence |
| --- | --- | --- | --- |
| Claude Code | `claude --session-id {agent_session}` | `claude --resume {agent_session}`; fallback `claude --continue` | Flags exist [ran: `claude --help`, 2.1.314]. Behaviour after `/clear`, on a reused id and with no prompt sent is [unverified] until the Phase 0 probe |
| Claude Code in devbox | `devbox claude --session-id {agent_session}` | `devbox claude --resume {agent_session}` | [unverified]: assumes devbox passes arguments through and keeps Claude's sessions between runs; checked in the Phase 0 devbox probe |
| Codex | `codex` | `codex resume --last` with `resume_latest: true`; `codex resume {agent_session}` once hooks report the id | [ran: `codex resume --help`, 0.147.0: takes a session UUID or name, `--last`, or no argument for a picker filtered to the cwd] |
| pi | `pi` | likely a continue or session flag | [unverified] |
| Copilot CLI | `copilot` | likely `--resume` or `--continue` | [unverified] |
| Antigravity | `agy` | `agy --conversation {agent_session}` | Owner's answer (section 12). Where the id comes from is [unverified]: if `agy` accepts an id at launch, the generic launch UUID works; if not, until a hook or report gives it, Antigravity restores as `"ask"` |

These are the starter file's agent templates, not code; section 9 shows a fuller example config. **Codex before hooks** shows why `resume_latest` exists: `codex resume --last` picks the single most recent session in the cwd, so two Codex tabs in one directory would both reopen the same conversation. Until Phase 3 records ids, only one gets `--last`; the other restores as `"ask"`, whose button runs `resume_pick`.

Phase 0 checks each installed agent's `--help` on the work Mac and fills in the table. A wrong guess is a config edit.

## 4. Git review monitor

### Discovery

- Walk breadth-first from each workspace folder using `d_type` only, no symlinks, maximum depth 6. Skip dot-directories and heavy names: `node_modules target build dist out vendor venv .venv __pycache__ .gradle .m2 .cache .idea bazel-out Pods DerivedData`.
- Walk each workspace folder the owner picked (section 1). `~/src` below is just the home machine's example.
- **Stop at a valid `.git`:** a directory containing `HEAD`, or a file starting with `gitdir:`. On this machine `~/src/.git` is an empty directory and Git says `~/src` is not a repository; without the check the walk found nothing [ran]. Always descend into the folder itself.
- **Budget:** 20,000 directories or 2 s. Past either, stop and name the heavy plain subtree so the owner can exclude it.
- **Cost** [measured]: on the 200-repo fixture, stopping at `.git` read 819 directories in 2.0 ms on one thread; a full walk read 12,729 in 100 ms. On the real `~/src` (ext4/NVMe), the validated stop walk took 0.26 ms; a partly cold full walk took 2.3 s for 23,795 directories.
- **Re-run the walk on every full sweep** (every 60 s while focused). It needs no watches, so a new clone in `~/src/team-a/new-svc` appears within a minute.
- **Repositories the walk cannot reach** (the full walk of `~/src` found five nested clones in ignored directories [ran]) come from `git worktree list --porcelain` per repository (3 ms; finds `.claude/worktrees/agent-x`), open files, directories the Projects panel (Phase 0: the Explorer) expands, and session cwds. The registry persists in `repos.json` in the state directory. Closing a workspace folder drops the repositories found only by walking it; one still holding an open tab or session stays until that tab closes (section 1).

### Status

```text
git --no-optional-locks status --porcelain=v2 --branch --show-stash -z --untracked-files=normal
```

Run with `LC_ALL=C GIT_TERMINAL_PROMPT=0`. Use `-uall` only for an untracked directory the owner expands.

[measured] 202 repos with a pool of 8: 49 ms wall; p50 1.7 ms, p95 2.5 ms, max 20 ms (a 25k-file repo); about 0.4 s CPU, mostly fork/exec. `-uall` produced 612 KB against 25 KB for `-unormal`. The slow path is a stale index stat cache: two real repos took 315 ms and 118 ms, and 1.3 ms and 1.7 ms after one ordinary `git status` refreshed the index.

- Pool of `min(8, cores)`; at most one status in flight per repository, with generation counters, as the Explorer already does [read: `GitState`]. 10 s timeout, then "slow". Entries capped at 10,000.
- **fsmonitor stays off unless asked for.** Scryne passes `-c core.fsmonitor=false` unless `git.use_fsmonitor: true`. **On macOS** Git's built-in fsmonitor daemon exists (`core.fsmonitor=true`) [docs] and could make cold status on large work repositories fast, but with a global `core.fsmonitor=true` Scryne's sweep would start a daemon in every repository it checks, about 200 at work. The speed-up is [unverified] until measured on the work Mac.

### Refresh triggers

Each trigger is debounced 300 ms per repository. The base is polling, not inotify.

| Trigger | Notes |
| --- | --- |
| **Fingerprint poll, every 5 s:** stat `index HEAD FETCH_HEAD packed-refs MERGE_HEAD rebase-merge rebase-apply CHERRY_PICK_HEAD REVERT_HEAD BISECT_LOG` in each Git directory | About 2,000 stats for 202 repos; the 8-name version took 2.5–3.1 ms [measured]. Catches commit, add, checkout, stash and fetch. No inotify watches. **Misses push**, which changes only `refs/remotes/**` [measured] |
| A session in the repository produced output, then was quiet for 2 s | Catches a push from a Scryne terminal, and agent edits |
| **Any agent changes to done, needs-* or error** | A **full** sweep, at most one per 10 s. Agents often edit sibling repositories, not just their cwd. About 50 ms wall per sweep warm [measured] |
| A document is saved or reloaded from disk | Refreshes its repository |
| Explorer watcher events in listed directories | Exist today [read: `panels/explorer/watch.rs`] |
| Full sweep: startup; window regains focus (repos not refreshed in 60 s); every 60 s focused; every 5 min unfocused | Catches edits made outside Scryne. Also re-runs discovery |
| inotify on Git metadata (later, only if 5 s latency annoys) | 995 watches for 202 repos [measured]. Budget min(8,000, 15% of `max_user_watches`). This machine already uses about 17.7k of 65,536, mostly VS Code [measured] |

Watching worktrees is ruled out: 12k–15k watches on the fixture [measured], an extrapolated 376k for 200 real repositories [unverified].

### Index refresh

**Off by default, with a one-click action** [proposal]. A repository whose read-only status takes over 100 ms twice shows "status slow (315 ms)" and a **Refresh index** button that runs `git update-index -q --refresh`. That writes only stat data, as the owner's own `git status` does, but it can briefly hold `index.lock` while an agent runs Git in the same repository, and the agent's command would fail. `git.refresh_index: "auto"` enables the research's rule: no `index.lock`, no output from a session in the repository for 30 s, 2 s since the last event. Ignore the `index` event the refresh causes.

### What counts as "to review"

**Decided:** uncommitted changes, untracked files and unpushed commits all count, on both machines. Gitignored files never count; the status command does not list them. An ignored file that is **open in a panel** and changes on disk still gets the tab notice and a Changed files row, because that tracking comes from `Documents`, not from Git (below). Per-repository mutes stay available for noise but are off by default.

| State | Listed | Badge |
| --- | --- | --- |
| Conflict (`u` entries), or merge, rebase, cherry-pick, revert or bisect in progress (stat in the Git directory) | yes, and also in **Needs you** | red `CONFLICT` / `REBASING` |
| Staged changes | yes | `+3` |
| Unstaged modified, deleted or type-changed; dirty submodule | yes | `~5` |
| Untracked (a collapsed directory counts as one) | yes, counted separately; mutable per repository | `?2` |
| Ahead of upstream; or no upstream and commits on no remote (`rev-list --count HEAD --not --remotes`, 1 ms) | yes | `↑2` / `↑3 local` |
| Repository with **no remote at all** | no; the unpushed check is skipped (one config read) | none |
| Behind only; stash only; detached HEAD with nothing unique | no; "Show all" shows them | `↓1`, `stash 2` |
| Clean | no; counted in the footer | — |

Without the no-remote rule, `--not --remotes` excludes nothing in a local-only repository, and every personal or experiment repository would show `↑N local` forever [unverified: from Git semantics].

### Rows

```text
⚠ svc-orders   feat/retry ↑2   +1 ~3 ?1   ◐ claude  ● codex   4m   (slow)
```

- Path relative to its workspace folder; branch or `detached @abc1234`; ahead and behind; counts; any operation in progress. Linked worktrees are listed under their main repository.
- **Agent badges:** one per session whose cwd is inside the repository, with its status glyph. Clicking focuses the terminal.
- **Last change:** the latest of the `.git/index` and `HEAD` mtimes, the last trigger, and the last status change. Never scans the worktree.
- **"New" dot:** the snapshot differs from when the owner last expanded the row. The snapshot is the porcelain output (minus `branch.ab`) plus `(size, mtime_ns)` of every dirty path. Porcelain v2 lines carry no worktree content, so an agent editing a file that is already ` M` leaves the line unchanged [unverified: from the format]. The extra `lstat` calls are at most a few hundred.

**Expanding a row** shows files straight from the held status output; no Git command runs. Each file shows XY status, both paths for a rename, `(open)` if a panel has it, and ✓ once viewed (Phase 3). `+/−` counts come from `git diff --numstat` (10 ms on the 25k-file repo [measured]), run once on expand.

**Commits to review.** A repository that is only ahead has a clean worktree, so its file list is empty. At home agents commit on branches ([requirements](requirements.md)), so this is the main home case. When a row is ahead or has local-only commits, expanding it also runs `git log --oneline --no-decorate @{u}..HEAD` (or `HEAD --not --remotes`) and `git diff --name-status <base>...HEAD`. Those files open with a `Range` diff target [proposal; about 0.5 day, estimate].

**Opening a file.** Enter opens the file, or focuses the panel that has it, in **Diff** mode:

| Target | Command | When |
| --- | --- | --- |
| Head (default) | `git diff HEAD -- path` | always; today's only mode [read: `panels/file/git.rs::diff_file`], which the owner has used |
| Staged / Unstaged | `git diff --cached -- path` / `git diff -- path` | a switch shown only when the file has both |
| Range | `git diff <base>...HEAD -- path` | from the commits list |
| Untracked | `--no-index /dev/null` | exists |

**Diff in context** (Phase 0b, decided 2026-10-31). The owner: "Just seeing the changed lines isn't always helpful." The file panel's Diff shows the whole file, with removed and added lines inline and every unchanged run collapsed behind an expander that opens it in place (more lines at a time, or all). The Diff header has two switches: **Whole file**, which expands every run, and **Side by side**. Scryne asks Git for the full file (`git diff -U<lines in file>`) instead of the default three lines of context. gpui-kit's diff viewer already has unified and split modes, collapsed unchanged runs and expansion [read: gpui-component 0.8.1 `diff/state.rs`, `with_context_lines`, `expand_unchanged`, `DiffMode::Split`]; today Scryne gives it Git's default patch [read: `panels/file/git.rs::diff_file`]. About half a day [estimate].

A file deleted in the worktree has nothing for `FilePanel::open` to open. It opens as a diff-only view built from `git diff HEAD -- path`. One diff takes 4–8 ms on the 25k-file repository [measured].

**Actions** on a repository: new session here, terminal here, open Git view (Phase 2b), reveal in Projects, refresh, mute untracked, hide. **In Phase 2 the owner runs Git by hand in a terminal** (decided 2026-10-31: "A MVP could even just have me open up a terminal and do git commands by hand with the UI having the notifications of changes and a visual diff"). Scryne shows what changed: Repos to review in the Inbox under each project (section 2), Git status on repository rows in the Projects panel, and the diff in context (from Phase 0b). Only repositories with something to review are listed, so clean ones never appear; the owner left VS Code's Git view because it "kept shoving all my repos in my face". Scryne never runs a Git write by itself, except the opt-in index refresh.

### Git view (Phase 2b, about 3 days, decided 2026-10-31)

The owner has "often wanted to git add and revert from the UI and even do the commit". The Git view does that over the git CLI; the model is Magit's status buffer ([Magit manual 4.7.1](https://raw.githubusercontent.com/magit/magit/main/docs/magit.org)).

- Opened from a repository's row in the Inbox or the Projects panel, or from a Diff. Sections for untracked (capped), unstaged, staged and unpushed changes, plus a banner for a merge or rebase in progress.
- **Stage** and **unstage** a file or a hunk; **revert** (discard) a file or a hunk, which always asks first; a **commit box** beside the staged diff, with amend.
- Each button runs one git command, shown in a command log with its output. Commits run the owner's hooks, because the CLI does.
- **Safety.** Scryne refuses a Git write while an agent in that repository is `working` or `index.lock` exists, and never runs one without a button press.
- **Later, when asked:** pull, push, fetch, create and switch branch, and compare against a ref, as buttons over the same CLI.

### When a review is done

**Git decides:** a repository leaves the list when Git reports nothing to review. **Viewed marks (Phase 3)** track progress; they are not approval. Each stores a fingerprint per (repository, path): XY, index OID, worktree size and mtime (plus a content hash when those match). A file is marked viewed after its Diff has had focus for 1 s, or by `v`. If the fingerprint changes, the mark drops and the row gets the "new" dot. Stored in `review.json` in the state directory.

### Changed open files

`Documents::check_disk` polls open files once a second, reloads clean buffers and raises a conflict for dirty ones [read: `documents.rs`]. It works for any open file, inside a repository or not, ignored or not. Phase 2 adds:

- `external_change_seq` and `seen_seq` on each document;
- a **Changed files** row per document reloaded while unseen, with "+N −M since you looked", computed in memory from the buffer before and after reload (not a diff against HEAD);
- a red **Needs you** row for a dirty buffer with a disk change, or a file deleted on disk.

Scryne never says "the AI changed this" unless a hook supplies the path.

**Turn scope (Phase 3).** When a session goes from working to done, compare two snapshots of its repository, including the dirty-path fingerprints above. The Done row then shows "changed 3 files in svc-orders", expandable. This is the cheap version of Antigravity's "N files changed" cards [docs].

## 5. Panel and tab indicators

Every tab has two slots. The left slot holds the panel's icon (the session's icon for terminals and agents, section 3; the file kind for documents) with the status glyph below drawn as a badge on its corner. The title is the session's label or the file name. Each condition has its own shape and colour, so colour-blind users can tell them apart.

| Condition | Applies to | Badge on the icon | Title | Clears when |
| --- | --- | --- | --- | --- |
| Needs you | needs-permission (lock), needs-input (`?`), needs-auth (key); document conflict or deleted (`!`) | amber filled circle with glyph | normal | the state changes, never on focus |
| Error | error; abnormal exit | red ✕ circle while unread, red outline once read | normal | unread on focus; glyph on next `working` or restart |
| Done / changed (unread) | done-unread; exited-0-unread; document changed on disk; BEL; a watch pattern match | green check (sessions) or blue dot (documents, BEL, patterns) | **semibold** | 1 s of focus, or typing |
| Done (read) | `done`, read | outlined green check | normal | typing; a new `working` or `blocked`; dismissing its Inbox row |
| Working | working | small static grey ring; reported progress as a thin underline | normal | the state changes |
| Exited (read) | exited and seen | grey square | dimmed | restart or close |
| Unsaved | dirty document | **right slot:** a dot that becomes × on hover | normal | save |

- **Static glyphs, no animation.** Thirty animated tabs would repaint continuously.
- **No Git letter in the tab.** The Diff switch already appears only when a diff exists, the Projects panel shows letters, and the Inbox lists repositories.
- **Roll-ups (Phase 1e):** the overflow chevron shows the highest-priority hidden glyph and a count; collapsed areas show amber and green counts.
- **Implementation:** one helper, `workspace/badges.rs`, maps an `Indicator` to an element. Today the glyph is drawn twice: `skin.rs::tab_row_element` tints the kind icon with `theme.warning`, and `TerminalPanel` draws its own dot [read]. Both move to the helper; file panels use it too.

## 6. Layout and default arrangement

`Workspace::build_default_layout` builds this default; the trial lays out its own `agent`, `shell`, `tunnel` and `logs` terminals (`fixture::layout`):

```text
┌ title bar:  ▲1  ✓1   Scryne (1)                                                         ┐
├───────────────┬─────────────────────────────────────────────────────────┬───────────────┤
│ INBOX     [–] │ center: agents   ◆ retry-fix ▲ | ◇ dto-gen ◌            │ right dock:   │
│ ▾ scryne ▲1   │ ─────────────────────────────────────────────────────── │ context rail, │
│   ◆ retry ▲   │ center: work     spec.md • | /Retry.java (diff)/        │ closed        │
│               │                  (/italic/ = the preview tab)           │ [proposal]    │
│ ▾ svc ✓1      │                                                         │               │
│   ◆ fix ✓     │                                                         │               │
├───────────────┤                                                         │               │
│ PROJECTS      │                                                         │               │
│ ▾ scryne      │                                                         │               │
│   ◆ retry ▲   │                                                         │               │
│   ◇ dto-gen ◌ │                                                         │               │
│   ▸ shell     │                                                         │               │
│   ▸ ~/src/... │                                                         │               │
│ ▸ svc         │                                                         │               │
├───────────────┴──────────── bottom: Utilities (collapsible) ────────────┴───────────────┤
│ shell | tunnel                                                                          │
├ status bar: focused session status · source · repo/branch ──────────────────────────────┤
```

- **Fixed:** the title bar and the status bar. Everything else can move.
- **Left dock:** 340 px (section 2), the Inbox above the Projects panel (decided 2026-11-01). Edge docks hold a full split tree; gpui-kit has no top dock and no floating windows [read].
- **The Inbox sizes to its rows** (decided 2026-11-01). Scryne sets the split between the Inbox and the Projects panel from the Inbox's row count through `DockArea::set_split_sizes`, giving Projects the rest [read: gpui-base 0.8.1 `dock/dock_area.rs`]. A split slot is never drawn below 100 px (`PANEL_MIN_SIZE`) [read: `resizable/panel.rs`], so up to about four rows the Inbox stays at 100 px. It resizes only when its row count changes, and not while the pointer is over it. A size the owner drags is kept as its largest size.
- **A minimized Inbox is a strip, never nothing** (decided 2026-11-01; the owner: it "should always be visible in some way but possible to minimize when you are focusing on something"). The `[–]` button in the Inbox header, X on its tab, or the command `inbox.minimize` (no default key) minimizes it. It stays in the dock but reports itself hidden through `Panel::visible`, so its slot collapses and Projects takes the height, while the Inbox keeps its place and split [read: `dock/panel.rs`, `dock/dock_area.rs::render_node`]. The Projects panel then draws a one-line strip at its top, wherever that panel is: `INBOX ▲1 ✓1 ▸`. A click on the strip, or Ctrl+Shift+I, brings the Inbox back at its last size and focuses it. Hiding the Projects panel while the Inbox is minimized brings the Inbox back first, and minimizing the Inbox while the Projects panel is hidden brings the Projects panel back first, so the strip is never lost. If the Projects panel is a background tab in its group while the Inbox is minimized, the Inbox comes back. Nothing expands by itself. Only the singleton `inbox` minimizes; a filtered instance (Phase 1c) is an ordinary panel that X hides.
- **The right dock is a context rail** for the focused session [proposal]: its cwd, branch and worktree; its repository's changes, a click opening the diff in context; and, from Phase 3, the files its last turn changed. Closed by default. The Browser Preview (spec 009), one reusable web and media panel that cannot be dragged into tab groups, lives there. It needs Phase 2's Git data, so it would come with Phase 2b (about one more day [estimate]).
- **Tabs** in the sketch show each session's icon (◆ Claude, ◇ Codex) and label, not the command name.
- **Singletons:** the Inbox and the Projects panel (keyed `inbox` and `projects`; Phase 0's Explorer is keyed `explorer`, section 1). Opening one again focuses it. When minimized (the Inbox) or hidden with X (the Projects panel), its shortcut brings it back where it was (Tabs, below); Reset layout puts it in the default place. Positions persist.
- **New panels:** an agent session goes to the center group that last held a focused agent; a utility profile to the bottom area; a file to the last focused center group (exists). Profiles can override with `area`. A jump always focuses the existing panel and reveals its area.

### The Projects panel (replaces the Explorer, Phase 1b; decided 2026-10-31)

Two purposes, two panels: the Inbox shows what needs the owner; Projects shows what is in each project. The owner: "If I wanted just an explorer, I could create a project with just a folder in it."

- Each project is a node whose header always shows, even with one project, because it holds the project's menu: New session, New terminal, Add folder…, Rename, Close project.
- Under it come its **sessions**, agents first and then terminals, one line each with its icon, label and status badge. This includes every session not yet ended, whether or not it has a tab (owner: "Make sure that terminals and agents that hadn't been terminated still can be found under their project"). A session with no tab has a small "no tab" marker (accepted, section 12, seventh round); a click shows it in the preview tab (Tabs, below).
- Then come its **folders**, each a file tree that works as Phase 0's Explorer does: loaded on demand, New session here on every directory, and, once Phase 2 is built, Git status on repository rows.
- "Just an explorer" is a project with one folder.

Phase 0 built this as the Explorer, below the Inbox in the left dock; the rules below carry over to the Projects panel.

**Dragging rule** [read: gpui-base 0.8.1 `dock/tab_group.rs`]: a group is draggable when `!is_locked && !is_last_panel`, and `is_last_panel` means the group is alone in its container with at most one visible panel. In the prototype the Explorer was alone in the left dock and could not be dragged out; since Phase 0 it shares the left dock with the Inbox and can be dragged.

If it is moved, the shortcuts follow. In the prototype `area_name` mapped `DockPlacement::Left` to "Explorer" and `on_toggle_explorer` always toggled the left dock, so after a move Ctrl+Shift+B would have hidden the Inbox. Phase 0 fixed this: `ToggleExplorer` finds the area holding the Explorer and reveals and focuses it, or collapses that area, and area names are positional (Left, Right, Bottom, Main). The Projects panel keeps that behaviour.

**What the Projects panel's folder trees must do** with about 200 repositories. Row virtualization (`uniform_list`) limits what is drawn; it does not stop eager walks or unbounded Git work, so [proposal]:

- Never load every file at startup. Enumerate directories on demand, with caching and targeted invalidation (section 1, Startup).
- Keep Git status apart from tree expansion: a collapsed repository can be dirty. Today the Explorer runs `git status` only for a repository it has listed, so with `~/src` open, a collapsed `~/src/scryne` shows nothing (the owner noticed, section 12, fourth round) [read: `panels/explorer/mod.rs`]. From Phase 2 the Projects panel reads status from `Repos` (section 4): a collapsed repository row shows its status dot, the branch and the same `+ ~ ? ↑` counts as its Inbox row; when the row is too narrow, the counts and branch shorten before the name does [proposal].
- **New session here** (owner's request: "Right click in the explorer to open an agent in that directory"). Every directory row's context menu has **New session here**, a submenu listing the profiles with their icons and labels in file order, and **New terminal here** (`default_profile`). Both start in that directory; on a file row they use its directory. A folder's own row has Remove folder from project. Phase 1b [proposal].
- Limit concurrent file system and Git work, and never block the UI thread.
- Keep filtering the loaded entries separate from searching file names across repositories that are not loaded. Changing the tree filter never starts a whole-workspace scan; cross-repository search is `rg` and Quick open (Phase 3e and 3f).
- Preserve selection, focus and expansion across external file system changes.
- Keep its useful view state when it is hidden, moved or restored.

### Tabs: preview, hide and end (Phase 1b, about 1.5 days, decided 2026-10-31)

The owner wants "something like the file preview mode in vs code", extended to "Agents, terminals, files, even explorers, git operations", without being able "to accidentally close my terminal running port forwards or agent session" (section 12, fifth round).

- **One preview tab per center group** (each set of tabs in the main area), its title in italics. A single click on a row in the Projects panel or the Inbox shows that item in the preview tab, replacing the previous preview. The row can be a file, a file under Repos to review, a repository (its Git view opens), or a running session with no tab. The preview becomes an ordinary tab when the owner double-clicks its row or the tab, edits the file, types in the session, or chooses **Keep open** in the tab menu. The first edit is enough, so a preview tab is never dirty and a click elsewhere can never replace a changed file (owner: "Don't want to accidentally close a changed file without saving"). Next attention shows a session with no tab in the preview tab.
- **X hides a running session; it never ends one.** On an agent or terminal whose process is running, X removes the tab; the session keeps running and stays under its project in the Projects panel with its badge, and in the Inbox while it needs the owner or has a Done row or an unread exit. **End session** in the row or tab menu ends it, asking first while an agent is `working` or needs the owner. X on an exited session closes it.
- **Files:** X closes a saved file. On a dirty file it asks Save, Discard or Cancel.
- **The Inbox:** X minimizes it to its strip and never hides it (Left dock, above). **The Projects panel and the Git view:** X hides them. Ctrl+Shift+E or the command palette brings the Projects panel back in its last place, with the same rows expanded and selected. The Git view comes back on the next click on a repository row.
- **Split view:** the tab menu has **Split right** and **Split down**, which call `workspace/mod.rs::move_panel_to`; dragging a tab still works.
- **Today** [read at 4b6065b]: X on a terminal tab already leaves its session running with no tab, found again only through the New session picker or Next attention (`workspace/mod.rs::on_layout_changed`, `reattach_session`). X on a dirty file tab closes it without asking; the buffer stays in `Documents`. A closed Inbox comes back only through Reset layout. gpui-kit's dock has no preview or pinned tab, but `Panel::title` can return an italic title, and a tab can be replaced in place by adding the new panel, moving it to the old tab's position, and removing the old one [read: gpui-base 0.8.1 `dock/`].
- If this proves wrong: a setting can turn preview tabs off, and if X should end a session after all, X on a running session can ask Hide or End instead.

**Inherited from the prototype:** one-panel groups keep their tab bar and close button, scrollbars are always visible, and the Diff tab appears only when `git diff` finds changes. Phase 0 starts from these behaviours ([GPUI trial results](../prototypes/gpui-trial/docs/results.md); the fixes are listed in the [design process](../prototypes/gpui-trial/docs/design-process.md#trial-fixes-after-the-owners-first-use)).

## 7. Markdown editing

### Decided

Source plus Preview, with comments added inline from the Preview. In the owner's words, "the main thing I'd be doing is commenting, answering questions, etc. If I need to do real edits, I can go to the edit view." The owner already writes comments under several labels, such as `Decision:`, `Question:` and `TODO:`, and sometimes none, and points to Antigravity's document comments as a model. No rendered editor is planned.

### Inline comments in the Preview (Phase 2, 1–1.5 days, estimate)

- Hovering a block in Preview shows a **Comment** button below it. It opens a small **inline input in the preview**, never in Source, with a **label picker** in front: `Decision`, `Question`, `TODO`, `Note` and *(none)*. The list is configurable (`markdown.comment_labels`), and the last label used is preselected.
- On Enter it inserts `\n> Decision: <text>\n` (or `> <text>` with no label) after the block's span, as one range insert in the rope, so it is one undo step and untouched bytes never change. Shift+Enter adds a line; each extra line also starts with `> `.
- **Answering:** a block that is already a labelled comment, such as an agent's `> Question:`, gets a **Reply** button that inserts the comment directly below it, preselecting `Decision`. Section 12 of this document is the example.
- Labelled comments render as tinted callouts in Preview, coloured by label, so the owner's comments stand out from the agent's text.
- Task checkboxes toggle `[ ]` / `[x]` by the same kind of range edit.
- Blocks come from `editor_host::parse_markdown` with `BlockNode::span()`.
- Double-click in Preview jumps to Source at that position (Phase 3, with styled source).

**Not planned:** threaded or anchored comments stored outside the file. Comments are plain Markdown in the file, which is what agents read.

### The owner's tip: range decorations

The owner suggested using the editor's range decorations for Markdown styling. The API exists [read: gpui-base 0.8.1 `input/editor/decorations.rs`, via review]. `create_decorations_collection` takes GPUI `HighlightStyle`s (colour, weight, style, background, underline, strikethrough, `fade_out`) over ranges that follow edits and are not part of undo. `create_range_decorations_collection` draws `Fill` or `Frame` backgrounds. `EditorState` is `InputBaseState<EditorMode>`, so the prototype's buffer has both. Limits: no font size, and decorations do not affect layout, so headings cannot grow and markers can only be faded, not hidden.

**Styled source mode** [proposal; Phase 3, 1–2 days, estimate]: bold and italic spans; headings bold in the accent colour; syntax markers faded; labelled comment blocks with a `Fill` background in their label's colour; code spans tinted. It is byte-faithful by construction and keeps one rope, one undo and the existing conflict handling. Tables and images stay the Preview's job.

### Path

| When | What |
| --- | --- |
| Now (Phases 0–1) | Keep Source (`EditorState`) and Preview (`TextView`, 150 ms debounce) [read: `panels/file.rs`, `panels/file/preview.rs`]. One rope is the only source of truth; dirty and conflict state live in `Documents` |
| Phase 2 | Inline comments in the Preview, above |
| Phase 3 | Styled source mode; double-click Preview to Source |

Every edit is a range replacement in the existing rope, so untouched bytes never change. The micro-edit pattern comes from Zed's preview; copy the idea, not the code (section 8).

**Dependency rule.** Keep Markdown editing code inside Scryne, or vendor a crate at a commit known to compile with the pinned gpui-kit. A `^0.3` requirement is not enough: gpui-pre 0.3.9 → 0.3.10 changed `KeyBinding::new` to take `&'static str` and `Modifiers::secondary` to take `cx` [read in research], so a crate can resolve and still not compile.

## 8. Zed crates and licensing

**Decided: no Zed crates.** In the owner's words, "Since we don't need any zed crates now, we don't need to include it." Nothing in Phases 0–3 needs them; every planned feature is in Apache-2.0 crates already or is small application code. This keeps the closed-source option open.

**Why** [read in research]:

- At Zed 08cbb88, every Zed crate above GPUI that Scryne would want is **GPL-3.0-or-later**. GPUI and its plumbing are Apache-2.0.
- Linking any GPL crate makes the distributed binary GPL-3.0. Porting Zed code into Scryne files makes those files GPL derivatives, and removing the dependency later does not undo that. This is the standard reading of GPL-3.0, not legal advice.

**Keep these swappable** anyway, so the question can be reopened cheaply:

- **Git behind a trait,** `repos::Backend`, on the Git CLI. It covers reads (`status`, `diff`, `worktrees`) and the writes the plan adds (worktree add and remove in Phase 1d; stage, unstage, revert and commit in Phase 2b), so a library can later replace one operation at a time [proposal]. If Zed's `git` crate (22 internal crates, also drives the CLI) is ever used, it goes behind a `zed-git` cargo feature, never into core code.
- **Git libraries later, not now** (owner's decision, 2026-10-31: "We can consider just wrapping the cli for what we need"). Two are worth revisiting, both permissively licensed and pre-1.0 [read on 2026-10-31]:
  - **gitoxide** (`gix` 0.90, MIT or Apache-2.0) has status, diff, blame, fetch, clone, commit, branch and reference edits, and worktree add and remove. It lacks push, pull, checkout, switch, reset and hooks ([crate status](https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md)).
  - **grit** (GitButler's, `grit-lib` 0.5.27, MIT; independent of gix and libgit2) claims status, diff, blame, commit, checkout, switch, reset, branch, pull, fetch, push, clone, worktree add and remove, and hook execution. It was written mostly by AI agents, and its author wrote in June 2026 that "Nobody has used this for anything real yet" ([repository](https://github.com/gitbutlerapp/grit), [docs.rs](https://docs.rs/grit-lib), [blog](https://blog.gitbutler.com/true-grit)). Its old git-compatible CLI crate, `grit-git`, is GPL-2.0-only and must not be used.
  - GitComet uses `gix` for status and blame and the git CLI for the rest ([gitoxide discussion #2810](https://github.com/GitoxideLabs/gitoxide/discussions/2810)), and is AGPL-3.0-only ([repository](https://github.com/Auto-Explore/GitComet)); Magit is GPL-3.0. Scryne takes ideas from them, no code.
  - **When to revisit:** if Phase 2's first sweep of about 200 repositories on the work Mac, on a cold cache, does not finish in under 5 s (Phase 2's target), the first thing to try is computing status in-process with one of these libraries instead of the git CLI.
- **Terminal features on Apache-2.0 `alacritty_terminal`**, with Zed's code as specification only: `file:line` links (`RegexIter`, `Cell::hyperlink` for OSC 8), scrollback search (`RegexSearch`), foreground process and cwd tracking.
- **Rule for contributors and agents:** read Zed for ideas; never paste or adapt its code into Scryne files.

**Dependencies.** Choose best-in-class components that fit Scryne's actual workflow, not the ones mentioned first. MIT is Scryne's licence: MIT dependencies are the default, and another permissive licence needs an explicit compatibility and notice check. A dependency is selected only after it has been tried in integration with Scryne, with representative data and its neighbouring components.

**Before any release** (from the [GPUI trial's licence audit](../prototypes/gpui-trial/docs/results.md#packaging-and-license-observations-package), which covered Linux only):

- `option-ext` (via `dirs`) is MPL-2.0 only; there is no alternative licence to elect.
- Elect Apache-2.0 for `self_cell` (Apache-2.0 OR GPL-2.0) and `ryu` (Apache-2.0 OR BSL-1.0).
- 31 linked crates ship no LICENSE file, including gpui-kit itself and the tree-sitter grammars; notices must come from their repositories.
- Nothing bundles notices automatically. A cargo-about style third-party-license step is required, plus the Lucide (ISC) and Feather (MIT) notices for icons, and a FreeType credit if a build ever bundles FreeType.
- About 239 macOS, Windows and wasm crates in the lockfile need a per-target recheck.

## 9. Configuration

The owner is "good with declarative json config". **Recommendation: JSONC now**, deserialized into typed Rust structs with `#[serde(deny_unknown_fields)]` and defaults. Minimal in Phase 0, full in Phase 3.

- **Files:** `~/.config/scryne/settings.jsonc` on Linux and macOS alike (`$XDG_CONFIG_HOME` if set), so one dotfiles repository serves both machines; in Phase 3, an optional per-repository `.scryne/settings.jsonc`. Windows later uses `%APPDATA%\scryne`.
- **State** (layout, folders, review marks): `$XDG_STATE_HOME/scryne/` (default `~/.local/state/scryne/`) on Linux, `~/Library/Application Support/scryne/` on macOS.
- **Workspace folders are state, not config.** The owner picks them in the app (section 1). Config may list `folders` to seed a first run.
- **Parser:** `serde_json_lenient` 0.2.4 (Zed's choice) is in the local registry; `jsonc-parser` is not. Pick one in Phase 0.
- **Schema:** `schemars` 1.2.3 generates it through `scryne schema`. `deny_unknown_fields` would reject the `"$schema"` key, so the root struct gets `#[serde(rename = "$schema", default)] schema: Option<String>`, and a test parses the shipped example.
- **Paths:** `~` and `$VAR` are expanded on load; `Command` does not expand them.
- **Live reload (Phase 3):** `notify` 8.2.1 (already a dependency), 100 ms debounce. A bad save keeps the last good config and adds a Needs-you row that points at the line.
- **App-written state is separate:** `layout.json`, `workspace.json`, `repos.json`, `review.json` in the state directory. The app never rewrites config; the one exception is the commented starter file it writes once when no `settings.jsonc` exists (section 3). Dragging, renaming a tab and adding a folder change state only.

**Example:**

```jsonc
{
  "$schema": "./settings.schema.json",
  "version": 1,
  "folders": ["~/src"],   // seeds the first run only; afterwards the app's own list wins
  "discovery": { "max_depth": 6, "exclude": ["~/src/scratch"], "dir_budget": 20000 },
  "default_profile": "terminal",
  "profiles": {
    // Every profile is the user's own; Scryne's code names none. First run writes a starter set.
    // No command/program: a plain terminal. "command" is typed into the shell; "program" replaces it.
    // {agent_session} is the conversation id (section 3: Quitting and resuming).
    "terminal": { "area": "bottom" },
    "fish":     { "shell": ["fish", "-l"], "icon": "terminal", "label": "fish" },
    "claude": { "command": "claude --session-id {agent_session}", "resume": "claude --resume {agent_session}",
                "resume_fallback": "claude --continue",
                "agent": true, "icon": "claude", "label": "claude", "area": "center" },
    "claude-devbox": { "command": "devbox claude --session-id {agent_session}",
                       "resume": "devbox claude --resume {agent_session}", "agent": true, "icon": "claude", "color": "orange",
                       "label": "claude (devbox)" },
    "codex":  { "command": "codex", "resume": "codex resume --last", "resume_latest": true,
                "resume_pick": "codex resume", "agent": true, "icon": "codex" },
    "agy":    { "command": "agy", "resume": "agy --conversation {agent_session}", "agent": true,
                "icon": "antigravity", "label": "antigravity" },
    "pi":     { "command": "pi", "agent": true, "icon": "pi" },
    "tunnel": { "program": "~/bin/tunnel-bastion.sh", "icon": "tunnel", "label": "bastion",
                "area": "bottom",
                "watch": [ { "pattern": "[Pp]assword:", "state": "needs-auth" },
                           // The owner fills in the script's real lines for the Okta sign-in.
                           { "pattern": "<line before the browser opens>", "state": "needs-auth",
                             "until": "<line once signed in>" } ] }
  },
  "terminal": { "shift_enter": "\u001b\r", "shell_integration": true },
  "markdown": { "comment_labels": ["Decision", "Question", "TODO", "Note"] },
  // Omitted: the default is config::DEFAULT_SCRUB. A list here replaces it.
  // "scrub_parent_agent_env": ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION"],
  "attention": { "mark_read_on": "focus", "read_delay_ms": 1000, "dedupe_seconds": 30,
                 "desktop": ["needs", "error"], "sound": null },
  "git": { "pool": 8, "untracked": "normal", "review_unpushed": true,
           "sweep_seconds": { "focused": 60, "unfocused": 300 },
           "refresh_index": "manual", "muted_untracked": [], "hidden_repos": [] },
  "keys": { "attention.next": "secondary-shift-a", "attention.back": "secondary-shift-alt-a", "inbox.focus": "secondary-shift-i", "inbox.minimize": null },
  "hooks": { "attention": ["notify-send", "{title}"] }   // Phase 3: external command, JSON event on stdin
}
```

Profiles map onto the existing `ShellSpec` (`program`, `args`, `cwd`, `env`, `watch`, `title`) [read], adding `command`, `resume`, `resume_fallback`, `resume_latest`, `resume_pick`, `restore`, `agent`, `icon`, `label`, `color`, `shell`, `monitor`, typed watch targets, `area` and `shift_enter` (which overrides the `terminal` default). No `path_map`: sandbox paths match the host's (section 3).

External-command hooks come in Phase 3g; configuration as code is not planned.

## 10. MVP plan

**Working rules:** stay on gpui-kit =0.8.1 and add no Zed crates. Every phase ends with `cargo test --lib` passing, the headless `trial` passing (61/64 in the prototype's headless trial, three expected failures), a Linux build, and the owner using the build for real work. The Mac build is checked when the owner pulls (below); a Mac failure becomes a task, not a gate on the next phase. Platform-specific code (process info, shell integration, paths, dock badge) sits behind small per-OS modules so a Windows build stays possible. Days are agent-assisted working days [estimate].

**Where the code lives.** Phase 0 copies the prototype into a new top-level `app/` directory as the `scryne` crate. `prototypes/gpui-trial` stays frozen as the trial record, with its docs. File paths in the phase tables below (`src/...`, `assets/...`, `Cargo.toml`, `scripts/...`) are relative to `app/`.

**How the Mac gets tested** (owner's answer, section 12). Development sessions run on the Ubuntu machine. The owner pulls the branch on a Mac, the personal Mac mini for testing, runs the Mac checklist, and debugs there, as soon as each phase allows. Proposed: the first pull is the goal of Phase 0. Agents cannot build for the Mac from Linux [proposal for what follows]:
- **No compile check from Linux.** gpui-pre-apple's build script does its work only when the build host is macOS, and `metal_renderer.rs` `include_str!`s the shader file that script generates, so `cargo check --target aarch64-apple-darwin` fails on Linux [read: gpui-pre-apple 0.3.10 `build.rs`, `src/metal_renderer.rs`]. gpui-kit already enables `runtime_shaders` [read: gpui-kit 0.8.1 `Cargo.toml`], so the Mac needs no Metal toolchain.
- **`scripts/mac-check.sh`**: builds the `.app`, runs `cargo test --lib`, launches it once, and prints a short checklist of what to try by hand. The owner pastes back anything that fails.
- **No macOS CI** (owner's decision: "I'll just do the build myself on my mac mini for now"). Compile breaks show up at the owner's next pull. Pushing stays with the owner.

| Phase | Days | The owner can then |
| --- | --- | --- |
| 0 | 3.5–4 | On Linux, then the Mac: open and close the folders they pick, define their own profiles for terminals, agents and programs, start sessions from them with icons and labels, rename tabs, quit and get Claude sessions back in their conversations (other agents as their templates allow, or a Resume button), edit and preview files, review diffs |
| Projects lite (spec 003, part of 1b) | about 2.5 | Name projects, each with its folders and the sessions started in it, in the Explorer's place; start sessions in a project; find a session by its project |
| Repo status (spec 004, part of 2) | about 1 | See on a collapsed repository row that an agent changed something |
| 0b | about 0.5 | Read a diff with the whole file around it, collapsed runs and side by side |
| 1a | about 2 | See on every tab whether it needs them, finished or failed, including an agent typed by hand; jump to the next one |
| 1b | 6–7 | Work in several projects at once; see each project's agents, terminals and folders in the Projects panel and only what needs them in the Inbox; start agents from either; keep the number of tabs small with preview tabs; close a session's tab with X without ending the session, which stays under its project |
| 1c | about 2 | Jump back, keep a second filtered Inbox, mute noisy sessions |
| 1d | 1.5–2 | Start a second agent on the same repository in its own worktree |
| 2 | 5.5–7 | See which of ~200 repos need review, in the Inbox and on collapsed repository rows in Projects, read diffs and agent commits, comment on Markdown from the preview |
| 2b | about 3 | Stage, unstage, revert and commit from a Git view |
| 1e | about 1.5 | On the Mac, see an agent return to the shell; get a desktop notification while the Scryne window is unfocused; see status in the window title, status bar and collapsed areas |
| 3 | pick items | Fix daily pain one item at a time |

The rows are in build order (decided 2026-10-31; the two work-ready rows moved first on 2026-11-02, so the owner can move to Scryne at work after about 3–4 days instead of about 10). Phase 1e is the part of the original Phase 1a that waits until after Phase 2b; it moves earlier if the Mac needs it first. Phase 4 (projects) is now part of Phase 1b.

**Spec order** (decided 2026-10-31, reordered 2026-11-02). Each spec is kept to about 1,000 words. Specs are numbered in build order, and the work-ready path renumbered them. **003** is projects lite, the part of Phase 1b's first spec the owner needs to work: projects in the Explorer's place with their folders and sessions, New project…, and New session in the selected project. **004** is status on collapsed repository rows, Phase 2's P12 drawn from the panel's own Git state, which Phase 2 later moves onto `Repos`. **005** is diff in context (Phase 0b), a lightweight spec. **006** is agent status and attention (`specs/006-attention-spec.md`), Phase 1a: OSC 7501 and 3008, agents typed by hand, unread, tab badges, title-bar counts and Next attention. After 006 the owner uses Scryne at work and daily pain picks what follows; the default is the rest of Phase 1b in two specs (the rest of the project model, the Projects panel with sessions without tabs, Close project, Move to project and New session here; then the Inbox by project and tabs), then Phases 1c, 1d, 2 and 2b, and Phase 1e last. Until Phase 1e, Scryne on the Mac can tell that an agent returned to the shell only from its 7501 `clear`.

**Why Phase 0 grew.** The owner's answers move three things into it: the Mac build (the work machine), launch profiles with icons and labels (the "sea of terminals"), and resume on relaunch (warn and resume, for every agent). All three shape what is persisted, so they are cheapest before anything else is built on top. User-defined profiles (the starter file, Edit profiles and Reload settings) and Close folder add about half a day.

### Phase 0: run it on real work (3.5–4 days)

| Task | Files |
| --- | --- |
| Tag `gpui-trial-final` first. Copy `prototypes/gpui-trial` into a new top-level `app/` directory (without `target/` and trial output); rename the crate and binary to `scryne`; update the "throwaway" wording. `prototypes/gpui-trial` stays as it is, the frozen trial record | new `app/`; `Cargo.toml`, `src/lib.rs`, README |
| Minimal `config.rs`: profiles as data with no built-in names, in file order (`IndexMap`): `command`/`program`, `shell`, `agent`, `icon`, `label`, `color`, `area`, `shift_enter`, `watch`, `monitor`, `resume`, `resume_fallback`, `resume_latest`, `resume_pick`, `restore`; `default_profile`; `folders` seed; `$schema` field; path expansion. Read at startup, again on save from a Scryne panel and on Reload settings. A failed load keeps the last good config and shows a prompt with the file, line and message; at startup it falls back to the built-in shell | new `src/config.rs`; `src/main.rs` |
| Per-OS state and config directories (section 9); layout no longer keyed by one root (still honour `$SCRYNE_LAYOUT`) | new `src/paths.rs`; `src/workspace/layout.rs` |
| **Workspace folders:** Open folder… (native picker, several at once), Close folder with its tab prompt, Open recent, `workspace.json`; Explorer keyed `explorer` with folders as top-level nodes; command-line folder added for the run | `src/panels/explorer/mod.rs`; new `src/workspace/folders.rs` |
| Default layout from section 6; Inbox slot shows a placeholder until 1b | `src/workspace/mod.rs::build_default_layout` |
| `ToggleExplorer` follows the Explorer; positional area names | `src/workspace/mod.rs` (`area_name`, `on_toggle_explorer`); `src/workspace/chrome.rs` |
| Session UUIDs, persisted, as `SCRYNE_SESSION_ID`; agent profiles run inside the login shell (`command` vs `program`) | `src/sessions/terminal.rs`; `src/workspace/layout.rs` |
| **Icons and labels:** label chain (typed name, OSC 0/2 title, profile, command), Rename (double-click, F2, tab menu), icon set plus SVG path, persisted per session; tabs draw icon plus label | `src/sessions/terminal.rs`; `src/panels/terminal/mod.rs`; `src/workspace/skin.rs`; new `assets/icons/agents/` |
| **Profiles are user data:** first-run starter `settings.jsonc` from the agents found on the login shell's PATH, built from `assets/starter-settings.jsonc` (embedded with `include_str!`); New session picker (profile, then directory) ending in Edit profiles…; Reload settings; `default_profile` for New terminal; `shell` per profile | `src/config.rs`; `src/picker.rs`; `src/actions.rs` |
| **Quit and resume:** quit prompt lists running agent sessions with icon and label (today it lists only dirty documents; status joins in 1a); `command`/`resume`/`resume_pick` templates; relaunch resumes per `restore` | `src/workspace/mod.rs::ask_before_quitting`; `src/sessions/terminal.rs`; `src/workspace/layout.rs` |
| Environment scrub at the top of `main`; per-profile `shift_enter` | `src/main.rs`; `src/panels/terminal/keys.rs` |
| **macOS build:** keep `primary!` for built-in bindings, load config keys with `KeyBinding::load`; a minimal `.app` bundle with a `CFBundleIdentifier` (cargo-bundle or a small script), since notifications are off outside a bundle and the Dock launch test needs one; `scripts/mac-check.sh` for the owner's pull on the Mac (notifications, the native folder picker, key chords) | `src/workspace/mod.rs::init`; `Cargo.toml`; new `scripts/mac-check.sh` |
| Enable tree-sitter for the owner's languages (Java, TypeScript, Python, YAML and others gpui-kit offers; it has no JSON grammar [read in review]). Measure build time | `Cargo.toml` |
| Probe: one Claude prompt that triggers a permission request in `ptyprobe.py`; record the 7501 reports. On the work Mac, record `--help` for Codex, Copilot, pi, `agy` and `devbox` (does `agy` take a conversation id at launch?); run `devbox claude` under `ptyprobe.py` and check that the 7501 handshake and reports arrive; fill in section 3's resume table and the starter-file templates | `app/scripts/ptyprobe.py`; the work-Mac runs are owner checks |

**Acceptance:**

- [ ] **First run** with no config shows Open folder…; picking two folders shows both in the Explorer, and they are back after a restart. On Linux the inotify watch count in `/proc/<pid>/fdinfo` equals the number of listed directories.
- [ ] **Close folder.** Closing one of the two removes it from the Explorer and its directories from the watch list, and it stays closed after a restart; a terminal running in it keeps running; Open recent brings it back.
- [ ] **Own profiles.** With an empty `profiles` object, New session offers only Edit profiles… and New terminal opens the built-in shell. Adding a profile for a script, saving `settings.jsonc` in Scryne, and pressing Ctrl+Shift+N lists it with its icon and label, with no restart. No launch command line (`--session-id`, `--resume`, `--conversation`, …) and no profile key appears in `src/` outside `assets/starter-settings.jsonc` and tests; icon names, the environment scrub list and format parsers are allowed.
- [ ] Claude Code and Codex run for an hour of real work on Linux, and again on the owner's first Mac pull: paste, multi-line paste, Shift+Enter, Ctrl+C, mouse, resize. With Scryne started from the GNOME launcher or the macOS Dock, `claude` is found on PATH, and exiting it leaves a live shell in the tab.
- [ ] **Identity.** Ten sessions from four profiles are told apart at a glance by icon and label. A renamed tab keeps its name across a restart; a session the owner did not rename shows the title Claude sets.
- [ ] **Resume** (Linux first, then on the owner's first Mac pull). Quit with two Claude sessions, a devbox Claude session and a Codex session: the prompt lists all four. Relaunch: each Claude session, including the devbox one, is back in its own conversation; Codex is in its most recent one. A Claude session that was `/clear`ed before Phase 3 hooks resumes its first conversation, which is known and acceptable.
- [ ] **Launcher.** A `devbox claude` profile starts the sandboxed Claude and shows its own icon colour and label.
- [ ] After dragging the Explorer to the right dock, Ctrl+Shift+B toggles the right dock and the Inbox stays visible. It survives a restart, and Reset layout puts it back on the left.
- [ ] Every new chord works on the owner's GNOME session, and on the owner's first Mac pull (Cmd+Shift), including inside a terminal panel.

### The work-ready path (decided 2026-11-02)

The owner wants to move to Scryne at work as soon as possible: projects, a file browser, an editor, shells and Markdown preview are needed; launching agents, seeing that an agent changed something and the Inbox are wanted. Running agents and tunnels by hand in a shell is acceptable for now. Phase 0 has all but projects and Git status on collapsed repositories, so two slices of later phases come first.

| Slice | Task | Files |
| --- | --- | --- |
| Projects lite (spec 003, about 2.5 days, with folders shared between projects) | Projects as the Explorer's top-level nodes: a name, folders or files, and the sessions started in it; New project…, Add folder…, Rename, Remove from project; New session and New terminal in the selected project; a session row focuses its tab; Phase 0's folders become the first project; `workspace.json` holds projects | `src/workspace/folders.rs` → `src/workspace/projects.rs`; `src/panels/explorer/`; `src/workspace/new_session.rs`; `src/sessions/terminal.rs` |
| Repo status (spec 004, about 1 day) | A repository row shows its status dot and `+ ~ ?` counts while collapsed, from the panel's `GitState`, on a timer and on file changes | `src/panels/explorer/git.rs`; `src/panels/explorer/mod.rs` |

Projects lite lets any folder or file be in any number of projects, nested or not (owner, 2026-11-02: research in `~/src` while working in `~/src/scryne`); Scryne keeps one listing, watch and Git status per directory behind them. What it leaves to the rest of Phase 1b: Close project and Open recent for projects, Move to project…, New session here on every row, sessions with no tab, and the Inbox.

### Phase 0b: diff in context (about half a day; spec 005)

| Task | Files |
| --- | --- |
| Ask Git for the whole file (`-U<lines in file>`); collapsed unchanged runs with in-place expanders; Whole file and Side by side switches in the Diff header (section 4, Rows) | `src/panels/file/git.rs`; `src/panels/file.rs` |

**Acceptance:**

- [ ] A one-line change in a 500-line file shows that line with its neighbours, and the rest as collapsed runs that open in place. Whole file shows every line; Side by side shows the two versions in columns.

### Phase 1a: agent status and attention (about 2 days; spec 006)

| Task | Files |
| --- | --- |
| Always-on escape scanner split from `LineWatcher`; `WatchReader` gets `pty_slot`; `SessionEvent::Status`, typed-input event, last-output time, cwd from 3008 | `src/sessions/terminal.rs` |
| 7501 reply and parser; OSC 3008 and 7; unit tests for split reads, invalid reports and dedupe | new `src/sessions/osc.rs` |
| Status model: `SessionStatus { state, kind, source, app, detail, since }`, precedence, dedupe, `idle` after `working` as done | new `src/attention/status.rs` |
| `attention.rs` becomes a view over session status and document flags, with unread marks (`change_seq`/`seen_seq`). Keep `raise` for patterns | `src/attention.rs` → `src/attention/` |
| Stop focus from clearing needs-*; 1 s focus-to-read timer | `src/panels/terminal/mod.rs` |
| Tab indicator helper | new `src/workspace/badges.rs`; `skin.rs`; `panels/terminal/mod.rs` |
| Title-bar counts; Next attention in the new order | `src/workspace/chrome.rs`; `src/workspace/mod.rs` |
| A session is an agent from an agent-profile spawn or its first 7501 report until it returns to the shell (section 2); the quit prompt, the Projects panel's agents-first session order and where a new agent's tab opens (section 6, New panels) use this test; the quit prompt shows status; relaunch gives a report-only agent the banner of the profile with the same glyph (section 3) | `src/sessions/terminal.rs`; `src/sessions/restore.rs`; `src/workspace/quit.rs` |
| Icon from OSC 7501 `app=` when the profile gives none; the 7501 `title` joins the label chain (section 3) after the OSC 0/2 title and before the profile label | `src/sessions/osc.rs`; `src/sessions/terminal.rs` |
| `monitor`: a typed command's end gives `done` or `error` when unfocused; a watch rule's `until`; `WatchRule` gains `until` and a checked `state`, and `monitor` with `program` is rejected (spec 006 R2.7, R2.8) | `src/config.rs`; `src/sessions/terminal.rs` |

**Acceptance:**

- [ ] **Handshake.** `claude` reaches `idle` with source OSC 7501 within 2 s, with no hooks. This proves the reply beats DA1.
- [ ] **Transitions.** Submit a prompt: `working`. Switch away and let it finish: the tab gets a check and the green count rises. Focus it for 1 s: read. Type: `idle`.
- [ ] **Permission.** As the Phase 0 probe found. If Claude sends `blocked`, the tab shows needs-permission within 1 s, focusing does not clear it, approving does. If not, record it and move hooks earlier.
- [ ] **Codex** (a 7501 release): the same transitions with no configuration.
- [ ] **Shell return.** On Linux, quit Claude: the session goes back to `unknown`, not `exited`, through OSC 3008; after `cd`, a new session from it starts in the live cwd.
- [ ] **Owner's agents.** pi and Antigravity reach `idle` through OSC 7501 with no setup, as the owner reports they should.
- [ ] **Tunnel pattern.** `Password:` shows `needs-auth (pattern)` until Enter is typed.
- [ ] **Monitor and `until`.** A monitored command ending unfocused with exit 1 gives `error`; the Okta rule's status clears on its `until` line.
- [ ] **Typed by hand.** `claude` typed into a plain terminal shows Claude's icon and `idle` within 2 s; after `/exit` it shows the terminal icon and leaves the quit prompt.

### Phase 1b: projects, the Projects panel and the Inbox (6–7 days; two specs)

Spec 003 (projects lite, above) builds the start of the Projects task; this phase builds the rest.

| Task | Files |
| --- | --- |
| **Projects:** model in `workspace.json` (name, folders, sessions by key); Phase 0's folders become the first project; New project…, Close project, Open recent, Add folder…, Move to project…; `group_path` returns project, then repository (section 1) | new `src/workspace/projects.rs`; `src/workspace/folders.rs`; `src/sessions/terminal.rs` |
| **Projects panel** in the Explorer's place: project nodes with their menu, sessions (with or without a tab), folder trees from the Explorer; New session here and New terminal here on every directory; Ctrl+Shift+E (section 6) | `src/panels/explorer/` → `src/panels/projects/`; `src/workspace/mod.rs::start_profile` |
| **Inbox:** attention rows by project (section 2), `uniform_list`, one-line rows with icon, label and truncation, j/k/Enter/Space/←/→, `/`; "Group by repo" through `group_path`; each row shows its repository, found by walking up from the session's live cwd to the nearest valid `.git`; Ctrl+Shift+I; a New session button in the Inbox header, profile rows when the Inbox is empty, and New session here on an agent row's menu; height from its row count (`set_split_sizes`); minimize through the `[–]` button, X and `inbox.minimize` (`Panel::visible`), with the strip drawn by the Projects panel (section 6); Space dismisses a Done row and the header has Dismiss all done (section 2, When unread clears) | `src/panels/inbox.rs` (Phase 0's placeholder); `src/actions.rs` |
| **Tabs:** preview tab per center group; X hides a running session; End session; dirty-file prompt; X minimizes the Inbox; X hides the Projects panel and Git view and the key restores the Projects panel; Split right and Split down (section 6, Tabs) | `src/workspace/mod.rs`; `src/workspace/skin.rs`; `src/panels/file.rs` |

**Acceptance:**

- [ ] With two projects and 10 real or scripted agents, every agent is in the Projects panel under its project without expanding anything; the Inbox shows only those that need the owner or are done, in stable order; a working agent is in the Projects panel with its grey ring and not in the Inbox, with no focus change or tab reordering. Enter on an Inbox row reveals a collapsed area and focuses the session.
- [ ] An idle terminal is in the Projects panel and not in the Inbox; the tunnel's `Password:` prompt puts it in Needs you.
- [ ] An agent asking permission is in Needs you and badged in the Projects panel. Answering it from its Projects panel row removes its Inbox row with no other step, and answering another from its Inbox row clears its Projects panel badge; both rows open the same tab.
- [ ] A done agent the owner looks at for 5 s without typing keeps its Done row, now not bold, with an outlined check. Typing in it removes the row; so does Space on another done agent's row.
- [ ] Minimizing the Inbox, with `[–]` or X, leaves `INBOX` and the amber and green counts on one line at the top of the Projects panel; a click there or Ctrl+Shift+I brings the Inbox back at its last size and focuses it. With one row the Inbox is 100 px high; it grows as rows arrive, never while the pointer is over it.
- [ ] After the owner drags the Inbox taller, it never shrinks below that height as rows leave. X on the Projects panel hides it, and Ctrl+Shift+E brings it back in the same place with the same rows expanded and selected. Hiding the Projects panel while the Inbox is minimized brings the Inbox back first, and the reverse.
- [ ] X on a running agent's tab removes the tab only: the agent keeps running, stays under its project, and a click on its row shows it in the preview tab. End session on a working agent asks first.
- [ ] Single-clicking three files in turn leaves one italic preview tab showing the third; editing it makes it an ordinary tab. X on a dirty file asks Save, Discard or Cancel.
- [ ] Right-clicking `~/src/scryne` in the Projects panel and choosing New session here → claude starts Claude in `~/src/scryne`, in that project; the Inbox's New session button and an agent row's New session here do the same.
- [ ] Close a project that has a running terminal, a running agent and an unsaved file: Close project asks about the file first, and Cancel leaves the project open. After Save, both sessions stay listed under the dimmed project in the Projects panel. Reopen it from Open recent: its folders come back, and both sessions are still running. Close it again and end both sessions: the project leaves the panel.

### Phase 1c: polish the loop (about 2 days)

- Jump-back history (Ctrl+Shift+Alt+A); several Inbox instances with filters; 1–9, `m`, `r` (with confirmation) and `x`.
- **20–30 scripted sessions:** each prints `printf '\e]7501;state=blocked:kind=permission:app=t\e\\'` and variants; rows land in the right group under the right project header, in stable order.
- **Flood:** 20 sessions run `yes | head -c 50M` while the owner types in an editor. No dropped characters, no visible stall.

### Phase 1d: agents in worktrees (1.5–2 days)

| Task | Files |
| --- | --- |
| In a new worktree option in New session and New session here; `git worktree add -b scryne/<name>`; `.git/info/exclude`; `worktree_setup`; keep or remove on End session; the picker's suggestion while another agent is `working` in the repository; list of the worktrees Scryne made (section 3) | `src/picker.rs`; new `src/repos/worktree.rs`; `src/workspace/mod.rs::start_profile`; `src/config.rs` |

**Acceptance:**

- [ ] With an agent `working` in `~/src/scryne`, New session suggests a worktree; accepting it starts a second agent in `~/src/scryne/.worktrees/<name>` on `scryne/<name>`, and `git status` in the main checkout shows nothing new.
- [ ] Ending that session and choosing Remove removes a clean worktree and keeps the branch; with uncommitted changes, Git refuses and Scryne shows why.

### Phase 2: review without opening VS Code (5.5–7 days)

This phase does not replace VS Code for everything: there is no repository-wide search yet (Phase 3).

| Task | Files |
| --- | --- |
| `Repos` global **beside** the folder trees' `GitState` (from Phase 0's Explorer): registry, snapshots, classification, scheduler, pool, `Scope`. The Projects panel moves onto it later in this phase | new `src/repos/mod.rs` |
| Discovery with validity check, budget, re-run on each sweep | new `src/repos/discover.rs` |
| Porcelain v2 parser (branch, ab, stash, `u`, submodule); dirty-path `(size, mtime)` | new `src/repos/status.rs` |
| Fingerprint poll; sweep timer; full sweep on agent transitions (1 per 10 s); no-remote rule | new `src/repos/poll.rs` |
| `tcgetpgrp(pty.file())`, then `/proc/<pid>/{cwd,comm}` on Linux or `proc_pidinfo` on macOS, as the cwd fallback when the shell reports nothing. `Pty::file()` exists on Unix [read: alacritty `tty/unix.rs`] | new `src/sessions/procinfo/{linux,macos}.rs` |
| Document change tracking, before/after counts, conflict and deleted rows, refresh on save and reload | `src/documents.rs` |
| Diff targets `Head` (default), `Staged`, `Unstaged`, `Range { base }`, `Untracked`; deleted files as diff-only view | `src/panels/file/git.rs`; `src/panels/file.rs`; `OpenFile` in `src/actions.rs` |
| Repos to review and Changed files rows; agent badges; commits list for ahead and local-only rows | `src/panels/inbox.rs`; `src/repos/mod.rs` |
| The Projects panel reads `Repos` instead of its own `GitState` (formerly Phase 3k): collapsed repository rows, which show their dot and counts since spec 004, gain the branch | `src/panels/projects/mod.rs`; `src/panels/projects/git.rs` |
| Inline comments with a label picker, Reply under an existing labelled comment, callout rendering, checkbox toggles in Preview | `src/panels/file/preview.rs`; `src/panels/file.rs` |

**Acceptance:**

- [ ] **Home machine.** With `~/src` as a folder of a project, the Inbox lists exactly the repositories with non-empty porcelain v2 output, or that are ahead or unpushed with a remote. The empty `~/src/.git` does not stop discovery. Ignored files never list a repository.
- [ ] **Work machine.** The first sweep over about 200 repositories finishes in under 5 s on a cold cache. Clean repositories never appear; slow ones are flagged. **Record the numbers**; cold cost is the main unknown.
- [ ] **Fixture** (`make_fixture.py`): all 12 dirty scenarios appear; the touched-but-unchanged, behind-only and stash-only repositories do not.
- [ ] **Agent round trip.** An agent in X edits X and sibling Y, then finishes its turn. Within 3 s (the done transition's full sweep), both are listed. Enter focuses the file panel in Diff against HEAD.
- [ ] **Agent commits.** An agent commits on a branch with no upstream. The row shows `↑N local`; expanding it lists the commits; a file opens as a range diff.
- [ ] **Commit and push.** `git commit` in a terminal updates the row within 5 s. `git push` from a Scryne terminal clears `↑N` within 3 s; from outside, within one sweep.
- [ ] **Open-file change.** An agent changes an open, clean, background file: the tab gets a blue dot and a Changed files row appears. The same happens for an open gitignored file. A dirty buffer gets a red row and loses no text.
- [ ] **Comment.** From Preview, add a `Question:` comment below a table and a `Decision:` reply below an agent's `> Question:`: `git diff` shows only the inserted lines, and one undo removes each.
- [ ] **Remove a folder.** After removing a folder from its project (or closing the project), its repositories leave Repos to review, except one still holding an open tab, which leaves when that tab closes.
- [ ] **Projects panel.** With `~/src` in a project and nothing expanded, a dirty `~/src/scryne` row shows its dot, branch and counts within one sweep, and a clean one shows none.
- [ ] **No new inotify watches** beyond the folder trees'. **No `.git/index` write** by Scryne with `refresh_index: "manual"` (compare mtimes).

### Phase 2b: the Git view (about 3 days)

| Task | Files |
| --- | --- |
| Git view panel: untracked, unstaged, staged and unpushed sections; merge or rebase banner (section 4, Git view) | new `src/panels/git_view.rs` |
| Stage, unstage and revert on a file or a hunk, through `git apply --cached` and `git apply -R` on the hunk's patch; revert always asks | `src/repos/write.rs` |
| Commit box with amend; command log with each command and its output; refusal while an agent in the repository is `working` or `index.lock` exists | `src/panels/git_view.rs`; `src/repos/write.rs` |

**Acceptance:**

- [ ] Staging one hunk of a file with two leaves `git diff --cached` showing only that hunk; reverting the other asks first, then leaves the file as staged.
- [ ] A commit from the commit box runs the repository's pre-commit hook, and the command log shows the command and the hook's output.
- [ ] With an agent `working` in the repository, every write button is disabled with the reason.

If the owner accepts the context rail (section 6) [proposal], it is built here, about one more day.

### Phase 1e: the rest of the attention work (about 1.5 days)

The part of the original Phase 1a that waits until after Phase 2b, or comes earlier if the Mac needs it first.

| Task | Files |
| --- | --- |
| OSC 9/777/99 and 133; focus reports; `working (stale?)` after 30 min with no refresh | `src/sessions/osc.rs`; `src/panels/terminal/mod.rs`; `src/attention/status.rs` |
| Shell integration for zsh (four `ZDOTDIR` files) and bash (`--rcfile`, without `-l`): OSC 7 and 133; the bash script stands down when Ubuntu's 3008 functions are defined; typing a profile's command at the first prompt mark; the exit-report rule for `resume_fallback` and the most-recently-active rule for `resume_latest` (section 3) | new `assets/shell/`; `src/sessions/terminal.rs` |
| Window title, status-bar source, collapsed-area counts | `src/workspace/chrome.rs`; `src/workspace/mod.rs` |
| Desktop notifications through GPUI, only while unfocused | new `src/notify.rs` |

**Acceptance:**

- [ ] **Shell return on the Mac.** Quit Claude: the session goes back to `unknown` through Scryne's zsh integration, and the status bar shows the live cwd after `cd`.
- [ ] **Desktop.** With Scryne unfocused, a blocked agent raises one notification; three within 10 s merge into one.

### Phase 3: items picked by daily pain

Each item is independent.

| Item | Days | Acceptance |
| --- | --- | --- |
| a. Terminal path and URL links: Ctrl-click `src/foo.rs:42`, resolved against the cwd, opens or focuses the panel at that line | 1–2 | Paths in agent output open the existing panel |
| b. `scryne` CLI, ingest-only socket, hook installer with diff and clean removal for Claude Code and Codex, then pi, Copilot and Antigravity as their formats are checked; Codex resume by exact id | 2–3 | A permission row shows the tool name; hook plus 7501 for one event make one bump; removal restores the file byte for byte |
| c. Viewed fingerprints; turn-scoped "changed N files" | 1–2 | Mark viewed; the agent edits the file again; ✓ drops |
| d. Styled source mode (range decorations); double-click Preview to Source | 1–2 | `git diff` empty after opening and saving an unedited file |
| e. Repository text search through `rg` | 1 | Search the focused panel's repository |
| f. Quick open in a repository (`git ls-files`, no indexing) | 0.5 | Ctrl+P in the focused panel's repository |
| g. Config live reload, schema, key overrides, external hooks | 1 | A bad save keeps the last good config and shows a row |
| h. In-app toasts | 0.5 | Only for off-screen sessions |
| i. Index refresh, one click and `auto` | 0.5 | A 300 ms repository drops to about 2 ms |
| j. Scrollback search on `RegexSearch` | 1 | Find text in a long agent transcript |
| l. Scratch documents survive restart ([requirements](requirements.md)) | 1 | An untitled buffer is back after quit and relaunch |

**Not in the MVP:** pull, push and branch buttons (after Phase 2b, when asked); a rendered Markdown editor; inotify metadata watches; a Windows build (kept possible, tested later on the home Windows machine); a supervisor that keeps agents alive after Scryne quits; monitoring agents started outside Scryne; Lua and gpui-shell; Zed crates.

## 11. Risks

| Risk | Mitigation |
| --- | --- |
| Claude's `blocked` report has never been observed | Phase 0 probe; hooks move earlier if it is missing |
| OSC 7501 was proposed 2026-10-06; its grammar may change | Strict parser; the source is always labelled; BEL, patterns and hooks as fallbacks |
| The 7501 reply could lose to DA1 in practice despite the reading | First Phase 1a check. If it fails, write straight to the PTY writer from inside `read()` |
| The macOS build has not been compiled or run; GPUI's macOS backend is Zed's main platform, but gpui-kit on macOS is untested here. Agents work on Ubuntu, so Mac breakage surfaces only when the owner pulls | `scripts/mac-check.sh`; the owner builds on the Mac mini at each pull on the Mac mini as soon as Phase 0 builds there |
| Shell integration conflicts with the owner's setup (Oh My Zsh, Powerlevel10k, a custom `ZDOTDIR`, Homebrew in `~/.zprofile`) | All four zsh startup files source the owner's own; `ZDOTDIR` restored at the end; hooks re-appended after the owner's; `shell_integration: false`; process-info cwd as fallback |
| Resume flags for Copilot and pi are unknown here; whether `agy` accepts a conversation id at launch is unknown | Templates in config, so a wrong default is an edit; Phase 0 records each `--help` |
| Agents in a sandbox report container paths | The owner's devbox mounts `~/src` at the same path (section 12); a mapping returns only if a Windows/WSL setup needs one |
| Work machines run older or centrally managed agents [unverified] | BEL and patterns now, hooks in Phase 3; the row says "no status support" |
| Cold-disk `git status` at work is unmeasured; a stale stat cache made two repositories 100–200× slower [measured] | Rows fill progressively; "slow" flag; one-click index refresh; configurable sweep |
| gpui-kit releases about weekly with exact pins | Stay on 0.8.1; vendor any GPUI-dependent crate at a known-good commit |
| Attention noise with 30 agents | Stable order, dedupe, mutes; idle sessions and plain shells stay out of the Inbox; a Done row stays only until the owner types in the agent, it works again, or the owner dismisses it |
| `/proc` process info is Linux-only; OSC 3008 is Ubuntu/systemd-specific | Scryne's own shell integration (OSC 7/133) on macOS; `proc_pidinfo` fallback; Windows later |

## 12. Owner decisions (2026-10-30)

The owner answered the design's questions inline. The first four rounds keep each question as asked, with the answer verbatim; the fifth and sixth record the answers verbatim, and the questions' substance is in the sections above.

### First round

1. **Markdown default.** Is Source plus Preview, with inline "Add decision" and checkbox edits in Preview (Phase 2) and styled source (Phase 3), enough for daily use? Or is the 3–6 week editable rendered editor needed sooner?
  > Decision: source plus preview with inline add comment is good (I used comments with different labels like "Decision:", "Question:", "TODO:", without some label, etc).  Antigravity does something like that and the main thing I'd be doing is commenting, answering questions, etc.  If I need to do real edits, I can go to the edit view.
2. **Agents outside Scryne.** Should user-level hooks also report agents running in VS Code, Claude Desktop or other terminals, as read-only "external · cwd" rows with no focus target? If not, the Inbox is complete only once agents move into Scryne.
  > Decision: We can just monitor the agents inside scryne.  Once I have something with basic functionality, I'll switch over to it 100%.
3. **Agents and quitting.** Is "warn on quit, resume Claude by session id, restore other agents as a shell" acceptable? The alternative is keeping agents alive while Scryne is closed: a background supervisor, or tmux. tmux would hide OSC 7501 and `terminalSequence`, leaving only hooks and the socket.
  > Decision: We can do warn on quit and resume session.  Keep in mind it isn't just claude; its also codex, copilot, pi, and antigravity. All of those except copilot support OSC 7501 and I could use copilot through pi I think.
4. **Work machine.** What OS, and are agents launched directly or through Docker or devbox? macOS means a first macOS build and `proc_pidinfo`. A launcher means `/proc` reports the launcher's cwd, so profiles need the repository and possibly a path mapping. OSC 7501 works either way.
  > Decision: My work machine is Mac OSX.  I used to have a windows machine at work and do have one at home I could at least test on.  I also have a mac at home too.
5. **What counts as review.** Should untracked files and unpushed commits both count by default, with per-repository mutes? At home agents commit on branches; at work it may be noise.
  > Decision: Untracked files and unpushed commits do as well.  A gitignored file doesn't need to count for a git needing review.  If an ignored file is open for editing and changes, there should be be the tab notice.
6. **Hook installation.** In Phase 3, may Scryne offer to edit `~/.claude/settings.json` and `~/.codex/hooks.json`, always showing a diff first and offering one-click removal? Or only show snippets to paste?
  > Decision: Offering to edit the claude, codex, and other agent configurations would be nice.
7. **Zed crates.** Confirm "no Zed crates and no code adapted from Zed" for now, to keep the closed-source option. A GPL phase would allow Zed's `git` crate and freer reading of its terminal code, at the cost of that option.
  > Decision: Since we don't need any zed crates now, we don't need to include it.
8. **Projects later.** Once Phases 1–2 are in use, are filters (an Inbox scoped to a project) enough, or does each project need its own saved layout? The second needs a spike on several `DockArea`s in one window.
  > Decision: I really don't know what I want from projects.  I definitely still want to see my whole inbox all the time.  Mostly I thought of projects as the ability to group items in something like a tree not really as a filter to not see things.


> Important Note:  I would like to be able to identify which agent is for what and what a terminal is for.  It would be nice to have something like and icon (claude, codex, etc) and label (which could default to be the session name if available).  I imagine a sea of terminals without any identifier being confusing.  we will need to be able to define how an agent launches in the terminal, like `claude` would launch it in on the same machine but `devbox claude` would launch the one in my work docker sandbox.  This could extend to a terminal that launches a program right away like `tunnel-bastion.sh`.  A preconfigured launch like that is separate from the label we need for each panel but could inform the default label and icon.

> Important Note: There is a lot of discussion of opening `~/src` but we should let the user pick the directory, maybe multiple directories.  I know that terminal panels and likely agent panels need a current workign directory but that's probably managed by the terminal and/or the agent cli.

**Where each answer landed:** 1 → section 7; 2 → section 2 (Scope); 3 → section 3 (Quitting and resuming) and Agents in scope; 4 → Status, sections 2, 3, 9 and 10 (macOS in Phase 0); 5 → section 4 (What counts); 6 → section 3 (Installing hooks) and Phase 3b; 7 → section 8; 8 → section 1 (projects as a grouping tree) and Phase 1b (formerly Phase 4); the first note → section 3 (Launch profiles, icons and labels) and section 5; the second note → section 1 (Workspace folders).

### Second round (2026-10-30)

The follow-up questions and the owner's answers, verbatim:

1. **devbox paths.** The handoff says sandbox source paths are "often identical" to the host's. Is that true for every repository in the work devbox? If so, no mapping is needed; if some are mounted elsewhere, the profile's `path_map` ties the agent's rows to the right repository.
  > Answer: I've configured my devbox so it mounts the host (mac) ~/src to the devbox ~/src so paths are the same.  I setup the docker to edit the mac folder and mirror the structure for convenience.  The whole point of the docker devbox is to sandbox the AI so it can't reach any credentials or tools that could do damage at work.  I haven't done that at home because I don't have production servers and databases with PII to worry about.  I'm considering sandboxing at home though and would set it up similarly.  If I went back to windows at work the mounts would be different between windows and an ubuntu docker and I don't really know how I'd set it up there.  Previously I did all my windows development on wsl and would likely do that again because the development I did was annoying on windows.  Right now we can assume that the agent is working in a context that looks similar to the scryne host (or is on the scryne host).
2. **Antigravity in a terminal.** Which command starts Antigravity's agent in a terminal, and how does it resume a conversation? Scryne has only seen Antigravity described as an IDE.
  > Answer: antigravity is launched with `agy` .  `agy --conversation <id>` to resume conversation
3. **Which machine first.** Phase 0 targets both. If the Mac build hits a GPUI problem, should Phase 0 ship on Linux and keep going (recommended), or stop until the Mac works?
  > Answer: I'll start work on my ubuntu machine but would like it working on my mac as soon as possible.  We can do sessions on my ubuntu machine to get things working and then I could git pull on my mac to test and debug there.  I have a personal mac mini I can use for testing.

Two more requests came with these answers, in the owner's words:

> Make sure the launch profile isn't hardcoded, it needs to be configurable as I (or another user) adds their own shells for just a terminal, running an agent, or running a script/program.

> Just like you can open a folder, should be able to close one when no longer relevant.

**Where these landed:** 1 → section 3 (Launchers: no path mapping; the sandbox rules) and section 9; 2 → section 3's resume table and the example config; 3 → section 10 (How the Mac gets tested); profiles → section 3 (Profiles are the user's data) and Phase 0; Close folder → section 1 (Workspace folders) and Phase 0.

### Third round (2026-10-30)

1. **macOS CI.** Agents cannot compile for the Mac from Linux (section 10). Should a GitHub Actions `macos-latest` job check each push, so Mac compile breaks show up before you pull? On a private repository it uses paid macOS minutes. Without it, breaks show up at your next pull.
  > Decision: I'll just do the build myself on my mac mini for now.
2. **Hooks inside devbox** (Phase 3, not needed before). In-band OSC 7501 works inside devbox with nothing added. Hooks there would need Scryne's ingest-only socket mounted into the container: it accepts status reports and cannot run anything, but it is still a path out of the sandbox. Allow it as an option, or keep devbox agents on 7501 only?
  > Decision: I can open the socket.  Need a note to remind me to do so.
  > Question: Will it still work if I forget to open the socket?

**Where these landed:** 1 → section 10 (How the Mac gets tested) and section 11; 2 → section 3 (Launchers: hooks inside devbox, and what happens if the socket is forgotten). The answer to the question in 2: yes. Status still arrives through OSC 7501, and Claude's hooks through `terminalSequence`; only details with no in-band path are lost, and Scryne shows a hint.

### Fourth round (2026-10-31)

After using the Phase 0 build, the owner wrote, verbatim:

> It looks ok and is ready for final review, but its not quite usable for me yet and maybe I have to configure it or something.
>
> In the terminal that was running I ran `claude` and it didn't show up in the inbox.
>
> I need to be able to define agents and then open one or more of them.  There should be a way to do so from the inbox and from the explorer.  Right click in the explorer to open an agent in that directory.
>
> I made a change to a file and the diff appears as one of the views, but nothing in the inbox shows I have a pending git in that repo.  I'm going to need to work on how to view and manage a repo git operations.
>
> The explorer doesn't show any information about the git changes either.

Later the same day, while the attention spec (now 004) was being drafted, verbatim:

> Considering using gitoxide to provide a richer feature set for git.  Possible I'll want to be able to launch an agent with a git worktree or something like that to have multiple agents working in the same repo.  There is a tool called gitcomet that uses gitoxide.  I'm not sure how fully featured I want git to be and what exactly the workflow should look like.  Many praise magit (and its mentioned with gitcomet).  I use git alot of course but the most common stuff is pull, branch, compare, commit, etc and worktrees will be important if I try doing multiple agents in the same api.
>
> I'm starting to think how workspaces will work.  A workspace would be a collection of one or more folders and agents doing some work.  It might even look like the left panel in claude desktop, codex, and several others where each workspace in the inbox has a dropdown showing its agents, repos that need work, etc.  Still refining what goes there and how to keep it from showing too much.  Maybe an inbox organized by workspaces attention, and an explorer organized by workspace.  Its a mechanism of grouping work or projects and I expect I'd be adding and removing projects as I work.

And then:

> The inbox and explorer will be the main dashboard for the app and by default on the left like I can see in many of these agent managers

Then, before answering section 13's questions:

> Its not worth writing a git tool now , we can use the command line git just like we use the CLIs for agents.   Hopefully we can do an inline git diff so I can see changes in context.  Just seeing the changed lines isn't always helpful.  I've not used worktrees and because of that I've restricted my work mostly to one agent working on one (or maybe a couple repos) at a time.  This has caused me to have to put a fix on the back burner because an agent was already working on what I needed to fix.  I didn't even know worktrees existed and its something I need to use in my workflow.
>
> As I think on how I work the idea of a workspace for projects the more I think of it as a first class citizen and how I partition things in my head but didn't have the tools in vs code.  I work on multiple projects at a time and those projects involve one or more repos (could even be all repos at work with ~/src), one or more agents, and one or more terminal windows (for scripts, builds, etc) .  Projects will come and go as new ones arise and old ones finish.

And, correcting how question 1 was first read:

> I wasn't suggesting that there would be no git UI, I was saying its not worth it at this time to use gitoxide or gitcomet and try to add the missing features... at least your earlier comment led me to believe it didn't have pull and push.  So I wasn't sure what gitoxide actually gave me and its likely worth revisiting.  Right now if we can git away with just having the UI wrap calls to a git command line its good.  A MVP could even just have me open up a terminal and do git commands by hand with the UI having the notifications of changes and a visual diff.  Right now I've been falling back to using git on the command line because I didn't like how vs code kept shoving all my repos in my face.  Its not that I hate a good gui git tool.  I've often wanted to git add and revert from the UI and even do the commit but vs code drove me to the cli.
>
> I agree with the idea of using Project as my UI word for my projects.

**Where these landed:** `claude` typed by hand → section 2 (The Inbox panel: an agent typed by hand is an agent), section 3 (Quitting and resuming) and Phase 1a (spec 006); opening agents from the Inbox and the Explorer → section 2 (Starting agents from the Inbox), section 6 (The Projects panel: New session here) and Phase 1b; defining agents is Phase 0's profiles in `settings.jsonc` (section 3), already built; a pending change in the Inbox → Phase 2's Repos to review, unchanged; Git status on collapsed Explorer rows → section 6, moved from Phase 3k into Phase 2; managing Git operations → section 4 (Actions, Git view). The later messages, on gitoxide, worktrees, workspaces, diff in context and projects, → questions 1–10, since answered in the fifth and sixth rounds below; the Inbox and Explorer as the main dashboard on the left → Status.

### Fifth round: answers to section 13 (2026-10-31)

The owner answered section 13 inline. Accepted as recommended: question 1 (Git in Scryne: through the CLI, with a Git view later), question 3 (an agent in its own worktree), question 5 (which project a session belongs to), question 6 (the Inbox by project) and question 9 (diff in context, first, as a lightweight spec). Question 4's word, "Project", was settled in the fourth round; the rest of question 4 was not answered. The owner's question 7 answer settles what a project holds ("0 or more of each" of folders, agents and terminals); a folder in two projects and the first-run migration of Phase 0's folders stay open in question 4. The other answers, verbatim:

- Question 2 (gitoxide): "Accept recommendation.  We can consider just wrapping the cli for what we need.  There is also another rust project grit to consider."
- Question 7 (the Explorer by project): "I don't understand this and I was thinking on folding the explorer into a project and making the project and inbox the main dashboard (and even considering trying to fold them together somehow but I think they server two purposes). A project contains a collection (0 or more of each) of folders, agents, terminals, etc.  If I wanted just an explorer, I could create a project with just a folder in it."
- Question 8 (projects and the order of work): "Accept reccomendation pending looking at #7 answer."

And a note on tabs, verbatim:

> Important Note:  I've been considering a workflow that utilizes something like the file preview mode in vs code.  There you click on a file and it previews in the edit area but goes away when you click on another; double click to open permanently or pin it.  This could be extended to more things than just files to keep an explosion of tabs from happening (something I'm very guilty of).  Agents, terminals, files, even explorers, git operations, etc.  Agents, terminals, and maybe some other panels that are still active running something wouldn't actually close on hitting x on a tab, they would just be hidden to be found back in the project tree or inbox.  Files can be closed if saved.  Explorers can be closed but maybe keep track of what was open.  I'm really bad with having too many tabs open sometimes but defintiely don't want to accidentally close my terminal running port forwards or agent session between prompts (or worse one that is working).  I'm shooting for a clean workflow where the focus is on that dashboard of projects/inbox plus the things you are actively working on (editor, git diff, pull request, etc); I may have several things I'm actively editing and might even need a split view to compare files or coordinate work.

**Where these landed:** Git through the CLI, the Git view and gitoxide later → Status, section 4 (Actions, Git view), section 8 and Phase 2b; worktrees → section 3 and Phase 1d; projects and session membership → Status and section 1; the rest of what a project is → question 4, open again; the Inbox by project → section 2; diff in context → section 4 (Rows) and Phase 0b, with its spec first (section 10, Spec order); the Explorer → question 7, restated; the order of work → question 8; the note on tabs → question 10. Questions 4, 7, 8 and 10 were all settled in the sixth round.

### Sixth round: the last open questions (2026-10-31)

The owner accepted question 4 (what a project is) and question 8 (the order of work) as recommended. The other answers, verbatim:

- Question 7 (a Projects panel in place of the Explorer): "Accept recommendation.  The inbox being attention management and if you don't need attention you aren't there is good.  So an idle terminal is in the projects but not the inbox."
- Question 10 (preview tabs, and X hides a running session): "Accept recommendations.  Make sure that terminals and agents that hadn't been terminated still can be found under their project."

**Where these landed:** the project definition → section 1; the Projects panel → section 6 and Status; the Inbox as attention only → section 2; tabs → section 6 (Tabs) and Status; the order of work → section 10 (phase table, Spec order, Phases 1a, 1b and 1e).

### Seventh round: the sixth round's proposals (2026-11-01)

The owner answered the four proposals added in the sixth round, verbatim:

> As for the proposals:
> "close project" - yes anything with running sessions should stay or things would just get lost.  this implies that to completely remove a project you have to reslolve/terminate all the agents, terminal windows, un-saved files, etc.  That reminds me that if you edit a file, it should be taken out of the preview state.  Don't want to accidentally close a changed file without saving.
>
> "monitor: true" - Yes a shell can get inbox rows.  I'm going to need to figure out how to keep my tunnels from constantly being in the inbox though.  When the tunnel is used there are log messages coming to the screen I honestly don't care about.  What I care about is when the tunnel exits (rare), prompts me for my bastion login (often), or wants to open the browser for okta sign-in (daily).
>
> "project with nothing to show has no inbox header" - yes, the inbox should only be for things that need human input.
>
> "no tabs" - yes some sort of marker could help.  I'm trying to figure out what an empty project would be for though.  It would need a folder, shell, agent, or something for me to make a project.

**Where these landed:** Close project → section 1, Status and Phase 1b's acceptance; a preview tab stops being one at the first edit → section 6 (Tabs); shells with Inbox rows → section 2 (Plain shells), and keeping tunnels quiet → question 11; no header for a project with no rows → section 2 and Status, and whether Working rows fit "only for things that need human input" → question 13; the "no tab" marker → section 6 (The Projects panel); an empty project → question 12.

The owner then wrote about the layout, verbatim:

> Spending time in claude desktop gives me ideas for a layout.  Claude shows all of the sessions on the left with the ability to make new ones.  That is like my project panel and does have some indicators of activity like I want my project panel to have.  There is the chat in the middle like agents, shells, files, etc in mine.  On the right there is something showing the environment and notes on git changes, files, its where the browser would be), all the session rail info.  I've been trying to decide where the inbox goes, this is the critical action needed stuff that is kinda hidden in the claude desktop session management.  Do I split the left side between the project and inbox, put the inbox on the right,  have the inbox slide down on the left or right with some indicator when minimized that you need to look at something.  It should always be visible in some way but possible to minimize when you are focusing on something.

**Where this landed:** question 14.

### Eighth round: questions 13 and 14 (2026-11-01)

Question 13 asked whether working agents keep Inbox rows; question 14 asked where the Inbox sits and how it minimizes. The owner, verbatim:

> The inbox should be for "needs human attention" not for "actively working".  The project view can show something is working but what I need to know is when something is done working and either needs to ask me something or is waiting on my next prompt.  Like right now in claude desktop I have a couple sessions doing things and it shows progress but when it is done the color changes, but if that is in a list of 20 agents I can loose them.  One thing that would be nice is that if I deal with something that needs my attention from the inbox or the project panel it takes me to the same place and the "needs attention" is resolved in the inbox from each path.  I would find it annoying to notice an agent needs my attention in the project panel, go prompt it, but then find it in the inbox still claiming it needed attention.
>
> I like the suggestion above about the inbox ui.

**Where these landed:** no Working rows → section 2 (The Inbox panel) and Phase 1b's acceptance; attention resolved from either panel clears everywhere → section 2 (One state, wherever it shows) and Phase 1b's acceptance; the Inbox above Projects, sized to its rows and minimized to a strip → section 6 (Left dock, Singletons, Tabs), section 2 (keys, Width, Several instances), section 9 (`keys`), Status and Phase 1b, now 6–7 days. The context rail on the right was part of question 14's recommendation, but the answer names only "the inbox ui", so the rail stays a proposal (section 6, Phase 2b). The owner's "is waiting on my next prompt" raised question 15.

### Ninth round: question 15 (2026-11-01)

Question 15 asked when a Done row leaves the Inbox. The owner, verbatim:

> A done row should stay until I type into an agent, it starts working again, or I explicitly clear the inbox item.  I'll have to experiment with how an agent behaves using sub-agents.   Sometimes claude desktop shows a sub-agent as being under the main agent and sometimes you don't see anything in the left panel while the agent prompt comes back and you can type, there is still something running in the background.

**Where this landed:** section 2 (Session states, When unread clears, the Group table, keys, One state), section 5's indicator table, Ctrl+Shift+A's order, spec 006 R4.3 and R5.1, and Phase 1b's task and acceptance. Background sub-agents are for the owner's experiment; section 3's hook table already keeps a Claude session `working` while `background_tasks` is non-empty (Phase 3), and the 7501 path has no such signal yet.

### Tenth round: levels of agent autonomy (2026-11-01)

The owner, verbatim:

> I had the session doing some ADE research add some todo items.  There was an important item surfaced in the comparison about "isolation in levels"  I also need to consider levels of agent autonomy.  For example: At work I've been careful to not let agents commit before my review but at home I've started to allow agents to implement entire spec/plans and commit along the way.  They work in a branch (a worktree would probably be better).  At work I could do that at work but guard a final merge to a branch with squashing commits and guard the push up to github where I manually do a PR to the default branch (that PR by a human is required at work).  At home I'm more comfortable letting the agent commit, I haven't let it push yet but its not off the table.  At work I also isolate agents in docker because there are risky credentials on the machine I shouldn't let the agent touch.

**Where this landed:** the [requirements](requirements.md) (Git review and commit workflows) and [TODO.md](../TODO.md) (Decide: levels of agent autonomy). Not yet in the design; it bears on section 3's worktree agents (Phase 1d) and the comparison's "Isolation in levels".

### Eleventh round: worktrees, workspace folders, one Scryne (2026-11-01)

The owner answered questions 11 and 12 (section 13) and added, verbatim:

> For the kelper and worktree issue.  I think when creating a project you can pick 0 or more folders.  If you pick folders that are git repos we might want the default or optional behavior to be creating a worktree for each.  I think that AI work should at the very least branch by default and likely make a worktree.  There are cases you are just doing research and don't need a worktree.  Also might have folders without a git repo (I'm doing that now in a digitalgragon folder but getting nervous about not using git).  At the very least if you start agents in the same directory there should be warnings and suggestions about worktrees.

> One thing I am wondering about is the whole "workspace" needing a folder choice.  I wonder if this is a leftover concept from when you needed to pick a folder to work in and/or a legacy from my specific preference of using `~/src` for where my repos are.  Honestly we don't need to ask for a place for the generic place to use as a workspace.  We can just use something like `~/.scryne` like there is a `~/.claude`.  I intentionally don't want to have multiple copies of scryne running as it defeats the point of having a central place to do my work and not forget all the projects.  I'm tired of having 4 different vs code windows open with one for each project and sometimes loosing track of which onem has that shell window I was doing something in.  I want one place for my projects so I can define a project and open tools I need for that project.

On the proposals: "I'm actually having trouble responding to all the proposals because they are scattered all over."

**Where this landed:** questions 16 (worktrees by default) and 17 (workspace folders after projects, and one running Scryne) in section 13, and a single list of the proposals that wait on the owner at the end of section 13.

## 13. Open questions

11. **Keeping a tunnel quiet in the Inbox.** The owner wants a tunnel in the Inbox when it exits, asks for the bastion login, or wants to open the browser for Okta, and never for its log lines. What do the profile settings do?

    Recommendation:
    - **Output alone never makes a session unread or gives a plain shell a row.** Only a watch pattern, BEL (which marks only the tab) or an exit does (spec 006 R4.1); with `monitor`, a command's end would too (below). The tunnel's log lines need nothing.
    - **Every exit of a `program` profile gives a row:** Needs you for an abnormal exit (a non-zero code, or a signal other than SIGINT, SIGTERM or SIGHUP after the owner typed, spec 006 R2.6), Done for exit 0. ssh exits 255 when the connection drops; the script passes that on if it ends with ssh (`exec ssh …`). Section 9's tunnel is a `program` profile, so it needs no other setting.
    - **`monitor: true` gives a row when a command typed at the shell's prompt ends** (from OSC 3008, on macOS from Phase 1e through OSC 133): Done for exit 0, Needs you (`error`) for any other code, and none while it runs. Neither happens while the session has keyboard focus, and an end with code 130 or 143 after the owner typed counts as exit 0, as R2.6 treats SIGINT and SIGTERM. So a failing `grep` or a Ctrl+C in a focused terminal gives nothing. It suits a terminal where the owner runs long builds, and a tunnel typed in through `command`, whose end is a command's end. It is rejected on a `program` profile, which has no prompt; its exit already gives a row.
    - **A watch rule can have `until`**, a pattern whose match ends the rule's status. Typing Enter still ends it too (spec 006 R2.4); `until` is for a prompt the owner answers outside the terminal. The bastion login needs no `until`. The Okta prompt does, since the owner signs in in the browser:

      ```jsonc
      "watch": [
        { "pattern": "[Pp]assword:", "state": "needs-auth" },
        { "pattern": "<the line the script prints before opening the browser>", "state": "needs-auth",
          "until": "<the line it prints once signed in>" } ]
      ```

    If accepted: spec 006 gains `until` in R2.4, monitor's end-of-command status in R2.1 (with the focus and R2.6 exemptions) and its unread in R4.1; section 10's Phase 1a gains a task for both and an acceptance check that a monitored command ending unfocused with exit 1 gives Needs you and that the Okta rule clears on its `until` line; `config.rs` adds `until` to `WatchRule`, carries it per rule into the session, and rejects `monitor` with `program` as it rejects `shell` (its test `every_profile_field_parses` moves `monitor` to a `command` profile); section 3's profile table and spec 001 R3 list `monitor` for the Terminal kind and for a Program with `command`, and spec 001 R3.1 adds `monitor` with `program` to the rejected loads; section 9's example tunnel gets the Okta rule. Cost if wrong: small; these are profile fields, and the owner fills in the two Okta patterns from the script's real output.

  > Decision: Accept recommendation.

12. **Can a project be empty?** The owner: "It would need a folder, shell, agent, or something for me to make a project."

    Recommendation: no. A project always holds at least one folder or one session.
    - **New project…** asks for a name and then for folders, a profile to start, or both; it cannot finish with neither.
    - A project closes when it has no folders and its last session is ended (End session, or X on an exited session; an exited session not yet closed still counts) or moved to another project (Move to project…), or when it has no sessions and its last folder is removed. Open recent lists a closed project while it has folders or running sessions.
    - With no project open, New session, New terminal, the Inbox's profile rows and Open folder… start a new project named after the start directory or the folder.
    - Phase 1b's first run puts Phase 0's open folders and every restored session into one project, and makes none when there are neither; the Projects panel then offers New project… and Open folder….

    If accepted: section 1 (Projects) changes the first-run sentence to Phase 0's folders and restored sessions, adds the no-project-open case to the New session rule, and puts this rule under New project…; section 10's Phase 1b project task and acceptance gain New project… refusing to finish empty and the automatic close; the Status bullet on projects and decisions.md say a project is never empty.
    This refines "0 or more of each": zero of any one kind, but not zero of everything. Cost if wrong: small; an empty project could be allowed later with no change to the data.

  > Decision: A project needs something... a folder (maybe just a file), an agent, a terminal.  There needs to be a reason you have a project.  One of my projects at work is going to be two shells running my tunnels.  Other projects would be work.

16. **Worktrees by default.** The owner (section 12, eleventh round): AI work should "at the very least branch by default and likely make a worktree"; research needs none; some folders are not in Git; agents started in the same directory should get "warnings and suggestions about worktrees". Section 3 has a worktree only when the owner ticks **In a new worktree** (Phase 1d).

    Recommendation:
    - **An agent profile starts in a new worktree by default** when its start directory is inside a Git repository: the New session picker shows **In a new worktree** ticked, and **Here** is one click away. A profile sets `"worktree": false` to make Here its default, for research or review agents. Terminal and program profiles default to Here. A worktree always makes a branch (`scryne/<name>`), so "branch by default" comes with it; Scryne offers no branch-in-place choice, since switching branches in the main checkout moves the owner's own files and blocks a second agent there.
    - **Outside Git**, the picker says the folder is not in a Git repository, so Scryne cannot show the agent's changes or undo them, and offers **git init** on the owner's click. Starting anyway is allowed.
    - **Another agent in the same place:** when any agent session that has not exited has its cwd in the same repository (or, outside Git, the same directory), the picker names it and ticks In a new worktree even for a `"worktree": false` profile; outside Git it shows the warning only. This widens section 3's rule, which looks only at a `working` agent: a waiting agent will still edit.
    - **Worktrees across a project's repositories** (the Kepler model, where one task holds a branch in each of several repositories) stay open until the Kepler research in [TODO.md](../TODO.md), before Phase 1d. It cannot be the default for every repository in a project, since a project may hold all of `~/src`. Until then a worktree covers one repository.
    - **Merging back** stays with levels of agent autonomy (TODO.md).

    If accepted: section 3's worktree subsection and Phase 1d's task and acceptance change as above, the profile table gains `worktree`, and Phase 1d grows by about a quarter day [estimate]. Cost if wrong: small; it is a default in the picker.

17. **Workspace folders after projects, and one running Scryne.** The owner asks whether picking a workspace folder is a leftover, suggests something like `~/.scryne` for Scryne's own files, and wants exactly one Scryne running (section 12, eleventh round).

    What is true today: Scryne never asks for a folder to store its own data. Settings live in `~/.config/scryne/settings.jsonc`, and layout, open folders and review marks in one state directory (`~/.local/state/scryne/` on Linux, `~/Library/Application Support/scryne/` on macOS; section 9), the way `~/.claude` holds Claude Code's. The workspace folder list is Phase 0's stand-in for projects: the first run shows an empty Explorer with **Open folder…**, and nothing else waits on a folder. One window already holds everything, but nothing stops a second copy from starting.

    Recommendation:
    - **From Phase 1b there is no workspace folder list**, only projects. Folders belong to projects (Add folder… on a project), `workspace.json` holds projects and Open recent, and "workspace folder" leaves the UI and this document; "Workspace" stays the code's name for the window (section 1). Open folder… with no project selected makes a new project from that folder.
    - **A session in a project with no folder** (the owner's two tunnel shells) starts in its profile's `cwd`, or the home directory.
    - **Keep the current paths** rather than `~/.scryne`: they are built and tested, they follow each system's convention, and keeping settings apart from state lets a dotfiles repository carry settings without layout churn.
    - **One Scryne** (Phase 1c, about half a day [estimate]): at start, Scryne connects to a socket in the state directory. If another Scryne answers, it passes on its command-line folders, that Scryne raises its window and adds them, and the new process exits. A stale socket from a crash is removed. Phase 3b's `scryne` CLI later uses the same socket.

    If accepted: section 1's Workspace folders subsection folds into Projects, the Status bullet "The owner picks the folders" changes to say folders belong to projects, and Phase 1b (folders) and Phase 1c (one Scryne) gain the tasks. Cost if wrong: small; `~/.scryne` would be a path change in `paths.rs`.

Phase 0's probe still checks some facts: each agent's `--help` on the Mac, whether `agy` accepts a conversation id at launch, and whether OSC 7501 passes through devbox.

### Proposals waiting on the owner

Every behaviour the owner would notice that is marked [proposal] and not yet built, in one place, by phase. Answer under an item with `> Decision:`, as for the questions above. **Recommended:** a proposal left unmarked is accepted when its phase's spec is reviewed, so only the ones to change need an answer. Engineering choices also marked [proposal] are left to the specs and not listed: the grouping rules (section 1), the Projects panel's limits on walking and Git work (section 6), Git behind a trait (section 8), how the macOS shell integration reports (section 3) and the hook fallback without a socket (section 3).

Now:

- **P1. The Mac's first pull** (section 10, How the Mac gets tested): done 2026-11-02; the owner reports the Mac good enough to continue.

Phase 1a (spec 006):

- **P2. A hand-typed agent is an agent** (section 2, The Inbox panel): `claude` typed in a plain terminal gets the agent's icon, Inbox rows and a place in the quit prompt once it sends an OSC 7501 report, and stops counting when it exits to the shell.
- **P3. An agent that had already exited at quit** (section 3, Quitting and resuming): its tab comes back with the "agent not running" banner instead of resuming.
- **P4. Restoring a hand-typed agent** (same place): the tab comes back as a shell with the banner, and Resume runs the matching profile's `resume_pick`; it never resumes by itself.

Phase 1b (projects):

- **P5. Starting agents from the Inbox** (section 2, The Inbox panel): a **New session** button in the Inbox header, and profile rows to click when no project has a row.
- **P6. The default layout** (section 6, the diagram).
- **P7. New session here and New terminal here** on every directory row of the Projects panel, and Remove folder from project on a folder's row (section 6, The Projects panel).

Phase 1d (worktrees; see also question 16):

- **P8. The owner names each worktree**, with a default filled in (section 3, An agent in its own worktree).
- **P9. Worktrees…** on a repository's row lists the worktrees Scryne made, with branch and changes, and offers Remove (same place).

Phase 2 and 2b (Git review and the Git view; P12's dot and counts come first, in spec 004):

- **P10. Refresh index off by default**, with a one-click button on a slow repository (section 4, Index refresh).
- **P11. Commits to review**: expanding a repository that is only ahead lists the files its local commits changed (section 4, Rows).
- **P12. A collapsed repository row in the Projects panel** shows its status dot, branch and counts (section 6, The Projects panel).
- **P13. The context rail** on the right for the focused session (section 6; also in TODO.md, Decide).

Phase 3:

- **P14. Styled source mode** for Markdown (section 7).
