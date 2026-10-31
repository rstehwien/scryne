# Scryne design: attention-first workspace on GPUI

Date: 2026-10-30. Prototype: `prototypes/gpui-trial` on branch `gpui-trial` at `d3086e9`.

This is a design proposal. The owner's decisions are listed under Status and recorded in their own words in section 13. Everything else is a recommendation that the owner can change. Section 14 lists any questions still open.

## Status

### Decided by the owner (2026-10-30)

- **Platform: GPUI.** In the owner's words: "I'll go with the gpui based tool rather than electron." Scryne is built on gpui-kit =0.8.1, which pins gpui-pre =0.3.10. This supersedes "Desktop platform: Electron" in [decisions](decisions.md).
- **Platforms: Linux and macOS.** The home machine is Ubuntu; the work machine is a Mac, and there is also a Mac at home. Windows is a later test target (a home machine exists), so core code stays portable. Sections 3 and 10.
- **Markdown:** Source plus Preview, with **inline comments added from the Preview** under a label such as `Decision:`, `Question:` or `TODO:`, or none. Real edits happen in Source. No rendered editor is planned. Section 7.
- **Only agents started inside Scryne are monitored.** The owner will switch to Scryne fully once the basics work. Section 2.
- **Quitting:** warn, then resume each agent's conversation on relaunch. This covers Claude Code, Codex, Copilot, pi and Antigravity, not just Claude. Section 3.
- **Review counting:** uncommitted changes, untracked files and unpushed commits all count. Gitignored files do not, but an open ignored file that changes on disk still gets the tab notice. Section 4.
- **Hook installation:** Scryne may offer to edit each agent's settings file, showing the diff first. Section 3.
- **No Zed crates.** None is needed now. Section 8.
- **Projects** stay undecided. The whole Inbox stays visible at all times; a project, if added, groups items in a tree rather than hiding them. Section 1.
- **Every terminal and agent shows an icon and a label**, and launch profiles define how a session starts (`claude`, `devbox claude`, `tunnel-bastion.sh`). **Profiles are configurable, not hardcoded**: any user defines their own for a plain terminal, an agent, or a script or program. Section 3.
- **The owner picks the folders** Scryne opens, possibly several, and **closes** one when it is no longer relevant. Nothing assumes `~/src`. Section 1.
- **Sandbox paths match the host's.** The work devbox mounts the Mac's `~/src` at `~/src`, so no path mapping is needed. Section 3.
- **Antigravity** runs as `agy` and resumes with `agy --conversation <id>`. Section 3.
- **Ubuntu first, the Mac as soon as possible.** Sessions run on the Ubuntu machine; the owner pulls on a Mac, the personal Mac mini for testing, to test and debug. Section 10.

### What the owner asked for

| Need | Owner's words | Where it is handled |
| --- | --- | --- |
| Speed | "something ready quickly so I can start using it and refine it as I go" | Section 10: small phases, each usable daily |
| Attention | "I need to see everything that needs attention in one place and make it clear when looking at individual panels that a tab need attention or had some change" | Sections 2 and 5: one Inbox panel and tab indicators |
| Identity | "I imagine a sea of terminals without any identifier being confusing." | Section 3: profiles, icons and labels |
| Own profiles | "it needs to be configurable as I (or another user) adds their own shells for just a terminal, running an agent, or running a script/program" | Section 3: profiles are user data |
| Folders | "we should let the user pick the directory, maybe multiple directories"; "should be able to close one when no longer relevant" | Section 1: workspace folders |
| Projects | "I really don't know what I want from projects." | Section 1: not built now; grouping, never hiding |
| Configuration | "gpui-shell from the kit might let us do wezterm like customizations with code. But I'm also good with declarative json config." | Section 9 |

### Recommendations in this document

None of these is decided, and each is cheap to reverse. Every threshold, key binding and module name below is a proposal until built.

- **Model.** Stable keys, derived attention, grouping by repository. Projects later, as a grouping tree.
- **One Inbox panel** for everything that needs the owner: agents, repositories to review, and open files changed on disk.
- **OSC 7501 is the main agent status source.** The shell supplies the cwd and command boundaries: OSC 3008 on Ubuntu, and Scryne's own shell integration (OSC 7 and 133) on macOS. Hooks add detail later. Watch patterns stay, labelled as weak.
- **Git:** discovery stops at a valid `.git`; status uses porcelain v2; refresh by polling, not inotify.
- **Configuration:** declarative JSONC.
- **Phase order:** attention first, then Git review, then polish. Projects last.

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

## The three candidate designs

Three designs were drafted and scored out of 40 (fit, speed to daily use, growth without rework, soundness).

| Design | Score | One line |
| --- | --- | --- |
| **MVP** (fastest path) | 34 | Short phases on real seams; attention split across two panels. **Recommended backbone.** |
| **Inbox** (attention first) | 32 | Best match to "one place"; week-long phases and inotify from day one. |
| **Projects** (projects first) | 26 | Good roll-up ideas, but makes projects structural while the owner did not yet know what projects should be. |

Taken from the Inbox design: one Inbox panel, read vs resolved, stable ordering, the Changed files section, "since you looked" counts, viewed fingerprints, and the turn-scoped "N files changed" summary. Taken from the Projects design: a 1 s "seen" delay, no automatic relaunch of anything except an agent's own resume command, the Home project and a self-hiding rail for later, and a GNOME key-clash check.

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

The owner picks which folders Scryne opens, possibly several; nothing assumes `~/src` [proposal].

- **First run** with no saved folders shows an empty Explorer with an **Open folder…** button, which uses GPUI's native folder picker (`App::prompt_for_paths` [read: gpui-pre `app.rs`]). The picker allows several folders at once.
- **Open folder…** (also Add folder) and **Close folder** live in the Explorer's header, its context menu on a top-level node, and the command palette. The list persists in `workspace.json` (app state, beside `layout.json`). A folder passed on the command line is added for that run only.
- **Close folder** takes a folder out of the workspace when it is no longer relevant. Nothing on disk changes. Its Explorer node goes and Git discovery stops walking it. Repositories found only by walking it leave the Inbox and `repos.json`; one still holding an open tab or session stays until that tab closes. If open files or sessions are under it, a prompt lists them and offers **Close folder only** (the default: tabs stay open, and their rows group under "No repo" or their own repository) or **Close folder and its tabs**. The second goes through the usual unsaved-file and running-agent warnings.
- **Open recent** lists closed folders, newest first, from `workspace.json`. Reopening one brings back its review marks: `review.json` is keyed by repository path, and entries untouched for 90 days are pruned.
- The **Explorer** shows each folder as a top-level node. **Git discovery** (section 4) walks each folder.
- **A session's cwd is its own business.** A new session starts in the folder or repository selected in the Explorer, or in the focused session's cwd; after that the shell or agent moves wherever it likes, and Scryne follows the reported cwd. A session's cwd does not have to be inside a workspace folder; such a session groups under "No repo" or its own repository.

**Singleton keys.** The Explorer is keyed `explorer:<root>`, and `LayoutFile` stores one `root` and drops a layout saved for another [read]. With several folders: one Explorer keyed `explorer`, each folder a top-level node; a layout file not keyed by folder; Inbox instances keyed `inbox` and `inbox:<filter-name>`.

### Derived objects

These are computed, not stored:

- **Agent.** A session whose profile says `agent: true`, or that has reported `app=` over OSC 7501. It is a role a session has while a program runs in it.
- **Attention row.** Computed from the status of a session, repository or document, plus its read mark. Only read marks and review fingerprints are stored, so a lost or duplicated event cannot leave a stale *read* state. A lost *status* event is caught by the stale timeout, the shell's command-end report (OSC 3008 `end` or OSC 133 `D`), or process exit.
- **Review.** A repository's `git status` plus per-file viewed fingerprints.

```text
Folder ──discovers──▶ Repo ◀──cwd inside── Session   (follows the live cwd)
                       ▲
                       └──path inside── Document
Project (later) ──members/rules──▶ { Session, Repo, Document }   (a group in a tree; hides nothing)
```

### Rules that keep projects a later add-on

The owner does not yet know what projects should be, except that the whole Inbox stays visible all the time and that a project groups items "in something like a tree", not a filter that hides things. From Phase 1 on [proposal]:

