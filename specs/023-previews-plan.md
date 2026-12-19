# Plan 023-previews

Spec: [023-previews-spec.md](023-previews-spec.md).
Status: Phases 01–08 complete (2026-12-19); Phase 09 is the developer's. Approved for implementation by the developer's instruction to plan and implement the whole spec in one run (2026-12-19).

## Run rules

Phases 01–08 run one at a time, each in a fresh subagent, with a commit at
each phase's end; Phase 09 is the developer's.

- Pass all nine checks in `AGENTS.md` before marking a phase complete,
  the wasm32 builds, the Windows cross-build and `cargo audit` included.
- Phase 01 sets protocol 0.4 and `scryned` 0.4.0. Later phases change the
  0.4 contract without another bump, and each updates
  `docs/scryned-protocol.md` for its own change, so
  `scryne-protocol/tests/golden.rs` decodes every example.
- New crates, daemon only unless named: `zip` (deflate only, no default
  features), `tar`, an xz reader and a zstd reader (Phase 01); a YAML
  parser that keeps key order (`scry`, Phase 04); `csv` (`scry`, Phase
  05). Prefer pure-Rust decoders. Each passes `cargo deny check
  licenses` with no new license in `deny.toml`. Stop and report if any
  other crate seems needed.
- The daemon runs `pdftoppm`, `ffmpeg` and `ffprobe` as programs, found
  with `detect::lookup`; it never installs anything.
- Tests never touch the developer's daemon, home or installed programs.
  A test that needs a preview tool skips when it is missing, unless
  `SCRYNE_TEST_REQUIRE` names it.
- New seams, each documented where its variable is read:
  `SCRYNED_TEST_HIDE_TOOLS` (Phase 02), a comma-separated list of tool
  names the daemon treats as missing.
- Daemon behaviour is tested in process in `app/crates/scryned/tests/`
  (new `previews.rs`). Tests needing the tools, and client and TUI
  tests, go end to end in `app/integration-tests/tests/` (new
  `previews.rs`); model tests sit beside their module. Visible states
  get review captures in the three themes of `tests/captures.rs`.
- Change an existing test's expected text only where the output itself
  changed; Evidence lists each.
- Each phase ends with an Evidence block: modules changed, tests added,
  test count, check results, deviations, and developer observations
  added to Phase 09.
- An agent never marks a developer observation passed, and an
  observation never stops the run.

## Gaps

- `app/crates/scry/src/tui/docview.rs:645`: every opened document is read whole up to 16 MiB; archives, PDF and media must not be.
- `app/crates/scry/src/tui/docview.rs:1617`: a binary file's Source draws a sentence; the switch has no unavailable state for it.
- `app/crates/scryne-protocol/src/methods.rs:1947`: `file.read` is the only content method; 0.4 adds `file.archive` and `file.preview`.
- `app/integration-tests/src/require.rs:7`: the required-program list has no preview tools, and `scryned`'s own tests cannot use it.
- The spec bounds no archive listing; Phase 01 sets the bound under "Availability and resource limits".

## Phase 01 - Protocol 0.4 and archive listings

Goal: `scryned` and every client speak 0.4, and `file.archive` lists an archive's entries on the daemon.

### Tasks
- [x] `VERSION` 0.4 (`types.rs`), `scryned` 0.4.0, and every 0.3
      reader of version output: `rows.sh`, `rows.ps1`, `run.rs` tests,
      `tests/conformance.rs`, `scryne-client` `wasm.rs`, Node
      `scryne.ts`, `a04.ts` and `wasm-host.mjs`.
