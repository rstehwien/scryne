# Scryne to-do

Unchecked items are unfinished work or decisions, not approved implementation
specs. Candidate items are optional. [Handoff](docs/handoff.md) describes current
runtime coverage; [desktop design](docs/design.md), [architecture](docs/daemon-architecture.md)
[protocol](docs/scryned-protocol.md) and [client editing](docs/client-editing.md) describe the target. Numbered specs and Git
retain completed work and research history.

Current cycle: [013 scryned](specs/013-scryned-plan.md). Phases 01–13 are
complete; Phase 14 awaits the developer's platform runs and Phase 15 has not
started. The [014 TUI prototype](specs/014-tui-prototype-plan.md) has Phases 01–07,
09 and 10 complete; its Phase 08 observations move to the daily-use spec's hand
testing. 014 may overlap 013 acceptance (see the TUI prototype workstream below).
[015 file operations](specs/015-file-operations-spec.md) has a plan awaiting approval. Spec 011's
owner checks remain open; specs 009/010 still have owner and macOS checks.

## Projects and getting to work

- [ ] Decide whether a one-folder agent starts in a selected subfolder; current
  behavior uses the folder root. Keep an explicit directory choice.
- [ ] Check the shortest path for an existing checkout, non-Git directory,
  single file, session-only project and multiple repositories. Avoid mandatory
  issue/branch/worktree/agent setup and eager indexing; respect profile policy.
- [ ] Complete Close/Open recent project, moving sessions, New session here,
  discoverability of sessions without tabs and remaining tab navigation. Keep
  Inbox attention global across project focus and never lose hidden running work.
- [ ] Reconcile every session's project membership and nonempty project creation
  with files and session-only projects; spec 003 and the desktop design are the
  product contract. Shared folders need shared daemon listings/watches.
- [ ] Decide same-installation second-launch window handoff as client UX. It
  must not prevent simultaneous clients or redefine a workspace as a window.

## Editing, navigation and Git review

- [ ] Fix wide side-by-side diffs and complete real-work acceptance in
  [005](specs/005-diff-plan.md); both columns must be useful at normal widths.
- [ ] Add daemon project-scoped find-in-files with ignore rules, bounded work,
  cancellation and file/line results; evaluate ripgrep components at implementation.
- [ ] Extend Quick open and the panel picker to unopened files and
  project/session navigation, including hidden and pinned views.
- [ ] Wire terminal/preview file links to the existing file panel and Projects
  reveal. Preserve workspace identity and file/line targets; URLs use explicit
  external navigation. `Workspace::reveal_path` has no terminal trigger yet.
- [ ] Add terminal scrollback search.
- [ ] Decide Clear Terminal in alternate-screen programs; current implementation
  clears their screen and cannot expose shell scrollback behind it.
- [ ] Complete review marks, stage/unstage/revert, commit and Markdown
  Preview comments as ordinary source text. Preserve developer delivery gates.
- [ ] Decide a context rail for focused-session cwd, branch, worktree and changes.
- [ ] Candidate: audit find/replace, go-to-line, undo/redo, save/reload and
  external changes on real files before expanding the editor. LSP, debugging,
  authoritative autosave and a rendered editor require separate decisions.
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
- [ ] Candidate: baseline Source editing keys and mouse: Ctrl+S, Ctrl+Z,
  double-click selects a word, triple-click a line (micro).

## File viewers, browser and media

Native GPUI text/data/image surfaces and the optional native webview remain the
current desktop split. [009](specs/009-previews-plan.md) owns existing checks;
012's broker/isolation/cache requirements still need implementation.

| Surface | Remaining coverage |
| --- | --- |
| Native text/data | CSV/TSV, JSON and Parquet models, paging/schema/decoding and an explicit read/edit policy; no default whole-file loads for large data |
| Images/SVG | Preserve existing native coverage; validate complex SVG before choosing a browser adapter |
| Browser HTML/media | Mac probes, codecs, WebGL/pointer interaction, overlay/focus/resize/hide/show/project-switch behavior |
| PDF/office/other formats | Validate a bounded adapter per needed format; standalone Mermaid, notebooks, SQLite and 3D are candidates |
| Unsupported files | Verify a real default-app launch, macOS opener and remote-file export/open behavior; remote paths are not client paths |

