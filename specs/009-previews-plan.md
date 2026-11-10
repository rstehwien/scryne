# Plan 009-previews

Implement [009-previews-spec.md](009-previews-spec.md) in the order below.
Phases 01–08 are complete on Ubuntu; final cross-platform acceptance
is pending macOS. The answered questions remain in
[009-previews-questions-01.md](009-previews-questions-01.md). Daemon extraction
and broader viewer work are outside this plan.

## Verification at every phase boundary

Use red/green tests for behavior and failure policies; native engine pixels,
focus and codecs require real-window evidence. From `app/`, run `cargo build`,
`cargo test --features trial`, `cargo clippy --all-targets --features trial`, and the full
`cargo run --features trial --bin trial`. Inspect both trial result files,
including individual failures and blocked checks; a zero exit code alone does
not establish success. Record commands, outcomes, known baseline failures and
new warnings in the phase's Evidence section. Unexpected failures block completion.

Native checks use a development build with separate state/config paths and
disposable fixtures, preserving the running installed application's sessions.
Do not run install/launch scripts against live production state as an automated
shortcut. Record OS, display backend, scale, dependency versions and engine.
Ubuntu evidence can support intermediate implementation phases while Mac checks
remain explicit follow-ups; final cross-platform acceptance stays pending until
both platforms have the spec's native checks.

## Phase 01 — Compatible engines and X11 startup

Goal: establish a buildable, runnable engine combination before product integration
(R1, required decoding fixtures).

### Tasks

- [x] Record the existing build/test/trial baseline and check upstream Kit,
  webview and player releases together. Record upgrade/defer reasoning in TODO;
  retain existing pins unless compatibility requires a bounded change.
- [x] Resolve one compatible GPUI type family. Try a compatible native player
  release or narrow patch; otherwise use the authorized browser-media fallback.
  Record exact versions/features, patch provenance and removal condition.
- [x] Add a minimal native-window probe using the selected dependencies: web
  rendering/WebGL, hide/show and overlay suppression, and playback/seek of
  MP4/H.264/AAC, MKV/VP9/Opus and WAV/PCM fixtures.
- [x] Select X11 explicitly in Linux startup; test actionable failure without
  a usable display and preserve native macOS startup and the headless harness.
- [x] Document build/runtime prerequisites and reproducible fixture generation;
  run the shared verification and record available native-platform results.

### Acceptance criteria

- No incompatible GPUI duplicates; an actual supported-platform window renders
  HTML and decodes/seeks all required media fixtures through the chosen engine.
- Linux selects X11/XWayland; missing-display failure is understandable. Mac
  build/native evidence is recorded or explicitly pending.

### Out of scope

Product routing, browser dock UI, complete playback controls, broad framework fork.

### Risks / blockers

If the engine does not satisfy the fixtures, mark blocked rather than
substituting external opening or weakening the spec. Native overlay failure
also blocks integration.

### Notes

`app/Cargo.toml:32` pins the GPUI family; `app/src/platform/mod.rs` `application()` is the single place startup picks the platform.

### Evidence

Complete on Ubuntu, 2026-11-09: Ubuntu 26.04.1, GNOME Wayland session through
XWayland, Rust 1.99.0, WebKitGTK 2.52.6, GStreamer 1.28.2 (WebKit's media
backend). macOS: pending (build, `preview-probe --auto`, startup), required
before final acceptance.

- Engine: `gpui-webview` =0.8.1 with `lb-wry` =0.53.3, behind the optional
  `previews` feature; one GPUI (`gpui-pre` 0.3.10). Media uses the engine's
  `<video>`/`<audio>` (owner decision, questions-01). `gpui-video-player` was
  built through a repin but dropped: no controls, no audio-only, and a
  322-px-wide video panicked a debug build. `gpui-fast` stays off, so native
  views must hide under overlays. Kit 0.9.x upgrade deferred in TODO.
- X11: `platform::application()` selects `WindowingModes::X11`; test
  `linux_startup_needs_an_x11_display` (written with the code, not run red).
  No `DISPLAY`: exit 2 with the XWayland message. Unreachable `DISPLAY=:99`:
  GPUI panics naming the X server. Normal dev launch (separate
  `SCRYNE_CONFIG`/`SCRYNE_STATE_DIR`) maps an X11 window.
- `preview-probe --auto target/preview-fixtures` on XWayland: 9/9 PASS. JavaScript
  and WebGL (pixel readback; renderer masked as "Apple GPU"); MP4/H.264/AAC,
  MKV/VP9/Opus and WAV/PCM each open paused, play, seek to the middle and pause
  without drift; `corrupt.mp4` reports error code 4; hide/show; overlay
  suppression. Also 9/9 with 322-px-wide videos. Visual check is the owner's.