- [x] `scryne-protocol`: `file.archive`, a query paged as `file.list`:
      params `file`, `expectedRevision?`, page fields; each page carries
      the archive's `FileVersion` and entries `{segments, kind, length,
      modifiedAt}`, in archive order. Errors: `unsupported` for an
      unknown format, `conflict` for a stale revision.
- [x] `scryned` `files/archive.rs`: zip, tar, tar.gz, tgz, tar.xz,
      tar.zst, by extension then by magic bytes; reads the listing only,
      streaming, and stops at 100,000 entries with `truncated: true`.
- [x] Docs: Status and evolution say 0.4; `file.archive` under Files;
      the bound under "Availability and resource limits"; an example
      exchange.

### Acceptance criteria
- `scryned/tests/previews.rs`: each format lists its fixture's entries
  with sizes and dates (fixtures built in the test with the same
  crates); a truncated listing; an unknown format is `unsupported`.
- `connection.rs`: a 0.3 client gets `-32002` with both versions.
- `tests/conformance.rs`: the Node clients and the WebAssembly host pass
  against 0.4.

### Out of scope
- The TUI tree (Phase 06).

### Risks / blockers
- An xz or zstd crate that does not cross-build for `windows-gnu`; stop
  and report rather than vendoring C.

### Evidence

Modules changed:
- `scryne-protocol`: `types.rs` (`VERSION` 0.4), `methods.rs`
  (`FileArchive`, `ArchiveEntry`, `ArchivePage`; `file.archive` a query,
  77 methods), module docs `lib.rs`, `rows.rs`.
- `scryned`: new `files/archive.rs` (format by name, then by first bytes;
  zip central directory, tar streamed through gzip, xz or zstd; 100,000
  entries then `truncated`; the last four listings kept by revision),
  `files/mod.rs` (`Files.archives`), `files/calls.rs` (`archive`, the
  snapshot from the revision), `server/dispatch.rs` (`page_in`, which
  `page_of` now uses; the `file.archive` arm), `Cargo.toml` 0.4.0 and the
  crates `zip` 9 (deflate only), `tar` 0.4, `flate2` 1, `lzma-rust2` 0.26
  (xz reader; `encoder` in dev-dependencies for fixtures) and `ruzstd` 0.9,
  each pure Rust with a comment.
- Version readers: `rows.sh`, `rows.ps1`, Node `scryne.ts` (`PROTOCOL`
  0.4); `a04.ts`, `wasm-host.mjs`, `wasm.rs` and `tests/conformance.rs`
  read the version from the core and needed no change.
- Docs: `scryned-protocol.md` (Status, Types and evolution, light profile,
  Page fields, `file.archive` row, rules and exchange under Files, the
  bound after the limit table, initialize exchanges at 0.4),
  `README.md`, `app/README.md`, `tui-design.md` (protocol 0.4),
  `tui-walkthrough.md` scenarios 16 and 17 (0.4 outputs, 0.5 as the other
  version), `captures/README.md`.

Tests added:
- `scryne-protocol` `methods::tests::file_archive_takes_a_file_and_pages_entries_with_the_version`.
- `scryned` `files::archive::tests::the_name_decides_before_the_first_bytes`,
  `paths_become_names_and_times_stay_in_range`, `a_tar_stops_at_its_bound`.
- `scryned/tests/previews.rs` (new):
  `each_format_lists_its_entries_with_sizes_and_dates` (zip, tar, tar.gz,
  tgz, tar.xz, tar.zst, and two named by no extension),
  `pages_follow_the_revision_and_a_change_conflicts`,
  `a_listing_stops_at_its_bound_and_says_so` (100,001-entry zip),
  `an_unknown_format_is_unsupported_and_a_broken_archive_corrupt`.
- `scryned/tests/connection.rs`
  `a_version_mismatch_names_both_versions_after_authentication` now sends
  a 0.3 client first and checks `-32002`, both versions and its message.
- `tests/conformance.rs` unchanged; its Node and WebAssembly cases pass
  against 0.4.

Test count: 1317 before, 1325 after (`cargo test --workspace`, Linux).

Expected text changed, each because the output changed:
- Initialize fixtures in `scryned/tests` (`attention`, `availability`,
  `connection`, `daemon`, `files`, `git`, `host`, `profiles`, `settings`,
  `shared_state`, `terminals`) send 0.4.
- `tests/cli.rs`, `tests/install.rs`: `scryned 0.4.0`, `protocol 0.4`,
  and the seam's newer release `0.4.9` (0.3.9 would now be older).
- The "other version" moved from 0.4 to 0.5 in `tests/protocol.rs`,
  `navigator.rs`'s band test, `scryne-client` `connection.rs`'s mismatch
  test and capture `36-protocol`.
- `methods.rs` `every_method_has_a_class`: 76 methods to 77.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1325); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, none from the new crates);
`cargo deny check licenses` pass, no license added.

Deviations:
- Errors the plan did not name: a known format whose bytes do not read
  is `io` with `details.reason` `"corrupt"`; a compressed stream needing a
  window over 128 MiB is `unsupported`; a file larger than
  `fileObservationBytes` is `limit`, as `file.stat`. A compressed stream
  recognized only by its first bytes that holds no tar is `unsupported`.
- `version` is a full observation (the archive is hashed once per
  revision), and a minted `expectedRevision` is checked by metadata as
  `file.read` does; the listing is read on a second open and its stamp
  checked before and after (`unstable` on a change).
- Every page carries `total` (entries listed) and `truncated`; the
  snapshot is derived from the revision, so a stale cursor is
  `historyLost`.
- Zip times record no zone and are read as UTC; tar hard links,
  devices and pipes are `other`; non-UTF-8 tar names are `unix-bytes`.
- The 100,000-entry bound is documented after the limit table, not as a
  row in it: it is not a `limits` key.

Developer observations added to Phase 09: none.

## Phase 02 - PDF and media previews on the daemon

Goal: `file.preview` returns a PDF's first page, a video's frame and an audio file's details, cached per workspace.

### Tasks
- [x] `scryne-protocol`: `file.preview` params `file`,
      `expectedRevision?`, `width`, `height` (pixels, bounded); result
      the `FileVersion`, `details` (`pages?`, `durationMs?`, `width?`,
      `height?`, `codec?`, `tags?`) and `image?` as a PNG stream, as
      `file.read` returns bytes. `unsupported` data names the missing
      `tool`.
- [x] `scryned` `previews/`: `pdftoppm -f 1 -l 1 -png -scale-to`, page
      count from `pdfinfo` (the same package) when present, else from
      the PDF's page tree `/Count`; `ffprobe -show_format -show_streams` as JSON; `ffmpeg -ss`
      at a tenth of the duration, one frame, scaled to fit. A timeout
      ends a tool that hangs.
- [x] Cache under `state/previews/<workspace>/`, keyed by revision and
      requested size, 256 MiB per workspace, least recently used evicted
      first.
- [x] Seam `SCRYNED_TEST_HIDE_TOOLS` (`paths.rs`).
- [x] `require.rs` learns `pdftoppm`, `ffmpeg`, `ffprobe`; CI's Linux
      job installs `poppler-utils ffmpeg` and requires them.
- [x] Docs: `file.preview`, the cache, an example.

### Acceptance criteria
- `scryned/tests/previews.rs`: with a tool hidden, `unsupported` names
  it; a cache unit test hits by revision and size and evicts past a
  small budget.
- `integration-tests/tests/previews.rs`: a PDF fixture gives a PNG and
  its page count, a video (made by `ffmpeg` in the test) gives a frame
  and duration, audio gives duration, codec and tags; a second request
  is served from the cache.

### Out of scope
- Drawing them (Phase 06).

### Risks / blockers
- `pdfinfo` may be absent where `pdftoppm` is present; the page count
  must not need it.

### Notes
- A test fixture PDF is a small hand-written file under
  `integration-tests/fixtures/`.

### Evidence

Modules changed:
- `scryne-protocol` `methods.rs`: `FilePreview` (width and height
  1..`PREVIEW_PIXELS` = 4096), `PreviewDetails`, `Preview`; `file.preview`
  a query, 78 methods.
- `scryned`: new `previews/` — `mod.rs` (`Previews` on `Shared`; the
  handler: observe, cache, make with at most two at once, check the file
  unchanged, keep, announce the PNG as `file.read` does), `tools.rs`
  (`Finder`: login `PATH`, then the daemon's, hidden names never found;
  `run`: no input, bounded output, killed at 60 s; `missing` is
  `unsupported` with `details.tool`; Windows paths lose `\\?\`),
  `pdf.rs` (`pdftoppm` arguments fitting the page by its longer side from
  `pdfinfo`'s page size, else `-scale-to` the box's shorter side; `pdfinfo`
  parsing; the page tree's largest `/Type /Pages` `/Count`; decimals read
  as thousandths without floats), `media.rs` (`ffprobe` JSON to details:
  video unless only cover art, tags bounded; `ffmpeg` frame arguments,
  scaled down only, through `file:`), `cache.rs` (one file per entry under
  `state/previews/<workspace>/`, LRU by use, order kept in file mtimes,
  256 MiB budget). `paths.rs` (`test_hide_tools` from
  `SCRYNED_TEST_HIDE_TOOLS`), `server/mod.rs` (`Adapters.hidden_tools`,
  `Shared.previews`), `daemon.rs` (passes and logs the seam),
  `server/dispatch.rs` (the arm), `files/{calls,archive,observe}.rs`
  (`blocking`, `download`, `credit`, `current`, `opened` now `pub(crate)`).
- `integration-tests`: `require.rs` names the preview tools;
  `fixtures/previews/two-pages.pdf` (hand-written, 650 bytes, binary in
  `.gitattributes`); `world.rs` and every test-built `Paths`/`Adapters`
  gain the new empty field.
- CI: both Ubuntu jobs install `poppler-utils ffmpeg` and require
  `pdftoppm pdfinfo ffmpeg ffprobe`.
- Docs: `scryned-protocol.md` (Status, light profile, evolution, the
  `file.preview` row, rules, details table, cache, three exchanges, the
  bounds after the limit table), `platform-testing.md` (the variable, the
  Ubuntu runner row, `tests/previews.rs`).

Tests added:
- `scryne-protocol` `methods::tests::file_preview_takes_a_bounded_size_and_gives_details_and_an_image`.
- `scryned` `previews::pdf::tests` (4), `previews::media::tests` (3),
  `previews::tools::tests::hidden_names_are_a_comma_list`,
  `a_run_is_bounded_in_output_and_time` (Unix: overflow, a hung tool
  stopped at its timeout, a vanished program).
- `scryned/tests/previews.rs`: `a_tool_the_host_lacks_is_unsupported_naming_it`
  (pdftoppm by name and by first bytes, ffprobe; a stale revision
  conflicts first; sizes 0 and 4097 are `-32602`),
  `the_cache_hits_by_content_and_size_and_evicts_the_least_recently_used`
  (also: an entry over the budget is not kept; a new cache reads the old).
- `integration-tests/tests/previews.rs` (new):
  `a_pdf_gives_its_first_page_and_its_page_count` (640×320 and 100×50
  PNGs, two pages; with `pdfinfo` hidden, two pages from the page tree),
  `a_video_gives_a_frame_and_its_details_and_audio_its_details` (2000 ms,
  64×48 mpeg4, frame not scaled up, 32×24 scaled down; flac 1500 ms with
  title and artist, no image), `a_second_request_is_served_from_the_cache`
  (a daemon restarted with every tool hidden serves the same page and
  frame; another size names `pdftoppm`). All ran here, none skipped.
- `paths.rs` `overrides_win_…` checks the seam.

Test count: 1325 before, 1340 after (`cargo test --workspace`, Linux).

Expected text changed: `methods.rs` `every_method_has_a_class`, 77
methods to 78.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1340); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, unchanged); `cargo deny check
licenses` pass. No crate added.

Deviations:
- `file.preview` takes `credit?`, as `file.read` does, so a client
  needs no `stream.credit` before a small image flows.
- The cache key is the file's SHA-256 (which its revision binds) with the
  size, not the revision itself: revisions are minted per incarnation, so
  a revision key would miss after every restart.
- Errors the plan did not name: a failing tool is `io` with
  `details.reason` `"tool"`; a tool past 60 s is `deadline` with
  `details.tool`; a file `ffprobe` reads no video or audio in is
  `unsupported` without a `tool`; an image over `fileChunkBytes` is
  `limit`; a file changed meanwhile is `unstable`.
- A PDF is known by `.pdf` or `%PDF-`; anything else goes to `ffprobe`,
  so a hidden or missing `ffprobe` names `ffprobe` for any non-PDF file.
- CI and `require.rs` also name `pdfinfo` (the PDF test needs it; it
  comes with `poppler-utils`).

Developer observations added to Phase 09: none.

## Phase 03 - Binary files and the fallback

Goal: a binary file has Source unavailable and shows in Preview, and every unshowable file draws the one-line fallback.

### Tasks
- [x] `document.rs` `Format` gains `Data`, `Table`, `Archive`, `Pdf`,
      `Video`, `Audio`; formats added later draw the fallback until
      their phase.
- [x] The presentation switch shows Source unavailable for a binary
      file, its reason `binary file` in the status line on hover; a
      binary file opens in Preview. Diff says there is no text to
      compare.
- [x] `tui/fallback.rs`: icon, reason, `[ Source ]` for text files,
      `[ Open in default app ]`; cut with `…`, full reason on hover.
      Reasons: too large, unknown binary, missing tool (naming it), no
      images (half-block shown), read error.

### Acceptance criteria
- Model tests per spec Acceptance 2, and the fallback cut at narrow
  widths with its full reason on hover.

### Out of scope
- A hex Source view (a `TODO.md` candidate, Phase 08).

### Evidence

Modules changed:
- `scry` `tui/document.rs`: `Format` gains `Data`, `Table`, `Archive`,
  `Pdf`, `Video`, `Audio` (`format_of` by extension; `.tar.gz`,
  `.tar.xz`, `.tar.zst` by name); `Format::previews` (Markdown and
  images only, until Phases 04–06); `Content` finds `binary` once;
  `Document.unshown`, the fallback's reason for a file too large or not
  read.
- `tui/fallback.rs` (new): `Reason` (too large, binary, missing tool
  naming it and the workspace, no images, unreadable) and its one-line
  text; `grouped` (`48,213`); `layout`: icon and reason cut with `…`,
  then `[ Source ]` and `[ Open in default app ]`, Source giving way
  first, then Open, so the reason keeps twelve cells.
- `tui/docview.rs`: `presentation_of` opens a binary file in Preview and
  never in Source; `fallback_of` (binary bytes anywhere but an image's
  Preview, too large, unreadable); `draw_fallback`, `fallback_said`,
  `fallback_click`; Diff says `binary: no text to compare` for binary
  content too; `draw_source`'s binary sentence removed.
- `tui/actions.rs`: Show Source refused for a binary file with
  `binary file`; Show Preview allowed for one. `tui/editing.rs`:
  `shows_source` by `Format::previews`. `tui/app/mouse.rs`:
  `Hit::Fallback` hovers, names its part (the reason whole) and clicks
  (Show Source, Open in default app through `invoke`).
- `tui/icons.rs`: `tsv`, `tgz`, `zst`, `mov`, `mkv`, `webm`, `flac`,
  `ogg`, `m4a` take the existing CSV, archive, video and audio icons.

Tests added:
- `fallback::tests` (4): each reason's text, grouped numbers, the wide
  line, the narrow cut and buttons giving way (ASCII `...` too).
- `document::tests::formats_are_known_by_extension_and_a_tar_by_its_compression`.
- `docview::tests::a_binary_file_has_no_source_and_an_unknown_type_shows_the_fallback`
  (spec Acceptance 2: Preview, Source dim with `Source: binary file` on
  hover, click and Show Source refused, the fallback with Open and no
  Source, Open's hover and click, Diff's note),
  `formats_with_previews_still_to_come_show_the_fallback_when_binary_and_source_when_text`,
  `the_fallback_is_cut_to_fit_and_names_its_reason_whole_on_hover`
  (40, 60 and 80 columns).

Test count: 1340 before, 1348 after (`cargo test --workspace`, Linux).

Expected text changed: `docview::tests::an_image_file_previews_as_a_picture_and_source_says_it_is_binary`
became `…_and_has_no_source`: Source is unavailable for an image now
(spec Binary files 2), where it drew `A binary file of …`.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1348); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, unchanged); `cargo deny check
licenses` pass. No crate added.

Deviations:
- `Data` and `Table` files are text, so until Phases 04 and 05 they
  keep Source with Preview unavailable, as before, rather than draw the
  fallback; archives, PDFs and media are binary in practice and draw it
  (`A binary file of a type Preview does not show`) until Phase 06.
- A file too large or not read draws the fallback in Source as in
  Preview (neither has text); its reason text replaces the old
  `… past the 16 MiB document limit; Open in default app or Copy path`
  sentence.
- Keyboard: the buttons are the palette's Show Source and Open in
  default app; the line has no focus of its own.
- `[ Source ]` is built and laid out but has no reason that reaches it
  until a text file's preview can fail (Phases 04–06), as with the
  missing-tool and no-images reasons.

Developer observations added to Phase 09: none.

## Phase 04 - JSON, YAML and TOML

Goal: data files show formatted, highlighted and foldable in Preview, with parse errors placed.

### Tasks
- [x] `tui/data.rs`: parse to one ordered tree (`serde_json` with
      `preserve_order`, `toml_edit`, the YAML crate), format in the
      file's own syntax, highlight through `highlight.rs`.
- [x] `▸`/`▾` per object and array in `gutter`; a click, or Enter with
      the Preview caret on its line, folds and unfolds.
- [x] A parse error shows its line and column, then the source.
- [x] Above 16 MiB, the fallback says too large to format.

### Acceptance criteria
- Model tests per spec Acceptance 1 for each format: key order kept,
  fold and unfold, error position.

### Risks / blockers
- Folding state must survive a Following file refresh where the path
  still exists.

### Evidence

Modules changed:
- `scry` `tui/data.rs` (new): `Syntax` by extension; `format` to
  `Formatted` lines with their source bytes and fold paths (`/` then each
  key or index, escaped as a JSON pointer; YAML paths start with the
  document's index). JSON is checked by `serde_json` (its error's line,
  column and message), then walked for each value's bytes; YAML from
  `saphyr-parser` events (character positions turned to bytes; nesting
  past 128 is an error); TOML from `toml_edit::Document` spans (values
  and dotted keys first, then `[table]` and `[[array]]` headers one level
  in). Scalars as written on one line, else double-quoted. `render`:
  the gutter marker (`▾`/`▸`, `v`/`>` in ASCII) in `gutter`, then the
  line highlighted through `highlight::lines`, as one code block so wide
  lines scroll sideways; a parse error lays out `Not valid JSON at line
  L, column C: …`, a blank line, then the source with exact bytes.
- `tui/markdown.rs`: `Rendered.folds` (piece to fold path).
- `tui/render.rs`: `Work::Data`. `tui/document.rs`: `Format::previews`
  takes `Data`; `Format::opens_in_preview` (Markdown, images);
  `Document.folded`, which a refresh keeps. `tui/fallback.rs`:
  `Reason::TooLargeToFormat`.
- `tui/docview.rs`: the data Preview job (stamped by generation, width,
  folds, glyph set and theme); drawn as Markdown's Preview; `fallback_of`
  gives too large to format past `FORMAT_LIMIT` (16 MiB) with `[ Source ]`
  when the text is there, and for a file not read for its size; status
  `formatted, read only · Source edits the file`.
- `tui/editing.rs`: data Preview keys (cursor and selection, Enter folds,
  nothing edits); a click on the marker's two cells folds; Copy allowed.
  `tui/find.rs`, `tui/goto.rs`: Find in Preview and Go to line work on
  data files (Go to line lands on the formatted line showing that source
  line). `tui/screen.rs`: the status hint. `tui/actions.rs`: Show
  Preview's refusal names data files.
- `scry/Cargo.toml`: `saphyr-parser` 0.4 (MIT or Apache-2.0, pure Rust,
  deps `arraydeque` and `thiserror`), with a comment.

Tests added:
- `data::tests` (6): JSON, YAML and TOML formatted in key order with
  their fold paths, folded and unfolded, line sources; parse errors'
  line and column in each syntax and the nesting bound; the layout's
  gutter, ASCII markers, error line then source; toggling and the stamp.
- `docview::tests::a_data_file_previews_formatted_and_folds_by_click_and_enter`
  (key order, read only, a click on the marker folds and on the text does
  not, the fold kept through a refresh, Enter unfolds and folds, Enter
  off a marker, Copy, Find and Go to line allowed, rendered edits refused,
  Source as written), `a_data_file_that_does_not_parse_shows_where_then_its_source`
  (and YAML and TOML in Preview),
  `a_data_file_past_the_limit_shows_the_fallback_too_large_to_format`.
- `fallback::tests::each_reason_says_why_in_one_line` gains the new reason.

Test count: 1348 before, 1357 after (`cargo test --workspace`, Linux).

Expected text changed: `document::tests::formats_are_known_by_extension_and_a_tar_by_its_compression`:
`Format::previews` now includes the three data files (and checks
`opens_in_preview` keeps Markdown and images).

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1357); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, unchanged); `cargo deny check
licenses` pass, no license added.

Deviations:
- A data file still opens in Source when no presentation was chosen;
  Preview formats it on the switch. The spec names no default, and data
  files (`Cargo.toml`, `package.json`, the daemon's settings) are edited
  as text daily; the formatted view is read only.
- JSON keeps its order by walking the checked text, not through
  `serde_json::Value` with `preserve_order`, so lines keep their source
  bytes and numbers stay as written; `serde_json` only checks and names
  the error.
- The YAML crate is `saphyr-parser` alone (events with spans), not
  `saphyr`'s tree. Comments, anchors on collections and tags are not
  shown; an anchored scalar and an alias show as written.
- TOML dotted keys show as written (`owner.name = …`); implicit parent
  tables get a header line of their own; inline tables open over lines.
- A folded line shows `{ … }`, `[ … ]` or `[table] …`, with no count.
- A data Preview is one code block, so a line wider than the view
  scrolls sideways with the bar after the last line, as a Markdown code
  block's does; the markers scroll with it.
- Folding has no palette command; Enter and the marker click are its
  ways in (spec Data files 1).

Developer observations added to Phase 09: none.

## Phase 05 - CSV and TSV tables

Goal: CSV and TSV show as a table of the first 1000 rows, with the notice row when cut short.

### Tasks
- [x] `tui/table.rs`: header on `surface.strip`, one-cell gaps,
      columns as wide as their widest shown cell up to a third of the
      view, cut with `…`.
- [x] Count every row; past 1000, the notice row spans every column,
      `text.muted`, and scrolling to the end reaches it.
- [x] Sideways scrolling for tables wider than the view, as Source.

### Acceptance criteria
- Model tests: a long column cut at a third; 1001 rows end with
  `Showing 1,000 of 1,001 rows · Source shows all`, reached by scrolling
  to the end; 1000 rows have no notice.

### Evidence

Modules changed:
- `scry` `tui/table.rs` (new): `Delimiter` by extension; `read` counts
  every record with the `csv` crate (no headers, ragged rows allowed;
  quoting on for CSV, off for TSV), keeping the header and the first
  1000 rows with each record's bytes, line breaks left out; `notice`
  (`Showing 1,000 of 48,213 rows · Source shows all`, grouped by
  `fallback::grouped`); `render` lays the table out as one block: the
  header in `title` on `surface.strip` (gaps and padding too, to the
  table's width), rows in `text`, a one-cell `│` gap (`|` in ASCII) in
  `divider`, columns as wide as their widest shown cell up to a third of
  the view, cut with `…` (`...` in ASCII), a field's line breaks and tabs
  drawn as spaces; past 1000 rows the notice in `text.muted`, its bytes
  the records not shown. A read error lays out as a data file's does.
- `tui/data.rs`: the error layout is `invalid`, shared with tables;
  `Problem::at` visible to `table.rs`.
- `tui/markdown.rs`: `Rendered.pinned`, a block whose sideways bar is on
  the view's bottom row. `tui/document.rs`: `Format::previews` takes
  `Table`; `Format::formatted` (Data, Table); `rows` puts no bar under a
  pinned block. `tui/render.rs`: `Work::Table` (bounded by
  `FORMAT_LIMIT`).
- `tui/docview.rs`: the table Preview job (stamped by generation, width,
  glyph set and theme); drawn as Preview, with `rows_area` leaving the
  bottom row to a pinned bar (hits stop above it); the status says
  `formatted, read only · Source edits the file`; `fallback_of` gives too
  large to format past 16 MiB for tables too.
- `tui/editing.rs` (caret keys and Copy for tables; Enter folds data
  files only), `tui/find.rs`, `tui/goto.rs` (Find in Preview and Go to
  line allowed), `tui/screen.rs` (the hint `↑↓ move the cursor · Shift
  selects · Ctrl+C copies`).
- `scry/Cargo.toml`: `csv` 1 (Unlicense or MIT, pure Rust; deps
  `csv-core`, `itoa`, `ryu`, `serde_core`), with a comment.

Tests added:
- `table::tests` (3): `records_are_read_with_their_bytes_quotes_and_ragged_rows`
  (CRLF, quoted fields with commas, quotes and line breaks, a blank line,
  ragged rows, TSV quotes as text, empty file);
  `a_long_column_is_cut_at_a_third_of_the_view_and_the_header_is_on_the_strip`
  (the layout's text, roles, record bytes, the pinned wide block, ASCII);
  `a_table_cut_short_ends_with_the_notice_and_one_shown_whole_has_none`
  (1001 rows end with `Showing 1,000 of 1,001 rows · Source shows all`,
  positions past the table land on it; 1000 rows have none).
- `docview::tests::a_csv_file_previews_as_a_table_and_scrolling_to_its_end_reaches_the_notice`
  (opens in Source, Preview laid out, status and hint, scrolling to the
  end shows the notice under row 1000, Go to line past the table lands
  on it, read only, Enter folds nothing, Find allowed, a 1000-row TSV has
  no notice), `a_wide_table_scrolls_sideways_with_its_bar_on_the_bottom_row`
  (the bar on the view's bottom row, none under the last line, the wheel
  scrolls the table, the notice reached above the bar),
  `a_table_past_the_limit_shows_the_fallback_too_large_to_format`.

Test count: 1357 before, 1363 after (`cargo test --workspace`, Linux).

Expected text changed: `document::tests::formats_are_known_by_extension_and_a_tar_by_its_compression`:
`Format::previews` now includes `rows.csv` and `rows.TSV`, and the test
checks `formatted`.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1363); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, unchanged); `cargo deny check
licenses` pass, no license added.

Deviations:
- A CSV or TSV file opens in Source when no presentation was chosen, as
  Phase 04 decided for data files; the spec names no default, and the
  table is read only and shows at most 1000 rows.
- The one-cell gap draws `│` in `divider`, the role Values lists, rather
  than a blank cell.
- A TSV field is read as written (no quoting), as the TSV format has no
  quotes; a CSV field may be quoted.
- The table is one block (`Kind::Code`, not Markdown's `Kind::Table`), so
  Copy gives the drawn line, gaps and cut cells included, not cells by
  tab; Find in Preview finds the drawn text, so text past a cut is found
  in Source. Go to line lands on the row showing the line, and past the
  table on the notice.
- "As Source" for sideways scrolling is taken as the bar on the view's
  bottom row (`Rendered.pinned`), not under the table's last line as a
  Markdown table's; the notice row scrolls sideways with the table.
- An empty file lays out no rows.

Developer observations added to Phase 09: none.

## Phase 06 - Archives, PDF and media in the TUI

Goal: Preview draws archive trees and PDF, video and audio previews from the daemon, without reading those files whole.

### Tasks
- [x] `scryne-client` and `scry` `files.rs`: archive and preview
      commands; `scry tui` opens these formats with `file.stat` and the
      new call, never `file.read`.
- [x] Archive: a tree of entries, folders first, size and date columns,
      drawn as navigator rows; entries do not open.
- [x] PDF and video: the image through the existing picture path at the
      view's pixel size, then the details block; audio: details only.
- [x] `unsupported` with a tool draws the fallback naming it.

### Acceptance criteria
- Model tests: tree order and columns; details text; the fallback for a
  missing tool.

### Evidence

Modules changed:
- `scryne-client` `files.rs`: `Listing` (an archive's `file.archive`
  pages bound to one revision; a page at another revision discards it)
  and `missing_tool` (the `tool` an `unsupported` error names); both
  build for wasm32.
- `scry` `tui/fetch.rs`: `FileCommand::View { request, file, known,
  what }` with `View::Archive` or `View::Preview { width, height }`: stat
  first (an unchanged digest is `Viewed::Same`), then every
  `file.archive` page at the stat's revision, or `file.preview` with
  initial credit and its PNG taken as a read's stream is; `Unviewed::
  Missing(tool)` or `Failed(reason)`. `tui/model.rs` `Update::Viewed`,
  `app/connection.rs` routes it.
- `tui/document.rs`: `Format::remote` (archives, PDF, video, audio),
  `Format::folds` (data files, archives); `previews` is every format but
  Text, `formatted` takes archives, `opens_in_preview` the remote
  formats; `Remote` (a listing, or a boxed `Previewed`: version, details,
  image); `Document.remote`, `Document.asked` (the pixel size last asked
  for), `Document::binary(path)` (bytes that look binary, or a remote
  format) and `Document::version`.
- `tui/archive.rs` (new): the tree as a `Rendered` layout (folders
  first, then files, by name ignoring case; implied folders made; the
  navigator's `folder_mark` and file icons, two cells a level; size and
  UTC date columns in `text.muted` one cell short of the row's end, the
  date then the size giving way below 16 cells of name; names cut with
  `…`; fold paths per folder; a truncated listing's and an empty
  archive's note). `navigator::folder_mark` is `pub(super)`.
- `tui/media.rs` (new): `picture_rows` (the view less the details block
  and the no-images note), `pixels` (cells times the picker's font size,
  1..4096), `details` (`2 pages · 650 B`, `0:02 · 64×48 · mpeg4 · 2 KiB`,
  audio `0:02 · flac · 25 KiB` then a `name: value` line per tag).
- `tui/render.rs`: `Work::Archive`.
- `tui/docview.rs`: remote formats skip `file.read`; `remote_read` asks
  when a shown Preview is opened, reconnected, refreshed (Following file
  timings, Refresh now) or, for a PDF or video, at a new pixel size, the
  digest named when the size is unchanged; `viewed` keeps the listing or
  preview (a new generation), or sets the fallback (`Missing` naming the
  tool and workspace, `Unreadable`), or marks a shown one stale. Render
  jobs: the archive layout (stamped by generation, width, folds, glyph
  set, theme) and the PNG through `Work::Image` (stamped by generation,
  cells and protocol). `draw_media`: in a half-block terminal the
  `NoImages` fallback line (with Open in default app, its reason whole on
  hover) above the picture; the picture; why not (graphics off); then the
  details in `text.muted`. Archives draw through `draw_preview`. The
  status says `read only · entries do not open here` for an archive; the
  language chip says Archive, PDF, Video or Audio.
- `tui/editing.rs`: Enter and a click on the marker (the two cells after
  the line's indent) fold archive folders as data files' objects;
  `tui/find.rs` (Find in an archive's Preview), `tui/goto.rs` (Go to line
  refused: `a binary file has no lines`), `tui/actions.rs` (Show Source
  refused as binary), `tui/screen.rs` (hints).

Tests added:
- `scryne-client` `files::tests::a_listing_is_whole_at_one_revision`,
  `a_missing_tool_is_named_by_an_unsupported_error_only`.
- `archive::tests` (3): folders first, implied folders, order, depth,
  columns and their roles, fold paths; a folded folder, the date then
  the size giving way, cut names, ASCII; the truncated and empty notes.
- `media::tests` (2): details text for PDF, video and audio; pixels and
  picture rows.
- `docview::tests::an_archive_previews_as_a_tree_the_daemon_lists_and_is_never_read`
  (no `file.read`, the watch, order and columns, no Source, an entry
  click opens nothing, fold by marker and Enter, a refresh naming the
  digest, `Same`, a changed revision's truncated listing),
  `a_pdf_previews_its_first_page_then_its_details_and_a_new_size_asks_again`
  (pixels from the view and font, the note, picture and details in
  order, `text.muted`, the note's hover, a smaller view asks again,
  graphics off),
  `a_video_shows_its_frame_and_details_and_audio_its_details_only`,
  `a_missing_tool_draws_the_fallback_naming_it_and_a_read_error_its_reason`.

Test count: 1363 before, 1374 after (`cargo test --workspace`, Linux).

Expected text changed, each because the output changed:
- `docview::tests::formats_with_previews_still_to_come_show_the_fallback_when_binary_and_source_when_text`
  became `archives_pdfs_and_media_open_in_preview_from_the_daemon_and_data_files_in_source`:
  those files are no longer read and draw the binary fallback; the
  daemon is asked instead.
- `document::tests::formats_are_known_by_extension_and_a_tar_by_its_compression`:
  `previews`, `formatted` and `opens_in_preview` take the remote formats.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1374); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, unchanged); `cargo deny check
