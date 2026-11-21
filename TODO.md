# Scryne to-do

A concept-based backlog for a low-friction workspace: open a project, run the
existing CLI tools, edit and review files, and get to work. Scryne should replace
the owner's everyday IDE without requiring an agent workflow, repository setup,
or a task board before ordinary work can begin.

Unchecked items are unfinished work or explicit decisions to make, not approved
specs. New comparison ideas are marked **Candidate**. Completed work and dated
verification evidence are at the end. The [design](docs/design.md) remains the
phase plan; write each spec against the code when its turn comes. The
[Orca gap analysis](docs/comparison.md#current-gap-analysis-low-friction-ide-replacement)
explains the priorities below. Reorganized and research checked 2026-11-08.

Current cycle: [011-scryned](specs/011-scryned-spec.md), the workspace daemon,
its protocol, `scry`, and the UI running every session on the local daemon.
Phases 01–05 of its [plan](specs/011-scryned-plan.md) are built on Ubuntu; the
[final review](specs/011-scryned-final-review.md) fixes are Phases 06–09,
then the owner checks. Spec 009's and 010's macOS and owner checks are still
pending. The ordered next steps are under
[Toward daily use of scryned](#toward-daily-use-of-scryned). Daily use still
selects the remaining work; the spec review process remains in place.

## Projects and getting to work

- [x] **Focus a newly created project.** When focus mode is on, creating a
  project makes it current and shows its tabs immediately. Spec 009 Phase 06
  (Ubuntu; Mac pending).
- [x] **Skip an unnecessary directory prompt.** When starting an agent in a
  project with exactly one folder, use that folder automatically. Keep a way
  to choose another directory; ask when the target is ambiguous. Spec 009
  Phase 06 (Ubuntu; Mac pending).
- [ ] **Decide: should a one-folder agent start in a selected subfolder?**
  Today it starts at the folder's root even with a subfolder row selected
  in Projects (spec 009 Phase 06). Owner decision.
- [ ] **Check the shortest path to useful work.** Try an existing checkout,
  non-Git folder, single file, session-only project, and multi-repository
  project. Count required choices before the first edit or command; remove
  redundant naming, folder selection and setup. Opening existing work must
  not require creating a branch/worktree, linking an issue, configuring an
  agent, or indexing every repository. Respect explicit launch-profile policy.
- [ ] **Finish the remaining project/tab workflow** from Phase 1b, then
  1c, 1d, 2, 2b and 1e as daily use warrants. Keep the Inbox visible across
  project focus; clicking an Inbox row makes its project current (spec 008
  R4.3/R4.6). Projects lite and focus mode are already built.
- [ ] **Question 17: project folders and one Scryne.** Reconcile project-owned
  folders from Phase 1b, XDG/Application Support state, and a second launch
  handing its paths to the running UI and exiting (Phase 1c), with the daemon
  direction below.
- [ ] **Finish documenting answers 11 and 12.** Verify spec 006/design contain
  the accepted tunnel-monitoring answer (`monitor`, exits, watch-rule `until`,
  real pre-Okta and signed-in lines). Verify spec 003/design/requirements agree
  that every session belongs to a project and a project has a folder, file or
  session; remove any remaining contradictory “ungrouped sessions” wording.

## Editing, navigation and Git review

- [ ] **Fix wide side-by-side diffs** (spec 005). GPUI Kit halves the wider
  of the longest line and the panel; make both columns useful at normal panel
  widths. Use diff-in-context on real work before closing the remaining
  acceptance item in [spec 005's plan](specs/005-diff-plan.md).
- [ ] **Find in files.** Add project-scoped text search with file/line results,
  ignore rules, cancellation and bounded work across large source trees.
  Investigate ripgrep's `grep-searcher`, `grep-regex` and `ignore` crates.
- [ ] **Quick open files and jump to existing work.** Extend the existing
  panel/command picker to unopened files and project/session navigation
  (Phase 3f and the requirements' panel picker). Keep hidden/pinned tabs
  reachable without manually rearranging the layout.
- [ ] **Clickable terminal and preview links** (Phase 3a). Route file/line
  links to the existing file panel and reveal the item in Projects; route
  URLs to the selected browser. `Workspace::reveal_path` exists, but R2.9
  has no terminal trigger and Markdown links currently open without revealing.
- [ ] **Terminal scrollback search** (Phase 3j). Make logs and CLI output
  searchable without leaving Scryne.
- [x] **Draggable terminal/agent scrollbars.** Grab the thumb to inspect older
  output, including while output continues; return to the bottom to follow it.
  Spec 009 Phase 06 (Ubuntu; how it feels is the owner's check).
- [x] **Clear Terminal.** Add a terminal hamburger-menu action that clears the
  visible screen and scrollback while leaving the server/agent running, so the
  next event can be inspected in a clean view. Spec 009 Phase 06 (Ubuntu).
- [ ] **Decide: Clear Terminal under a full-screen program.** In htop, vim
  or another alternate-screen program it clears only that program's screen;
  `alacritty_terminal` exposes no shell scrollback behind it. Accept, or
  find another way. Owner decision.
- [ ] **Complete the planned Git review flow** (Phases 2/2b): review state,
  stage/unstage/revert, commit, and Markdown Preview comments saved as ordinary
  text. Preserve the owner's commit/merge/push/PR gates.
- [ ] **Candidate: send context to a chosen agent.** Start with copy/send of
  a file path, selection or file/line reference and drag/drop files or images
  into supported CLI prompts. Preserve each CLI's quoting and attachment rules.
- [ ] **Candidate: batch diff review notes.** Collect file/line comments and
  send them to a selected agent on the owner's action; retain notes for
  re-review. Avoid requiring a new chat UI or Scryne-specific agent harness.
- [ ] **Decide the context rail** (design section 6, Phase 2b proposal): show
  the focused session's cwd, branch, worktree and repository changes, or use
  less UI. Consider a branch on session rows now that cwd tracking exists.
- [ ] **Candidate: audit the minimal editor's daily essentials.** Check
  find/replace, go-to-line, undo/redo, save/reload and external-change handling
  on real files; record actual gaps before adding features. Language servers,
  debugging, autosave and a rich rendered editor are not implied by “replace
  my IDE”; decide them only when the owner's workflow needs them.

## File viewers, browser and media

Use a hybrid architecture: native GPUI for text/data and existing image views,
and `gpui-webview` for browser content, complex previews and local media
(its HTML `<video>`/`<audio>`; decided 2026-11-09, see
[the decision](specs/009-previews-questions-01.md)). Spec 009 covers the first web/media delivery
and external opening; broader formats remain below. Engine choice is not
evidence that every format or platform already works.

| Content | Intended surface | Scope and checks |
| --- | --- | --- |
| Source, scripts, Markdown | Native GPUI editor and existing Markdown Preview | Keep text buffers and file identity shared; LSP is a separate decision |
| CSV/TSV, JSON, Parquet | Native GPUI data views backed by separate data models | Text source remains available where meaningful; tables/trees, schemas, paging and decoding need implementation |
| Existing raster images and simple SVG | Existing native image panel | Preserve working coverage; use the webview for SVG needing browser behavior |
| Web pages, HTML, documentation, web prototypes | Dedicated `gpui-webview` panel | General browsing, local servers, Storybook/component previews, Cybergyre's three.js pallet viewer |
| PDF, complex SVG/diagrams, rich document previews | Webview candidate | Validate each engine; PDF may require a bundled renderer such as PDF.js; other document formats need explicit adapters |
| Video/audio, initially MP4, MKV and WAV | The engine's `<video>`/`<audio>` in the browser panel | macOS does not play MKV, FLV or OGV (accepted); verify codecs and packaging on both primary platforms |
| Unsupported assets, including Blender files | Open in default/external application | Useful fallback without forcing binary data into the text editor |

- [ ] **Prototype `gpui-webview` against the pinned GPUI stack.** Built
  and checked on Ubuntu (spec 009; X11/XWayland chosen); the Mac check
  remains. Scryne uses
  GPUI Kit 0.8.1 / `gpui-pre` 0.3.10; match packages and features before
  considering a backend/version change. The [versioned WebView guide][webview]
  documents native child-view overlay/clipping limits and Linux support through
  X11/XWayland, not native Wayland. That display choice affects the whole app.
  Test Ubuntu and macOS; decide whether the Linux tradeoff is acceptable and
  retain an external-browser fallback.
- [ ] **Give webviews an isolated utility panel first.** Ubuntu probes pass
  (spec 009); the Mac and the owner's hands-on checks remain. Spec 009 places one
  reusable Browser Preview panel in the right dock, outside editor tab groups.
  Check resize, clipping, menus/dialogs above it, keyboard focus and shortcuts,
  hide/show, project changes and closing. Dedicated placement reduces exposure
  to native-view problems but does not prove them solved. Spec 009's accepted
  placement is an exception to the older “all panels can split/tab” direction.
- [ ] **Later: HTML Source/Preview in the same file panel.** The owner wants
  the Markdown-style mode switch eventually. Spec 009 uses an associated
  center source and right-dock browser; revisit same-panel rendering when
  native-webview layout and overlay behavior support it reliably.
- [ ] **Later: browser tabs in the right-dock Browser Preview.** The owner
  prefers tabs in the one panel to separate windows (disliked, not ruled out),
  and focus mode must keep them focused (2026-11-09). Each tab belongs to its
  project; focus mode shows only the current project's tabs and restores them
  on return without reloading. Hidden tabs keep their page, pause media and
  need a memory limit. Spec 009's code assumes one browser (one active page in
  `native.rs`, one parked page on Linux, a loopback server serving only what
  that browser shows): move to one page per tab, per-tab serving, and a small
  pool of parked pages because teardown still leaks on Linux. Decide: tabs
  allow no side-by-side comparison, and R4.5 pauses audio in a background tab
  (an exception would allow background listening). See
  [daemon architecture](docs/daemon-architecture.md#more-than-one-browser-or-media-view).
- [ ] **Later: design mode.** An explicit toggle injects a picker; a click
  copies the element's outer HTML, computed styles, selector and URL, or pastes
  them into a chosen agent terminal. A narrow exception to spec 009 R3.5's
  no-bridge rule: only while toggled on, one checked message type. Screenshots
  wait on checking engine support. See
  [daemon architecture](docs/daemon-architecture.md#design-mode).
- [ ] **Load workspace assets and local web apps.** Built (loopback server,
  spec 009 Phases 04 and 08); the three.js page renders on Ubuntu. Pointer
  interaction and the Mac remain. HTML, relative assets and diagrams come
  from a scoped loopback server; support existing dev-server URLs. Define reload, navigation, zoom, new-window behavior,
  file-access boundaries and separation from privileged application IPC.
  Test WebGL with the actual three.js prototype.
- [x] **Prototype `gpui-video-player`.** Built against Kit 0.8.1 through a
  vendored `gpui-pre` repin (spec 009 Phase 01): it decoded MP4/MKV but has no
  controls, cannot open audio-only files, and panics (debug) or draws skewed
  (release) on padded frame rows. Dropped for browser media (2026-11-09).
- [x] **Media inside local HTML pages.** Saved pages and their assets now
  come from the loopback server, so a page's own `<video>` and `<audio>`
  play and seek on Ubuntu (spec 009 Phase 08, `media-probe`). Mac pending.
- [x] **Release WebKit render buffers on close.** On Linux the closed page is
  parked (hidden, web process ended) and reused, so 20 close/reopen cycles
  leave Scryne's descriptors and WebKit processes flat (spec 009 Phase 08).
  Tearing a page down still leaks the buffers (Wry destroys its X11 window
  before the GTK window on it); an upstream fix would allow releasing it.
  The one shared `WebKitNetworkProcess` stays for the session.
- [x] **Define one file routing/capability contract.** `panels/route.rs`
  (spec 009 Phase 02). Use extension/MIME and
  supported capabilities to select editor, viewer and Git diff when appropriate.
  Reuse an already-open document; keep source and rendered surfaces associated
  even if the webview must live elsewhere. Do not offer meaningless binary text
  diffs or fail unsupported files with only “not UTF-8 text”.
- [ ] **Open externally from the tree and file panel.** Built with a fake
  launcher (spec 009 Phase 02); one real launch by the owner, the Mac's
  `open`, and remote files (with `scryned`) remain. Offer a right-click
  “Open in default app” action, including unsupported `.blend` files; use the
  platform opener (`open` on macOS, `xdg-open` on Linux) with an argument-safe
  path. Explain missing associations. Define remote-file handling with `scryned`
  rather than assuming remote paths exist on the UI machine.
- [ ] **Build structured-data views incrementally.** Start with needed CSV/TSV
  and JSON views; add Parquet only with a decoder/schema model and bounded reads.
  Keep raw text and tabular representations consistent; decide read-only preview
  versus editing explicitly. Do not make whole-file loads the large-data default.
- [ ] **Define the agent-facing asset contract separately from rendering.**
  Provide file/workspace identity and version plus text, schema, extracted PDF
  text or media metadata/time ranges when available. Label derived extracts and
  missing extraction; never require a binary asset to masquerade as editable
  text. Existing agents can read files using their own tools.
- [ ] **Decide how CLI agents access browser context.** Explore a small explicit
  CLI/MCP interface for the active URL, selection, screenshot or DOM context;
  distinguish human previews from browser automation. Do not assume embedding
  a webview gives agents a control API. Start with copy/send context if enough.
- [ ] **Check viewer lifecycle and coverage.** Ubuntu: engines start on
  first use, hidden media pause, closing releases pages (the two leaked
  descriptors above aside); the Mac remains. Create heavy engines on demand;
  define hidden-panel playback and release on close. Record tested formats,
  platform/codec failures and fallbacks. Later candidates: standalone Mermaid,
  notebook previews, SQLite, rich office documents and 3D assets, only as needed.
- [x] **Update the browser design decision after the prototype.**
  [“Embedded browser: a right-dock preview”](docs/decisions.md#embedded-browser-a-right-dock-preview-2026-11-09),
  the requirements' scope and the design's right dock now match spec 009;
  CEF and CDP remain the alternatives.
- [ ] **Reinstall the stable copy to get previews.** The bundle and install
  scripts build with `previews` since spec 009 Phase 07; an installed copy
  from before has no web engine. Run `scripts/linux-install.sh` (and
  `mac-install.sh`) when no long session is running. Owner action.

[webview]: https://gpui-kit.com/versions/v0.8.1/docs/webview/

## Panels, layout and platform reliability

- [ ] **Keep files out of the Explorer's group.** With no terminal/file center
  group, `center_target_group`/`place()` can fall back to the Explorer's group.
  Create a new center group instead (first reported on the Mac).
- [ ] **Move the last tab out of a dock.** GPUI Base's `TabGroup::draggable`
  forbids dragging the last panel, although `DockArea::move_panel` permits it.
  Add Move to Center/Left/Right/Bottom in the tab menu and palette, collapsing
  the empty dock, or resolve the drag restriction upstream.
- [ ] **Default area per panel kind.** Extend profiles' `area` setting to
  files, Projects and Inbox; make Reset layout follow it. Areas are center,
  left, right and bottom (Utilities).
- [ ] **Mac: Cmd+B after moving Explorer right.** Establish whether it was in
  the right dock or a center split, then verify the expected toggle.
- [ ] **Mac: Shift+drag past Claude's mouse capture.** Confirm selection/copy
  works; treat failure as a bug.
- [x] **Explain an X11 authorization failure at startup.** Scryne now
  connects to X11 before GPUI starts; a refused connection names `DISPLAY`
  and `XAUTHORITY` and exits 2 (spec 009 Phase 08).
- [ ] **Intermittent display artifacts on Linux; compare Wayland and
  XWayland** (owner, 2026-11-08; testing deferred). The installed Scryne
  regularly shows brief horizontal rendering artifacts, including while the
  owner was typing today; agent streaming is not required. This machine is
  Ubuntu 26.04.1, GNOME 50.1 on Wayland, AMD Strix Halo graphics (`amdgpu`),
  with Mesa Vulkan drivers 26.0.8. Zed's
  [horizontal-artifact report #63358](https://github.com/zed-industries/zed/issues/63358)
  is a possible upstream match, not a confirmed diagnosis. The current
  Scryne source already uses WGPU through GPUI Kit; the older
  [Blade-to-WGPU transition advice #47650](https://github.com/zed-industries/zed/issues/47650)
  does not establish a fix for this symptom. The suggested
  `WLR_RENDER_NO_EXPLICIT_SYNC=1` is a wlroots setting and does not apply to
  GNOME/Mutter; terminal font alignment fixes concern a different symptom.
  When convenient to end active sessions and quit Scryne, compare the same
  installed executable normally and with `env -u WAYLAND_DISPLAY scryne`
  (use its full installed path if it is not on PATH). No development build
  is needed for this comparison. Fully quit between runs so the environment
  applies to a fresh process. Repeat typing and streaming workloads; record
  the installed build/version, display refresh rate/scaling, and whether
  artifacts occur in each mode. If XWayland avoids them, investigate the
  native Wayland rendering/presentation path; this alone does not identify
  the faulty component. No workaround or configuration change applied yet.
  From spec 009, Scryne always connects through X11 (XWayland here), so a
  build from then on cannot be run natively on Wayland for this comparison;
  record whether the artifacts persist under XWayland.

## CLI sessions, attention and recovery

- [ ] **Pass the selected cwd into devbox.** `devbox claude` starts in its
  default container directory, forcing `/cd` every work session. Check its
  flags/environment/path mapping and fix the launch profile early. A later
  container agent should solve this generally, but this daily problem need
  not wait for the remote architecture.
- [ ] **Show live cwd in terminal tooltips.** Verify the tooltip uses spec
  006's OSC 7/3008 tracking rather than the launch directory; container cwd
  remains a separate mapping/reporting problem.
- [ ] **Probe sub-agents and background tasks.** Check whether Claude Code's
  OSC 7501 reports working/idle/done while background work continues and whether
  Done appears too early. Phase 3 hooks can keep working while
  `background_tasks` is nonempty; the current 7501 path has no such signal.
- [ ] **Finish Phase 0's external probes.** Check each agent's `--help` on
  the Mac, whether `agy` accepts a conversation ID at launch, and whether OSC
  7501 passes through devbox (design section 13).
- [ ] **Finish planned attention features** (remaining 1b/1e and Phase 3b):
  Inbox integration, desktop/dock notifications, hooks and the ingest CLI.
  Preserve the attention-only Inbox and distinction between status and unread.
- [ ] **Candidate: hook endpoint discovery after restart.** Hooks re-read a
  known endpoint file on each call so surviving sessions reach the current
  socket (Phase 3b and daemon design).
- [ ] **Candidate: recent agent sessions per project.** Browse and resume past
  conversations through the agent's own supported history/resume interfaces.
  Distinguish restarting a process from restoring a conversation or reconnecting
  to a live PTY; Resume/Restart banners for restored, nonrunning agents already
  exist. Check ordinary process exits before treating restart UX as complete.
- [ ] **Candidate: restore useful terminal scrollback.** Pair bounded output
  recovery with daemon reconnect rather than promising full TUI restoration.
- [ ] **Candidate: short last-message previews in Inbox rows.** Show only
  trustworthy available context, without turning the Inbox into a chat history.
- [ ] **Candidate: hibernate finished hidden agents only if measurements justify
  it.** For 10–30 agents, measure memory first; never stop working sessions
  merely because their panels are hidden.

## Worktrees, autonomy and optional workflow

- [ ] **Question 16: worktrees by default.** Decide with autonomy levels:
  agent profiles may default to a new branch/worktree, research profiles may use
  `"worktree": false`, and non-Git folders/two agents sharing a checkout need
  appropriate guidance. Offer `git init` where useful without making it a gate
  for ordinary file, shell or research work. Multi-repository worktrees need
  the Kepler research below.
- [ ] **Define autonomy independently of isolation.** Decide what a profile
  or project allows an agent to commit, merge and push and where Scryne shows
  or guards a human gate. Home: whole-spec implementation and branch commits,
  perhaps pushes later. Work: possible agent commits with human control of the
  squash merge, push and hand-made PR to the default branch. Worktrees are not
  a security sandbox.
- [ ] **Candidate: make a new worktree usable** (Phase 1d). Decide explicit
  shared/copied gitignored paths, optional setup commands, progress/errors and
  cleanup/archive behavior. Avoid mandatory setup recipes on the ordinary
  open-folder path.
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
- [ ] **Agentic software factories and agentic development security.** A
  Google search went off the rails; start fresh. What the terms mean and who
  uses them, how the security side works (sandboxing agent actions, policy
  that intercepts tool calls, reviewing code agents write), and what bears on
  Scryne's levels of isolation. Write the result under
  `prototypes/` or as a new section of `docs/comparison.md`, as the docs rule
  allows. Prompt: `Use the deep-research skill to research agentic software
  factories and agentic development security, and how they relate to Scryne
  (docs/comparison.md, docs/requirements.md "Host and sandbox coexistence")`.
- [ ] **Triage remaining ADE proposals.** Review the historical “Ideas to take
  to the plan” in [comparison](docs/comparison.md), avoiding duplicates already
  listed here. Keep account/usage tracking, theme import and richer Markdown
  navigation optional; consider “what's next per project” after the MVP, if
  useful, using the plan's unchecked items before inventing a task board.
- [ ] **Resolve design proposals P1–P14 by phase.** Record exceptions and
  clarify whether unmarked recommendations are accepted at their spec review.
- [ ] **Consult Arbor before building GPUI infrastructure from scratch.** Its
  terminal, diff and daemon are useful references; check current licensing and
  API compatibility before reuse (`gpui` and Scryne's `gpui-pre` differ).

## Persistent sessions and remote workspaces

The detailed [daemon architecture](docs/daemon-architecture.md) preserves the
discussion, ownership and sequence diagrams, local-cache/remote-save conflicts,
transport design, multi-file preview implications, Zed/Orca references and
licensing direction. It is a design proposal for the next architectural cycle,
not part of spec 009. The checklist here tracks the remaining decisions.

Consolidated direction from the owner's remote-work and `scryned` notes:
a rootless, separate daemon per machine/container owns projects, sessions,
monitoring and shared file/Git watches. A workspace is that machine's set of
projects. One UI can connect to several workspaces, including local. The UI
owns layout/presentation and editing. This is future design work, not built.

### Toward daily use of scryned

The goal: move the owner's work and personal projects onto Scryne. The UI runs
on macOS and Ubuntu; `scryned` runs on macOS, the Ubuntu desktop, Ubuntu in
Docker or Podman, and Ubuntu in WSL as a stretch. At home most work is on the
Ubuntu desktop, directly or from the Mac mini; at work the MacBook runs
natively and the agents are moving into Podman. Driving personal projects from
the work machine must not need remote desktop. Take these in order; write each
spec against the tree when its turn comes.

- [ ] **Finish spec 011.** Plan Phases 06 and 07 (the final-review fixes), then
  the owner checks: R10's `kill -9` with Claude Code, Remote (`ssh` to the
  Ubuntu desktop, `docker exec` to the devbox) and Logout.
- [ ] **scryned and the UI on macOS.** Run `scripts/mac-check.sh` on the Mac
  mini and the work MacBook, extended with the daemon: the bundle installs
  `scryned` and `scry`, the UI starts the daemon, sessions survive quitting
  the UI. Spec 011 final review T8 lists what has never run on macOS (PTY
  `poll` handling, socket paths).
- [ ] **scryned in Podman at work.** The static Linux binary in the work
  container, reached with `--podman NAME`; where the binary lives in the
  container (image, volume or copied in); the container's lifetime ends its
  sessions.
- [ ] **Remote sessions in the UI (next spec).** One UI holds several
  workspaces at once: local, `ssh:` the Ubuntu desktop, `podman:` the work
  container. Sessions first; remote files and Git follow (the items below).
  Takes spec 011's T1 (dead-connection detection: ping and handshake
  deadlines) and T2 (checkpoints over slow links). Every remote workspace is
  one command transport (one `ssh` or `podman exec` per machine, carrying all
  its sessions); nothing listens on the network. `ssh` must log in without
  prompting (keys and an agent; `ControlMaster` speeds reconnects), because
  the UI has no terminal and stdin carries the protocol.
- [ ] **Stretch: scryned in Ubuntu on WSL.** The Linux daemon inside WSL. First
  check that WSL keeps the distro, and so the daemon, running once no
  Windows-side `wsl.exe` is attached; add a `wsl:` route shorthand.

For co-workers on Windows, WSL and macOS, if they become interested. Not
scheduled:

- [ ] **The UI on Windows, on a WSL daemon.** Reach the daemon through the
  command transport (`wsl.exe … scryned connect --stdio`), so Windows needs no
  local socket. Replace `poll()` with a reader thread per connection, build
  the Unix-socket code only on Unix, start `wsl.exe` without a console window.
  The same build reaches `ssh.exe`, `docker.exe` and `podman.exe` targets
  (Docker and Podman Desktop run Linux containers in a WSL2 VM). A WSL
  workspace has Linux paths: until remote files exist, the UI can only reach
  them through the slow `\\wsl.localhost\<distro>\…` share. Spec 011 final
  review I13.
- [ ] **`scry` on every platform.** `crossterm` in place of the hand-written
  raw mode, so `scry attach` runs on Windows too.
- [ ] **A native Windows daemon.** `interprocess` local sockets (named pipes on
  Windows) with a same-user check through the pipe client's process token;
  ConPTY through `alacritty_terminal::tty`; a Job Object per session for
  `session.end`. First, a fidelity check like spec 011 Phase 01: do OSC 7501,
  3008 and 133 survive ConPTY, and if not, does a bundled newer
  `conpty.dll`/OpenConsole fix it. Sessions end at Windows sign-out. Other
  machines reach it through Windows' OpenSSH Server (`ssh winbox scryned.exe
  connect --stdio`). Local TCP
  was rejected (it cannot tell who is connecting), and AF_UNIX cannot cross
  the WSL2 boundary.
- [ ] **The UI inside WSL (WSLg).** The Linux build with a local daemon; a
  test pass, not code. GPUI may fall back to software rendering.
- [ ] **Spec 011 debt.** T3 (unknown enum values and `Request::minor` before
  protocol 1.0), T4 (launch blocks the UI thread), T5 (SIGTERM handling,
  thread exhaustion), T7 (file sizes). T10 (unbounded input channel) and
  T15 (a handler panic leaks the connection count) are proposed for the next
  daemon cycle, and T11–T14 for remote sessions in the UI; the developer
  chooses. See the [final review](specs/011-scryned-final-review.md).

### Remote workspace design

- [x] **Design `scryned` lifecycle before a spec.** Settled and built in spec
  011 (R7, R9): the first client starts the daemon, sessions outlive the UI,
  several UIs per daemon, stop commands that name the sessions they end.
- [x] **Design one protocol over byte streams.** Settled and built in spec 011
  (R2–R6): local socket, command transports (`ssh`, `docker`, `podman`),
  versioning, streaming, reconnect.
- [ ] **Separate UI state from machine state.** Move `Sessions` and shared
  directory listings/watches/Git status into the daemon. Replace the old use of
  “workspace” for the window (`Workspace`) and `workspace.json`. Reconcile
  single-instance question 17 and design section 3/open question 3 about quit.
- [ ] **Make remote projects feel local without confusing paths.** Show them
  beside local projects, mark their host and disambiguate equal paths; hide on
  disconnect and restore on reconnect. Support files, agents, sessions, diffs
  and Git status. Define local editable copies, synchronization/conflicts and
  how `scryned` supplies a local path for remote files; a remote/container path
  is never assumed to exist on the UI machine.
- [ ] **Serve previews of remote projects through `scryned`.** Keep the UI's
  loopback server; it answers each page request with a ranged file read from
  the owning daemon over the protocol's bulk channel, cached by revision. No
  HTTP server or port forward per daemon; the daemon still enforces the project
  root. Remote dev servers (WebSockets, hot reload) need a TCP tunnel carried
  by the protocol instead. See
  [daemon architecture](docs/daemon-architecture.md#serving-previews-from-a-daemon-2026-11-09).
- [ ] **Research remote references and container sequencing.** Compare Zed
  remote/dev containers, VS Code Remote-SSH, Orca SSH and Arbor's daemon.
  Zed's and Orca's code was read on 2026-11-09 ([notes](docs/daemon-architecture.md#remote-terminals-in-orca-and-zed-2026-11-09));
  VS Code Remote-SSH and Arbor remain.
  Connect to the existing devbox first; Docker/Podman workspace support and
  building/starting from `.devcontainer/devcontainer.json` come later. Zed's
  server upload and devcontainer CLI are reference approaches to verify.
- [ ] **Candidate: a full-screen terminal client, `scry tui`.** For people who
  prefer not to use the GUI, and for a plain SSH login, with projects, the
  Inbox and live sessions in panes. Leaning Ratatui on the same
  `scryne-client` crate as the GUI (spec 011 R1); Zig with libvaxis is the
  alternative, at the cost of a second client implementation. Each pane needs
  an emulator: the daemon's choice from spec 011 Phase 01 (`libghostty-vt`
  has Rust bindings), or a Ratatui widget such as `tui-term` (unchecked).
  After spec 011; `scry attach` covers single sessions until then.
- [ ] **Candidate: an Electron UI sharing the Rust client.** Two ways to reuse
  the spec 011 crates, both through a thin bridge crate in the Cargo workspace
  beside `scryne-client`, with no Electron or wasm code in the shared crates:
  - **Native Node addon (`napi-rs`) in the main process. Leaning this way.**
    Wraps `scryne-client` and `scryne-transport`, so Rust keeps the network:
    the local socket, `ssh`/`docker exec` command transports, reconnect and
    timers. The renderer gets session events and terminal bytes over IPC,
    replaying checkpoints into xterm.js. `napi-rs` generates the TypeScript
    `.d.ts`. Cost: a `.node` build per platform and architecture.
  - **WebAssembly (`wasm-pack`, `wasm-bindgen`) in the renderer.** Only the
    I/O-free `scryne-protocol` and `scryne-client` (spec 011 R1.4 checks they
    build for `wasm32-unknown-unknown`); Node or the browser does the I/O. The
    same package would serve a web or phone client.
  Not started; no Electron UI is planned until one is begun (spec 011
  questions 02, Q19).

The motivating setup is the Ubuntu desktop (most development), personal Mac
mini (itself and Ubuntu), work Mac (itself, Ubuntu, work EC2 and devbox), headless
work EC2 instances, and the work Mac's devbox container. Remote desktop currently
renders badly and sometimes repeats characters. Each machine/container owns its
paths; an agent inside devbox should start sessions in that container's directories.

## Dependency maintenance

- [ ] **Recurring: check GPUI Kit updates weekly and before dependency or
  viewer integration work.** Compare the pinned version with upstream releases;
  read fixes and breaking changes, especially Linux rendering, native webviews,
  editor/diff behavior and GPUI snapshot compatibility. Record the check date,
  available release and upgrade/defer decision here. Check related webview and
  media pins together; validate candidate upgrades before changing pins.
  Last checked 2026-11-09 (spec 009 Phase 01): Scryne pins Kit 0.8.1 /
  `gpui-pre` 0.3.10; Kit and `gpui-webview` 0.9.0 (`gpui-pre` 0.3.11) and
  0.9.1 (`gpui-pre` 0.3.12, released today) are available.
  Media no longer needs a separate player. Deferred: keep Kit 0.8.1 with
  `gpui-webview` 0.8.1 for spec 009, rather than mixing an engine bring-up with
  a framework upgrade. Revisit after spec 009. Keep this recurring item open.

## Validation and documentation still open

- [ ] **Next Mac pull: run `scripts/mac-check.sh`.** Specs 003–009 have only
  Ubuntu evidence so far; spec 009's final acceptance waits for it (its
  native preview checks run from the script). Record Mac failures as follow-ups rather than
  reopening completed specs.
- [ ] **Record spec 006's passed Phase 1a acceptance in the design.** Ubuntu's
  Agent status check passed; tick only what the evidence establishes.
- [ ] **Formally review specs 007 and 008.** Their implementation/manual checks
  are complete, but the previous TODO recorded no formal review.
- [ ] **Refresh stale handoff/status prose.** `docs/handoff.md` and README
  still describe early Phase 0/design-stage work. Use the spec plans and the
  completion record below to distinguish built behavior, checks and future work.

A spec's manual checks close it on either Ubuntu (`scripts/linux-check.sh`) or
Mac (`scripts/mac-check.sh`). The other platform's run is a follow-up and does
not hold the next spec or commit. The owner pushes; the one-time permission to
push the Phase 0 merge was not standing permission.

## Completed work and retained context

| Work | Evidence/status |
| --- | --- |
| Phase 0, specs 001/002 | Built on `phase-0`; design sessions and ADE analysis merged to `main` and pushed 2026-11-01 |
| First Mac pull | 2026-11-02, `66b525b`, merged into `phase-0`: window, devbox Claude/Copilot profiles, rename, Cmd+K and quit/restore passed |
| Questions 11/12 | Answered; documentation reconciliation remains above |
| Spec 003: projects lite | Built 2026-11-03; [plan](specs/003-projects-plan.md) complete, tried on Ubuntu; Mac pending |
| Spec 004: repository status/discovery | Built/reviewed; [final review](specs/004-repo-status-final-review.md), phase 05 fixes; Ubuntu check 2026-11-07 |
| Spec 005: diff in context | Built 2026-11-03; one implementation phase done; real-work use and column-width fix remain above |
| Spec 006: attention | Built/reviewed; [final review](specs/006-attention-final-review.md); Ubuntu Agent status check 2026-11-07; design acceptance update pending |
| Spec 007: changed files | [Four phases complete](specs/007-changes-plan.md), 2026-11-07: Changed only toggle, deleted-file Diff-only view, Next/Previous file; Ubuntu check passed; formal review pending |
| Spec 008: tab management | [Three phases complete](specs/008-tabs-plan.md), 2026-11-07: preview tabs, focus mode/pins, bulk close and unsaved-only close prompts; Ubuntu check passed; formal review pending |
| Spec 009: previews | [Seven phases](specs/009-previews-plan.md), 2026-11-09, on Ubuntu (XWayland): X11 startup, file routing and Open in default app, right-dock Browser Preview, saved HTML, media, project launch and terminal inspection; native probes pass. Mac, owner hands-on checks and two decisions pending |
| Tree expansion restore | Built 2026-11-03; collapsed projects/expanded folders saved; `projects.expansion` trial |
| Window size/state restore | Built 2026-11-03; `layout.json`, `projects.window-size` trial; Wayland chooses position |
| Native image tabs | Built 2026-11-03; PNG/JPEG/GIF/WebP/SVG/BMP/TIFF/ICO/PNM, fit-to-panel and reload on show after changes; `files.image` trial |

Retained diagnostic/research notes:

- Both trials' resize redraw was bash behavior, not a terminal defect.
- Dependency `block v0.1.6` has a future-incompatibility warning; no action now.
- The VS Code hang involved a short clone path; its cause is unknown, not an
  established large-paste problem.
- [RepoSwarm](https://github.com/reposwarm) is a separate inquiry into generating
  architecture Markdown across work repositories without cloning them all. It
  is not a Scryne feature; review what it exposes before using it at work.