- Shared verification after the media switch: build ok; 291 tests passed
  (baseline 290); clippy with `trial` and `trial,previews`: the 12 baseline
  warnings, none new; `cargo tree`: no GStreamer or player crates; trial 150/153
  both runs, identical, only the 3 declared expected failures.

## Phase 02 — File routing and external opening

Goal: classify assets without feeding binaries into the text editor, preserving
document identity and providing a useful fallback (R2, R4.3–4.4).

### Tasks

- [x] Add failing tests for HTML/media/image/text/unsupported classification,
  explicit Source/Diff routes, same-file identity and missing/unreadable files.
- [x] Introduce a small shared file-routing boundary in `workspace` and `panels`;
  preserve existing text/image routes. Prepare HTML/media route descriptors for
  later phases without instantiating unfinished viewers.
- [x] Add the unsupported-file surface with path, Copy path, external-open and
  failure/retry feedback; ensure binary changed-file requests avoid text decoding.
- [x] Add argument-safe platform openers and file-row/panel actions, including
  `.blend`. Exercise spaces, quotes and shell metacharacters with a fake launcher;
  show launch errors and the unsaved-source notice without saving anything.
- [x] Add routing/open-or-focus trial coverage, then run shared verification.

### Acceptance criteria

- Existing text, Markdown, images and text diffs retain their routes and buffers.
- Unsupported binaries have a useful surface. External-open failures are visible;
  literal paths reach the launcher and unsaved edits remain untouched.

### Out of scope

Embedded HTML/media activation, remote files, a generic plugin/router framework.

### Risks / blockers

Extension alone is not a decoder guarantee. File identity must survive separate
source/preview surfaces; avoid keys that duplicate `Documents` entries.

### Evidence

Complete on Ubuntu, 2026-11-09 (same machine and versions as Phase 01).
macOS: pending (`open` launcher, asset tab, layout restore).

- Routing: `panels/route.rs` classifies by extension (images, HTML, media),
  else by the first 8 KiB (NUL or non-UTF-8 is binary), and maps content and
  intent to a surface; `workspace/routing.rs` builds the panel. HTML still
  opens its source; media and binaries open the new asset tab
  (`panels/asset.rs`, `file:` key, re-routed on layout restore). Missing/unreadable files show the error and Retry,
  which swaps in the right panel in place. Deleted binaries in Diff get the
  asset tab, never a text diff.
- Opener: `platform::run_opener` passes the path as one argument without a
  shell, reports exit status and stderr; `$SCRYNE_OPENER` overrides
  `xdg-open`/`open`. `external.rs` runs it off the UI thread, notifies
  failures and the unsaved-edits notice, saves nothing. On Projects file
  rows, file/image/asset tab menus and the asset tab.
- Red/green: 8 new unit tests (6 route, 2 fake-launcher: spaces, quotes,
  `$(...)`, `;`, `&`, backticks, failure) failed against stubs, then passed.
- Shared verification: build ok; 299 tests (baseline 291); clippy `trial`
  and `trial,previews`: the 12 baseline warnings, none new; trial 154/157 in
  both runs, identical; only the 3 declared failures. New checks:
  `files.route-binary`, `.route-media-html`, `.route-missing-retry` (incl.
  mode 000), `.open-externally` (fake launcher, failure, dirty buffer).
- Native (XWayland, dev build, scratch state/config, fake opener): asset tabs
  for `.blend`, `.mp4` (Diff) and a missing file restored from a layout and
  rendered (screenshots). Real `xdg-open` on a missing path exits 4 with a
  message. Pending owner: clicking Open in default app/Copy path/Retry
  and the context-menu items in a real window, one real opener launch, and
  the look of the asset tab.

## Phase 03 — Browser dock, navigation and visibility

Goal: one reusable right-dock browser behaves correctly around native input and
application overlays (R2.4, R3.1–3.2, R3.5, R3.7–3.8, R3.10, R3.12).

### Tasks

- [x] Add failing tests for browser ownership, replace/reuse, focus filtering
  and overlay-driven visibility; keep engine callbacks behind a narrow adapter.
- [x] Add the singleton Browser Preview panel, stable ownership/state and
  restoration hooks in `panels`, `workspace/layout`, the picker and dock skin.
  Restrict drag placement; activate HTTP/HTTPS URL opening and navigation controls.
