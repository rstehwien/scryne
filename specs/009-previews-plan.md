# Plan 009-previews

Implement [009-previews-spec.md](009-previews-spec.md) in the order below.
All phases are unstarted. The answered questions remain in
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

- [ ] Record the existing build/test/trial baseline and check upstream Kit,
  webview and player releases together. Record upgrade/defer reasoning in TODO;
  retain existing pins unless compatibility requires a bounded change.
- [ ] Resolve one compatible GPUI type family. Try a compatible native player
  release or narrow patch; otherwise use the authorized browser-media fallback.
  Record exact versions/features, patch provenance and removal condition.
- [ ] Add a minimal native-window probe using the selected dependencies: web
  rendering/WebGL, hide/show and overlay suppression, and playback/seek of
  MP4/H.264/AAC, MKV/VP9/Opus and WAV/PCM fixtures.
- [ ] Select X11 explicitly in Linux startup; test actionable failure without
  a usable display and preserve native macOS startup and the headless harness.
- [ ] Document build/runtime prerequisites and reproducible fixture generation;
  run the shared verification and record available native-platform results.

### Acceptance criteria

- No incompatible GPUI duplicates; an actual supported-platform window renders
  HTML and decodes/seeks all required media fixtures through the chosen engine.
- Linux selects X11/XWayland; missing-display failure is understandable. Mac
  build/native evidence is recorded or explicitly pending.

### Out of scope

Product routing, browser dock UI, complete playback controls, broad framework fork.

### Risks / blockers

The player pins 0.3.9; Kit pins 0.3.10. Browser MKV decoding is unproven.
If neither engine satisfies the fixtures, mark blocked rather than substituting
external opening or weakening the spec. Native overlay failure also blocks integration.

### Notes

`app/Cargo.toml:32` pins the GPUI family; `app/src/main.rs:33` currently chooses the platform automatically.

### Evidence

Not run.

## Phase 02 — File routing and external opening

Goal: classify assets without feeding binaries into the text editor, preserving
document identity and providing a useful fallback (R2, R4.3–4.4).

### Tasks

- [ ] Add failing tests for HTML/media/image/text/unsupported classification,
  explicit Source/Diff routes, same-file identity and missing/unreadable files.
- [ ] Introduce a small shared file-routing boundary in `workspace` and `panels`;
  preserve existing text/image routes. Prepare HTML/media route descriptors for
  later phases without instantiating unfinished viewers.
- [ ] Add the unsupported-file surface with path, Copy path, external-open and
  failure/retry feedback; ensure binary changed-file requests avoid text decoding.
- [ ] Add argument-safe platform openers and file-row/panel actions, including
  `.blend`. Exercise spaces, quotes and shell metacharacters with a fake launcher;
  show launch errors and the unsaved-source notice without saving anything.
- [ ] Add routing/open-or-focus trial coverage, then run shared verification.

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

Not run.

## Phase 03 — Browser dock, navigation and visibility

Goal: one reusable right-dock browser behaves correctly around native input and
application overlays (R2.4, R3.1–3.2, R3.5, R3.7–3.8, R3.10, R3.12).

### Tasks

- [ ] Add failing tests for browser ownership, replace/reuse, focus filtering
  and overlay-driven visibility; keep engine callbacks behind a narrow adapter.
- [ ] Add the singleton Browser Preview panel, stable ownership/state and
  restoration hooks in `panels`, `workspace/layout`, the picker and dock skin.
  Restrict drag placement; activate HTTP/HTTPS URL opening and navigation controls.
- [ ] Implement load/error state, explicit external-open and new-window routing;
  reject privileged page IPC and automatic non-web application launches.
- [ ] Synchronize native bounds, visibility and destruction with dock resize,
  collapse, close, focus mode and every overlapping menu/dialog/picker path.
  Preserve the page across temporary hiding and restore focus predictably.
- [ ] Test browser/terminal keyboard separation and a local dev-server URL;
  record native-window checks alongside shared verification.

### Acceptance criteria

- Opening another URL reuses the right panel; source/editor groups remain usable.
- Hidden/closed views intercept no input and cover no UI. Overlays are usable;
  project switches hide/reveal without navigation or reload.
- URL errors and external navigation do not strand focus or crash Scryne.

### Out of scope

Workspace HTML asset loading, media controls, additional browser tabs/profiles.

### Risks / blockers

Native webviews can escape GPUI clipping. A test double cannot establish real
composition; keep the phase open if popup coverage is incomplete.

### Notes

`app/src/workspace/focus.rs:108` handles current tab filtering; browser visibility needs its explicit right-dock ownership rule.

### Evidence

Not run.

## Phase 04 — Saved HTML and linked assets

Goal: local mockups render from saved contents with working assets and associated
source/diff actions (R2.1–2.3, R3.3–3.6, R3.9, R3.11–3.12).

### Tasks

- [ ] Add failing tests for project-root selection, relative URL resolution,
  percent encoding, canonical/symlink escapes, missing assets and allowed schemes.
- [ ] Implement a scoped local resource loader through the browser adapter,
  choosing a custom protocol or loopback endpoint supported by Phase 01's engine.
  Preserve MIME types/origin behavior; restrict access to the selected root and
  keep page requests separate from application capabilities.
