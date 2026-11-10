# Final Review - 009 previews

## Executive summary
- Phases 01 to 08 are implemented and committed (`31f3ea0`..`4b44481`): X11/XWayland startup with explained failures, file routing with an asset tab and argument-safe external opening, one right-dock Browser Preview over WebKitGTK/WKWebView, saved HTML served from a token-scoped loopback server, media in a generated player page, the one-folder agent launch, new-project focus, scrollbar dragging and Clear Terminal.
- One review: mine, from the spec, the plan, the questions file and the code (`git diff 581e46d 4b44481`, about 5,500 production lines). It is not independent: the same model family wrote the code.
- No critical findings. Three important ones: a restored browser whose local file is missing comes back blank (R2.3), the access root can be another project's folder (R3.4), and hiding a saved page pauses only its top-level media elements (R4.5).
- Verified now on Ubuntu: `cargo build` ok; `cargo test --features trial` 336 passed; clippy `trial,previews` the 12 baseline warnings (9 library, 3 trial), none new; full trial 179/182 in both runs (467 s and 460 s), outcomes identical, no flakes; the 3 failures are the declared ones (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).
- Not run: macOS (every native check, `mac-check.sh`), and the owner's hands-on checks listed at the end of the plan's Phase 07 evidence. Cross-platform acceptance is therefore not met.

## Spec compliance
| Requirement | Verdict | Evidence |
|---|---|---|
| R1.1 | met on Ubuntu, macOS pending | `platform::application`, `x11_startup_check`; tests `linux_startup_needs_an_x11_display`, `an_unusable_x11_display_is_explained_not_a_panic` |
| R1.2 | met | `gpui-webview` 0.8.1 behind `previews`; one GPUI (`gpui-pre` 0.3.10) |
| R1.3 | met on Ubuntu, macOS pending | README, `linux-check.sh`, `preview-checks.sh`; codec failures reported from `MediaError` (`player::error_message`) |
| R1.4 | met on Ubuntu | lazy `ensure_engine`; Phase 08 20-cycle probe: fds 101→100, WebKit processes 1→1 |
| R2.1 | met | `open_source`, `FilePanel::show_page`, `preview_local` focuses an already-shown file; trial `browser.html-source` |
| R2.2 | met | `route::route`, `opens_page`; trial `files.route-*` |
| R2.3 | partial | open and Retry paths met (`browser.html-missing-retry`); a restored browser with a missing file is blank (I1) |
| R2.4 | met | owner kept in `dump`/`restore`; trial `browser.restore`, `browser.media-restore-close` |
| R3.1, R3.2 | met | `show_browser`, `keep_browser_docked`, `policy::normalize_url`; trial `browser.reuse`, `.stays-docked` |
| R3.3 | met on Ubuntu | `html-probe` 13/13 (modules, WebGL, offline CDN) |
| R3.4 | met, wider than specified | canonical/symlink checks in `local::read`; root chosen across all projects (I2) |
| R3.5 | met | no IPC handler, `policy::navigation`, `new_window`, gate and `Host`/`Origin` checks; `stream` tests |
| R3.6, R3.11 | met | `no-store`, `reload_bypass_cache`, `DocumentEvent::Saved` reload; trial `browser.html-saved` |
| R3.7 | met on Ubuntu | `present_browser`, `overlay_open`, `notifications_reach`; trial `browser.overlays`; tab menus over the page are an owner check |
| R3.8 | met by trial | `sync_page_focus`; trial `browser.keys`; native typing is an owner check |
| R3.9, R3.10, R3.12 | met | Markdown routes through `open_any_file`; trial `browser.project-switch` |
| R4.1, R4.2 | met on Ubuntu | `player.rs`, `stream.rs` ranges; `media-probe` 14/14; sound is an owner check |
| R4.3, R4.4 | met | `run_opener` tests (spaces, quotes, `$(...)`, leading dash); one real launch is an owner check |
| R4.5 | met for players, partial for saved pages | `PAUSE_SCRIPT` on every hide (I3) |
| R5.1 | met | `create_project` sets the current project; trial project checks |
| R5.2 | met | `new_session::single_folder`, `Picker::quick_folder`, Choose directory rows |
| R5.3 | met | `ScrollTrack`, `press_scrollbar`; `inspect-probe` 5/5 |
| R5.4 | met, with two limits | `clear_term` keeps the cursor's line (D2) and on the alternate screen clears only the program's screen (owner decision pending) |
| Acceptance, Ubuntu | met | Phase 07/08 evidence tables |
| Acceptance, macOS | not run | no Mac access |