- [x] Implement load/error state, explicit external-open and new-window routing;
  reject privileged page IPC and automatic non-web application launches.
- [x] Synchronize native bounds, visibility and destruction with dock resize,
  collapse, close, focus mode and every overlapping menu/dialog/picker path.
  Preserve the page across temporary hiding and restore focus predictably.
- [x] Test browser/terminal keyboard separation and a local dev-server URL;
  record native-window checks alongside shared verification.

### Acceptance criteria

- Opening another URL reuses the right panel; source/editor groups remain usable.
- Hidden/closed views intercept no input and cover no UI. Overlays are usable;
  project switches hide/reveal without navigation or reload.
- URL errors and external navigation do not strand focus or crash Scryne.

### Out of scope

Workspace HTML asset loading, media controls, additional browser tabs/profiles.

### Risks / blockers

Native webviews can escape GPUI clipping. Wry's Linux IPC handler aborts
the process for `file://` pages, so pages get no IPC handler at all. A test double cannot establish real
composition; keep the phase open if popup coverage is incomplete.

### Notes

`app/src/workspace/focus.rs:108` handles current tab filtering; browser visibility needs its explicit right-dock ownership rule.

### Evidence

Complete on Ubuntu (XWayland), 2026-11-09. macOS: pending (`scripts/browser-probe.sh`).

- Design: `panels/browser/` (panel; `policy.rs` rules; `engine.rs` adapter;
  `native.rs`, the only Wry code). `workspace/browser.rs` shows the page only
  while drawn, its project shown, and no focused menu, dialog, picker, prompt,
  drag or notification is up. Pages get no IPC handler.
- Fixed natively: closing the browser ended Scryne (GDK exits on Wry's
  teardown `BadWindow`); teardown now runs under a GDK error trap. WebKit's
  error page no longer replaces the failed address. The full trial showed
  a stale current project; the browser's owner is now a live project.
- Red/green: 8 policy tests, then the trial `browser.*` checks, failed first.
- Shared verification: builds ok; 309 tests (baseline 299); clippy `trial`
  and `trial,previews`: the 12 baseline warnings; trial 164/167 in both runs,
  identical; only the 3 declared failures.
  New: `browser.open-url`, `.reuse`, `.overlays`, `.dock-visibility`,
  `.stays-docked`, `.project-switch`, `.keys`, `.errors-links`, `.restore`,
  `.close`.
- Native (`browser-probe`, scratch state, recording opener, local
  `http.server`): 14/14, three runs. Dev-server page loads; hidden under picker,
  dialog, notification, collapsed dock and another focused project, back
  without reload; resize follows; `mailto:` offered only; `file:` not
  followed; refused port shows its error; close releases, reopen and quit
  clean. Screenshots confirm the hidden states and error page.
- Pending owner: native typing stays out of terminals; `target=_blank` click
  opens externally (scripted `window.open` is blocked); tab menus over the
  page; appearance.

## Phase 04 — Saved HTML and linked assets

Goal: local mockups render from saved contents with working assets and associated
source/diff actions (R2.1–2.3, R3.3–3.6, R3.9, R3.11–3.12).

### Tasks

- [x] Add failing tests for project-root selection, relative URL resolution,
  percent encoding, canonical/symlink escapes, missing assets and allowed schemes.
- [x] Implement a scoped local resource loader through the browser adapter,
  choosing a custom protocol or loopback endpoint supported by Phase 01's engine.
  Preserve MIME types/origin behavior; restrict access to the selected root and
  keep page requests separate from application capabilities.
- [x] Activate `.html`/`.htm` routing; associate right-dock preview with one
  center `Document`. Add Source/Preview actions, applicable text diff and the
  dirty-source saved-file notice, without implicit saves.
- [x] Refresh on explicit Reload and successful main-HTML save; invalidate linked
  resource caches. External changes wait for Reload; unsaved linked buffers stay
  out of previews. Retain Markdown image/link behavior through the common router.
- [x] Add self-contained, multi-file and WebGL fixtures; exercise offline/CDN
  failures and linked HTML. Use the owner's local mockups as extra manual samples,
  not portable test dependencies. Run shared verification and native checks.

### Acceptance criteria

- Relative CSS/JS/images/HTML resolve within the root; traversal/symlink escapes
  are denied with useful feedback.
- Dirty HTML previews saved contents; saving refreshes, external writes do not.
- Local mockups/WebGL work, Markdown links route correctly and source buffers
  remain unique and byte-preserving.

### Out of scope

Live unsaved HTML, whole-tree automatic reload, new Mermaid support, daemon resource APIs.