1. Cross-references use the stable keys above, never entity handles.
2. Grouping goes through one function, `group_path(key) -> Vec<GroupLabel>`, which returns a path in a tree: `[repo]` now, `[project, repo]` later. Sessions outside any repository group under "No repo". Every grouped view (the Inbox's "Group by" toggle, the Repos section) renders that path as nested, collapsible headers, so adding a level later changes no view.
3. Counts are always for everything. Nothing in the MVP narrows what the Inbox shows by project.

**Projects, if added** (Phase 4). A project is a named group: explicit members plus path rules, and possibly nested projects. Items outside any project fall into an implicit **Ungrouped** node. The Inbox can group by project, then repository; every row stays visible. A project may also carry a layout preset. Whether anything more is wanted is left until the owner has used Phases 1–2. The UI says "project", the owner's word; the glossary's "Activity" entry should be renamed to match.

### Startup with about 200 repositories and 10 agents

1. The layout and workspace folders are restored from the state directory (section 9; today `./layout.json` or `$SCRYNE_LAYOUT` [read]).
2. Sessions start fresh. Each agent session is relaunched with its profile's resume command, so the conversation continues (section 3). Profiles with no resume command come back as a shell in the same cwd, labelled "agent not running · Restart".
3. Discovery takes about 2 ms warm on the 200-repo fixture; budget about 0.1 ms per directory on a cold disk [measured, one data point].
4. A pooled `git status` sweep takes about 50 ms wall time warm for 202 repos [measured].
5. The Inbox lists only repositories that need review, with a footer such as `187 clean · 1 slow`. The Explorer lists only each workspace folder's top level; nothing else is walked or indexed.

## 2. Attention monitor

### Status vs read

Following the [glossary](glossary.md), **status** is the current condition and changes only when evidence arrives. **Unread** means "changed while you weren't looking". **Viewing clears unread. It never resolves a status:** focusing a blocked agent does not answer it.

The prototype does not separate these. `TerminalPanel::set_active` and the focus observers call `clear_attention`, which removes the whole entry [read: `panels/terminal/mod.rs`]. A watch-pattern "needs input" disappears as soon as its tab is shown.

**Scope (decided).** Only sessions started inside Scryne are monitored. Agents in VS Code, Claude Desktop or another terminal are not shown; hook snippets are guarded by `SCRYNE_SESSION_ID` and the socket needs a per-session token. The owner will move to Scryne fully once the basics work, so the Inbox becomes complete then.

### Session states

The vocabulary is OSC 7501's plus Scryne's own states.

| State | Meaning | Entered by (strongest first) | Left when | Attention |
| --- | --- | --- | --- | --- |
| `unknown` | Alive, no report yet | spawn | any report | none; row shows "output 3s ago" |
| `working` | Running a turn or tool; optional progress | 7501 `working`; hook `UserPromptSubmit`/`PostToolUse` | another report; exit; 7501 `clear`; OSC 3008 `end`; OSC 133 `A` | none. After 30 min with no refresh: `working (stale?)` |
| `needs-permission` | Waiting for approval | 7501 `blocked:kind=permission`; hook `PermissionRequest` or `Notification permission_prompt` | another report from the same or a stronger source; exit | **amber** |
| `needs-input` | Asked the owner something | 7501 `blocked:kind=question`; hook `elicitation_dialog`/`agent_needs_input`; watch pattern | another report. From a pattern: also when Enter is typed | **amber** |
| `needs-auth` | Login or password needed | 7501 `blocked:kind=auth`; pattern with `state: needs-auth` | as needs-input | **amber** |
| `done` | Finished a turn the owner has not seen | 7501 `done`; hook `Stop`; 7501 `idle` directly after `working` (labelled "inferred") | typing in the pane; a new `working` | **green** while unread; once read it shows as "done 12m ago" in Idle |
| `error` | Failed and stopped | 7501 `error`; hook `StopFailure` | typing; a new `working` | **red** |
| `idle` | At rest, nothing unseen | 7501 `idle`; hook `SessionStart` | any report | none |
| `exited` | The PTY child exited | `TermEvent::ChildExit` [read] | restart or close | code 0: unread until seen. Non-zero or signal: **red**, except SIGINT, SIGTERM or SIGHUP after the owner typed in the pane (Ctrl+C), which count as a normal exit |

- **`idle` after `working` as done** covers agents that never send `done`. Which one Claude Code sends at the end of a turn has not been observed; only its idle handshake has [ran].
- **"The agent exited back to the shell"** is the shell's command-end report for the command that ran the agent (OSC 3008 `end=` on Ubuntu, OSC 133 `D` from Scryne's shell integration on macOS), or 7501 `state=clear` (Codex sends it [read in Codex source, per research]). The session returns to `unknown`, not `exited`, because the shell is alive. This needs agents launched inside a shell (section 3).
- **BEL and OSC 9/777/99 are notifications, not states.** They set unread and a message. If the session is still `unknown`, they set `done (inferred)`. `OSC 9;4;…` is progress.

### Signal precedence

From the agents research, strongest first: hook or socket report (Phase 3); OSC 7501; OSC 9/777/99; BEL; watch pattern; heuristics (opt-in, non-agent terminals only, always labelled). OSC 3008 is not a status source; it supplies cwd and command boundaries.

A stronger source holds the status until it changes it, the process exits, or 30 minutes pass; weaker sources can still set unread. **Every status carries its `source`**, shown in the tooltip and status bar ("Needs permission · Claude Code via OSC 7501"). **Dedupe:** at most one unread bump per (session, state, kind) per 30 s.

### When unread clears

- After the panel has had keyboard focus in the active window for **1 s** (setting: `focus`, `visible` or `explicit`), or at once on typing. The delay stops Ctrl+Shift+A from marking items read as it passes. A session that reaches `done` while focused is never unread.
- Space on a row; "Mark all done as read" in the Inbox header.
- **Clear status** sets a stuck status to `idle` with source `manual`, because hooks can miss `SessionEnd` (Paradev has the same action [docs]).

### The Inbox panel

Panel type `scryne.inbox`. Sections in order, each with a count, each collapsible:

| Section | Contents | Order |
| --- | --- | --- |
| **Needs you** | needs-*, error, abnormal exits; repositories in conflict or mid-operation (Phase 2); open documents in disk conflict or deleted | **Oldest first, append only.** A row moves only when its section changes; re-sorting waits while the pointer is over the list |
| **Done** | done-unread, exited-0-unread | oldest first |
| **Repos to review** (Phase 2) | section 4 | priority, then repos with an agent in them, then most recent change |
| **Changed files** (Phase 2) | open documents changed on disk while unseen | oldest first |
| **Working** | working | by start time |
| **Idle** | idle agents and done-read agents; plain shells only if `monitor: true` | by name |

- **Agents are never folded**, since the owner asked to see all running agents. Idle agents get compact one-line rows. Only plain shells fold into a line of chips, above `inbox.fold_shells_above` (default 8).
- **Grouping** is by status. A "Group by repo" toggle, off by default, groups rows within each section under nested, collapsible headers from `group_path` (section 1).
- **Rows** are one line, about 24 px, so `uniform_list` works (the Explorer uses it for 5,000 rows [read]): status glyph, the session's icon and label (section 3), repository, detail (tool name, or the first line of the last message), time in state. Times update every 30 s.
- **Width.** The left dock is 272 px today [read], and a full repository row needs roughly 500 px [unverified]. Proposal: a 340 px default, truncating agent badges to glyphs first, then the branch, then the time. The tooltip has the full text.
- **Keys:** ↑/↓ or j/k, Enter jumps, Space marks read, →/← expand and collapse, `/` filters, Esc goes back. Phase 1c adds 1–9 (nth Needs-you row), `m` (mute), `r` (restart; asks first unless the session has exited) and `x` (dismiss).
- **Several instances** (Phase 1c), each with a section filter, for example "Repos to review" alone in the right dock. This replaces the MVP design's separate Changes panel.

### Other surfaces

| Surface | Phase | Content |
| --- | --- | --- |
| Tab indicators | 1a | Section 5 |
| Overflow chevron and collapsed areas | 1a | The highest-priority hidden glyph plus counts. Extends `Workspace::hidden_attention` and `chrome.rs::dock_toggle` [read] |
| Title bar | 1a | An amber "needs you" count and a green "done" count, replacing today's single count [read: `chrome.rs::title_bar`]. Clicking runs Next attention |
| Window title | 1a | `Scryne (2)` through `Window::set_window_title` [read: gpui-pre `window.rs`]. Ubuntu's dock shows icons, not titles, so this mostly helps Alt+Tab. A dock count badge would help more: on Ubuntu through Unity LauncherEntry D-Bus, on macOS through `NSDockTile`'s badge label. gpui-pre 0.3.10 exposes neither [read: no badge API in `gpui-pre` or `gpui-pre-macos`], so either needs a small platform call; later |
| Status bar | 1a | The focused session's status, detail and source |
| Desktop notification | 1a | Only while the Scryne window is unfocused. needs-* and error on by default, done off. Uses GPUI's `App::show_system_notification` with tags, so several within 10 s merge into "3 agents need you"; `on_system_notification_response` focuses the session [read: gpui-pre `app.rs`; the Linux backend uses notify_rust over D-Bus; the macOS backend implements it too]. **On macOS, notifications work only from an app bundle:** without a bundle identifier, as under `cargo run`, they are disabled with a log line; inside one, permission is requested through `UNUserNotificationCenter` on first use [read: gpui-pre-macos `system_notifications.rs`]. Whether a click raises the window on Wayland is [unverified] |
| In-app toast | 3 | Only for sessions not on screen; at most 2; auto-dismissed after 6 s; never takes focus |
| Sound | 3 | Off by default |

Do not rely on urgency hints: `Window::request_attention` is a no-op on Wayland [read: gpui-pre-linux], and the owner's session is Wayland [ran]. Scryne never steals focus, reorders tabs, or opens a collapsed area by itself (brainstorm rules).

### Keyboard flow

All bindings are configurable. Ctrl+Shift chords work everywhere, including inside terminals [read: `actions.rs`]. The prototype already binds Ctrl+Shift+K, B, A, T, Q and W [read: `workspace/mod.rs::init`].

**On macOS** Ctrl becomes Cmd. Built-in bindings keep the prototype's `primary!` macro, which writes `cmd-` on macOS and `ctrl-` elsewhere [read: `workspace/mod.rs`]; on macOS it already binds Cmd+K, B, Q and W without Shift, and Cmd+Shift+A and T. `KeyBinding::new` does not resolve GPUI's `secondary-` modifier, and would panic on it; only `KeyBinding::load(.., cx)` does [read: gpui-pre `keymap/binding.rs`, `platform/keystroke.rs`]. So bindings from config are loaded with `KeyBinding::load`, and config writes them as `secondary-shift-a`. Cmd chords never reach a terminal program, which leaves Ctrl+letter free for the shell and agents there. The table below writes the Linux form.