- [ ] Activate `.html`/`.htm` routing; associate right-dock preview with one
  center `Document`. Add Source/Preview actions, applicable text diff and the
  dirty-source saved-file notice, without implicit saves.
- [ ] Refresh on explicit Reload and successful main-HTML save; invalidate linked
  resource caches. External changes wait for Reload; unsaved linked buffers stay
  out of previews. Retain Markdown image/link behavior through the common router.
- [ ] Add self-contained, multi-file and WebGL fixtures; exercise offline/CDN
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

Not run.

## Phase 05 — Media controls and lifecycle

Goal: usable embedded video/audio with bounded buffering and no hidden playback
(R1.3–1.4, R2, R3.10, R4.1–4.2, R4.5).

### Tasks

- [ ] Add failing lifecycle tests for initial/restored/reloaded pause, hidden
  pause, reveal without resume, close/replacement stop, seek and engine failures.
- [ ] Wire Phase 01's selected engine into media routes. Native panels integrate
  with preview-tab reuse, pinning, project focus, picker and layout restoration;
  browser media uses the singleton right panel and its visibility constraints.
- [ ] Implement play/pause, position/duration, seek, volume/mute, aspect-ratio
  video and audio-only controls; reject autoplay on reload/restore.
- [ ] Bound buffering, release handles/files on close or browser replacement,
  and implement deletion/replacement, unavailable codec and retry feedback.
- [ ] Exercise all three required fixtures, corrupted/unsupported media, a large
  asset, repeated open/close, hidden/project-switched playback and restored state.
  Record memory/resource behavior and native decoding results; run shared verification.

### Acceptance criteria

- Actual video/audio decode and seek, including audio without video frames.
- Hiding pauses at the current position; revealing never resumes automatically.
  Closing/replacing stops playback, and relaunch is paused.
- Repeated use does not accumulate live players, file handles or unbounded buffers;
  terminal input remains responsive during playback.

### Out of scope

Background playback, media editing, extra format guarantees and remote streaming.

### Risks / blockers

Browser codec failure cannot be disguised as embedded success via external-open.
Temporary overlay hiding also pauses browser-backed media. Codec availability
and native resource release require platform evidence.

### Evidence

Not run.

## Phase 06 — Project creation and direct agent launch

Goal: remove the two agreed repeated choices without changing ambiguous launch
targets (R5).

### Tasks

- [ ] Write failing tests for new-project focus, cancelled creation, exactly
  one existing folder item, multiple folders, file-only/mixed items, missing
  folders and the explicit-directory override.
- [ ] Make `Workspace::create_project` set the current project before launching
  its initial profile; preserve existing project-selection behavior otherwise.
- [ ] Add the eligible-agent fast path in profile selection, capturing the
  intended project before picker focus changes. Keep ordinary shell launches
  and ambiguous target precedence unchanged.
- [ ] Expose Choose directory alongside the eligible launch path without
  making it another required confirmation. Revalidate paths before spawning.
- [ ] Extend project/profile/tab trial checks, then run shared verification.

### Acceptance criteria

- Focus mode immediately shows the new project's first session; cancellation
  changes nothing.
- Only an agent launched into a project with exactly one existing folder item
  skips the directory step. Explicit override and all ambiguous cases still work.

### Out of scope

Devbox path mapping, worktree creation, launch-policy redesign and other TODO fixes.

### Risks / blockers

Picker focus can change the inferred origin; do not let the shortcut silently
move a session into another project. Disappearing folders must not launch in home.

### Notes

`app/src/picker.rs:163` always enters the directory step; `app/src/workspace/mod.rs:1616` creates/selects projects without updating the focus project's ID.

### Evidence

Not run.

## Phase 07 — Packaging and native acceptance

Goal: verify the complete workflow on the supported desktop paths and leave
repeatable installation/check instructions (all spec acceptance items).

### Tasks

- [ ] Update `app/README.md`, `app/scripts/linux-check.sh`, `mac-check.sh` and
  relevant bundle scripts for engine prerequisites, codec failures, XWayland
  startup and viewer checks; verify launcher/bundle behavior, not just Cargo runs.
- [ ] Exercise the complete acceptance matrix on Ubuntu XWayland and macOS:
  scaling/resizing, overlays, keyboard focus, project switching, HTML/WebGL,
  source/reload, every required codec, pause/close and session continuity.
- [ ] Record ordinary typing/streaming artifacts separately from embedding
  results, plus repeated open/close resource behavior and missing-dependency errors.
- [ ] Run shared verification; resolve regressions without expanding scope.
  Reconcile browser direction in design/requirements/decisions and mark only
  evidenced TODO items complete; retain daemon work as the next separate cycle.
- [ ] Record each platform's results, exact versions and any unresolved limitation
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

Not run.

## Coverage and review gate

| Spec area | Implementation | Final evidence |
| --- | --- | --- |
| R1 engines/startup | 01, 05 | 07 |
| R2 routing/identity | 02–05 | 07 |
| R3 browser/assets/focus | 03–04; media constraints in 05 | 07 |
| R4 media/external open | 02, 05 | 07 |
| R5 launch improvements | 06 | 06–07 |

Review this plan before implementation. An optional human checkpoint commit
after spec/plan approval provides a useful return point before dependency work.
Then run `implement-next-phase` for `009-previews-plan.md`; whole-spec execution
is available only when explicitly requested through `implement-spec`.