### Risks / blockers

Custom protocols differ in origin handling; loopback endpoints need scoped access.
Neither implementation may disable page content policies to make a sample pass.

### Notes

`app/src/documents.rs:562` emits `DocumentEvent::Saved`; external reload uses a separate event, enabling the required refresh distinction.

### Evidence

Complete on Ubuntu (XWayland), 2026-11-09. macOS: pending (`scripts/html-probe.sh`).

- Design: `panels/browser/local.rs` serves `scryne://TOKEN/path` from disk
  (`no-store`, MIME types, byte ranges); TOKEN is a random per-run name of the
  access root. Canonical paths stay inside it; web pages and web origins get
  nothing; refusals reach the panel's notice. `native.rs` serves off the UI
  thread; only local pages and Scryne's own loads, Back and Forward reach
  local pages. No IPC, CORS or CSP changes. The layout keeps file and root.
- Red/green: route and policy tests failed first; loader tests were written
  with the loader and fail when its symlink or web-origin guard is removed.
- Shared verification: builds ok; 316 tests (baseline 309); clippy `trial`
  and `trial,previews`: the 12 baseline warnings; trial 169/172, both runs
  identical, twice; only the 3 declared failures. New: `browser.html-open`, `.html-source`,
  `.html-saved`, `.html-restore`, `.html-missing-retry`.
- Native (`html-probe`, scratch state): 13/13, final three runs: linked CSS,
  scripts, ES module, images, JSON; symlink escape and missing file refused
  and reported; Reload rereads a changed script; dirty notice, save refresh,
  external write waits; linked HTML, WebGL, offline CDN; a web page cannot
  read or reach local pages; restore; close. three.js from its CDN and both
  owner mockups (read only) render in screenshots. `browser-probe` 14/14.
- Pending owner: WebGL/three.js pointer interaction, clicking Source,
  Preview and menu items, appearance.

## Phase 05 — Media in the browser panel

Goal: video and audio play in the browser panel with standard controls,
bounded resources and no hidden playback (R1.3–1.4, R2, R3.10, R4.1–4.2, R4.5).

### Tasks

- [x] Add failing lifecycle tests for paused open/restore/reload, pause on
  panel hide (overlay, collapse, project switch), reveal without resume, stop
  on replace/close, and decode-failure surfacing.
- [x] Route the R2.2 media extensions to the browser panel through the Phase 04
  loader: a generated player page with one `<video>` or `<audio>`, `controls`,
  no `autoplay`, `preload="metadata"`, aspect-preserving video.
- [x] Pause from Scryne by script evaluation whenever the panel hides; never
  resume on reveal. Report media errors (title report or evaluated query, not
  IPC) as the error surface with Retry and Open externally.
- [x] Handle file deletion/replacement and macOS's unsupported `.mkv`/`.flv`/`.ogv`
  through that surface; release the file on close or replacement.
- [x] Exercise the three fixtures, corrupt/unsupported media, a large asset,
  repeated open/close, hidden/project-switched playback and restored state.
  Record memory/resource behavior and native results; run shared verification.

### Acceptance criteria

- Video and audio decode, seek and show standard controls, including audio
  without a video frame.
- Hiding pauses at the current position; revealing never resumes. Closing or
  replacing stops playback, and relaunch is paused.
- Repeated use does not accumulate webviews or file handles; terminal input
  remains responsive during playback.

### Out of scope

Background playback, custom controls, media editing, remote streaming.

### Risks / blockers

Pausing relies on script evaluation reaching the page before or as it hides.
Codec availability and resource release need platform evidence; a decode
failure must not be disguised as success through Open externally.

### Notes

From Phase 04: serve the player page and media through `panels/browser/local.rs`
(byte ranges exist, not yet exercised by media); `PageEvent::NotLoaded` reports missing files.

### Evidence

Complete on Ubuntu (XWayland), 2026-11-09. macOS: pending (`media-probe`,
loopback media in WKWebView, the `.mkv` failure path).

- Design: a generated player page (`player.rs`) at the file's `scryne:`
  URL. WebKitGTK plays no custom-scheme media, so media stream from a
  loopback server (`stream.rs`: per-file random token, root rechecked,
  chunked ranges). Errors arrive as titles; hiding evaluates a pause.
  Linux pages share one WebKit context: per-page network processes leaked.
- Red/green: 9 unit tests and four `browser.media-*` trial checks failed first.
- Shared verification: builds ok; 325 tests (baseline 316); clippy `trial`
  and `trial,previews`: the 12 baseline warnings; trial 173/176, both runs
  identical; only the 3 declared failures.
