# Scryne to-do

Unchecked items are unfinished work or decisions, not approved implementation
specs. Candidate items are optional. [Handoff](docs/handoff.md) describes what
is implemented; [architecture](docs/daemon-architecture.md),
[protocol](docs/scryned-protocol.md), [client editing](docs/client-editing.md),
[TUI design](docs/tui-design.md) and the [desktop design](docs/design.md)
describe the target. Numbered specs and Git keep completed work and research
history.

## Where things stand

| Cycle | State |
| --- | --- |
| [013 scryned](specs/013-scryned-plan.md) | Phases 01–13 and 15 complete. Phase 14's developer runs are paused (see [Paused](#paused-platform-acceptance)); 013 stays open until they are recorded |
| [014 TUI prototype](specs/014-tui-prototype-plan.md) | Closed 2026-12-06 |
| [015 groundwork](specs/015-groundwork-spec.md) | Implemented with its final-review phase; CI green on all six jobs |
| [016 file operations](specs/016-file-operations-plan.md) | Phases 01–06 complete (2026-12-09); Phase 07 is the developer's |
| [017 visual design](specs/017-visual-design-plan.md) | Phases 01–14 and 16 complete (2026-12-10); Phase 15 deferred by the developer until the daily driver is ready |
| [018 navigator](specs/018-navigator-plan.md) | Phases 01–11 and 13 complete (2026-12-10); Phase 12 deferred by the developer until the daily driver is ready |
| [019 arrangement](specs/019-arrangement-plan.md) | Phases 01–10 complete (2026-12-11); Phase 11 deferred by the developer until the daily driver is ready |
| [020 editing](specs/020-editing-plan.md) | Phases 01–12 complete (2026-12-11); Phase 13 deferred by the developer until the daily driver is ready |
| [021 protocol 0.3](specs/021-protocol-next-plan.md) | Phases 01–15 complete (2026-12-11); Phase 16 deferred by the developer until the daily driver is ready |
| [022 getting started](specs/022-getting-started-plan.md) | Phases 01–13 complete (2026-12-11); Phase 14 deferred by the developer until the daily driver is ready |
| [023 previews](specs/023-previews-plan.md) | Phases 01–08 complete (2026-12-19); Phase 09 deferred by the developer until the daily driver is ready |
| [024 Markdown editing](specs/024-markdown-plan.md) | Phases 01–09 complete (2026-12-26); Phase 10, developer observations, waits for the developer |
| GPUI desktop client | Not built since 013; protocol 0.1 and the client are in the commit tagged `gpui-protocol-0.1-final`. Its backlog is [frozen](#frozen-with-the-gpui-01-client) |

## Toward daily use of `scry`, in order

The goal is the developer working in `scry tui` every day, on real projects,
to put `scryned` and `scry` to the test. The old single 017 daily-use scope
is split into the specs below, each drafted with its questions. Every spec
follows `AGENTS.md`'s "Tests, not manual checklists": checks run in
`cargo test` on Linux, macOS and Windows, CI stays green on every job, and
hand testing keeps only what no test can reach.

Each spec was drafted ahead of its turn, against the tree after 015. When its
cycle starts: answer its questions, `fold-questions`, then `review-spec`
against the tree as it then stands (earlier cycles change the code under
it), then `generate-plan` and `implement-spec`.

1. [x] Close 014 (owner, 2026-12-06).
2. [x] [015 groundwork](specs/015-groundwork-spec.md): one integration-test
   crate, `scry tui` end to end, review captures, the `App` split.
3. [ ] [016 file operations](specs/016-file-operations-spec.md): Phases
   01–06 of the [plan](specs/016-file-operations-plan.md) are done; Phase 07,
   developer testing, waits.
   Its draft recovery is the store 020's scratches use (a record with no
   location), and its location browser is 020's Save as browser. Its Phase
   01 also takes 015's debt T2 (`live_cwd` skips a report that repeats the
   last one) and T3 (the protocol reference says when `liveCwd` is null or
   kept), per [017 questions](specs/017-visual-design-questions-01.md) 3;
   the plan does not list them yet.
4. [ ] [017 visual design](specs/017-visual-design-spec.md)
   ([questions](specs/017-visual-design-questions-01.md)): style roles,
   themes and Theme…, title rows instead of boxes, tabs, dividers, drop
   zones, scrollbars, hover, icons. Questions 01 are folded (its questions
   1–4 settled this list's order), and so are [questions
   02](specs/017-visual-design-questions-02.md) and [questions
   03](specs/017-visual-design-questions-03.md); nothing is open. Phase 01 ends
   direct writes to `App`'s shared state (015's debt T1), before themes and
   hover add more. The [v3.1 mockup](prototypes/scry-design-v3/README.md)
   draws 017–020's chrome and navigator; `tokyo-night`'s role colours were
   sampled from it.