| Key | Action | Phase |
| --- | --- | --- |
| Ctrl+Shift+A | **Next attention**, in a new order: needs-* oldest first, then error, then done-unread, then changed files. Reveals the area and focuses the panel. Never changes a status | 1a |
| Ctrl+Shift+I | Focus the Inbox, revealing its area. Pressed again, return to the previous panel | 1b |
| Ctrl+Shift+E | Focus the Explorer. Ctrl+Shift+B toggles the area that holds it (section 6) | 0 |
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

The owner uses **Claude Code, Codex, Copilot, pi and Antigravity**. By the owner's account, all except Copilot support OSC 7501, and the owner thinks Copilot can be used through pi. Only Claude Code (2.1.314) and Codex (0.147.0) are installed on the home machine [ran: `command -v`], so everything below about Copilot, pi and Antigravity is [unverified] until Phase 0 runs each one's `--help` on the work Mac. Antigravity's terminal command is `agy` (owner's answer).

### Launch profiles, icons and labels (Phase 0)

A sea of identical terminals is the problem the owner named. Two separate things solve it [proposal]:

**A launch profile says how a session starts.** It is a named entry in the user's config: what to run, an icon, a default label, where it opens, and how it resumes. Examples: `claude` runs Claude on this machine; `claude-devbox` runs `devbox claude`, the Claude in the owner's work Docker sandbox; `tunnel` runs `tunnel-bastion.sh` straight away. New session (Ctrl+Shift+N) asks for a profile, then a directory.

**Profiles are the user's data, never code** (owner's request: "Make sure the launch profile isn't hardcoded"). Outside the starter-file template, a JSONC data file (`assets/starter-settings.jsonc`, embedded with `include_str!`), Scryne's code names no profile and no agent command. Any user can add, change or delete profiles in `settings.jsonc`, and the New session picker lists them in file order [proposal]:

| Kind | What it runs | Fields |
| --- | --- | --- |
| **Terminal** | just a shell | no `command` or `program`; optional `shell` |
| **Agent** | a command typed into the shell, watched as an agent | `command`, `agent: true`, optional `shell`, `resume`, `resume_fallback`, `resume_latest`, `resume_pick`, `restore` |
| **Program** | a script or program, typed into the shell (`command`) or replacing it (`program`) | `command` (optional `shell`) or `program`, optional `monitor`, `watch` |

Every kind also takes `icon`, `label`, `color`, `area` and `shift_enter`.

- **`shell`** picks the shell: `$SHELL` by default, or any program with arguments (`["fish", "-l"]`, `nu`, `bash`). Scryne's shell integration covers zsh and bash. For those two, recognised by the program's basename, Scryne builds the arguments itself (section 3, Shell integration on macOS); user arguments other than `-l` and `-i` are appended, and bash's `-l` is emulated by the rcfile. Other shells get the user's arguments as given and run without integration; their cwd comes from process info (Phase 2) until they report OSC 7 themselves. A profile with `program` has no shell, so `shell` there is rejected on load.
- **First run** with no `settings.jsonc` writes a commented starter file and never touches it again. It holds a `terminal` profile plus one agent profile for each of `claude`, `codex`, `copilot`, `pi` and `agy` that the login shell finds on PATH. The templates come from section 3's resume table and are ordinary config the user can edit or delete.
- **Editing.** The New session picker ends with **Edit profiles…**, which opens `settings.jsonc` in a Scryne file panel. On save from Scryne, or on **Reload settings**, the new profiles apply to new sessions; running sessions keep the profile they started with. Watching the file for outside edits is Phase 3g. Scryne never rewrites the file: a profile editor UI would have to rewrite it and preserve the user's comments, which is not worth it yet.
- **`default_profile`** names the profile for New terminal (Ctrl+Shift+T); it defaults to the first Terminal-kind profile in file order. With none, or with no valid config, New terminal opens a nameless built-in `$SHELL` session. That fallback is not a profile: it has no command, icon or label of its own.
- **What is code:** knowledge of agent *formats*, not of profiles. That covers the hook parsers (`scryne hook claude`, `codex`, …, Phase 3), the bundled icon glyphs, and the map from a 7501 `app=` name to a glyph. A profile picks any icon by name or SVG path, whatever it runs.

**Every session has an icon and a label**, shown on its tab, its Inbox row, the status bar and notifications. The profile only supplies defaults:

| Field | Taken from, first match wins |
| --- | --- |
| **Icon** | the session's own setting; the profile's `icon`; the agent reported by OSC 7501 `app=` (`claude`, `codex`, …); a generic terminal icon |
| **Label** | a name the owner typed (Rename: double-click the tab, F2, or the tab menu); the title the program sets (OSC 0/2, already captured as `osc_title` [read: `sessions/terminal.rs`]; Claude sets it to the session's name or topic [unverified]); the 7501 `title` field; the profile's `label`; the command's name |

- A typed name is pinned; the program can no longer replace it. Clearing it returns to the automatic label.
- The tab shows the icon and the label, truncated; the tooltip adds the profile, cwd and repository. Two sessions with the same label get the repository appended, then a number.
- **Icons** are bundled monochrome glyphs for the known agents plus a few generic ones (terminal, server, tunnel, database). `icon` also takes a path to the owner's own SVG. Scryne does not ship other companies' logos [proposal].
- Optional per-profile `color` tints the icon, so for example everything in the devbox sandbox can be orange.
- The icon, label and profile persist with the session in the layout.

### Launching agents (Phase 0)

**Run agent profiles inside the owner's shell**, not as the PTY child. With `program: "claude"` as the child, there is no shell to return to when Claude exits, no cwd or command reports from the shell, and, when Scryne starts from the GNOME launcher or the macOS Dock, possibly no PATH entries from the shell's startup files, where `claude` and `codex` often live. On macOS this is certain for apps started from Finder or the Dock, which get launchd's minimal PATH [docs: standard macOS behaviour].

Proposal: spawn the owner's shell as a login, interactive shell (for bash, the `--rcfile` form below, which sources the login files itself), wait for the first prompt (an OSC 3008 `type=shell` or OSC 133 `A` report is the readiness signal once Phase 1a parses them; in Phase 0, 1 s of quiet), then write the profile's `command` line to the PTY. If that proves fragile, use `$SHELL -l -i -c '<cmd>; exec $SHELL -l -i'`. Profiles keep `program` for things that should replace the shell.

**Launchers** such as `devbox claude` work the same way, since the command is just typed into the shell. OSC 7501 should pass through the container's PTY [unverified; checked in the Phase 0 devbox probe], including Scryne's reply to the `7501;?` query. The shell integration below does not run inside a container.

**Paths inside the sandbox are the host's** (owner's answer, section 13): the work devbox mounts the Mac's `~/src` at `~/src`, and a home sandbox would be set up the same way. So paths an agent reports are used as they are, and the MVP has no path mapping. It would come back only for a Windows host (an Ubuntu Docker sandbox, or WSL), where the owner expects mounts to differ; that setup is undecided.