- Native (`media-probe`, muted): 13/13. MP4, MKV, WAV open paused, play,
  seek, pause; corrupt and unknown codecs show Retry/Open externally. A
  320 MB 1080p file: peak RSS +0 MB, no media descriptors held; `cat`
  echoes in 6 ms meanwhile. Every hide pauses; reveal, reload, restore stay
  paused; deletion and replacement report. Repeated opening: no growth;
  each panel close left 2 WebKit buffer descriptors (fixed in Phase 08).
  `browser-probe` 14/14, `html-probe` 13/13. Screenshots show the video,
  audio bar and error row.
- Pending owner: sound, clicking controls, Play in a Diff asset tab.

## Phase 06 — Project launch and terminal usability

Goal: simplify project/agent launch and make streaming terminal output easier
to inspect with draggable scrollbars and Clear Terminal (R5).

### Tasks

- [x] Write failing tests for new-project focus, cancelled creation, exactly
  one existing folder item, multiple folders, file-only/mixed items, missing
  folders and the explicit-directory override.
- [x] Make `Workspace::create_project` set the current project before launching
  its initial profile; preserve existing project-selection behavior otherwise.
- [x] Add the eligible-agent fast path in profile selection, capturing the
  intended project before picker focus changes. Keep ordinary shell launches
  and ambiguous target precedence unchanged.
- [x] Expose Choose directory alongside the eligible launch path without
  making it another required confirmation. Revalidate paths before spawning.
- [x] Add pointer-driven regression tests for terminal/agent thumb dragging,
  empty/long history, resize, streaming while scrolled up and returning to the
  bottom. In `panels/terminal/element.rs` and panel input handling, hit-test the
  thumb and capture dragging before text selection or terminal mouse reporting;
  map clamped track movement to `sessions/terminal.rs::scroll`.
- [x] Add Clear Terminal to the terminal hamburger menu in `panels/terminal/mod.rs`.
  Implement session-level screen/history clearing under the terminal lock;
  clear stale selection/offset and notify rendering without PTY writes, process
  restart or terminal-mode reset. Test queued output and alternate-screen behavior.
- [x] Extend project/profile/tab and terminal trial checks. With a continuously
  running producer, clear old markers, verify they cannot be scrolled back to,
  then display a new marker from the same process; verify other sessions are
  unchanged. Exercise actual menu invocation and run shared verification.

### Acceptance criteria

- Focus mode immediately shows the new project's first session; cancellation
  changes nothing.
- Only an agent launched into a project with exactly one existing folder item
  skips the directory step. Explicit override and all ambiguous cases still work.
- Thumb dragging scrolls retained terminal/agent output without selecting text
  or sending application mouse input; scrolling and follow-at-bottom still work.
- Clear Terminal empties the screen/history while keeping the session alive and
  accepting subsequent output. It neither sends input nor affects other sessions.

### Out of scope

Devbox path mapping, worktrees, launch-policy redesign, log filtering/search,
output pausing, shell-history deletion and other TODO fixes.

### Risks / blockers

Picker focus can change the inferred origin; do not let the shortcut silently
move a session into another project. Disappearing folders must not launch in home.
Scrollbar capture must release on mouse-up/focus loss; clearing must serialize
with PTY parsing. Full-screen applications may redraw after a clear.

### Evidence

Complete on Ubuntu (XWayland), 2026-11-09; macOS pending.

| Check | Result |
| --- | --- |
| Red first | 6 unit tests; both project trial checks with the change disabled |
| `cargo build`, `--features previews` | ok |
| `cargo test --features trial` | 331 passed (baseline 325) |
| clippy `trial`, `trial,previews` | 12 baseline warnings each |
| Full trial, two runs | 178/181 each, identical; only the 3 declared failures (baseline 173/176) |
| `inspect-probe` (native, scratch config, stub agent) | 5/5; CPU while streaming 48% scrolled up, 43% at bottom |
| Trial changes | `sessions.new` uses Choose directory (fixture is one folder); `session-project` uses two folders; producers print 10 lines/s, since 50 lines/s kept the headless harness from settling |

- Design: New session fixes its target before the picker takes focus; an
  agent row rechecks the folder (gone: directory step). On the alternate
  screen Clear clears only the program's screen: `alacritty_terminal`
  exposes no shell scrollback behind it.
- Pending owner: drag feel and looks, picker rows (native captures went
  stale after the drag); whether an agent should ignore a selected
  subfolder; the alternate-screen limit.

