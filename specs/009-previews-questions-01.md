# Questions for 009-previews

The working spec is [009-previews-spec.md](009-previews-spec.md). All three
explicit answers are folded into it; this file preserves the clarification
history. The [implementation plan](009-previews-plan.md) is ready for review.

## Context checked

- `app/Cargo.toml` and `app/src/main.rs`: GPUI Kit 0.8.1 pins `gpui-pre`
  0.3.10; startup currently selects the platform automatically. The requested
  X11/XWayland change is already in the draft, not another approval question.
- `app/src/workspace/mod.rs`, `workspace/focus.rs`, `picker.rs`: new-project
  creation does not set the focus project's ID; selecting a profile always
  enters directory selection. These are the two bounded TODO wins included.
- `app/src/documents.rs`, `panels/file.rs`, `panels/file/preview.rs`: documents
  own buffers, Markdown previews unsaved text, relative images/links are
  resolved locally, and saving checks for external changes. HTML has no viewer.
- `specs/008-tabs-spec.md` and its completed plan: center/bottom tabs are
  project-filtered; the right dock is not. Native child-view visibility cannot
  simply be assumed to follow the existing tab filter.
- Local examples exist at `~/src/audio-studio/mockups/voice-studio-concept.html`
  and `~/src/cybergyre/art/palettes/palette-review.html`. The latter loads
  three.js and fonts from HTTPS sources. External assets are therefore part
  of the draft's compatibility target, not a hypothetical extra.

## Must answer

### Q1 — Where should the first embedded browser live?

The [WebView guide](https://gpui-kit.com/docs/webview/) documents overlay and
clipping limits on `gpui-pre`. Existing dock behavior does not settle whether
temporary webview hiding or a separate window is acceptable to you.

**Recommend:** one reusable Browser Preview panel in the right utility dock,
with source in the center. It is not draggable into ordinary tab groups.
Opening another page replaces its content. Hide the native webview while an
application popup/dialog could overlap it, then restore it. In focus mode,
switching away from its owning project hides it without navigating or reloading.

**If wrong:** choose a separate preview window or broader browser tab support;
either changes layout, ownership and focus work. A GPUI backend migration is
not assumed. The right-panel approach still needs native-window verification.
> Decision: Use the recommendation.  Eventually I would like the ability to toggle back and forth from source and preview like we can with markdown, but I can live with a right panel browser for now.

### Q2 — Should HTML preview show saved contents or unsaved editor contents?

Markdown currently renders the unsaved buffer. HTML additionally executes
scripts and loads related files, so matching that behavior requires an explicit
buffer-serving policy; the existing Markdown code does not decide it.

**Recommend:** saved HTML for this cycle. Show “Previewing saved file” when its
source is dirty. Explicit Reload rereads the main file and linked assets;
saving that HTML source in Scryne refreshes its open preview. Agent/external
changes are picked up on Reload, preserving the page's interactive state until
then. No unsaved overlay for linked scripts/styles and no automatic whole-tree
watch/reload yet.

**If wrong:** live preview needs unsaved-buffer routing and a reload/debounce
policy, and may repeatedly reset JavaScript state while you type.
> Decision: Use the recommendation.

### Q3 — Does local media keep playing when its panel is hidden?

The current image panel and tab visibility rules provide no playback policy.
Audio Studio work makes listening while editing a plausible requirement.

**Recommend:** hiding a media panel, including switching projects in focus
mode, pauses it; revealing it leaves it paused at the same position. Opening,
restoring and reloading also remain paused. Closing stops playback.

**If wrong:** background playback needs an always-reachable playing indicator
and pause action so hidden audio can be found and stopped. Choose that if
listening while editing is part of this first cycle.
> Decision: Use the recommendation.  I hate having to hunt for the mysterious playing video or sound among all my tabs.

## Technical risks for planning, not user questions

- [gpui-video-player's manifest](https://github.com/cijiugechu/gpui-video-player/blob/main/Cargo.toml)
  pins `gpui-pre` 0.3.9, unlike Scryne's 0.3.10. Dependency resolution/API checks
  must establish a compatible release or a narrow maintained patch before
  native integration. The owner also accepts an embedded-browser media player
  if necessary. That alternative must demonstrate required formats on both
  platforms; it is not permission to report MKV support without decoding it.
  Audio-only behavior and codec installation need actual validation; the
  upstream README's minimum-version prose is not enough.
- A browser-backed media player shares the isolated Browser Preview surface;
  moving to another item stops that playback. Keeping native media panels
  separate remains possible with the native engine. If browser decoding cannot
  meet the required fixtures, record the limitation rather than treating Open
  externally as successful embedded playback.
- XWayland enables this embedding path; it does not guarantee correct overlays
  or fix the existing horizontal artifacts. Installation changes are distinct
  from testing the same installed executable under XWayland.
- The file viewer router, external-open action and webview lifecycle are part
  of this cycle. Wide diffs, dock movement, data viewers and daemon extraction
  remain separate work. No application code has been changed in this stage.

## How to answer

Under each question add `> Decision: accept recommendation`, or write the
behavior you want after `> Decision:`. Use `> Question:` for a clarification.
Blank answers remain unresolved.

Then run:

`Use the human-gated-spec-driven-ai-development skill to fold-questions from 009-previews-questions-01.md into 009-previews-spec.md.`

## Fold result

- Q1 accepted: one reusable right-dock browser, center source, restricted
  dragging, temporary hiding for overlapping UI and project-focus hiding.
  The desired future Markdown-like same-panel Source/Preview toggle is retained
  in TODO; it is not part of this cycle.
- Q2 accepted: saved HTML and linked assets, a dirty-source notice, refresh on
  main-source save, and explicit Reload for external changes.
- Q3 accepted: hidden media pauses, revealing does not resume, closing stops.
- No recommendations were overridden, no questions remain unanswered, and no
  further question set is required. Review the working spec, then run
  `generate-plan` for `009-previews-spec.md` if it matches the intended behavior.

## Post-plan decision: browser-based media (2026-11-09)

Phase 01 built `gpui-video-player` 0.1.3 against the Kit's GPUI through a
vendored repin. It decoded and sought MP4 and MKV, but it has no controls, starts
playing while opening, cannot open audio-only files, only logs decode errors,
and assumes unpadded frame rows: a 322-pixel-wide video panicked a debug build
and would draw skewed in release. WebKitGTK's own `<video>`/`<audio>` played
and sought MP4, MKV and WAV and rejected a corrupt file, with standard controls.

> Decision: Use browser-based media only. The owner accepts that macOS does not
> play `.mkv`, `.flv` or `.ogv`; the goal is more media formats and web
> previews, and the browser gives media for free with less to install and
> support.

Folded into the spec (R1.2–1.3, R2.2 table, R2.4, R3.10, R4.1, R4.5,
Acceptance). The vendored player and the GStreamer dependency were removed.