licenses` pass. No crate added.

Deviations:
- `scry` `files.rs` (the CLI) gains no command: the spec names none.
  The TUI's worker command is in `tui/fetch.rs`; the shared piece is
  `scryne-client`'s `Listing`.
- A hidden document is asked for when its view is shown, as a due
  refresh already waits; a view of another size asks for a PDF or video
  again, audio never.
- Entries sort by name ignoring case, as the navigator's do, not in
  archive order; every folder starts open. The tree is the Preview
  caret's text, so Copy and Find in Preview work on it.
- The no-images note is drawn for PDF and video only; an image file in
  a half-block terminal draws its half blocks without it, as before.
  With graphics off or no truecolor, a PDF or video says `The image is
  not shown: …` as an image does, then its details.
- The picture is fitted above the details, so a media Preview does not
  scroll. The preview is asked for with graphics off too, for its
  details.
- Durations are to the nearest second (`m:ss`, `h:mm:ss`); sizes in
  whole units (`B`, `KiB`, `MiB`…); dates in UTC.

Developer observations added to Phase 09: none.

## Phase 07 - Fixtures, end-to-end tests and captures

Goal: each type opens in Preview on a temporary daemon, and captures show every preview.

### Tasks
- [x] Sandbox `notes` gains one file of each type: JSON, YAML, TOML,
      CSV of 1001 rows, TSV, zip, tar.gz, PDF, a short video, audio and
      an unknown binary; beta's `beacon` gains an archive.
- [x] `tests/previews.rs`: each fixture in Preview; beta's archive
      listed while the daemon's read counter shows no whole-file read.
- [x] Capture `45-previews`: each preview, the cut-short table and a
      fallback.

### Acceptance criteria
- Spec Acceptance 5 and 6; captures pass the colour checks.

### Risks / blockers
- Media fixtures must stay small (a few KiB) and drawn deterministically
  in captures; tests needing the tools skip without them.

### Evidence

Modules changed:
- Fixtures: `integration-tests/fixtures/notes/samples/` (new):
  `settings.json` (one line, keys out of alphabetical order),
  `compose.yaml`, `config.toml`, `rows.csv` (a header and 1001 rows, a
  quoted note with a comma), `columns.tsv`, `bundle.zip` (deflate, fixed
  dates, an implied folder), `backup.tar.gz`, `two-pages.pdf` (Phase 02's),
  `clip.mp4` (2 s, 320×180 mpeg4, 8 KiB), `tone.mp3` (2 s, title and
  artist, 4.5 KiB), `blob.bin` (520 bytes with NULs);
  `integration-tests/fixtures/beacon/release.zip` (new). Archives and
  media made once with Python's `zipfile`/`tarfile` and `ffmpeg` and
  committed, so `scripts/tui-sandbox.sh` and `.ps1` copy the same files;
  `.gitattributes` marks `*.zip`, `*.gz`, `*.mp4`, `*.mp3`, `*.bin` under
  the fixtures binary.
- `integration-tests/src/sandbox.rs` and both `scripts/tui-sandbox.*`: a
  repository also takes the files of `fixtures/<name>` when that folder
  exists (beacon's `release.zip`), before its first commit, so beacon's
  Git status is unchanged.
- Seam `SCRYNED_TEST_READS` (`scryned` `paths.rs` `test_reads`): a file
  where each `file.read` is appended as a JSON line (`path`, `offset`,
  `length`); `Shared.read_log` (`server/mod.rs`), set in `daemon.rs`
  (logged), written in `files/calls.rs` `record_read`. Every test-built
  `Paths` gains `test_reads: None`.
- `integration-tests/src/capture.rs`: leading step `needs PROGRAM ...`
  (`Setup.needs`): a script whose program is missing skips through
  `require::skip`, failing when `SCRYNE_TEST_REQUIRE` names it.
  `captures/README.md` documents it.
- `captures/45-previews.capture` (new; tokyo-night, catppuccin-latte,
  terminal; 140×36, `COLORTERM truecolor`, Documents maximized; `needs
  pdftoppm pdfinfo ffmpeg ffprobe`): `data`, `table`, `cut-short`,
  `archive`, `pdf`, `video`, `audio`, `fallback`.
- `docs/platform-testing.md`: `tests/previews.rs`' new tests and the seam.

Tests added:
- `integration-tests/tests/previews.rs`:
  `data_tables_archives_and_an_unknown_binary_open_in_preview_on_a_temporary_daemon`
  (JSON, YAML, TOML formatted in file order with markers; the CSV table,
  Go to line past it landing on `Showing 1,000 of 1,001 rows · Source
  shows all` under row 1000; the TSV with no notice; zip and tar.gz trees,
  folders first, size and date columns; `blob.bin`'s fallback with Open
  and no Source), `a_pdf_a_video_and_audio_open_in_preview_on_a_temporary_daemon`
  (half-block picture above `2 pages · 650 B` and `0:02 · 320×180 · mpeg4
  · 7 KiB`; `0:02 · mp3 · 4 KiB` with its tags and no picture; skips
  without the tools), `a_remote_archive_is_listed_without_being_read_whole`
  (beta restarted with `SCRYNED_TEST_READS`; beacon's README.md's read is
  recorded, then `release.zip`'s tree shows and no read names it).
- `tests/captures.rs`: `data_table_archive_pdf_video_and_audio_previews_and_the_fallback`
  (the script, its colour checks passing under the terminal theme, 16
  colours and `NO_COLOR`) and
  `each_preview_a_cut_short_table_and_a_fallback_have_review_captures`
  (each row of 023's Values table, and audio, mapped to a capture in
  three themes).
- `paths.rs` `overrides_win_…` and `capture.rs`'s parse tests check the
  seam and `needs`.

Test count: 1374 before, 1379 after (`cargo test --workspace`, Linux,
with `SCRYNE_TEST_REQUIRE="pdftoppm pdfinfo ffmpeg ffprobe"`: nothing
skipped). The captures were written once with `SCRYNE_CAPTURES` to
`app/target/captures` (not tracked).

Expected text changed: none. Adding `samples/` to notes and
`release.zip` to beacon changed no existing test's or capture's
expected text.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1379); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, unchanged); `cargo deny check
licenses` pass. No crate added.

Deviations:
- The read counter is a record file, `SCRYNED_TEST_READS`, a seam the
  Run rules did not list; a test sees reads of a daemon in another
  process through it, as `SCRYNED_TEST_OPENER` does for `host.open`.
- The fixtures sit in a `samples` folder of notes, not at its top, and
  are committed rather than made in the sandbox build, so the developer's
  `tui-sandbox` has them too.
- `45-previews` needs the preview tools as a whole script (new `needs`
  step), so it skips on hosts without them (macOS and Windows CI as
  configured); Linux CI requires the tools and runs it.
- Data files and tables open in Source, so the script and tests choose
  Preview (Ctrl+K e p); the cut-short capture reaches the notice with Go
  to line.

Developer observations added to Phase 09: none (comparing `45-previews`
with the Values table is already there).

## Phase 08 - Walkthrough and docs

Goal: docs describe 023 as built.

### Tasks
- [x] `docs/tui-design.md` Previews, `docs/handoff.md`,
      `docs/tui-walkthrough.md` a previews scenario, `TODO.md` 023 state
      and a hex Source candidate.

### Acceptance criteria
- `tests/docs.rs` passes.

### Evidence

Phase 08 subagent, 2026-12-19.

- `docs/tui-design.md`: Previews rewritten as built (a table per file kind
  with what it draws and where it opens; read-only formatted views; the
  daemon's tools and cache; binary files; the fallback's reasons, cut and
  hover; what stays a candidate); the Widgets table's Preview row; V8 says
  what 023 built; Client state names `file.archive` and `file.preview`.
- `docs/handoff.md`: `scryned` and protocol 0.4, specs 014–023, 023's
  previews and Scenario 18.
- `docs/tui-walkthrough.md`: the opening names Scenario 18; What the
  sandbox holds names notes' `samples` and beacon's `release.zip`; 5.4
  (Source unavailable for an image, `Source: binary file`, Diff's
  `binary: no text to compare`) and 5.5 (Preview renders data files too)
  fixed. New Scenario 18: 18.1 JSON, YAML and TOML (folding by click and
  Enter, a parse error from a file made in a shell), 18.2 CSV and TSV (the
  notice row by Go to line), 18.3 archives, beta's `release.zip` too, 18.4
  PDF, video and audio (a new size, graphics off), 18.5 the binary
  fallback, narrow, and a missing tool through `SCRYNED_TEST_HIDE_TOOLS`.
- `TODO.md`: 023's row (Phases 01–08 complete, Phase 09 deferred), item 10
  names H27 and H28, item 11 says Phases 01–08 done and Phase 09 waits; the
  hex Source candidate marked low priority (questions 01, 4); one
  candidate for what Phases 04 and 05 left out (YAML comments, anchors on
  collections and tags; Copy of table rows as tab-separated cells, and Find
  past a cut).
- `docs/platform-testing.md`: By hand rows H27 (pictures in Kitty, iTerm2,
  WezTerm, Windows Terminal) and H28 (`45-previews` against the Values
  table), the rows scripts' and W04's `protocol 0.3` now 0.4.
- `docs/scryned-design.html`: 0.4 in its title, chips, wire examples and
  mockup, the 023 spec linked, `file.archive` and `file.preview` rows.
- `scry` `tui/mod.rs`: module table rows for `fallback`, `data`, `table`,
  `archive` and `media`; 023's phases on `document`, `docview`, `render`
  and `fetch`.
- `README.md`, `app/README.md` and `docs/scryned-protocol.md` already said
  0.4 and named both methods; unchanged.
- How checked: Scenario 18 was written from `tests/previews.rs`, capture
  `45-previews` (its text read from `app/target/captures`) and the model
  tests' strings; it was not run through the terminal driver, which this
  phase's tasks do not ask for.
- Tests added: none. Test count: 1379 before, 1379 after.
- Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass (1379, `tests/docs.rs`
  included); wasm32 `scryne-protocol` pass; wasm32 `scryne-client` pass;
  Windows clippy pass; Windows build pass; `cargo audit` pass (8 allowed
  warnings, unchanged); `cargo deny check licenses` pass.
- Deviations: `platform-testing.md`, `scryned-design.html` and
  `tui/mod.rs` were updated too, as 021's and 022's docs phases did; the
  existing hex-view candidate in `TODO.md` was reworded rather than a
  second one added.
- Developer observations added to Phase 09: none (H27 and H28 restate its
  two rows in the By hand table).

## Phase 09 - Developer testing

Goal: the developer records the observations no test can make.

### Tasks
- [ ] PDF pages and video frames in Kitty, iTerm2, WezTerm and Windows
      Terminal. Not automated: graphics protocols are drawn by the
      terminal emulator.
- [ ] Compare capture `45-previews` with the Values table in each
      theme. Not automated: visual judgment.

### Acceptance criteria
- The developer marks each observation passed, failed or deferred.
