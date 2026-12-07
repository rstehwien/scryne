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
| [014 TUI prototype](specs/014-tui-prototype-plan.md) | Closed 2026-12-06. Phase 08's observations move to 017 |
| 015 TUI groundwork | Not drafted; scope below |
| [016 file operations](specs/016-file-operations-spec.md) | Spec and [plan](specs/016-file-operations-plan.md) written (renumbered from 015); the plan awaits approval |
| 017 daily use | Not drafted; scope below |
| GPUI desktop client | Not built since 013; protocol 0.1 and the client are in the commit tagged `gpui-protocol-0.1-final`. Its backlog is [frozen](#frozen-with-the-gpui-01-client) |

## Toward daily use of `scry`, in order

The goal is the developer working in `scry tui` every day, on real projects,
to put `scryned` and `scry` to the test. Daily use starts after 017, so it
begins close to the end goal. Every spec follows `AGENTS.md`'s "Tests, not
manual checklists": checks run in `cargo test` on Linux, macOS and Windows,
and hand testing keeps only what no test can reach.

1. [x] Close 014 (owner, 2026-12-06).
2. [ ] 015 TUI groundwork: spec, plan, implement. No new behavior. Scope:
   - Split `App` by concern (connection updates, input dispatch, mouse, focus
     and layout) and narrow its `pub` fields (014 final review T1). Pass
     `NO_COLOR` into `App::new` with the other settings (C7).
   - One shared `tests/common` harness in place of the per-file `World`
     harnesses in `app/crates/scry/tests/` (`cli.rs`, `routes.rs`,
     `started.rs`, `availability.rs`, `tui.rs`) (T2).
   - An end-to-end harness that runs the real `scry tui` binary in a
     pseudo-terminal, types keys and mouse sequences, and reads its screen, on
     all three CI runners. One way: run it as a terminal session inside a
     temporary `scryned` and read the screen through the daemon. Then key
     encoding, the kitty keyboard push and pop, the alternate screen, resize
     and quit are tested for real, not only through `TestBackend`.
   - Review captures, moved here from daily use as test infrastructure:
     `scry tui --snapshot` renders colours and styles as SVG or HTML, not only
     text; named capture scripts add clicks, hovers, drags and waits for
     loaded content to today's keys; one command regenerates every capture
     into one review page. Terminal graphics are not captured.
   - Sort [014 Phase 08's 39 observations](specs/014-tui-prototype-plan.md#phase-08---developer-testing)
     into tests this harness can make (written in 015, or in 016 or 017 where
     the feature changes) and a short list only a person in a particular
     terminal or on a particular platform can check.

   It comes first because 016 Phase 03 extends `tests/cli.rs` and Phase 04 adds
   dialogs to `App`.
3. [ ] 016 file operations: approve the plan, then implement Phases 01–06.
   The plan now runs after 015, sends its fixes to 017, and makes its checks
   tests (real Trash and case-only rename on CI's runners). Its draft recovery
   (Phase 05) is the store 017's scratch-first New file needs.
4. [ ] 017 daily use: spec, plan, implement. Split it into more than one spec
   if it is too big; previews (below) are the first to move. Draft it while
   015 and 016 run, from [014 questions 03](specs/014-tui-prototype-questions-03.md)
   question 2, the [tui-design decisions](docs/tui-design.md#decisions) and the
   [014 handoff](specs/014-tui-prototype-plan.md#handoff). Scope:
   - Visual design (V1–V10): style roles; a neutral dark theme and `terminal`,
     switched from the palette; syntax themes per theme; no full boxes, with
     title rows, shades and single-cell dividers; tabs that look like tabs;
     drop marks while dragging; dividers that show they can be dragged;
     scrollbars wherever content scrolls; hover on every control and row,
     redrawing only when the hovered target changes (C6); file-type icons;
     Source, Preview and Diff as a thin segmented control, not tabs.
   - Navigator: Agents and Shells groups; one Files tree with Git status and a
     Changed filter (Git operations stay in a shell); names, not paths;
     workspaces and projects drawn differently from folders.
   - Management: add, rename and remove workspaces, projects and project
     folders, with confirmation saying what removal affects; End, Remove and
     Rename for agents and shells. The protocol already has `project.put`,
     `root.add`, `terminal.end` and `terminal.rename`.
   - Menus and arrangement: context menus of about eight entries in groups,
     then More…; right-click on a document, agent, shell or empty panel area
     offers New file, New agent and New shell; with no profiles of a kind, New
     agent or New shell says how to add one. Tab overflow arrows and Go to tab.
     A Layout button with Switch layout, Split right, Split down and Join. A
     panel area can be closed per project and comes back when something routes
     to it. Candidate: maximize a panel. Drop Close tab, which duplicates Close
     view (C3); the status-line button says Ctrl+P, not `F1 Palette` (C6).
   - Documents: selection and copy in Source and Preview; New file opens an
     untitled scratch draft whose first Save asks for the name (on 016's
     recovery store).
   - Startup: the kitty keyboard check with a one-time notice; an image check
     beside the glyph samples; `scripts/tui-sandbox.sh --empty` and the empty
     states; README and `scry tui --help` name the recommended terminals and
     font.
   - Keys ([collisions](docs/tui-design.md#terminal-emulator-collisions)):
     push `REPORT_ALTERNATE_KEYS` too, so disambiguated Alt+Shift+punctuation
     reaches programs shifted. Without the protocol, Ctrl+Shift+Z still undoes
     and Ctrl+Y redoes; Ghostty and others keep Ctrl+Shift+P, Ctrl+Shift+F and
     Shift+PageUp/PageDown.
   - Getting started: a guide for using Scry on real projects (`docs/getting-started.md`,
     linked from the README), separate from the sandbox walkthrough. It covers
     installing `scry` and `scryned` together (exact protocol versions, so
     update both), starting the daemon on demand or as a user service, launch
     profiles for a shell, Claude Code and Codex in `settings.jsonc`, local and
     remote workspaces (`scry login --ssh` and the others), adding projects,
     the recommended terminal, font and tmux settings, where drafts and state
     live, and what happens on a crash, quit or disconnect. The empty states
     above keep it short.
   - Previews: images, media thumbnails, PDF first page, archives, JSON, YAML
     and CSV, each with a fallback naming its reason. Daemon-made thumbnails
     are a protocol addition (V8) and the largest risk to the spec's size.
   - Questions to settle in the spec: Find in files in the TUI (the daemon's
     `search.text` exists, the TUI only finds names); what the GPUI app had
     that the TUI lacks (common editor commands, menus), compared with the
     owner's `~/src/emacs` setup.

   Suggested phase order, putting what blocks daily use first: style roles and
   themes (every later phase draws with them), navigator, management, menus and
   arrangement, documents, startup and keys, getting started, previews.
5. [ ] Hand testing, then daily use: the short list 015 leaves from 014 Phase
   08, 016 Phase 07 and 017's own, each naming the terminal or platform only a
   person can check, on Linux, macOS and Windows.

## Later TUI specs

- [ ] Markdown: hybrid editing (as in edamame and markdown-reader) beside the
  existing block edits, which become commands on the block under the cursor;
  Mermaid drawn as text or as images on the theme's background.
- [ ] Code editing: editor quality for small and large edits; completion and
  LSP later.
- [ ] Git beyond status, so fewer trips to a shell, including worktrees across
  every project folder (`git.write-v1` under [Worktrees](#worktrees-autonomy-and-optional-workflow)).
- [ ] Agent conversations: list a tool's past conversations, start an agent
  from one, and reopen the latest rather than the original. The GPUI client
  reopens an agent's original conversation even after it was switched.
- [ ] Split tabs (several views in one tab), removed from 014 in Phase 09;
  [tui-design](docs/tui-design.md#composite-tabs-and-responsive-layout) keeps
  the plan.
- [ ] Scratch documents (New scratch, kept with no path, Save as, scratch
  Trash) on 016's recovery store, as [tui-design](docs/tui-design.md) and
  [client editing](docs/client-editing.md) describe.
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

Each item is in [scryned-protocol-next](docs/scryned-protocol-next.md); the
TUI waits on them ([014 handoff](specs/014-tui-prototype-plan.md#handoff)).

- [ ] Detected launch profiles, so New agent and New shell work without
  hand-written settings.
- [ ] The `git` program setting and its resolution on the login `PATH`.
- [ ] `host.open`, for opening or showing files on a remote daemon's desktop.
- [ ] Deliberate resize admission and exact-version initialization, in a
  coordinated runtime cycle.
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
  (W08, W11–W16, W18 and the `windows-rows.ps1` results remain). Packaging is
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
- [ ] Review marks, stage/unstage/revert, commit and Markdown Preview comments
  as ordinary source text. Preserve developer delivery gates.
- [ ] Decide a context rail for focused-session cwd, branch, worktree and changes.
- [ ] Candidate: audit find/replace, go-to-line, undo/redo, save/reload and
  external changes on real files before expanding the editor. LSP, debugging,
  authoritative autosave and a rendered editor need separate decisions.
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
  Source (Fresh).
- [ ] Candidate: double-click selects a word, triple-click a line (micro).
- [ ] Define derived asset context (schema, extracted text, media metadata/time
  ranges) separately from rendering; label extraction and unavailable content.
- [ ] Candidate previews: standalone Mermaid, notebooks, SQLite, 3D and office
  formats, each through a bounded adapter.
- [ ] Data files: CSV/TSV, JSON and Parquet models, paging/schema/decoding and
  an explicit read/edit policy; no default whole-file loads for large data.

### Agents, attention and recovery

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