- [ ] Complete native webview checks against the pinned GPUI integration on
  macOS; Linux X11/XWayland evidence does not prove native Wayland support.
- [ ] Complete owner media/interaction and terminal scrollbar checks. macOS
  MKV/FLV/OGV exclusions remain accepted; expose unsupported codecs visibly.
- [ ] Verify workspace assets/local web apps and three.js pointer interaction;
  define daemon-backed ranged broker reads and explicit development-server routes.
- [ ] Track Linux page-teardown resource leakage; current code parks/reuses a
  page. Hidden media stays paused; validate lifecycle/process/descriptor bounds.
- [ ] Reinstall the stable preview-enabled bundle when convenient; installation
  is an owner action and must account for active work.
- [ ] Later: HTML Source/Preview in one file panel if native overlay/layout
  constraints can be met.
- [ ] Later: browser tabs in the right-dock panel with project focus, per-tab
  serving, retained navigation and a bounded parked-page pool. Decide side-by-side
  comparison and background-audio policy explicitly.
- [ ] Candidate: explicit design inspection mode (selector/styles/HTML/URL),
  screenshots and agent context access. Define any narrow message bridge in a
  separate spec; current preview content has no command authority.
- [ ] Define derived asset context (schema, extracted text, media metadata/time
  ranges) separately from rendering; label extraction and unavailable content.

## Panels, layout and platform reliability

- [ ] Keep files out of the Projects group's fallback when no center group
  exists; create a center group instead.
- [ ] Allow moving the last tab out of a dock through Move to area or an
  upstream drag change; collapse the empty dock.
- [ ] Add configurable default area per panel kind and make Reset layout use it.
- [ ] Mac: verify Cmd+B follows Projects after moving it right, and Shift+drag
  selection bypasses a terminal application's mouse capture.
- [ ] Investigate intermittent horizontal rendering artifacts on the owner's
  Ubuntu/GNOME AMD machine. Record installed build, display mode/scaling and
  typing/streaming conditions. Current builds force X11/XWayland, so comparing
  native Wayland needs a build that supports it. No workaround is established.

## CLI sessions, attention and recovery

- [ ] Pass the selected target cwd through devbox; check launcher's actual
  interface and fail visibly instead of requiring manual `/cd` every session.
- [ ] Verify terminal tooltips use live cwd rather than launch cwd; container
  path mapping/reporting is separate.
- [ ] Probe subagents/background tasks so Done does not imply all work stopped.
- [ ] Check each agent's launch/resume interface on the Mac, conversation-ID
  support for `agy`, and OSC status through devbox. Profiles remain user data.
- [ ] Complete desktop/dock notifications, shell integration, explicit hook
  installation and ingest adapters. Preserve source attribution, status versus
  unread, `monitor`/watch `until`, and privacy of authentication prompts.
- [ ] Candidate: hooks rediscover the current protected endpoint on each call;
  no alternate privileged RPC semantics or implicit execution through output.