## Phase 07 — Packaging and native acceptance

Goal: verify the complete workflow on the supported desktop paths and leave
repeatable installation/check instructions (all spec acceptance items).

### Tasks

- [x] Update `app/README.md`, `app/scripts/linux-check.sh`, `mac-check.sh` and
  relevant bundle scripts for engine prerequisites, codec failures, XWayland
  startup and viewer checks; verify launcher/bundle behavior, not just Cargo runs.
- [x] Exercise the complete acceptance matrix on Ubuntu XWayland:
  scaling/resizing, overlays, keyboard focus, project switching, HTML/WebGL,
  source/reload, every required codec, pause/close and session continuity.
- [ ] Exercise the same matrix on macOS: pending, no Mac access
  (`scripts/mac-check.sh`).
- [x] Record ordinary typing/streaming artifacts separately from embedding
  results, plus repeated open/close resource behavior and missing-dependency errors.
- [x] Run shared verification; resolve regressions without expanding scope.
  Reconcile browser direction in design/requirements/decisions and mark only
  evidenced TODO items complete; retain daemon work as the next separate cycle.
- [x] Record each platform's results, exact versions and any unresolved limitation
  in this plan; update maintenance notes and fixture/license notices.

### Acceptance criteria

- All spec scenarios have evidence; unavailable platform checks remain explicitly
  pending, never inferred from headless tests or another operating system.
- New automated checks pass; the full suite has no unexpected regressions.
  Installation instructions match the chosen engine and package requirements.

### Out of scope

Claiming an artifact fix without evidence, live daemon extraction, Windows qualification.

### Risks / blockers

Missing Mac access leaves cross-platform acceptance incomplete. Native-library
loading and plugin lookup may differ when launched from the desktop/Dock.

### Notes

`app/src/bin/trial.rs:3` declares three expected failures; baseline evidence must identify them explicitly, not report the trial as entirely passing.

### Evidence

Complete on Ubuntu, 2026-11-09: Ubuntu 26.04.1, GNOME Wayland via XWayland
(2560×1440, scale 1, 96 dpi), Rust 1.99.0, WebKitGTK 2.52.6, GStreamer
1.28.2, `gpui-webview` 0.8.1. **Final cross-platform acceptance is pending
macOS.**

| Check | Result |
| --- | --- |
| `cargo build`, `--features previews` | ok |
| `cargo test --features trial` | 331 passed (baseline 331) |
| clippy `trial`, `trial,previews` | 12 baseline warnings each |
| Full trial, two runs | 179/182 each, identical; only the 3 declared failures (baseline 178/181; new `browser.html-relaunch`) |
| `preview-checks.sh`, final tree | decoders ok; `preview-probe` 9/9, `browser-probe` 14/14, `html-probe` 13/13, `media-probe` 13/13 (muted; 1080p peak +0 MB, `cat` echo 6 ms) |
| `inspect-probe` | 5/5 in 6 of 7 runs; once `clear-terminal` saw 14 new history lines 50 ms after Clear: `seq` output still arriving (screenshot), old lines gone |
| Scaling | `browser-probe` 14/14 at `GPUI_X11_SCALE_FACTOR=2 GDK_SCALE=2` and at 1.5; screenshots show the page filling its panel |
| Bundle | `linux-bundle.sh` into a scratch `CARGO_TARGET_DIR`; entry validates. `gio launch` of it, minimal environment, scratch state: restored video shown paused on its first frame (screenshot), WebKit processes start, stopped by PID |
| Missing dependencies | No WebKitGTK `.pc`: bundle stops naming packages. No `DISPLAY`: exit 2 with the XWayland message. H.264 decoders hidden: preflight names it; Scryne reports "this format or codec is not supported…", other formats play. No GStreamer plugins: pages and WebGL work, media do not load |
| Repeated open/close | 8 rounds: WebKit processes 1→1, RSS 271→271 MB, no media descriptors; 2 descriptors per close remain |

- Regression fixed: relaunching with a Browser Preview in the layout
  panicked in the first frame (`overlay_open` read GPUI's empty focus
  path). New trial check `browser.html-relaunch` aborted the trial with that
  panic, then passed once the page stays hidden until a frame is drawn.
- Packaging: bundle and install scripts now build `previews`; the installed
  copy (`9bbcd9b`) has no engine until the owner reinstalls.
- Typing/streaming artifacts under XWayland: not observable from
  screenshots; owner check. Embedding results above are separate.