5. [ ] [018 navigator](specs/018-navigator-spec.md)
   ([questions](specs/018-navigator-questions-01.md)): workspace and project
   bands, Agents and Shells groups, one Files tree with Git status and a
   Changed filter, management of workspaces, projects, folders, agents and
   shells (Move to project…, and Forget and revoke… apart from Remove),
   empty states and `tui-sandbox --empty`. Questions 01,
   [02](specs/018-navigator-questions-02.md) and
   [03](specs/018-navigator-questions-03.md) are folded; nothing is open.
6. [ ] [019 arrangement](specs/019-arrangement-spec.md)
   ([questions](specs/019-arrangement-questions-01.md)): eight-entry context
   menus with More…, New file, agent and shell from any panel, the Layout
   button and `Ctrl+K Commands` keycap, clicks and the wheel in menus and
   the palette, tab overflow and Go to tab, Join, Maximize, Close area.
   Questions 01, [02](specs/019-arrangement-questions-02.md) and
   [03](specs/019-arrangement-questions-03.md) are folded; nothing is open.
7. [ ] [020 editing](specs/020-editing-spec.md)
   ([questions](specs/020-editing-questions-01.md)): selection and clipboard
   in Source, Preview, Diff and terminals; find and replace; go to line;
   Find in files and Reveal in Files; indentation; New file, scratches
   (Ctrl+N, the Scratch group, Discard) and Save as through the location
   browser. Questions 01, [02](specs/020-editing-questions-02.md) and
   [03](specs/020-editing-questions-03.md) and
   [04](specs/020-editing-questions-04.md) are folded; nothing is open.
   Phases 01–12 are done
   (Scenario 15 of the [walkthrough](docs/tui-walkthrough.md), and its
   findings fixed); Phase 13, developer testing, waits.
8. [ ] [021 protocol 0.3](specs/021-protocol-next-spec.md)
   ([questions](specs/021-protocol-next-questions-01.md)): exact version,
   detected launch profiles, the Git program, `host.open`, resize admission,
   folder completion outside roots, Edit workspace settings… and settings
   reload on change. Questions 01, [questions
   02](specs/021-protocol-next-questions-02.md) and [questions
   03](specs/021-protocol-next-questions-03.md) and [questions
   04](specs/021-protocol-next-questions-04.md) are folded; nothing is
   open. Phases
   01–15 are done (Scenario 16 of the [walkthrough](docs/tui-walkthrough.md),
   and its findings fixed); Phase 16, developer testing, waits.
9. [ ] [022 getting started](specs/022-getting-started-spec.md)
   ([questions](specs/022-getting-started-questions-01.md)): install
   scripts, `scryned service`, `scry tui` starting the local daemon, the
   keyboard and image checks, `REPORT_ALTERNATE_KEYS`, README and
   `docs/getting-started.md`, version numbering, a Windows logon task for
   `scryned service`, bare `scry` opening the TUI. Questions 01,
   [02](specs/022-getting-started-questions-02.md) and
   [03](specs/022-getting-started-questions-03.md) are folded; nothing is
   open. Phases 01–13 are done (Scenario 17 of the
   [walkthrough](docs/tui-walkthrough.md), and its findings fixed); Phase
   14, developer testing, waits.