**The sandbox exists to keep the agent away from credentials and tools** that could do damage at work (owner's answer). That supports two rules:
- **A failed sandbox launch never falls back to the host** (an earlier owner rule, from the [handoff](handoff.md)). If `devbox claude` exits non-zero, the session shows the error and stays in the host shell; Scryne does not retry with plain `claude`.
- **Scryne mounts nothing into the container by itself.** Scryne's environment variables (`SCRYNE_SESSION_ID` and the rest) cross in only if devbox forwards them. Inside devbox, status comes from in-band OSC 7501, which needs neither.
- **Hooks inside devbox** (Phase 3; owner's decision: "I can open the socket"). The owner opens the ingest-only socket to the container themself. The hook installer, offered for a profile whose command starts with a launcher such as `devbox`, ends with a reminder listing what the container needs: the socket mounted, `SCRYNE_SESSION_ID` forwarded, and a Linux build of the `scryne` CLI on its PATH (the host's Mac binary will not run there). Two cautions [unverified]: Docker Desktop on macOS runs containers in a VM, and bind-mounting a host Unix socket across it is known to be unreliable, so the socket may need a forwarder; and a forgotten mount must not look like a broken agent (below).
- **If the socket is forgotten**, the agent still reports [proposal]. 7501 status needs no socket. Claude's hooks fall back to `terminalSequence`, which Claude writes through its own terminal output, so they still arrive in-band; other agents fall back to `/dev/tty`, best effort. What is lost is only what has no in-band path, such as Codex's conversation id for exact resume. Scryne notices when a session gets 7501 reports but no hook events for a profile whose hooks are installed, and shows a one-line hint on that session: "hooks not reaching Scryne: is the socket open in the container?"

### Shell integration on macOS

Ubuntu's bash reports cwd and command boundaries by itself through OSC 3008 (Layer 1, item 5). macOS's default shell, zsh, does not: Apple's `/etc/zshrc_Apple_Terminal` sends OSC 7 only inside Terminal.app [unverified]. So Scryne ships a small **shell integration** for zsh and bash, as VS Code, Ghostty and WezTerm do [docs]: it emits OSC 7 (`file://host/cwd`) on every prompt and OSC 133 `A`/`C`/`D;<exit>` around each command [proposal].

- **zsh, VS Code style:** zsh rereads `$ZDOTDIR` before each startup file, so restoring it early would skip Scryne's hooks, and shipping only `.zshenv` and `.zshrc` would skip the owner's `~/.zprofile`, where Homebrew's installer puts `brew shellenv` (PATH again). So Scryne saves the owner's `ZDOTDIR` in `SCRYNE_USER_ZDOTDIR` (or marks it unset), starts `zsh -l -i` with `ZDOTDIR` on its own directory, and ships `.zshenv`, `.zprofile`, `.zshrc` and `.zlogin`. Each sources the owner's counterpart from the saved directory (default `$HOME`). `.zshrc` adds the hooks with `add-zsh-hook precmd/preexec`, and re-appends them on the first `precmd` so they run after Oh My Zsh or Powerlevel10k. `ZDOTDIR` is restored (or unset) at the end of `.zlogin`, or of `.zshrc` for a non-login shell.
- **bash:** bash ignores `--rcfile` in a login shell, so Scryne starts `bash --rcfile <scryne>/bash-integration.sh -i` without `-l`. The script does what a login shell would: it sources `/etc/profile` (which also keeps Ubuntu's OSC 3008 script running), then the first of `~/.bash_profile`, `~/.bash_login` or `~/.profile` that exists, then adds its hooks. Prompt-time marks (`A`, and `D` with the exit code) go in `PROMPT_COMMAND`. The command-start mark `C` comes from `PS0` on bash 4.4 and newer, and from a `DEBUG` trap (as bash-preexec does) on macOS's `/bin/bash` 3.2, which has no `PS0`.
- **Always injected; the script decides.** Whether the shell will send OSC 3008 is known only after the first prompt, too late to choose how to start it. So the bash script skips its own marks when Ubuntu's `__systemd_osc_context_*` functions are defined, and Scryne prefers 3008 when both arrive. `terminal.shell_integration: false` turns it off.
- Both scripts are in Phase 1a, since "the agent exited back to the shell" and the live cwd depend on them on the Mac.

**Environment:**

- Add `SCRYNE_SESSION_ID=<uuid>`, `TERM_PROGRAM_VERSION` and `SCRYNE_PROTOCOL=1` through `tty::Options.env`.
- Removal cannot go through alacritty, so scrub Scryne's own environment first thing in `main`, before any thread starts (`std::env::remove_var` is `unsafe` in edition 2024, which the crate uses [read]).
- Scrub only when Scryne was started with `CLAUDECODE` set, that is, from a Claude Code terminal. Strip a named list, never a wildcard, which would also strip settings the owner sets on purpose. Minimum: `CLAUDECODE`, `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_CODE_DISABLE_TERMINAL_TITLE` (the last turns off Claude's status reporting [ran]). A Claude Code session here exports about 30 `CLAUDE_*` names, including its own session id [ran: `env`]; which of these affect a child Claude is [unverified], so Phase 0 checks and extends the list.
- Never fake `TERM_PROGRAM=ghostty` (as cmux does) or `VTE_VERSION`.

**Shift+Enter** sends CR today [read: `keys.rs`], so multi-line prompts do not work. Add a per-profile `shift_enter` byte sequence, defaulting to `ESC CR`, which many TUIs read as Alt+Enter [unverified]. Zed sends LF [read in research]. Phase 0 tests both with Claude and Codex.

### Layer 1: in-band (Phase 1a, no setup)

1. **Always-on OSC capture.** Split `LineWatcher` into an always-present escape scanner, which buffers OSC payloads up to 4 KiB across read boundaries, and the optional line matcher. Payloads go to a new `sessions/osc.rs`.
2. **Answer the 7501 query.** On `7501;?`, send `ESC ] 7501 ; ? ESC \` as `Msg::Input` through the same `EventLoopSender` alacritty uses for its own replies. `WatchReader` needs a clone of `pty_slot`.
   - **Ordering, checked by reading** [read: alacritty `event_loop.rs`; prototype `sessions/terminal.rs`]: `pty_slot` is set before `event_loop.spawn()`. The loop calls `pty.reader().read()` before `parser.advance()`. The DA1 reply to the following `CSI c` is produced inside `advance` and goes through the same channel, and `drain_recv_channel` writes `Msg::Input` in FIFO order. So a reply queued inside `read()` is written before the DA1 reply.
   - Claude Code reports status only when this reply beats DA1 [ran]. **Not yet run inside Scryne**; it is the first Phase 1a check.
3. **Parse 7501 reports:** `key=value` pairs separated by `:`. `state` required; `app` at most 32 bytes; `msg` and `title` base64. Discard the whole report on any violation or on control characters in decoded text. At most 256 records per session, keyed by `id`; show the most urgent (blocked > error > done > working > idle).
4. **OSC 9 / 777 / 99** become notifications. Exclude ConEmu `9;<digit>;` forms; `9;4` is progress. Reserve the OSC 777 title `scryne` for structured JSON from Scryne's hooks.
5. **OSC 3008.** Ubuntu 26.04's `/etc/profile.d/80-systemd-osc-context.sh` makes bash emit, on every prompt and command, `3008;start=<id>;type=shell|command;…;cwd=<PWD>` and `3008;end=<id>;exit=…;status=N[;signal=SIGx]` [read the script; ran a login shell in review]. This gives the live cwd, command start and end with exit status, and the "agent returned to the shell" signal, with no setup and no `/proc`.
6. **OSC 7 and 133** are parsed everywhere. On the Ubuntu machine they do not fire by themselves: `vte-2.91.sh` emits them only when `VTE_VERSION` is set [ran in review]. On macOS they come from Scryne's shell integration (above). Fallback for cwd: the foreground process from `tcgetpgrp`, then `/proc/<pid>/cwd` on Linux or `proc_pidinfo(PROC_PIDVNODEPATHINFO)` on macOS (Phase 2).
7. **Focus reports.** When mode 1004 is set, write `CSI I` / `CSI O` on panel focus changes and window activation. Claude Code and Codex both enable it [ran]; Codex's default notification condition, `unfocused`, depends on it [docs].
8. **In-band reports are display only.** Anything printed to the PTY can forge them (`cat` of a hostile file). No button ever writes to the PTY because of a report; there is no Approve button. Strip control characters, cap `msg` at 200 characters, and attribute reports to the session, not to a named agent.

**Coverage with no setup:**

- Claude Code 2.1.295 or newer [docs]. 2.1.314 is installed, and its handshake was observed [ran]. **Its `working`, `blocked` and `done` reports have not been observed**, because no prompt was submitted. Before Phase 1a, spend one cheap prompt in the existing `ptyprobe.py` that triggers a permission request, record what Claude emits, and plan 1a from that. If `blocked` does not arrive, the most important state waits for hooks.
- Codex releases with `terminal_program_status.rs` (commits 2026-10-09 to 10-28; v0.166.0 is likely the first release [unverified]). **The installed 0.147.0 predates it** [ran]. Upgrade Codex rather than relying on BEL.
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

**Socket:** `$XDG_RUNTIME_DIR/scryne/<instance>.sock` on Linux, `$TMPDIR/scryne/<instance>.sock` on macOS (per-user, and kept under macOS's 104-byte `sun_path` limit); directory 0700, socket 0600; peer uid checked with `getpeereid()`, which works on both; per-session token; newline-delimited JSON, at most 16 KiB. **Ingest only:** no send, screen-read or run methods. Ingestion must not become an execution channel ([open questions](open-questions.md)).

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
notification_condition = "unfocused"  # works once Scryne sends focus reports (Phase 1a)
```

**Codex hooks, `~/.codex/hooks.json`.** Same file shape and guarded command as Claude's, with `scryne hook codex`, but different events [docs]: `SessionStart`, `UserPromptSubmit`, `PermissionRequest`, `PostToolUse`, `Stop`, `Interrupt` and `SessionEnd`. Codex has no `Notification` or `StopFailure`. `SessionEnd` and `Interrupt` time out at 1 s (maximum 3 s), so give them `"timeout": 1`. Codex asks the owner to trust changed hooks once.

Snippets for pi, Copilot and Antigravity are added in Phase 3 once their settings files and payload shapes are checked on the work Mac; they are [unverified] today. The installer handles each agent the same way: a diff first, then one-click removal.

### Quitting and resuming (Phase 0, no hooks)

**Decided:** warn on quit, then resume each agent's conversation when Scryne starts again. Agents do not keep running while Scryne is closed.

- **Quit prompt** lists running agent sessions as well as unsaved documents, with each session's icon and label. In Phase 0, "running" means started from an agent profile and not known to have exited, since Scryne cannot yet see the shell's prompt return. From Phase 1a the prompt adds each session's status and calls out one that is working or needs the owner.
- **Each profile carries two command templates**, `command` and `resume`. `{agent_session}` expands to the agent's conversation id as Scryne knows it, and `{cwd}` to the last known cwd. `{session}` is Scryne's own session UUID, used for read marks and `SCRYNE_SESSION_ID`, never as a conversation id: one Scryne session can hold several conversations over its life (a restart, Claude's `/clear`).
- **Where `{agent_session}` comes from.** This is generic, not per agent. If a profile's `command` contains `{agent_session}`, Scryne makes a fresh UUID at each launch and substitutes it, so it knows the id before the agent starts; Claude's `--session-id` works this way. Otherwise only a hook can report the id (Phase 3). For Claude, the `SessionStart` hook's `session_id` then replaces the launch UUID, which follows `/clear` and `/resume` inside the tab.
- **`restore`** is `"resume"` (the default when `resume` is set), `"ask"` or `"shell"`. On relaunch, `"resume"` runs the resume command in a fresh shell in the session's last known cwd (in Phase 0, its start directory; the live cwd arrives in Phase 1a). `"ask"` shows a "Resume" button, and `"shell"` gives a plain shell.
- **`resume_fallback`** runs if the resume command fails (for Claude, `claude --continue`, the most recent conversation in that cwd). In Phase 0 Scryne types one line, `<resume> || <resume_fallback>`, which bash, zsh and fish accept (another shell, such as nu, gets the resume alone, with no fallback); a non-zero exit after real use, such as quitting with Ctrl+C, also triggers it. From Phase 1a, in a shell that reports command ends (bash, zsh, or Ubuntu's 3008), the exit report replaces this, and the fallback runs only if the resume exits within 10 s; other shells keep the Phase 0 behaviour. If the resume needs `{agent_session}` and no id is known, the fallback runs directly; with no fallback, the session restores as `"ask"`. A fallback that opens the latest conversation could, in theory, open the same one in two tabs, but only after both tabs' exact-id resumes fail; Phase 0 accepts that.
- **`resume_pick`** is the command the Resume button runs. It defaults to `resume` when every placeholder in it can be filled, and otherwise to `command`, a fresh start. For Codex it is `codex resume`, the cwd-filtered picker.
- **`resume_latest: true`** marks a resume command that reopens the most recent conversation in the cwd rather than a named one, such as `codex resume --last`. Only one session per cwd and profile may use it on relaunch, the most recently focused (Phase 0) or most recently active (Phase 1a on); the rest restore as `"ask"` (below).

| Agent | Launch | Resume | Evidence |
| --- | --- | --- | --- |
| Claude Code | `claude --session-id {agent_session}` | `claude --resume {agent_session}`; fallback `claude --continue` | Flags exist [ran: `claude --help`, 2.1.314]. Behaviour after `/clear`, on a reused id and with no prompt sent is [unverified] until the Phase 0 probe |
| Claude Code in devbox | `devbox claude --session-id {agent_session}` | `devbox claude --resume {agent_session}` | [unverified]: assumes devbox passes arguments through and keeps Claude's sessions between runs; checked in the Phase 0 devbox probe |
| Codex | `codex` | `codex resume --last` with `resume_latest: true`; `codex resume {agent_session}` once hooks report the id | [ran: `codex resume --help`, 0.147.0: takes a session UUID or name, `--last`, or no argument for a picker filtered to the cwd] |
| pi | `pi` | likely a continue or session flag | [unverified] |
| Copilot CLI | `copilot` | likely `--resume` or `--continue` | [unverified] |
| Antigravity | `agy` | `agy --conversation {agent_session}` | Owner's answer (section 13). Where the id comes from is [unverified]: if `agy` accepts an id at launch, the generic launch UUID works; if not, until a hook or report gives it, Antigravity restores as `"ask"` |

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
- **Repositories the walk cannot reach** (the full walk of `~/src` found five nested clones in ignored directories [ran]) come from `git worktree list --porcelain` per repository (3 ms; finds `.claude/worktrees/agent-x`), open files, directories the Explorer expands, and session cwds. The registry persists in `repos.json` in the state directory. Closing a workspace folder drops the repositories found only by walking it; one still holding an open tab or session stays until that tab closes (section 1).

### Status

```text
git --no-optional-locks status --porcelain=v2 --branch --show-stash -z --untracked-files=normal
```

Run with `LC_ALL=C GIT_TERMINAL_PROMPT=0`. Use `-uall` only for an untracked directory the owner expands.

[measured] 202 repos with a pool of 8: 49 ms wall; p50 1.7 ms, p95 2.5 ms, max 20 ms (a 25k-file repo); about 0.4 s CPU, mostly fork/exec. `-uall` produced 612 KB against 25 KB for `-unormal`. The slow path is a stale index stat cache: two real repos took 315 ms and 118 ms, and 1.3 ms and 1.7 ms after one ordinary `git status` refreshed the index.

- Pool of `min(8, cores)`; at most one status in flight per repository, with generation counters, as the Explorer already does [read: `GitState`]. 10 s timeout, then "slow". Entries capped at 10,000.
- Not used: gitoxide 0.90 (no faster on one thread, slower pooled [measured]); Git's fsmonitor on Linux (not supported in git 2.53 [ran]). **On macOS** Git's built-in fsmonitor daemon exists (`core.fsmonitor=true`) [docs] and could make cold status on large work repositories fast, but with a global `core.fsmonitor=true` Scryne's sweep would start a daemon in every repository it checks, about 200 at work. So Scryne passes `-c core.fsmonitor=false` unless `git.use_fsmonitor: true`. The speed-up is [unverified] until measured on the work Mac.

### Refresh triggers

Each trigger is debounced 300 ms per repository. The base is polling, not inotify.

| Trigger | Notes |
| --- | --- |
| **Fingerprint poll, every 5 s:** stat `index HEAD FETCH_HEAD packed-refs MERGE_HEAD rebase-merge rebase-apply CHERRY_PICK_HEAD REVERT_HEAD BISECT_LOG` in each Git directory | About 2,000 stats for 202 repos; the 8-name version took 2.5–3.1 ms [measured]. Catches commit, add, checkout, stash and fetch. No inotify watches. **Misses push**, which changes only `refs/remotes/**` [measured] |
| A session in the repository produced output, then was quiet for 2 s | Catches a push from a Scryne terminal, and agent edits |
| **Any agent changes to done, needs-* or error** | A **full** sweep, at most one per 10 s. Agents often edit sibling repositories, not just their cwd ([open questions](open-questions.md)). About 50 ms wall per sweep warm [measured] |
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

**Commits to review.** A repository that is only ahead has a clean worktree, so its file list is empty. At home agents commit on branches ([brainstorm](brainstorm.md)), so this is the main home case. When a row is ahead or has local-only commits, expanding it also runs `git log --oneline --no-decorate @{u}..HEAD` (or `HEAD --not --remotes`) and `git diff --name-status <base>...HEAD`. Those files open with a `Range` diff target [proposal; about 0.5 day, estimate].

**Opening a file.** Enter opens the file, or focuses the panel that has it, in **Diff** mode:

| Target | Command | When |
| --- | --- | --- |
| Head (default) | `git diff HEAD -- path` | always; today's only mode [read: `panels/file/git.rs::diff_file`], which the owner has used |
| Staged / Unstaged | `git diff --cached -- path` / `git diff -- path` | a switch shown only when the file has both |
| Range | `git diff <base>...HEAD -- path` | from the commits list |
| Untracked | `--no-index /dev/null` | exists |

A file deleted in the worktree has nothing for `FilePanel::open` to open. It opens as a diff-only view built from `git diff HEAD -- path`. One diff takes 4–8 ms on the 25k-file repository [measured].

**Actions** on a repository: new session here, terminal here, reveal in Explorer, refresh, mute untracked, hide. **No stage, commit, discard or push in the MVP.** The owner commits in a terminal. Scryne never runs a Git write by itself, except the opt-in index refresh.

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
| Done / changed (unread) | done-unread; exited-0-unread; document changed on disk; BEL; new output in a hidden `unknown` terminal | green check (sessions) or blue dot (documents, output) | **semibold** | 1 s of focus, or typing |
| Working | working | small static grey ring; reported progress as a thin underline | normal | the state changes |
| Exited (read) | exited and seen | grey square | dimmed | restart or close |
| Unsaved | dirty document | **right slot:** a dot that becomes × on hover | normal | save |

- **Static glyphs, no animation.** Thirty animated tabs would repaint continuously.
- **No Git letter in the tab.** The Diff switch already appears only when a diff exists, the Explorer shows letters, and the Inbox lists repositories.
- **Roll-ups:** the overflow chevron shows the highest-priority hidden glyph and a count; collapsed areas show amber and green counts.
- **Implementation:** one helper, `workspace/badges.rs`, maps an `Indicator` to an element. Today the glyph is drawn twice: `skin.rs::tab_row_element` tints the kind icon with `theme.warning`, and `TerminalPanel` draws its own dot [read]. Both move to the helper; file panels use it too.

## 6. Layout and default arrangement

`Workspace::build_default_layout` builds a fixture-shaped layout today: `agent`, `shell`, `tunnel` and `logs` shells plus `README.md`, with the Explorer alone on the left [read]. Proposed default:

```text
┌ title bar:  ▲2  ✓3   Scryne (2)                                                          ┐
├───────────────┬─────────────────────────────────────────────────────────┬───────────────┤
│ INBOX  (55%)  │ center: agents   ◆ retry-fix ▲ | ◇ dto-gen ◌            │ right dock:   │
│  Needs you    │ ─────────────────────────────────────────────────────── │ empty, closed │
│  Done         │ center: work     spec.md • | Retry.java (diff)          │               │
│  Repos (7)    │                                                         │               │
├───────────────┤                                                         │               │
│ EXPLORER      │                                                         │               │
├───────────────┴──────────── bottom: Utilities (collapsible) ──────────────┴───────────────┤
│ shell | tunnel ▲                                                                          │
├ status bar: focused session status · source · repo/branch ────────────────────────────────┤
```

- **Fixed:** the title bar and the status bar. Everything else can move.
- **Left dock:** 340 px (section 2), the Inbox above the Explorer. Edge docks hold a full split tree; gpui-kit has no top dock and no floating windows [read].
- **Tabs** in the sketch show each session's icon (◆ Claude, ◇ Codex) and label, not the command name.
- **Singletons:** the Inbox and the Explorer (keys in section 1). Opening one again focuses it; when closed, its shortcut reopens it in the default place. Positions persist.
- **New panels:** an agent session goes to the center group that last held a focused agent; a utility profile to the bottom area; a file to the last focused center group (exists). Profiles can override with `area`. A jump always focuses the existing panel and reveals its area.

### The Explorer

**It stays on the left by default**, where the owner is used to it. The owner does not need to move it.

**Dragging rule** [read: gpui-base 0.8.1 `dock/tab_group.rs`]: a group is draggable when `!is_locked && !is_last_panel`, and `is_last_panel` means the group is alone in its container with at most one visible panel. So in today's layout the Explorer, alone in the left dock, **cannot be dragged out**. In the proposed layout it shares the left dock with the Inbox and **becomes draggable**.

If it is moved, the shortcuts must follow. Today `area_name` maps `DockPlacement::Left` to "Explorer", and `on_toggle_explorer` always toggles the left dock [read: `workspace/mod.rs`], so after a move Ctrl+Shift+B would hide the Inbox. Phase 0 fix: `ToggleExplorer` finds the area holding the Explorer and reveals and focuses it, or collapses that area; area names become positional (Left, Right, Bottom, Main).

### The owner's three complaints are fixed in `d3086e9` [read]

- **Close button:** one-panel groups use `PanelStyle::TabBar`, so the tab and its × always show.
- **Scrollbars:** `ScrollbarMode::Always`, with a stronger thumb.
- **Diff:** the Diff mode tab appears only when `git diff` finds changes; the diff runs on open, save, reload and activation.

The automated trial still passes 61 of 64 checks, with the same three expected failures. The owner has not yet tried the fixes in a real window.

## 7. Markdown editing

### Decided

Source plus Preview, with comments added inline from the Preview. In the owner's words, "the main thing I'd be doing is commenting, answering questions, etc. If I need to do real edits, I can go to the edit view." The owner already writes comments under several labels, such as `Decision:`, `Question:` and `TODO:`, and sometimes none, and points to Antigravity's document comments as a model. This replaces "editable rendered Markdown is central" in [decisions](decisions.md); no rendered editor is planned.

### Inline comments in the Preview (Phase 2, 1–1.5 days, estimate)

- Hovering a block in Preview shows a **Comment** button below it. It opens a small **inline input in the preview**, never in Source, with a **label picker** in front: `Decision`, `Question`, `TODO`, `Note` and *(none)*. The list is configurable (`markdown.comment_labels`), and the last label used is preselected.
- On Enter it inserts `\n> Decision: <text>\n` (or `> <text>` with no label) after the block's span, as one range insert in the rope, so it is one undo step and untouched bytes never change. Shift+Enter adds a line; each extra line also starts with `> `.
- **Answering:** a block that is already a labelled comment, such as an agent's `> Question:`, gets a **Reply** button that inserts the comment directly below it, preselecting `Decision`. Section 13 of this document is the example.
- Labelled comments render as tinted callouts in Preview, coloured by label, so the owner's comments stand out from the agent's text.
- Task checkboxes toggle `[ ]` / `[x]` by the same kind of range edit.
- Blocks come from `editor_host::parse_markdown` with `BlockNode::span()`.
- Double-click in Preview jumps to Source at that position (Phase 3, with styled source).

**Not planned:** threaded or anchored comments stored outside the file. Comments are plain Markdown in the file, which is what agents read.

### Candidates (kept for reference)

From the owner's pasted Google AI answer, each claim checked in the Markdown research. None is needed now that no rendered editor is planned:

| Candidate | Verified facts | Verdict |
| --- | --- | --- |
| `gpui-kit-markdown-editor` 0.1.1 | Exists (Apache-2.0); builds on `editor_host` [read]. Pins `gpui-pre =0.3.9`, so **does not resolve with gpui-kit 0.8.1** [ran]. Serializer rewrites to canonical Markdown; `set_source` clears undo [read] | Reference only |
| Markion | MIT; source-backed Visual Edit, byte-faithful by design [read]. On gpui 0.2.2, so a **second GPUI** in the graph [ran] | Reference only; the best written specification |
| Velotype | Apache-2.0; binary only; pins `=0.3.9`; canonical serializer [read] | Avoid |
| "gpui-kit's own WYSIWYG editor" | **False.** Block-editor PRs #3049 and #3566 closed unmerged; 0.8.1 has only the source `Editor` | — |
| zorite-editor 0.11.3 | MIT; resolves with gpui-kit 0.8.1 to one gpui-pre 0.3.10 [ran]. Live preview over a raw `String`. Obsidian-flavoured scanner, `$$` normalisation, table comment lines, needs CRLF handling [read] | Optional 1–2 day spike, later |

No candidate has been compiled. The `cargo check` runs were stopped by the /tmp quota and then by the permission policy [ran].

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

**Facts** [read in research]:

- At Zed 08cbb88, every Zed crate above GPUI that Scryne would want is **GPL-3.0-or-later**. GPUI and its plumbing are Apache-2.0.
- `gpui-pre` 0.3.10 is Zed's GPUI source at 08cbb88. One file differs in `gpui` (`action.rs`), and the wgpu backend is adapted to crates.io wgpu 30.0.1.
- Every crate with `editor`, `project` or `workspace` in its closure pulls in 90–112 Zed crates. Only `git`, `terminal` and `fs` are realistic as libraries.
- Mixing Zed crates with gpui-kit needs shim crates. Resolution was verified; compilation was not. A plain Cargo `[patch]` that renames the package silently does nothing [ran].
- Linking any GPL crate makes the distributed binary GPL-3.0. Porting Zed code into Scryne files makes those files GPL derivatives, and removing the dependency later does not undo that. This is the standard reading of GPL-3.0, not legal advice.

**Decided: no Zed crates.** In the owner's words, "Since we don't need any zed crates now, we don't need to include it." Nothing in Phases 0–3 needs them; every planned feature is in Apache-2.0 crates already or is small application code. This keeps the closed-source option open.

**Keep these swappable** anyway, so the question can be reopened cheaply:

- **Git behind a trait,** `repos::Backend` (`status`, `diff`, `worktrees`), on the Git CLI. Zed's `git` crate (22 internal crates, also drives the CLI) is the only realistic candidate. If used, it goes behind a `zed-git` cargo feature, never into core code.
- **Terminal features on Apache-2.0 `alacritty_terminal`**, with Zed's code as specification only: `file:line` links (`RegexIter`, `Cell::hyperlink` for OSC 8), scrollback search (`RegexSearch`), foreground process and cwd tracking.
- **Rule for contributors and agents:** read Zed for ideas; never paste or adapt its code into Scryne files.

## 9. Configuration

The owner is "good with declarative json config". **Recommendation: JSONC now**, deserialized into typed Rust structs with `#[serde(deny_unknown_fields)]` and defaults. Minimal in Phase 0, full in Phase 3.

**gpui-shell is not a configuration system** [read in research]. It is a QuickJS runtime for script-built *panels*, at milestone M0 ("not a stable interface"). Its default `webview` feature switches the whole app to GPUI Fast, so it would need `default-features = false`. The closest match to wezterm-style "configuration as code" is Lua through `mlua`, returning the same config struct.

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
                "area": "bottom", "monitor": true,
                "watch": [ { "pattern": "[Pp]assword:", "state": "needs-auth" } ] }
  },
  "terminal": { "shift_enter": "\u001b\r", "shell_integration": true },
  "markdown": { "comment_labels": ["Decision", "Question", "TODO", "Note"] },
  "scrub_parent_agent_env": ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_DISABLE_TERMINAL_TITLE"],
  "attention": { "mark_read_on": "focus", "read_delay_ms": 1000, "dedupe_seconds": 30,
                 "desktop": ["needs", "error"], "sound": null },
  "inbox": { "fold_shells_above": 8 },
  "git": { "pool": 8, "untracked": "normal", "review_unpushed": true,
           "sweep_seconds": { "focused": 60, "unfocused": 300 },
           "refresh_index": "manual", "muted_untracked": [], "hidden_repos": [] },
  "keys": { "attention.next": "secondary-shift-a", "attention.back": "secondary-shift-alt-a", "inbox.focus": "secondary-shift-i" },
  "hooks": { "attention": ["notify-send", "{title}"] }   // Phase 3: external command, JSON event on stdin
}
```

Profiles map onto the existing `ShellSpec` (`program`, `args`, `cwd`, `env`, `watch`, `title`) [read], adding `command`, `resume`, `resume_fallback`, `resume_latest`, `resume_pick`, `restore`, `agent`, `icon`, `label`, `color`, `shell`, `monitor`, typed watch targets, `area` and `shift_enter` (which overrides the `terminal` default). No `path_map`: sandbox paths match the host's (section 3).

**Later, configuration as code**, only if declarative config proves too limiting: external-command hooks first (Phase 3, any language); then Lua through `mlua`, where `scryne.lua` returns the same `ScryneConfig` plus `scryne.on("attention", fn)`; gpui-shell only for user-written panels, after it leaves M0.

## 10. MVP plan

**Working rules:** stay on gpui-kit =0.8.1 and add no Zed crates. Every phase ends with `cargo test --lib` passing, the headless `trial` passing (61/64 today, three expected failures), a Linux build, and the owner using the build for real work. The Mac build is checked when the owner pulls (below); a Mac failure becomes a task, not a gate on the next phase. Platform-specific code (process info, shell integration, paths, dock badge) sits behind small per-OS modules so a Windows build stays possible. Days are agent-assisted working days [estimate].

**How the Mac gets tested** (owner's answer, section 13). Development sessions run on the Ubuntu machine. The owner pulls the branch on a Mac, the personal Mac mini for testing, runs the Mac checklist, and debugs there, as soon as each phase allows. Proposed: the first pull is the goal of Phase 0. Agents cannot build for the Mac from Linux [proposal for what follows]:
- **No compile check from Linux.** gpui-pre-apple's build script does its work only when the build host is macOS, and `metal_renderer.rs` `include_str!`s the shader file that script generates, so `cargo check --target aarch64-apple-darwin` fails on Linux [read: gpui-pre-apple 0.3.10 `build.rs`, `src/metal_renderer.rs`]. gpui-kit already enables `runtime_shaders` [read: gpui-kit 0.8.1 `Cargo.toml`], so the Mac needs no Metal toolchain.
- **`scripts/mac-check.sh`**: builds the `.app`, runs `cargo test --lib`, launches it once, and prints a short checklist of what to try by hand. The owner pastes back anything that fails.
- **No macOS CI** (owner's decision: "I'll just do the build myself on my mac mini for now"). Compile breaks show up at the owner's next pull. Pushing stays with the owner.

| Phase | Days | The owner can then |
| --- | --- | --- |
| 0 | 3.5–4 | On Linux, then the Mac: open and close the folders they pick, define their own profiles for terminals, agents and programs, start sessions from them with icons and labels, rename tabs, quit and get Claude sessions back in their conversations (other agents as their templates allow, or a Resume button), edit and preview files, review diffs |
| 1a | 2.5–3 | See on every tab whether it needs them, finished or failed; jump to the next one; get a desktop notification while elsewhere |
| 1b | about 2 | See every agent and everything that needs them in one Inbox |
| 1c | about 2 | Jump back, keep a second section-filtered Inbox, mute noisy sessions |
| 2 | 5–6 | See which of ~200 repos need review, read diffs and agent commits, comment on Markdown from the preview |
| 3 | pick items | Fix daily pain one item at a time |
| 4 | when asked | Group by project |

**Why Phase 0 grew.** The owner's answers move three things into it: the Mac build (the work machine), launch profiles with icons and labels (the "sea of terminals"), and resume on relaunch (warn and resume, for every agent). All three shape what is persisted, so they are cheapest before anything else is built on top. User-defined profiles (the starter file, Edit profiles and Reload settings) and Close folder add about half a day.

### Phase 0: run it on real work (3.5–4 days)

| Task | Files |
| --- | --- |
| Rename the crate and binary to `scryne`; update the "throwaway" wording. Tag `gpui-trial-final` first. **Leave the directory where it is** until after Phase 1, so trial doc paths stay valid | `Cargo.toml`, `src/lib.rs`, README |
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
| Probe: one Claude prompt that triggers a permission request in `ptyprobe.py`; record the 7501 reports. On the work Mac, record `--help` for Codex, Copilot, pi, `agy` and `devbox` (does `agy` take a conversation id at launch?); run `devbox claude` under `ptyprobe.py` and check that the 7501 handshake and reports arrive; fill in section 3's resume table and the starter-file templates | scratch, not shipped |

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

### Phase 1a: signal (2.5–3 days)

| Task | Files |
| --- | --- |
| Always-on escape scanner split from `LineWatcher`; `WatchReader` gets `pty_slot`; `SessionEvent::Status`, typed-input event, last-output time, cwd from 3008 | `src/sessions/terminal.rs` |
| 7501 reply and parser; OSC 3008; OSC 9/777/99/133/7; unit tests for split reads, invalid reports, dedupe and stale | new `src/sessions/osc.rs` |
| Status model: `SessionStatus { state, kind, source, app, detail, since }`, precedence, dedupe, stale, `idle` after `working` as done | new `src/attention/status.rs` |
| `attention.rs` becomes a view over session status and document flags, with unread marks (`change_seq`/`seen_seq`). Keep `raise` for patterns | `src/attention.rs` → `src/attention/` |
| Stop focus from clearing needs-*; 1 s focus-to-read timer; focus reports | `src/panels/terminal/mod.rs` |
| Tab indicator helper | new `src/workspace/badges.rs`; `skin.rs`; `panels/terminal/mod.rs` |
| Title-bar counts, window title, status-bar source, hidden-area counts; Next attention in the new order | `src/workspace/chrome.rs`; `src/workspace/mod.rs` |
| Desktop notifications through GPUI, only while unfocused | new `src/notify.rs` |
| Shell integration for zsh (four `ZDOTDIR` files) and bash (`--rcfile`, without `-l`): OSC 7 and 133; the bash script stands down when Ubuntu's 3008 functions are defined | new `assets/shell/`; `src/sessions/terminal.rs` |
| Icon from OSC 7501 `app=` when the profile gives none; the 7501 `title` joins the label chain (section 3) after the OSC 0/2 title and before the profile label | `src/sessions/osc.rs`; `src/sessions/terminal.rs` |

**Acceptance:**

- [ ] **Handshake.** `claude` reaches `idle` with source OSC 7501 within 2 s, with no hooks. This proves the reply beats DA1.
- [ ] **Transitions.** Submit a prompt: `working`. Switch away and let it finish: the tab gets a check and the green count rises. Focus it for 1 s: read. Type: `idle`.
- [ ] **Permission.** As the Phase 0 probe found. If Claude sends `blocked`, the tab shows needs-permission within 1 s, focusing does not clear it, approving does. If not, record it and move hooks earlier.
- [ ] **Codex** (a 7501 release): the same transitions with no configuration.
- [ ] **Shell return.** Quit Claude: the session goes back to `unknown`, not `exited`. On Linux through OSC 3008, on the Mac through Scryne's zsh integration; on both the status bar shows the live cwd after `cd`.
- [ ] **Owner's agents.** pi and Antigravity reach `idle` through OSC 7501 with no setup, as the owner reports they should.
- [ ] **Tunnel pattern.** `Password:` shows `needs-auth (pattern)` until Enter is typed.
- [ ] **Desktop.** With Scryne unfocused, a blocked agent raises one notification; three within 10 s merge into one.

### Phase 1b: the Inbox (about 2 days)

| Task | Files |
| --- | --- |
| Inbox panel: sections, `uniform_list`, one-line rows with icon, label and truncation, j/k/Enter/Space/←/→, `/` | new `src/panels/inbox.rs`; register in `src/panels/mod.rs` and `layout.rs::register_panels` |
| Repository on rows from the reported cwd (3008 or 7), or the start directory, walked up to a valid `.git` | `src/panels/inbox.rs` |
| Ctrl+Shift+I; singleton Inbox; "Group by repo" through `group_path` | `src/workspace/mod.rs`; `src/actions.rs` |

**Acceptance:**

- [ ] With 10 real or scripted agents, every agent is visible without expanding anything, in stable order, with no focus change or tab reordering. Enter on a row reveals a collapsed area and focuses the session.

### Phase 1c: polish the loop (about 2 days)

- Jump-back history (Ctrl+Shift+Alt+A); several Inbox instances with section filters; 1–9, `m`, `r` (with confirmation) and `x`.
- **20–30 scripted sessions:** each prints `printf '\e]7501;state=blocked:kind=permission:app=t\e\\'` and variants; rows land in the right sections in stable order.
- **Flood:** 20 sessions run `yes | head -c 50M` while the owner types in an editor. No dropped characters, no visible stall.
- Move `prototypes/gpui-trial` to `app/` and update doc paths, now that nothing is in flight.

### Phase 2: review without opening VS Code (5–6 days)

This phase does not replace VS Code for everything: there is no repository-wide search yet (Phase 3).

| Task | Files |
| --- | --- |
| `Repos` global **beside** the Explorer's `GitState`: registry, snapshots, classification, scheduler, pool, `Scope`. The Explorer moves onto it in Phase 3 | new `src/repos/mod.rs` |
| Discovery with validity check, budget, re-run on each sweep | new `src/repos/discover.rs` |
| Porcelain v2 parser (branch, ab, stash, `u`, submodule); dirty-path `(size, mtime)` | new `src/repos/status.rs` |
| Fingerprint poll; sweep timer; full sweep on agent transitions (1 per 10 s); no-remote rule | new `src/repos/poll.rs` |
| `tcgetpgrp(pty.file())`, then `/proc/<pid>/{cwd,comm}` on Linux or `proc_pidinfo` on macOS, as the cwd fallback when the shell reports nothing. `Pty::file()` exists on Unix [read: alacritty `tty/unix.rs`] | new `src/sessions/procinfo/{linux,macos}.rs` |
| Document change tracking, before/after counts, conflict and deleted rows, refresh on save and reload | `src/documents.rs` |
| Diff targets `Head` (default), `Staged`, `Unstaged`, `Range { base }`, `Untracked`; deleted files as diff-only view | `src/panels/file/git.rs`; `src/panels/file.rs`; `OpenFile` in `src/actions.rs` |
| Repos and Changed files sections; agent badges; commits list for ahead and local-only rows | `src/panels/inbox.rs`; `src/repos/mod.rs` |
| Inline comments with a label picker, Reply under an existing labelled comment, callout rendering, checkbox toggles in Preview | `src/panels/file/preview.rs`; `src/panels/file.rs` |

**Acceptance:**

- [ ] **Home machine.** With `~/src` as a workspace folder, the Inbox lists exactly the repositories with non-empty porcelain v2 output, or that are ahead or unpushed with a remote. The empty `~/src/.git` does not stop discovery. Ignored files never list a repository.
- [ ] **Work machine.** The first sweep over about 200 repositories finishes in under 5 s on a cold cache. Clean repositories never appear; slow ones are flagged. **Record the numbers**; cold cost is the main unknown.
- [ ] **Fixture** (`make_fixture.py`): all 12 dirty scenarios appear; the touched-but-unchanged, behind-only and stash-only repositories do not.
- [ ] **Agent round trip.** An agent in X edits X and sibling Y, then finishes its turn. Within 3 s (the done transition's full sweep), both are listed. Enter focuses the file panel in Diff against HEAD.
- [ ] **Agent commits.** An agent commits on a branch with no upstream. The row shows `↑N local`; expanding it lists the commits; a file opens as a range diff.
- [ ] **Commit and push.** `git commit` in a terminal updates the row within 5 s. `git push` from a Scryne terminal clears `↑N` within 3 s; from outside, within one sweep.
- [ ] **Open-file change.** An agent changes an open, clean, background file: the tab gets a blue dot and a Changed files row appears. The same happens for an open gitignored file. A dirty buffer gets a red row and loses no text.
- [ ] **Comment.** From Preview, add a `Question:` comment below a table and a `Decision:` reply below an agent's `> Question:`: `git diff` shows only the inserted lines, and one undo removes each.
- [ ] **Close folder.** After closing a folder, its repositories leave Repos to review, except one still holding an open tab, which leaves when that tab closes.
- [ ] **No new inotify watches** beyond the Explorer's. **No `.git/index` write** by Scryne with `refresh_index: "manual"` (compare mtimes).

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
| k. Explorer reads `Repos` instead of its own `GitState` | 0.5–1 | One status caller per repository |
| l. Scratch documents survive restart ([brainstorm](brainstorm.md)) | 1 | An untitled buffer is back after quit and relaunch |

### Phase 4: projects (when the owner asks)

Shape to be settled with the owner after Phases 1–2 are in daily use. The current reading of the owner's answer: an app-owned `projects.json` (config can only seed it) of named, possibly nested groups; `group_path` returns project, then repository; the Inbox can group by project; an implicit Ungrouped node; nothing is ever hidden. Per-project layout presets only if asked. Nothing from Phases 1–3 changes shape, because grouping already goes through `group_path`.

**Not in the MVP:** stage, commit or discard UI and hunk staging; a rendered Markdown editor; inotify metadata watches; a Windows build (kept possible, tested later on the home Windows machine); a supervisor that keeps agents alive after Scryne quits; monitoring agents started outside Scryne; Lua and gpui-shell; Zed crates.

## 11. Risks

| Risk | Mitigation |
| --- | --- |
| Claude's `blocked` report has never been observed | Phase 0 probe; hooks move earlier if it is missing |
| OSC 7501 was proposed 2026-10-06; its grammar may change | Strict parser; the source is always labelled; BEL, patterns and hooks as fallbacks |
| The 7501 reply could lose to DA1 in practice despite the reading | First Phase 1a check. If it fails, write straight to the PTY writer from inside `read()` |
| The macOS build has not been compiled or run; GPUI's macOS backend is Zed's main platform, but gpui-kit on macOS is untested here. Agents work on Ubuntu, so Mac breakage surfaces only when the owner pulls | `scripts/mac-check.sh`; the owner builds on the Mac mini at each pull on the Mac mini as soon as Phase 0 builds there |
| Shell integration conflicts with the owner's setup (Oh My Zsh, Powerlevel10k, a custom `ZDOTDIR`, Homebrew in `~/.zprofile`) | All four zsh startup files source the owner's own; `ZDOTDIR` restored at the end; hooks re-appended after the owner's; `shell_integration: false`; process-info cwd as fallback |
| Resume flags for Copilot and pi are unknown here; whether `agy` accepts a conversation id at launch is unknown | Templates in config, so a wrong default is an edit; Phase 0 records each `--help` |
| Agents in a sandbox report container paths | The owner's devbox mounts `~/src` at the same path (section 13); a mapping returns only if a Windows/WSL setup needs one |
| Work machines run older or centrally managed agents [unverified] | BEL and patterns now, hooks in Phase 3; the row says "no status support" |
| Cold-disk `git status` at work is unmeasured; a stale stat cache made two repositories 100–200× slower [measured] | Rows fill progressively; "slow" flag; one-click index refresh; configurable sweep |
| gpui-kit releases about weekly with exact pins | Stay on 0.8.1; vendor any GPUI-dependent crate at a known-good commit |
| Attention noise with 30 agents | Stable order, dedupe, mutes, shells fold, done becomes idle once read |
| `/proc` process info is Linux-only; OSC 3008 is Ubuntu/systemd-specific | Scryne's own shell integration (OSC 7/133) on macOS; `proc_pidinfo` fallback; Windows later |

## 12. What was checked for this document

**Read in the prototype at `d3086e9`:** `attention.rs`, `lib.rs`, `actions.rs`, `panels/mod.rs`, `sessions/terminal.rs` (`ShellSpec`, `Listener`, `WatchReader`, `LineWatcher`, `spawn_with_id`, `next_id`), `workspace/mod.rs` (`build_default_layout`, `area_name`, `on_toggle_explorer`, key bindings, dock sizes), `workspace/layout.rs` (`LayoutFile`), `panels/explorer/mod.rs` (`key`), `panels/terminal/mod.rs` (attention clearing), `panels/file/git.rs::diff_file`, `theme.rs` and `skin.rs` (`ScrollbarMode::Always`, `PanelStyle::TabBar`), `Cargo.toml` (edition 2024, tree-sitter features), and the `d3086e9` commit.

**Read in the cargo registry and system:** gpui-base 0.8.1 `dock/tab_group.rs` (`draggable`, `is_last_panel`); gpui-pre 0.3.10 `app.rs` (system notifications) and `window.rs` (`set_window_title`); gpui-pre-linux 0.3.10 Wayland `request_attention`; alacritty_terminal 0.26.0 `event_loop.rs` and `tty/unix.rs` (env handling); `/etc/profile.d/80-systemd-osc-context.sh` (emits OSC 3008). Presence of `schemars` 1.2.3, `serde_json_lenient` 0.2.4 and `libc`; `jsonc-parser` is absent.

**Ran on this machine:** `gsettings` for IBus and GNOME key bindings; `claude --help` (2.1.314); `codex resume --help` (0.147.0); `XDG_SESSION_TYPE`; `env` for the `CLAUDE_*` names a parent session exports.

**Checked after the second round:** gpui-pre-apple 0.3.10's `build.rs` does nothing unless the build host is macOS, and its `metal_renderer.rs` includes a file that script generates, so a cross-check from Linux cannot work; gpui-kit 0.8.1 already enables `runtime_shaders` [read]; the prototype binds Ctrl+Shift+T (Cmd+Shift+T on macOS) to `NewTerminal` [read: `workspace/mod.rs`].

**Checked after the owner's answers:** `command -v` for each agent (only `claude` and `codex` are installed at home); gpui-pre 0.3.10 ships a `gpui-pre-macos` backend that implements `show_system_notification`, and has `App::prompt_for_paths` and a `secondary` key modifier, but no dock badge API; the prototype already keeps the OSC 0/2 title as `osc_title` and uses it as the tab title; `KeyBinding::new` rejects `secondary-` while `KeyBinding::load` resolves it; macOS notifications are disabled outside an app bundle [all read].

**Taken from this round's research and review, with their own evidence:** all timings and watch counts, agent behaviour, licence counts, crate resolution, gpui-base `decorations.rs`, the OSC 3008 and OSC 7/133 shell run under `script`, and the 61/64 trial result after `d3086e9`.

**Not done:** nothing was built or run in Scryne for this document. All module names, keys, thresholds and estimates are proposals.

## 13. Owner decisions (2026-10-30)

The owner answered the first draft's questions inline. Each question is kept as asked, with the answer verbatim; the sections above now follow them.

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

**Where each answer landed:** 1 → section 7; 2 → section 2 (Scope); 3 → section 3 (Quitting and resuming) and Agents in scope; 4 → Status, sections 2, 3, 9 and 10 (macOS in Phase 0); 5 → section 4 (What counts); 6 → section 3 (Installing hooks) and Phase 3b; 7 → section 8; 8 → section 1 (projects as a grouping tree) and Phase 4; the first note → section 3 (Launch profiles, icons and labels) and section 5; the second note → section 1 (Workspace folders).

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

## 14. Open questions

None. Phase 0's probe answers the factual ones (each agent's `--help` on the Mac, whether `agy` accepts a conversation id at launch, whether OSC 7501 passes through devbox).

## Appendix: review notes

The draft was revised against a critique. Every critique fix was applied. These were adjusted:

- **A1 (Markdown).** The critique says the draft overrode a recorded owner decision. [decisions](decisions.md) also records that the owner accepted source plus preview to trial GPUI, so the requirement was relaxed, not overridden. The fix was still applied: it became question 1, which the owner has since answered (section 13).
- **B1 (environment).** Applied: scrub at startup, only when started with `CLAUDECODE` set, no wildcard. The critique's three-name list is kept as the minimum, but a parent Claude Code session here exports about 30 `CLAUDE_*` names, including its session id [ran]. Phase 0 checks which matter and makes the list configurable.
- **B13 (Inbox width).** The critique offered three options. This document picks a 340 px left dock plus a truncation order, keeping one-line rows and `uniform_list`.
- **D3 (Shift+Enter).** Applied with `ESC CR` as default, but marked [unverified] and tested against LF (Zed's choice) in Phase 0.
- **D4 (directory move).** Done in Phase 1c, the first point after Phase 1.
- **B3 (Codex hooks).** The research snippet has no `Interrupt`; the critique adds it. Included, with a 1 s timeout.

**After the owner's answers**, the revision was checked by two independent reviewers, one for fidelity to the answers and one for technical claims. All 17 findings were applied. The main corrections: bash ignores `--rcfile` in a login shell, and the first zsh `ZDOTDIR` plan would have skipped either Scryne's hooks or the owner's `~/.zprofile`; `secondary-` in a default binding would panic; macOS notifications need an app bundle; Scryne's session UUID is no longer reused as Claude's conversation id; `codex resume --last` cannot restore two sessions in one directory; the socket and the fsmonitor note now cover macOS.