- Unresolved here, fixed in Phase 08: 2 leaked descriptors per close; a
  saved page's `<video>` did not play on Linux; page hid under any
  notification; no `XAUTHORITY` gave GPUI's panic. Still Linux-only: the
  shared WebKit context.
- Pending owner (Ubuntu): sound; clicking media controls and Play in a
  Diff asset tab; three.js pointer interaction; native typing kept from
  terminals; `target=_blank`; tab menus over the page; one real opener
  launch; Source/Preview and menu clicks; drag feel; real 200% scaling;
  appearance; the `linux-check.sh` checklist.
- Pending owner decisions: one-folder agent ignores a selected subfolder;
  Clear Terminal clears only an alternate-screen program's screen.
- Pending macOS: build, `mac-check.sh` (with `preview-checks.sh`), every
  native check above, MKV decode failure, `open` launcher, Dock launch.

## Phase 08 — Browser resource and visibility fixes

Goal: close the Ubuntu residuals from Phases 05–07 that breach R1.4, R3.3
and R3.7, and make an unusable X11 display fail with an actionable message.

### Tasks

- [x] Stop the per-close descriptor leak by keeping one native page for the
  session. Close hides it, pauses media, loads a blank page and terminates its
  web process; reopening reuses it. Fall back to fixing Wry's teardown order
  only if reuse cannot work. A red check counts descriptors over repeated
  open/close cycles.
- [x] Hide the page only for overlays that can cover it. While a page shows,
  place notifications where they cannot overlap the right dock, and drop the
  blanket any-notification rule. Menus, dialogs, the picker, prompts and drags
  still hide it.
- [x] Serve saved HTML pages and their linked assets from the loopback server
  rather than `scryne://`, so a page's own `<video>`/`<audio>` plays. Keep
  the per-run token, access-root and symlink checks and missing-asset notices,
  plus the web-page refusal. Accept only the server's own `Host`, and add no
  IPC or CORS relaxation. Remove `scryne://` if nothing needs it.
- [x] Before GPUI starts, test the X11 connection. An authorization or
  connection failure prints an actionable message naming `DISPLAY` and
  `XAUTHORITY` and exits 2 instead of panicking.
- [x] Rerun every native probe and the shared verification. Update TODO,
  README and this plan's Phase 05/07 residual notes to match the evidence.

### Acceptance criteria

- Closing and reopening the browser 20 times leaves Scryne's descriptor count
  and WebKit process count flat.
- A notification no longer hides a visible page unless it overlaps the page.
- A saved page's own MP4/WAV media plays and seeks. Every Phase 04 access and
  escape check still passes.
- Starting without a usable `XAUTHORITY` prints the message rather than a panic.

### Out of scope

macOS behaviour, which is verification only: a shared WebKit context there,
`mac-check.sh` results. Also new viewer features and other TODO items.

### Risks / blockers

Hiding a reused page must still block input. A blank page must not keep audio
alive. Loopback pages get an `http://127.0.0.1` origin, so check scripts,
modules and storage in the Phase 04 fixtures. Its token and `Host` checks are
the only access control.

### Evidence

Complete on Ubuntu (XWayland), 2026-11-09. macOS: pending (`mac-check.sh`).

| Check | Result |
| --- | --- |
| Leak fix | Linux parks the closed page (hidden, web process terminated, events and serving cut off) and reuses it; no `about:blank` load first (its late events reached the next browser); macOS still releases |
| Notifications | top left while the browser has a page; hidden only when that column reaches the page |
| Loopback | `http://127.0.0.1:PORT/TOKEN/…` for pages, assets, players; own `Host` only; foreign `Origin`/`Referer` refused; served only while a local page shows or opens; `Referrer-Policy: same-origin`; no CORS; root-relative links redirect under the page's root; `scryne://` removed |
| X11 | `XAUTHORITY=/nonexistent`, `DISPLAY=:77`: message, exit 2 (was a GPUI panic) |
| Tests | 336 (baseline 331); clippy `trial`, `trial,previews`: 12 baseline warnings |
| Trial | 179/182 both runs, identical; only the 3 declared failures |
| `preview-checks.sh` | decoders ok; `preview-probe` 9/9, `browser-probe` 14/14, `html-probe` 13/13 (adds localStorage), `media-probe` 14/14, `inspect-probe` 5/5 |
| 20 close/reopen cycles | one page throughout; Scryne fds 101→100; WebKit processes 1→1 (network only); RSS 270→270 MB |
| Page media | a saved page's MP4 and WAV play muted and seek to 2 s (screenshot) |