## Architecture assessment
- The browser is well layered. `policy.rs` holds every rule as pure functions and is unit-tested without GPUI; `engine.rs` is a narrow trait the headless trial replaces; only `native.rs` touches Wry and WebKit; `local.rs` decides what is served and `stream.rs` only speaks HTTP. That split is what made the trial's ten `browser.*` checks possible without a real engine.
- Routing has one owner. `route.rs` classifies and picks a surface, and `workspace/routing.rs` turns that into a panel; the three earlier copies of image-or-file logic in `mod.rs` and `preview.rs` are gone.
- The serving and page state is process-global: `ROOTS`, `GATE`, `PORT`, `REPORT` statics and the `ACTIVE`/`PARKED` thread-locals. That is correct for one window with one browser and keeps the callbacks simple, but it is the main coupling in the design (T1).
- Security model: a page reads only under a 128-bit token's root, only while a local page is the main frame, only with Scryne's own `Host`, never from another `Origin`/`Referer`, with no CORS and a `same-origin` referrer policy. What remains by design is that a previewed page runs its own JavaScript with network access and can read its whole access root, so the root's size matters (I2, T2).
- Tests: unit tests grew from 290 to 336 and the trial from 153 to 182 checks, plus five native probes (about 2,100 lines). The local and stream tests share the global gate and all set it to a local page, so they pass in parallel today; a test that sets it to `None` would make them flaky (T1).

## Critical issues
- None.

## Important improvements
- [x] I1. Fixed in Phase 09 (plan evidence, row I1; trial `browser.html-restore-missing`). A restored Browser Preview whose local file or access root is gone comes back blank, with the empty-browser prompt, losing the path. `BrowserPanel::restore` (`app/src/panels/browser.rs:180`) does `local::view_url(&file, &root).ok()`, and a failed canonicalize gives `None`. R2.3 asks for the path, the error and Retry or Open externally. Example: preview `site/index.html`, quit, rename `site`, relaunch: the right dock shows "Type an http or https address above". Fix: keep the file and root on the panel when the URL cannot be built, set `LoadState::Failed` with the reason, and let Retry rebuild the URL; add a trial check beside `browser.html-relaunch`.
- [x] I2. Fixed in Phase 09 (row I2; trial `browser.html-root-owner`). The access root is the outermost folder of every project, not of the page's project. `preview_local` passes `self.folders(cx)` (all projects' items) to `local::access_root` (`app/src/workspace/browser.rs:64`). R3.4 says the containing project folder. Example: project A holds `~`, project B holds `~/src/repo`; previewing `~/src/repo/demo.html` from B gives the page a root of `~`, so its scripts can read `~/.ssh` through `/TOKEN/.ssh/...` and send it anywhere. Fix: compute the owner first (`page_owner`) and pass only that project's folders, falling back to the file's folder; add a unit test with nested folders in two projects.
- [x] I3. Fixed in Phase 09 (row I3; trial `browser.media-pause-on-hide`, probe `media.hidden-silenced`; macOS code not compiled here). Hiding a saved HTML page pauses only `<video>`/`<audio>` elements in its top document. `player::PAUSE_SCRIPT` misses `new Audio()` objects not in the DOM, Web Audio, and media in iframes, so a game or audio mockup keeps sounding after a project switch or under a dialog. Player pages are unaffected. Fix: also mute the page while hidden (`webkit_web_view_set_is_muted` on Linux; `setAllMediaPlaybackSuspended` or `pauseAllMediaPlayback` on macOS) and unmute on reveal; R4.5 then holds for sound, and the probe gets a Web Audio fixture.