- [ ] Candidate: browse recent conversations through each tool's supported
  interface; distinguish live attach, restart and conversation resume. Fresh
  scans a machine for Claude and Codex transcripts and tmux panes and offers
  to resume one; see the [comparison](docs/comparison.md#fresh-and-micro-2026-12-05).
- [ ] Candidate: an Explain state command saying why a session shows as
  working or waiting, and whether that came from the agent's hooks or was
  guessed from output (Fresh).
- [ ] Candidate: Jump to attention (next session needing input) and Jump back
  to where the user was (Fresh).
- [ ] Candidate: bounded last-message context in Inbox rows; hibernate only
  finished hidden tools if measurements justify it, never merely hidden work.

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
- [ ] Evaluate current component/reference implementations before building new
  GPUI infrastructure; verify licensing and API compatibility before reuse.
- [ ] Decide remaining interaction options at their own spec review: Inbox
  quick-launch actions, worktree listing/naming, manual index refresh, commit
  range review and styled source. Silence does not approve a recommendation.

## Persistent sessions and remote workspaces

A per-user rootless daemon owns one workspace in its host/container. Clients can
present several independent workspaces simultaneously. Linux, macOS and native
Windows have equal design standing; WSL is an additional Linux deployment.
Current 0.1 runtime support is narrower, as the handoff and gap register show.

### Toward daily use of scryned

- [ ] Finish 011 owner checks: R10 UI `kill -9` with Claude Code, Remote over
  actual SSH and Docker/devbox, Logout, arm64 execution and logind/systemd-run.
  Code fixes through Phase 09 are recorded; they do not complete these checks.
- [ ] Run daemon/client packaging and real session checks on macOS (Mac mini
  and work MacBook), including quit/reattach, PTY fidelity and socket behavior.
- [ ] Finish [013 Phase 15](specs/013-scryned-plan.md#phase-15---conformance-and-close-out):
  validate the daemon contract with an independent second-language client
  (TypeScript, from the protocol doc only) before major UI migration. 013 is
  the bounded implementation spec from 012; `scry` already exercises the contract.
- [ ] Accept the 013 runtime on every platform (Phase 14). WSS/JSON-RPC, token
  commands and lifecycle, bounded operations/sync/streams, terminal
  control/recovery and the local, SSH, private WSS and Podman routes are
  implemented; Docker Engine is a recorded gap (`--docker` is tested through
  `podman-docker`). Mac M10–M13, Ubuntu U1–U3 and Windows runs remain.
- [ ] Windows: run the W01–W22 manual test in
  [platform testing](docs/platform-testing.md). 013 implemented the native
  daemon, client and `scry` adapters (ConPTY, job objects, DACL-protected
  storage, OS credential store, detached launch). Packaging is still open.
  WSL does not satisfy this requirement.
- [ ] Validate Podman/work-container binary installation, chosen daemon user,
  independent supervisor lifetime and durable-state mounts; stopping the
  container ends its processes.
- [ ] Validate optional service startup and sign-out persistence per deployment;
  manual/on-demand startup remains supported. Optional WSL/WSLg tests must report
  actual distro/process lifetime and rendering, not infer Windows support.
- [ ] Carry forward every 011 debt item using the
  [012 gap register](specs/012-scryned-design-final-review.md#implementation-differences-and-inherited-debt).
  T1–T15 and I13 remain open/deferred; former “spec 012” code owners now mean
  the subsequent daemon implementation cycle, not this documentation cycle.

### Remote workspace services and clients

- [ ] Move authoritative project/session metadata, listings, watches, Git,
  search and file services into the daemon; separate `scryned` settings/state
  from client `scryne` layout/cache/recovery and migrate existing state safely.
- [ ] Present multiple workspaces with stable identities, host labels and stale
  disconnected views. Never assume a daemon path is locally accessible.
- [ ] Implement conditional file saves, local draft/base checkpoints, explicit
  merge/deletion restoration, preview/edit modes and bounded caches from 012.
- [ ] Implement scoped preview resolution/broker reads, navigation, HTML
  isolation and Mermaid limits. Development servers need explicit routes, not
  assumptions about client localhost or an unspecified protocol tunnel method.
- [ ] Later: container lifecycle/devcontainer setup after reliable connections
  to existing environments. Route helpers must not own durable sessions.
- [ ] Production `scry` TUI spec (after the 014 mockup): the full-screen TUI on
  the shared core: several daemons at once, terminal panes, built-in editor,
  previews, host-terminal images, Mermaid in Markdown and scratch files. The
  design is [docs/tui-design.md](docs/tui-design.md) (consolidates
  [013 questions 01](specs/013-scryned-questions-01.md) and
  [02](specs/013-scryned-questions-02.md)). Candidate crates:
  [ratatui-code-editor](https://github.com/vipmax/ratatui-code-editor) and
  [awesome-ratatui](https://github.com/ratatui/awesome-ratatui);
  `ratatui-markdown` is set aside for its SySL license (see the design doc).
- [ ] The interaction standard is decided in [docs/tui-design.md](docs/tui-design.md#interaction-principles):
  one command registry behind the palette, Ctrl+K menus, mouse menus and a few
  direct shortcuts. Still open: during the 014 review, check what the GPUI app
  lacks (common editor commands, menus) and compare the owner's `~/src/emacs`
  setup (expanded vanilla Emacs, lighter than Doom, no evil mode).
- [ ] Candidate: additional desktop/browser/phone UIs. Reuse shared recovery
  policy where practical and prove wire independence with another language;
  selecting a UI framework/bridge is separate from 012.
  A phone is a light client: see when an agent is done, read some files and
  terminals, send the next prompt (possibly by voice), make small Markdown
  edits. It is not a visual file editor.
- [ ] Watch OSC 26, the proposed terminal agent protocol
  (<https://otty.sh/learn/osc-26-terminal-agent-protocol/>). It is
  informational today; map it to attention if it stabilizes.
- [x] When 013 lands, delete the "Removed behavior" and other comparisons with
  the GPUI app from `docs/` and `docs/scryned-design.html`; Git keeps them
  (013 Phase 15).

## Dependency maintenance

- [ ] Recurring: check GPUI Kit/webview and related pins before integration
  upgrades and at the owner's weekly review. Compare actual current releases,
  fixes, API compatibility and license notices; validate before changing pins.
- [ ] Verify third-party notices and target-specific dependency licensing before
  release. Keep app crates compatible with GPL-3.0-or-later; adapted code keeps
  its notice and names its source commit. Dependency warnings are not new runtime acceptance evidence.

## Validation and documentation still open

- [ ] Run outstanding Mac checks from the relevant spec plans and
  `app/scripts/mac-check.sh`; record platform failures with ownership.
- [ ] Formally review specs 007 and 008 if requested; implementation/manual
  evidence does not imply that formal review happened.
- [ ] Preserve 009/010 owner checks and the declared UI trial failures in
  [handoff](docs/handoff.md#acceptance-still-open). Documentation cannot pass them.
- [ ] Review 012 Phase 03 and the target acceptance matrix. Record implementation
  evidence in the later cycle; no real-machine 0.2 scenario has run here.

The developer owns commits, pushes and acceptance. A check on one platform does
not establish another platform's behavior. Product intent and completed
implementation must remain distinguishable in documentation.

## TUI prototype workstream

- [ ] Close [014](specs/014-tui-prototype-plan.md): Phases 01–07 (sandbox,
  navigator, layouts, terminals, documents, editing, browse/find/New file),
  09 (the chosen findings and the handoff) and 10 (the
  [final review](specs/014-tui-prototype-final-review.md) fixes) are complete.
  Phase 08's open observations move to the daily-use spec's hand testing. The
  owner closes 014 after the final review.
- [ ] [015 file operations](specs/015-file-operations-spec.md) ([plan](specs/015-file-operations-plan.md), awaiting approval): `scryned`
  `file.mkdir`, `file.rename` (rename and move), `file.copy` and `file.delete`
  to Trash; `scry mkdir`, `mv`, `cp` and `rm`; the same commands in `scry tui`;
  copy and move between workspaces driven by `scry`; and local draft recovery
  (Editing draft checkpoints restored after a crash or quit) in `scry tui`.
- [ ] Next spec: daily use of `scry tui`, so the developer can work in it
  every day. Scope, from [questions 03](specs/014-tui-prototype-questions-03.md)
  question 2 and the decisions in [tui-design](docs/tui-design.md#decisions):
  visual design (roles, themes, tabs, dividers, drop zones, scrollbars,
  hover, icons); the accordion navigator with Agents, Shells and one Files
  tree with Git status and filters; workspace, project and project-folder
  management; naming, ending and removing agents and shells; New file as
  scratch until saved; previews; shorter context menus and tab overflow;
  the terminal and image checks at startup and `--empty` start; plus
  arrangements, attention, Markdown preview, focus and follow modes, and
  editing with highlighting. Git stays status, the Changed filter and a
  shell. 014 itself takes no new features. Also from the 014 Phase 09
  review: right-click on a document, agent, shell or a panel's empty area
  offers New file, New agent and New shell (today only file and folder
  rows do, and agents, shells and empty areas offer none); with no
  profiles of a kind, New agent or New shell explains how to add one
  rather than only being disabled; and a panel area can be closed per
  project to give its space to the others, coming back when something
  routes to it (Fresh and the GPUI client do this), beside the maximize
  candidate. An early phase splits the TUI's `App` by concern (connection
  updates, input dispatch, mouse, focus and layout) and narrows its `pub`
  fields before new features land: `tui/app.rs` is about 2,100 lines and
  `App` has 39 fields across 9 modules ([014 final review](specs/014-tui-prototype-final-review.md)
  T1). The same phase passes `NO_COLOR` into `App::new` with the other
  settings instead of reading the environment there (C7), and replaces the
  per-file `World` harnesses in `app/crates/scry/tests/` (`cli.rs`,
  `routes.rs`, `started.rs`, `availability.rs`, `tui.rs`) with one shared
  `tests/common` harness (T2). Another early phase, before the visual work,
  adds review captures: `scry tui --snapshot` renders the screen with its
  colours and styles as SVG or HTML, not only text; named capture scripts
  beside the walkthrough add clicks, hovers, drags and waits for loaded
  content to today's keys; and one command regenerates every capture into a
  single review page, so visual changes are reviewed from pictures before
  hand testing. Terminal graphics (Kitty, Sixel, iTerm2 images) are not
  captured; images still need a real terminal. Its hand testing runs
  [014 Phase 08's observation list](specs/014-tui-prototype-plan.md#phase-08---developer-testing),
  none passed yet, dropping those the rework makes moot.
- [ ] Later spec: Markdown. Hybrid editing (as in edamame and
  markdown-reader) beside the existing block edits, which become commands on
  the block under the cursor; Mermaid drawn as text or as images on the
  theme's background.
- [ ] Later spec: code editing. Editor quality for small and large edits;
  completion and LSP later.
- [ ] Later spec: Git in the TUI beyond status, so fewer trips to a shell,
  including worktrees across every project folder (the `git.write-v1` item
  under Worktrees).
- [ ] Later spec: agent conversations. List a tool's past conversations,
  start an agent from one, and reopen the latest rather than the original.
  The GPUI client reopens an agent's original conversation even after it
  was switched.
- [ ] Later spec: split tabs (several views in one tab). Removed from 014 in
  Phase 09 until then; [tui-design](docs/tui-design.md#composite-tabs-and-responsive-layout)
  keeps the plan.
- [ ] Candidate: paste images (and drop files) into an agent that runs on the
  daemon's host. The agent CLI reads its own host's clipboard and paths, so
  the client must take the image from its local clipboard, upload it to the
  workspace, and paste the uploaded file's path into the terminal. Needs a
  daemon-managed uploads folder per workspace with retention, an upload
  purpose beside `file` in the protocol, and a Paste image command in the
  TUI and GPUI clients. Decide alongside the other daemon-managed locations:
  the worktree root, and whether scratch files stay client-local.
- [ ] Terminal key collisions, for the daily-use spec ([notes](docs/tui-design.md#terminal-emulator-collisions)).
  `scry tui` pushes kitty `DISAMBIGUATE_ESCAPE_CODES` and has a terminal
  history view. Left: push `REPORT_ALTERNATE_KEYS` too, so disambiguated
  Alt+Shift+punctuation reaches programs shifted; in terminals without the
  protocol Ctrl+Shift+Z still undoes (Ctrl+Y redoes); Ghostty and others keep
  Ctrl+Shift+P, Ctrl+Shift+F and Shift+PageUp/PageDown.
- [ ] Later spec: a Merge choice in Review that combines base, draft and server
  text like a standard three-way merge, as [client editing](docs/client-editing.md)
  designs it.
- [ ] Later spec: scratch documents (New scratch, kept with no path, Save as,
  scratch Trash) on 015's recovery store, as [docs/tui-design.md](docs/tui-design.md)
  and [client editing](docs/client-editing.md) describe.
- [ ] Protocol-next items the TUI waits on, each in
  [scryned-protocol-next](docs/scryned-protocol-next.md): detected launch profiles,
  the `git` program setting and resolution on the login `PATH`, and `host.open`
  for opening or showing files on a remote daemon's desktop.
- [ ] Finish 013 platform acceptance independently, including the remaining Windows
  observations; prototype work does not satisfy those checks.
- Ordering exception: 014 prototype work may overlap 013 acceptance. It does not
  supersede the 013 runtime/testing baseline. Current architecture/protocol docs
  include later target decisions; exact-version initialization and free-resize
  ownership still need a coordinated runtime cycle after prototype evaluation.