10. [ ] Hand testing, then daily use: the [By hand](docs/platform-testing.md#by-hand)
    rows, 016 Phase 07 and the By hand rows 017–024 add (022's are H21–H26:
    a real install and update, the login service after a reboot, the
    keyboard notice and keys in each terminal, the image check, the 022
    captures, and the getting-started guide on the owner's machines; 023's
    are H27 and H28: PDF pages and video frames in each terminal, and the
    `45-previews` captures; 024's is H29: lines opening and closing in a
    real questions file), each
    naming the terminal or platform only a person can check, on Linux,
    macOS and Windows. Fixes found go to a short follow-up spec, not back into a
    closed one.
11. [ ] [023 previews](specs/023-previews-spec.md)
    ([questions](specs/023-previews-questions-01.md)): JSON, YAML, TOML,
    CSV, archives, PDF and media, with daemon-made thumbnails (protocol
    0.4, `scryned` 0.4.0), and Source unavailable for binary files.
    Questions 01 are folded; nothing is open. Phases 01–08 are done
    (Scenario 18 of the [walkthrough](docs/tui-walkthrough.md)); Phase 09,
    developer testing, waits.
12. [ ] [024 Markdown editing](specs/024-markdown-spec.md)
    ([questions](specs/024-markdown-questions-01.md)): Edit in place of
    Preview for a Markdown file, formatted with the cursor's line, paragraph,
    block or table cell as source; lists, checkboxes and comments typed in
    place. Nothing is open. Phases 01–09 are done (Scenarios 6.1 and 15.2 of
    the [walkthrough](docs/tui-walkthrough.md)); Phase 10, developer testing,
    waits.

## Findings from the 016–022 run, waiting for a spec

- Review changes (draft conflict) also sets the project's Files filter to Changed; confirm that is intended (018).
- ratatui's `unstable-rendered-line-info` feature (`Paragraph::line_count`) may change in 0.30.x (018).
- Two agents with the same profile and project get the same tab title, `Fixture agent · atlas` (019).
- At 100 columns the palette's target line fills the status line, leaving no room for a notice (019).
- Focus mode: New shell here on a selected but inactive project starts the shell, but its tab stays hidden until the project is activated (021).
- Enter on the End question did nothing in the walkthrough; `e` works (021).
- A lost session's tab raises `No such session` at every start (022).
- New project…: a Tab pressed before the folder listing arrives moves focus to Name (022).

## Later TUI specs

- [ ] Markdown (spec 024, drafted): hybrid editing (as in edamame and markdown-reader) beside the
  existing block edits, which become commands on the block under the cursor;
  Mermaid drawn as text or as images on the theme's background.
- [ ] Code editing: editor quality for small and large edits; completion and
  LSP later. Includes converting tabs to spaces (and back) in a selection or
  file, as programming editors do; Replace in files with its own review step
  before writing; and Source gutter marks beside lines changed against the
  base (`▎` in `git.modified`, as the v3.1 mockup draws), kept current while
  typing.
- [ ] Git beyond status, so fewer trips to a shell, including worktrees across
  every project folder (`git.write-v1` under [Worktrees](#worktrees-autonomy-and-optional-workflow)).
- [ ] Agent conversations: list a tool's past conversations, start an agent
  from one, and reopen the latest rather than the original. The GPUI client
  reopens an agent's original conversation even after it was switched.
- [ ] Split tabs (several views in one tab), removed from 014 in Phase 09;
  [tui-design](docs/tui-design.md#composite-tabs-and-responsive-layout) keeps
  the plan.
- [ ] Scratch documents beyond 020 (which builds New scratch, the Scratch
  group, Discard and Save as): scratch Trash and Restore, Rename, Export copy,
  unassigned scratches, Show across projects and storage use, as
  [tui-design](docs/tui-design.md) and [client editing](docs/client-editing.md)
  describe.
- [ ] A Merge choice in Review that combines base, draft and server text like
  a standard three-way merge, as [client editing](docs/client-editing.md)
  designs it.
- [ ] Candidate: paste images (and drop files) into an agent that runs on the
  daemon's host. The agent CLI reads its own host's clipboard and paths, so the
  client takes the image from its local clipboard, uploads it to the
  workspace, and pastes the uploaded file's path into the terminal. Needs a
  daemon-managed uploads folder per workspace with retention, an upload purpose
  beside `file` in the protocol, and a Paste image command. Decide alongside
  the other daemon-managed locations: the worktree root, and whether scratch
  files stay client-local.

## Protocol-next

Accepted protocol changes wait in
[scryned-protocol-next](docs/scryned-protocol-next.md) until a coordinated
runtime cycle implements them. [021 protocol 0.3](specs/021-protocol-next-spec.md)
implemented everything it held (detected launch profiles, the Git program,
`host.open`, resize admission, exact-version initialization, daemon settings
in TOML), so it holds nothing now.

- [ ] Watch OSC 26, the proposed terminal agent protocol
  (<https://otty.sh/learn/osc-26-terminal-agent-protocol/>). It is
  informational today; map it to attention if it stabilizes.

## Paused: platform acceptance

Paused by the developer on 2026-12-03 to keep momentum; resumed when 013 is
closed. Prototype and daily-use work do not satisfy these checks, and a check
on one platform does not establish another's.

- [ ] 013 Phase 14: Mac mini M10–M13 and a Mac rerun of the post-run fixes;
  Ubuntu U1–U3; the optional MacBook Air A1–A5. Docker Engine is a recorded
  gap (`--docker` is tested through `podman-docker`).
- [ ] Windows: the W01–W22 manual test in [platform testing](docs/platform-testing.md)
  (W08, W11–W16, W18 and the `rows.ps1` results remain). Packaging is
  still open. WSL does not satisfy this requirement.
- [ ] The former 011 owner checks, now 012 gap T9 and covered by the rows
  above: UI `kill -9` with Claude Code (W16), sign-out (W18), logind and
  `systemd-run` (U1–U3, M10–M12). Real SSH and Docker/devbox routes too.
- [ ] Remaining [012 gap register](specs/012-scryned-design-final-review.md#implementation-differences-and-inherited-debt)
  items: I13, T8 and T9 await developer evidence; G09, G10, T4 and V01 stay
  with a client spec.
- [ ] Validate Podman/work-container binary installation, the chosen daemon
  user, independent supervisor lifetime and durable-state mounts; stopping the
  container ends its processes.
- [ ] Validate optional service startup and sign-out persistence per
  deployment; manual and on-demand startup stay supported. Optional WSL/WSLg
  tests report actual distro/process lifetime and rendering, not inferred
  Windows support.
- [ ] TUI on macOS and Windows: `scripts/tui-sandbox.sh` on macOS and
  `scripts/tui-sandbox.ps1` on Windows (014 Phase 08's first items).

## Worktrees, autonomy and optional workflow

- [ ] Decide default worktree/branch selection for agent profiles, opt-out
  research profiles, non-Git starts and warnings for shared checkout use.
- [ ] Decide multi-repository worktree UX: target directories, agent cwd,
  names/branches and partial-failure cleanup. No mandatory worktree setup for
  ordinary work; compare references only when this feature is specified.
- [ ] Specify `git.write-v1` around the derived-project flow: "Create Git
  worktree" on Project A adds a worktree on a new branch per repository and
  creates Project B with mapped roots and recorded lineage; "Finish worktree"
  merges each branch back, removes worktrees, ends B's sessions and removes B,
  stopping with B intact on dirty trees or conflicts. See the
  [protocol Git section](docs/scryned-protocol.md#git).
- [ ] Define profile/project autonomy independently of sandboxing: branch
  commits, merge, push and human PR gates are separate permissions.
- [ ] Specify optional setup commands/copied or shared ignored paths, progress,
  failures and cleanup; refuse destructive worktree removal by default.
- [ ] Candidate: evaluate agent-execution isolation/policy tools where they
  address a concrete deployment need; keep task boards, account/usage tracking,
  theme import and “what next” optional.
- [ ] Decide remaining interaction options at their own spec review: Inbox
  quick-launch actions, worktree listing/naming, manual index refresh, commit
  range review and styled source. Silence does not approve a recommendation.

## Workspaces and clients

A per-user rootless daemon owns one workspace in its host/container. Clients
present several independent workspaces at once; `scry tui` does, with stable
identities and stale disconnected views. Linux, macOS and native Windows have
equal design standing; WSL is an additional Linux deployment.

- [ ] Later: container lifecycle/devcontainer setup after reliable connections
  to existing environments. Route helpers must not own durable sessions.
- [ ] Desktop client: choose GPUI or Electron after `scry` is complete. The
  client core stays I/O-free and builds for wasm32 so either can use it. Needs
  scoped preview resolution and broker reads, HTML isolation and explicit
  development-server routes, not assumptions about client localhost.
- [ ] Candidate: sync client settings and presentation state (themes,
  navigator expansion, filters, Show hidden files) between a user's clients.
  Today each `scry` keeps them in its own client state on its machine, and
  the daemon never sees them.
- [ ] Installing without a checkout: a `curl --proto '=https' --tlsv1.2
  -sSf https://… | sh` installer (and a PowerShell one) that fetches
  released `scry` and `scryned`, then packaged installers (Homebrew,
  `.deb`, a Windows installer). Until then 022's install scripts build
  from a checkout.
- [ ] Candidate: browser and phone UIs. A phone is a light client: see when an
  agent is done, read some files and terminals, send the next prompt (possibly
  by voice), make small Markdown edits. It is not a visual file editor.

## Product backlog

Written against the GPUI client, these still describe the product. A spec
takes one up for `scry` or a later desktop client; until then they are
neither scheduled nor approved.

### Projects and getting to work

- [ ] Decide whether a one-folder agent starts in a selected subfolder; current
  behavior uses the folder root. Keep an explicit directory choice.
- [ ] Check the shortest path for an existing checkout, non-Git directory,
  single file, session-only project and multiple repositories. Avoid mandatory
  issue/branch/worktree/agent setup and eager indexing; respect profile policy.
- [ ] Close/Open recent project, moving sessions, New session here,
  discoverability of sessions without tabs and remaining tab navigation. Keep
  attention global across project focus and never lose hidden running work.
- [ ] Reconcile every session's project membership and nonempty project creation
  with files and session-only projects; spec 003 and the desktop design are the
  product contract.

### Editing, navigation and review

- [ ] Quick open over unopened files and project/session navigation, including
  hidden and pinned views. The daemon's `search.names` is its source.
- [ ] Terminal and preview file links open the file and reveal it in the
  navigator, keeping workspace identity and file/line targets; URLs use
  explicit external navigation.
- [ ] Terminal scrollback search.
- [ ] Decide Clear Terminal in alternate-screen programs; clearing their screen
  cannot expose shell scrollback behind it.
- [ ] Review marks, stage/unstage/revert and commit. Preserve developer delivery
  gates.
- [ ] Decide a context rail for focused-session cwd, branch, worktree and changes.
- [ ] Candidate: audit find/replace, go-to-line, undo/redo, save/reload and
  external changes on real files before expanding the editor. LSP, debugging,
  and authoritative autosave need separate decisions.
- [ ] Candidate: send file/line/selection or image context to a selected agent,
  respecting its CLI's quoting and attachment rules.
- [ ] Candidate: collect batch diff notes for explicit delivery to an agent,
  retain them for re-review, and offer styled Markdown source/navigation.
  Fresh keeps diff comments per repository and exports them as Markdown or
  JSON; see the [comparison](docs/comparison.md#fresh-and-micro-2026-12-05).
- [ ] Candidate: a command an agent runs to show the user a file range with a
  note in the running client, as Fresh's `open-file path:10-25@"message"
  --wait`. It shows and drives nothing.
- [ ] Candidate: Save All skips files changed on disk and reports which were
  skipped and why (Fresh).
- [ ] Candidate: Enter continues Markdown bullets, numbers and checkboxes in
  Source, as Edit does (Fresh).
- [ ] Presentations that do not apply are left out or greyed. A Markdown file
  with no changes shows Edit, Source and Diff alike, and a click on Diff only
  says there is nothing to compare (developer, 2026-12-27).
- [ ] Context menus: put the entries used most first, as Copy relative path,
  and leave out those that do not apply; Show changes is listed disabled
  (developer, 2026-12-27).
- [ ] Dialogs keep the size they open at. Many, as New project and choosing a
  folder, change size as their content does, which is distracting; the parts
  that grow scroll inside a fixed area instead (developer, 2026-12-27).
- [ ] Candidate: wrap text in the cells of a wide Markdown table, in Edit and
  Preview, in place of scrolling the table sideways.
- [ ] Markdown styling: code and comments do not stand out enough. They look
  mostly like regular text with a bar beside it (developer, 2026-12-27).
- [ ] Candidate: add, move and remove a table's rows and columns in Edit,
  which edits the text of cells only.
- [ ] Candidate: Mermaid diagrams drawn as text, or in the theme's colours.
- [ ] Define derived asset context (schema, extracted text, media metadata/time
  ranges) separately from rendering; label extraction and unavailable content.
- [ ] Candidate previews: standalone Mermaid, fonts, notebooks, SQLite, 3D and
  office formats, each through a bounded adapter.
- [ ] Candidate, low priority: a hex view and editor for binary files in
  Source, which 023 leaves unavailable for them. The developer rarely edits
  binary files ([023 questions 01](specs/023-previews-questions-01.md) 4).
- [ ] Candidate: 023's formatted views keep less than they could. A YAML
  Preview drops comments, anchors on collections and tags; Copy in a table
  gives the drawn line, gaps and cut cells included, not cells separated by
  tabs, and Find in a table finds only the text drawn.
- [ ] Data files: CSV/TSV, JSON and Parquet models, paging/schema/decoding and
  an explicit read/edit policy; no default whole-file loads for large data.

### Agents, attention and recovery

- [ ] Candidate: find agents that only an interactive shell has on its `PATH`.
  Detection reads a login shell that is not interactive (`$SHELL -l -c`), and
  Ubuntu's `.bashrc` returns early there, so Codex installed with `npm -g`
  under nvm and OpenCode in `~/.opencode/bin` are not listed, though a session
  runs them (found 2026-12-22, first daily setup). Either detection also reads
  the interactive `PATH`, or the getting-started guide explains it, with a
  settings profile as the way around it.
- [ ] Watch rules beyond launch profiles. The daemon already raises attention
  when output matches a session's `WatchRule` (for example a tunnel asking
  for a password or showing a sign-in URL), but rules come only from a
  profile or `terminal.create`. Wanted: `scry new --watch PATTERN=STATUS`;
  seeing a session's rules in the TUI; and adding or editing rules on a
  running shell, which needs a protocol method to change them.
- [ ] Candidate: sessions that start with a project or workspace, such as a
  tunnel shell running its script, as a WezTerm configuration opens tabs at
  launch. Daemon sessions already outlive the client; this covers after a
  reboot or daemon restart. Started visibly by the user's configuration,
  never as an automated loop.
- [ ] Pass the selected target cwd through devbox; check its launcher's actual
  interface and fail visibly instead of requiring manual `/cd` every session.
- [ ] Verify terminal tooltips use live cwd rather than launch cwd; container
  path mapping/reporting is separate.
- [ ] Probe subagents/background tasks so Done does not imply all work stopped.
- [ ] Check each agent's launch/resume interface on the Mac, conversation-ID
  support for `agy`, and OSC status through devbox. Profiles remain user data.
- [ ] Desktop/dock notifications, shell integration, explicit hook installation
  and ingest adapters. Preserve source attribution, status versus unread,
  `monitor`/watch `until`, and privacy of authentication prompts.
- [ ] Candidate: hooks rediscover the current protected endpoint on each call;
  no alternate privileged RPC semantics or implicit execution through output.
- [ ] Candidate: an Explain state command saying why a session shows as
  working or waiting, and whether that came from the agent's hooks or was
  guessed from output (Fresh).
- [ ] Candidate: Jump to attention (next session needing input) and Jump back
  to where the user was (Fresh).
- [ ] Candidate: bounded last-message context in Inbox rows; hibernate only
  finished hidden tools if measurements justify it, never merely hidden work.

## Frozen with the GPUI 0.1 client

These apply only to the GPUI build tagged `gpui-protocol-0.1-final`, which
013 removed from the workspace. They return only if GPUI is chosen for the
desktop client; they do not block `scry`.

- [ ] [005](specs/005-diff-plan.md): wide side-by-side diffs and real-work
  acceptance.
- [ ] Native webview checks against the pinned GPUI integration on macOS;
  owner media/interaction and terminal scrollbar checks; workspace assets,
  local web apps and three.js pointer interaction; Linux page-teardown
  leakage; Mac browser probes, codecs and overlay/focus/resize behavior.
- [ ] Unsupported files: a real default-app launch, the macOS opener and
  remote-file export/open behavior.
- [ ] Later: HTML Source/Preview in one file panel; browser tabs in the
  right-dock panel; explicit design inspection mode.
- [ ] Docks and layout: keep files out of the Projects group's fallback; move
  the last tab out of a dock; a default area per panel kind for Reset layout;
  Mac Cmd+B and Shift+drag selection checks.
- [ ] Intermittent horizontal rendering artifacts on the owner's Ubuntu/GNOME
  AMD machine (X11/XWayland builds).
- [ ] Same-installation second-launch window handoff.
- [ ] [009](specs/009-previews-plan.md) and [010](specs/010-inbox-plan.md)
  owner and macOS checks, the declared UI trial failures (012 gap V01) and
  `app/scripts/mac-check.sh` runs.
- [ ] Evaluate current component/reference implementations before building new
  GPUI infrastructure; verify licensing and API compatibility before reuse.
- [ ] Reinstall the stable preview-enabled bundle; recurring GPUI Kit/webview
  pin checks.

## Dependency maintenance

- [ ] Verify third-party notices and target-specific dependency licensing before
  release. App crates stay compatible with GPL-3.0-or-later; adapted code keeps
  its notice and names its source commit.
- [ ] Watch upstream for the 8 allowed `cargo audit` warnings from the
  `resvg`, `syntect` and `opener` trees.

## Validation and documentation

- [ ] Formally review specs 007 and 008 if requested; implementation/manual
  evidence does not imply that formal review happened.
- [ ] Review 012 Phase 03 and the target acceptance matrix. Record
  implementation evidence in the later cycle.

The developer owns commits, pushes and acceptance. Product intent and completed
implementation must remain distinguishable in documentation.