## Cleanup opportunities
- [x] D1. Fixed in Phase 09 (row D1; test `the_file_sent_is_the_one_checked_inside_the_root`). `Body::File` carries a path that `stream::reply` opens again after `local::read` checked it (`app/src/panels/browser/stream.rs:153`). Carry the opened `File` instead: one open, no window between the root check and the read.
- [x] D2. Fixed in Phase 09 by amending R5.4 to keep the cursor's line (row D2). Clear Terminal keeps the cursor's line (`clear_term`, `app/src/sessions/terminal.rs:747`), which can be the tail of earlier output, while R5.4 says the visible screen is cleared. Either amend R5.4 to "except the cursor's line" or clear it too; the prompt is redrawn on the next Enter either way.
- [x] D3. Fixed in Phase 09 (row D3; test `back_and_forward_approve_only_the_navigation_they_start`). `Native::back`/`forward` set `history`, which approves the next local navigation, even when there is nothing to go back or forward to; the flag then waits for whatever local navigation comes next. Low risk (a web page would still need a root's token), but the approval should be tied to the request: clear the flag if no load starts within a short time, or only set it when the engine reports it can go back or forward.
- [x] D4. Fixed in Phase 09 (row D4; test `only_a_meta_tag_declares_an_html_pages_charset`). `local::content_type` drops the UTF-8 charset whenever the word `charset` appears in the first 1 KiB, including in a comment or script. Match `<meta charset` and `http-equiv` only.
- [x] D5. Fixed in Phase 09 (row D5; trial `browser.html-diff-offer`). The browser's tab menu offers Show changes for every local page (`menu_items`), not only when a text diff applies (R2.2). Offer it only for a file in a repository with changes, as Projects does.
- [x] D6. Fixed in Phase 09 (row D6; test `a_failed_opener_is_reported_while_its_background_program_runs`). `run_opener_arg` reads the opener's stderr to its end after a failure; an opener that started a background program before failing keeps that pipe open, and the opener thread never returns, leaving the asset tab "Opening…". Read with a short limit or a timeout.
- [x] D7. Fixed in Phase 09 (row D7). Stale text: `TODO.md` says "all seven phases" (there are eight), the plan's "Coverage and review gate" section still says "Review this plan before implementation", and `app/src/bin/trial.rs:3` says "3 of 128" checks (now 182).

## Technical debt register
- [-] T1. Deferred to the owner named below. Process-global serving and page state (`local::ROOTS`, `GATE`, `stream::PORT`, `REPORT`, `native::ACTIVE`, `PARKED`). Correct for one window and one browser; a second window, a second browser or the UI/daemon split would need it moved onto a per-window object. Tests share `GATE`. Owner: the daemon-architecture cycle.
- [-] T2. Deferred to the owner named below. A previewed local page runs its own scripts with network access and read access to its whole root (R3.4 by design). Nothing tells the owner that previewing untrusted HTML is running it. Owner: decide whether an untrusted-folder warning or a narrower default root (the file's folder) belongs in a later spec.
- [-] T3. Deferred to the owner named below. `stream` spawns one thread per connection with no cap; a local page can open thousands. Owner: the next spec that touches the browser; a small fixed pool or a connection cap.
- [-] T4. Deferred to the owner named below. `workspace/mod.rs` is 2,016 lines after this cycle. Owner: the next spec that touches the workspace.
- [-] T5. Deferred to the owner named below. Linux keeps one shared WebKit context and one parked page for the process, so the network process and one page's memory persist after the browser closes. Accepted in Phase 08; macOS still releases. Owner: revisit if WebKitGTK fixes teardown or Wry's teardown order is changed.

## Resolution
- Phase 09 of the plan fixed I1–I3 and D1–D7; its Evidence table has one row per item with the fix and its regression check. Not yet committed.
- Verified on Ubuntu after the fixes: 340 unit tests; clippy at the 12 baseline warnings; full trial 182/185 in both runs, identical, only the 3 declared failures; `media-probe` 15/15.
- D2 changed the spec: R5.4 now says Clear Terminal keeps the cursor's line.
- I3's macOS path (`pauseAllMediaPlayback` on hide) was not compiled here; `mac-check.sh` runs it through `media-probe`.
- T1–T5 stay deferred to the owners named in the register.

## Go / no-go recommendation
- Go for using and merging the work on Ubuntu: I1 to I3 are fixed (see Resolution).
- No-go for declaring spec 009 complete: its acceptance requires macOS native evidence, and the owner's hands-on checks (sound, pointer interaction, native typing, real opener launch, tab menus over the page, drag feel, 200% scaling, appearance) are not run.

## User gate
- Review the Phase 09 changes, the plan's Phase 09 evidence and the Resolution above, then commit if you accept them.
- Remaining for spec 009 acceptance: `scripts/mac-check.sh` on a Mac and the owner's hands-on checks (plan, Phase 07 evidence).
- Example prompt once macOS evidence exists: `Use the human-gated-spec-driven-ai-development skill to final-review for 009-previews-spec.md and 009-previews-plan.md`
- Or start the next cycle: `Use the human-gated-spec-driven-ai-development skill to review-spec for specs/010-<label>-spec.md`