- Red first: X11, notification-column, `Host`, gate and root-relative unit
  tests and the extended `browser.overlays` trial check. The 20-cycle probe
  check was not rerun on the old tree, which leaked 2 descriptors per close.
- Pending owner: sound from a page's own media; notification placement.

## Phase 09 — Final-review fixes

Goal: close final-review items I1–I3 and D1–D7
(`009-previews-final-review.md`) without new features.

### Tasks

- [x] I1. A restored browser whose local file or root is gone keeps the path,
  shows the error with Retry and Open externally, and keeps both in the
  layout; Retry builds the URL again. Trial check beside `browser.html-relaunch`.
- [x] I2. The access root comes from the owning project's folders only, else
  the file's folder. Trial check with nested folders in two projects.
- [x] I3. Hiding the page also silences it: muted on Linux until shown again,
  all media paused on macOS. Trial check through the stand-in engine; native
  check on Linux.
- [x] D1. `Body::File` carries the file opened after the root check.
- [x] D2. R5.4 states that Clear Terminal keeps the cursor's line.
- [x] D3. Back and Forward approve a local navigation only for a short time.
- [x] D4. Only a `<meta>` tag's charset keeps an HTML page's declared charset.
- [x] D5. Show changes appears only for a file with Git changes.
- [x] D6. A failed opener's stderr is read for a bounded time.
- [x] D7. Stale text in `TODO.md`, this plan and `trial.rs`.

### Acceptance criteria

- Each item has a red-first test or check, or says why it cannot.
- Build, full test suite, clippy at baseline, full trial with only the
  declared failures; `media-probe` passes.

### Out of scope

The debt register (T1–T5), macOS verification, owner hands-on checks.

### Risks / blockers

The macOS silencing code cannot be compiled here; it goes to `mac-check.sh`.

### Evidence

Complete on Ubuntu (XWayland), 2026-11-09. macOS: pending (`mac-check.sh`).

| Item | Fix | Regression check |
| --- | --- | --- |
| I1 | `BrowserPanel::unserved` keeps root and file; short reason; Retry rebuilds the URL; `dump` keeps both | trial `browser.html-restore-missing` (red first) |
| I2 | `preview_local` passes the owner's items to `access_root` | trial `browser.html-root-owner` (red first: root was the outer folder) |
| I3 | `PageEngine::set_silenced` on every hide/show: `set_is_muted` (Linux), `pauseAllMediaPlayback` on hide (macOS, uncompiled) | trial `browser.media-pause-on-hide` extended; probe `media.hidden-silenced` |
| D1 | `Body::File { file, .. }` from the checked open | `the_file_sent_is_the_one_checked_inside_the_root` (red first) |
| D2 | R5.4 amended: the cursor's line is kept at the top | existing `clearing_empties_screen_scrollback_and_selection_and_keeps_the_cursor_line` |
| D3 | approval valid for `policy::HISTORY_APPROVAL` (2 s) | `back_and_forward_approve_only_the_navigation_they_start` |
| D4 | charset only inside a `<meta>` tag | `only_a_meta_tag_declares_an_html_pages_charset` (red first) |
| D5 | `ProjectsPanel::has_changes` gates the menu item | trial `browser.html-diff-offer` |
| D6 | `read_briefly`: stderr for at most 0.5 s | `a_failed_opener_is_reported_while_its_background_program_runs` (red first: 5 s) |
| D7 | `TODO.md`, this plan's gate, `trial.rs` header | — |
| Tests | 340 (baseline 336); clippy `trial`, `trial,previews`: 12 baseline warnings | |
| Trial | 182/185 both runs (922 s), identical; only the 3 declared failures; adds `browser.html-restore-missing`, `.html-root-owner`, `.html-diff-offer` | |
| `media-probe` | 15/15 (adds `media.hidden-silenced`: muted hidden, unmuted shown; a loose `new Audio()` keeps playing under the mute) | |

- I3's trial extension and D3's test were written with the change, not run
  red first. D5's check covers `has_changes`, not the menu drawing.


## Coverage and review gate

| Spec area | Implementation | Final evidence |
| --- | --- | --- |
| R1 engines/startup | 01, 05, 08 | 07–08 |
| R2 routing/identity | 02–05 | 07 |
| R3 browser/assets/focus | 03–04, 08; media constraints in 05 | 07–08 |
| R4 media/external open | 02, 05 | 07 |
| R5 launch/terminal improvements | 06 | 06–07 |

Phases 01–08 are implemented; Phase 09 closes the final review's important
and cleanup items. Spec acceptance still needs macOS evidence and the owner's
hands-on checks.
