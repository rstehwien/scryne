# Plan 020-editing

Spec: [020-editing-spec.md](020-editing-spec.md).
Status: Phases 01–12 complete (2026-12-11); Phase 13 deferred by the developer until the daily driver is ready. `020-editing-questions-04.md` folded (2026-12-19), every recommendation accepted. Phase 14 (2026-12-19) checked its decisions against code and tests and added the one missing check.
Open drafts: [020-editing-questions-04.md](020-editing-questions-04.md).

Findings from earlier specs taken in: Phase 09 (each marked "Finding"); Phase 12 also fixes 018's Reveal in Files listing (see its Evidence).
Not this spec (to 021–022): SSH BatchMode for the bridge, late messages after Remove, Review changes setting the Changed filter, the glyph override notice overwritten, Attention's `done` for a read exit, ratatui's `unstable-rendered-line-info`, atlas's `? 2` count, two agents' tabs named alike, a lost shell's `❯ sh` row, Attention's `? input` for a lost session, and the palette's target line at 100 columns.

## Run rules

Phases 01–12 run one at a time, each in a fresh subagent, with a commit at
each phase's end; Phase 13 is the developer's.

- Pass all nine checks in `AGENTS.md`, the Windows cross-build and
  `cargo audit` included, before marking a phase complete.
- No daemon or protocol change: 020 uses `search.text`, `file.save` and
  `file.mkdir` as they are. One new direct dependency, `regex` in `scry`
  (Phase 05), already in the tree through `scryned` at the same version.
  Stop and report if anything more seems needed.
- Tests never touch the user's daemon, client directories, secrets,
  `~/.ssh`, clipboard or Trash: temporary worlds, the sandbox,
  `SCRYNE_CREDENTIAL_STORE=file`. The real-clipboard test runs only with
  `SCRYNE_TEST_REAL_CLIPBOARD=1`.
- Model tests sit beside their module (`tui/buffer.rs`,
  `tui/editing/tests.rs`, `tui/docview/tests.rs`, `tui/app/tests.rs`,
  `tui/recovery/tests.rs`, …); end-to-end tests go in a new
  `app/integration-tests/tests/editing.rs`, with `Sandbox` and `Tty`, or
  in-process against the sandbox's daemons where OSC 52 bytes are read.
  Each new widget state gets review captures in the three themes of
  `tests/captures.rs`.
- Changing an existing test's expected text is allowed only where the row,
  menu or status line itself changed; Evidence lists each such test.
- Questions 04's recommendations are drafts: build them, name them in
  Evidence, and do not fold them into the spec.
- Each phase ends with an Evidence block: modules changed, tests added,
  test count, check results, deviations, drafts used, developer
  observations added to Phase 13.
- A developer observation is never marked passed by an agent and never
  stops the run.

## Gaps

- `app/crates/scry/src/tui/host.rs:181`: copies route by the workspace, not the display, and "no display variables" keeps no test off the macOS or Windows clipboard; questions 04, 1.
- `app/integration-tests/src/terminal.rs:561`: the PTY driver sees the daemon's screen updates, never scry's own OSC 52 output, so copies are read in-process (Phase 02).
- `specs/020-editing-spec.md:143`: Save as on an edited file leaves the original's draft unsaid; questions 04, 2.
- `specs/020-editing-spec.md:109`: one results tab or one per search; questions 04, 3.

## Phase 01 - Selection in Source

Goal: Source selects with the keys and the mouse, moves by word, and typing, pasting and deleting act on the selection.

### Tasks
- [x] `buffer.rs`: an anchor beside the cursor; `selection() ->
      Option<Range<usize>>`; Shift with every motion extends it, a motion
      without Shift clears it; `Motion::WordLeft` and `WordRight` (letters,
      digits and `_` against the rest); `select_all`; undo and redo restore
      the selection with the cursor.
- [x] `insert`, `backspace` and `delete` replace or remove a selection as
      one step; a bracketed paste (`editing.rs` paste path) replaces it.
- [x] `editing.rs` `source_key`: Shift with the arrows, Home, End, PageUp,
      PageDown, Ctrl+Home and Ctrl+End; Ctrl+Shift+Left and Right; Ctrl+A;
      Ctrl+Left and Right move by word.
- [x] `app/mouse.rs`: in a Source view (`Hit::Doc`'s source position) a
      drag selects, scrolling at the view's edges; double-click a word;
      triple-click a line; Shift+click extends. A drag here never starts a
      tab drag.
- [x] `docview.rs` `draw_source`: the selection's cells on `selection`,
      across wrapped and sideways-scrolled lines.

### Acceptance criteria
- `buffer.rs` tests: each Shift motion, word motion over punctuation and
  CRLF, select all, replace by typing and by paste, Backspace and Delete on
  a selection, undo restoring text, cursor and selection.
- `editing/tests.rs`: each key of Selection 1 and 4 in Source; each mouse
  gesture of Selection 2 as `MouseEvent`s, triple-click included.

### Out of scope
- Clipboard (02); Preview, Diff and terminals (03, 04); indentation (06).

### Risks / blockers
- Triple-click needs a click count; `left_click` knows only double.
- Ctrl+Shift+arrows may be taken by the emulator (tui-design's
  collisions); the model test is what counts, the emulators go to Phase 13.

### Notes
- Selection is in bytes on character boundaries, as buffer positions are.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 01 subagent). Drafts used:
none (questions 04 concerns Phases 02, 04, 07 and 09).

- Modules changed: `tui/buffer.rs` (`anchor`; `selection`, `select`,
  `select_to`, `select_all`, `extend`, `word_at`, `line_range`;
  `Motion::WordLeft`/`WordRight` with `Class` (word characters, spaces and
  tabs, the rest; a line break, CRLF as one, is its own stop); `step`
  clears the selection; `insert` replaces it, the typing after it in the
  same step; `backspace`/`delete` remove it as one step; each `Step` keeps
  the anchor before it, so undo restores text, cursor and selection);
  `tui/editing.rs` (`source_key`: Shift with every motion key,
  Ctrl+Left/Right by word, Ctrl+Shift+Left/Right, Ctrl+A; `paste_document`
  seals first so a paste is its own step; `source_press`, `source_drag`,
  `clicked_document`; `document_click`, now only a right-click's, keeps a
  selection the click is inside); `tui/app/mouse.rs` (`Pointing::clicks`
  counts presses in a row; a left press on Source text puts the cursor,
  selects a word or a line, or extends with Shift, then holds
  `Drag::Select`, so it never starts a tab drag; `source_area`);
  `tui/docview.rs` (`draw_source` puts the selected cells on `selection`,
  one cell past a line's text when its break is selected, offset by the
  sideways scroll; `selected_cells`).
- Tests added: `buffer::tests::each_motion_with_shift_extends_the_selection_and_without_it_clears_it`,
  `word_motion_stops_at_punctuation_and_crosses_a_crlf_as_one_break`,
  `select_all_a_word_and_a_line`,
  `typing_and_pasting_replace_a_selection_as_one_step`,
  `backspace_and_delete_remove_a_selection_as_one_step`;
  `editing::tests::source_keys_select_move_by_word_and_select_all`,
  `typing_pasting_and_deleting_replace_the_source_selection`,
  `source_mouse_drags_double_triple_and_shift_clicks_select`,
  `a_source_drag_past_the_views_edge_scrolls_it`,
  `source_draws_the_selection_on_its_role`. No existing test's expected
  text changed.
- Test count: 983 before, 993 after (`cargo test --workspace`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: Left or Right without Shift on a selection goes to its start
  or end, as editors do, rather than a character on from the cursor;
  Source lines do not wrap, so "across wrapped lines" applies only to
  Preview and Diff (Phase 03). A fourth press in a row starts again at a
  plain click. A drag that stops at the view's edge scrolls one line or
  column per reported move, not on a timer. A paste right after typing is
  now its own undo step (before, it joined the typing).
- Developer observations added to Phase 13: Shift+click in Source.

## Phase 02 - Clipboard: the route, Cut, Copy and Paste

Goal: Cut, Copy and Paste work in Source through the host's route, and tests read copies from OSC 52 bytes without reaching any clipboard.

### Tasks
- [x] `host.rs` (questions 04, 1): `Host` knows whether `scry tui` has a
      clipboard of its own (no `SSH_CONNECTION` or `SSH_TTY`, and arboard
      opens); `Action::Copy` loses `local`, and Copy path and Export draft
      follow the same route.
- [x] `Action::Paste`: the clipboard's text, delivered to the model as a
      paste; with none, a notice to use the terminal's own paste
      (Ctrl+Shift+V, Cmd+V), which arrives bracketed. `mod.rs` wires the
      outcome back.
- [x] `commands.rs`: Cut, Copy, Paste (Edit, Ctrl+X, Ctrl+C, Ctrl+V in
      documents), disabled with a reason when nothing is selected; the
      Source text menu's first group is Cut, Copy, Paste (019 questions 03,
      3), still at most eight entries plus More….
- [x] Harness: `Sandbox::tui_with` sets `SSH_CONNECTION` and empties
      `DISPLAY` and `WAYLAND_DISPLAY`; tests' in-process driver (moved from
      `tests/tui.rs` into the harness if shared) carries out Host effects
      through `Host::perform` into a byte buffer.
- [x] Real clipboard: one test, only with `SCRYNE_TEST_REAL_CLIPBOARD=1`,
      copies and pastes through arboard; `ci.yml` sets the variable on the
      three runners, with a display for Linux (Xvfb).

### Acceptance criteria
- `host.rs` tests: the route with and without SSH variables and with no
  clipboard; Paste's hint.
- `tests/editing.rs` (in-process): a Source selection copied, the text
  decoded from the OSC 52 bytes written; Cut removes it as one undo step;
  a paste replaces a selection.
- `tests/editing.rs` (PTY): Ctrl+C in Source says "through the terminal
  (OSC 52)"; Ctrl+V says to use the terminal's paste; the context menu
  lists Cut, Copy, Paste.
- Existing copy tests (`tests/tui.rs` copy dialog) pass unchanged.

### Out of scope
- Preview's, Diff's and terminals' copies (03, 04).

### Risks / blockers
- Linux CI has no display: the gated test needs Xvfb, or the phase
  reports a blocker instead of skipping it.
- Moving the in-process driver touches `tests/tui.rs`; behaviour stays.

### Notes
- The copy dialog stays the last resort when OSC 52 is refused.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 02 subagent). Drafts used:
questions 04, 1 (the host, not the workspace, picks the clipboard; the
sandbox runs `scry tui` as over SSH with no display).

- Modules changed: `tui/host.rs` (`Action::Copy` without `local`;
  `Action::Paste`; `Outcome::Pasted`; `over_ssh`, `paste_hint`;
  `Host::detect` (no clipboard over `SSH_CONNECTION`/`SSH_TTY`, else
  arboard opened on first use, OSC 52 when it will not open) and
  `Host::without_clipboard`; `route` takes whether Scry has a clipboard;
  `describe` for Paste); `tui/commands.rs` (`Cmd::Cut`, `Copy`, `Paste`,
  `edit.cut`/`edit.copy`/`edit.paste`, Ctrl+K e t/y/v, Ctrl+X/C/V; the
  Source text menu's first group Cut, Copy, Paste, six entries);
  `tui/editing.rs` (`check_editing`: Cut and Copy need a selection, Cut
  and Paste an editable document shown as Source; `run_editing`: Copy and
  Cut through `copy_selection`, Cut one undo step, Paste asks the host;
  `paste_source` split out of `paste_document`); `tui/docview.rs`
  (`Documents::paste_into`/`take_pasting`: the document Paste ran on);
  `tui/app.rs` (`hosted` pastes `Outcome::Pasted` there); `tui/actions.rs`,
  `tui/recovery.rs`, `tui/sessions.rs`, `tui/app/keys.rs` (Copy path,
  Copy relative path, Export draft, Review's copy and the example entry
  lose `local`); `tui/mod.rs` (`Host::detect` in the event loop).
  Harness: new `integration-tests/src/inprocess.rs` (`first_field`,
  `project`, `config`, `until`, `screen`, `perform`, `perform_with`,
  `drive`, `drive_with` moved from `tests/tui.rs`; `Driver`, whose host has
  no clipboard and writes OSC 52 into a buffer, `take_copies`,
  `osc52_texts`); `sandbox.rs` `tui_with` sets `SSH_CONNECTION` and empties
  `DISPLAY` and `WAYLAND_DISPLAY`. `.github/workflows/ci.yml`:
  `SCRYNE_TEST_REAL_CLIPBOARD: "1"` on the verify job, `xvfb` installed and
  Linux's `cargo test` run under `xvfb-run --auto-servernum`.
- Tests added: `host::tests::ssh_variables_mean_no_clipboard_of_its_own`,
  `a_host_without_a_clipboard_copies_through_the_terminal_and_paste_says_to_use_its_paste`,
  `the_real_clipboard_takes_a_copy_and_gives_it_back_to_paste` (only with
  `SCRYNE_TEST_REAL_CLIPBOARD=1`);
  `editing::tests::cut_copy_and_paste_act_on_the_source_selection_through_the_host`;
  `inprocess::tests::osc_52_sequences_decode_to_their_texts`;
  `tests/editing.rs`
  `source_copies_through_osc_52_cuts_in_one_step_and_a_paste_replaces_the_selection`
  (in-process) and
  `source_copy_goes_through_the_terminal_paste_says_to_use_its_paste_and_the_menu_starts_with_them`
  (PTY).
- Existing tests changed: `commands::tests::the_menus_follow_the_specs_table`
  (the Source menu row gained Cut, Copy, Paste);
  `host::tests::a_snapshot_describes_instead_of_acting` (the description
  changed with the route); `copies_go_to_the_clipboard_locally_and_through_the_terminal_otherwise`
  renamed `copies_go_to_scrys_own_clipboard_and_through_the_terminal_without_one`
  (`route`'s flag is now Scry's own clipboard);
  `app::tests::file_actions_copy_open_and_reveal_through_the_host_boundary`,
  `a_remote_workspace_disables_open_and_show_with_the_reason`,
  `editing::tests::a_changed_server_file_keeps_the_draft_and_review_offers_keep_take_and_copy`
  and `sessions::tests::with_no_profile_of_a_kind_new_shell_or_new_agent_says_how_to_add_one`
  (`Action::Copy` lost `local`). `tests/tui.rs` imports the moved helpers;
  its tests are unchanged, the copy dialog test included.
- Test count: 993 before, 1000 after (`cargo test --workspace`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: Paste is disabled only where it cannot edit (not Source, or
  read only), never for want of a selection: without one it inserts at
  the cursor. Until Phase 03, Copy in Preview and Diff says "select text
  in Source first", and Cut and Paste there say to use Source. The paste
  hint puts the action first ("Paste: use the terminal's own paste
  (Ctrl+Shift+V or Cmd+V); …") so a 120-column status line still shows
  it. The in-process driver carries out only Copy and Paste; Open and
  Reveal still panic. `ratatui` moved from the integration-tests crate's
  dev-dependencies to its dependencies for the driver's `screen` (already
  in the tree; no new dependency). The real-clipboard test is a `scry`
  unit test, so the verify job runs it and the test bundle does not; it
  was not run locally, since it would use the developer's clipboard.
- Developer observations added to Phase 13: Ctrl+X, Ctrl+C and Ctrl+V in
  Source in each emulator.


## Phase 03 - Preview and Diff: a cursor through the text shown

Goal: Preview and Diff move a character cursor through the text they show, select as Source does, and copy rendered text or the Markdown behind it.

### Tasks
- [x] `docview.rs`: one model of the text a view shows (Preview's pieces
      and spans with their source ranges; Diff's lines) mapping row and
      cell to a position and back.
- [x] Preview's selected row becomes that cursor (`Document::selected`,
      `pick`); the keys of Selection 1 and 4 and the mouse of Selection 2
      move and extend it; Space toggles the checkbox and Enter comments at
      the cursor's block.
- [x] A Preview table selects cell by cell in reading order; an image or
      diagram whole. Diff gets the same cursor, its text read only.
- [x] Copy (Ctrl+C, menus): Preview's rendered text without Markdown
      markers, table cells separated by tabs, an image as its alt text;
      Diff's lines as shown. Copy as Markdown (Preview's menu) copies the
      source lines behind the selection. Cut and Paste are disabled there
      with a reason.
- [x] Draw the cursor on `cursor` and the selection on `selection` over
      wrapped lines, sideways-scrolled blocks and visuals.
- [x] Context menus: Preview text starts Copy, Copy as Markdown; Diff text
      starts Copy.

### Acceptance criteria
- `docview/tests.rs`: each key and mouse gesture in Preview and Diff; word
  motion; a selection across a table, an image and a list; Space and Enter
  acting on the cursor's block, as before.
- `tests/editing.rs` (in-process): a Preview selection copied, decoded from
  OSC 52, has no Markdown markers; Copy as Markdown gives the source lines.
- Existing Preview edit tests pass with the cursor in place of the row.

### Out of scope
- Find in Preview (05).

### Risks / blockers
- The largest model change in 020: rendered edits act on a `Target` from
  the cursor's block, so the stale-target refusal must keep holding.
- A visual's picture rows have no text; they select as one unit.

### Notes
- Preview's existing tests on the selected row show what must keep working.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 03 subagent). Drafts used:
none (questions 04 concerns Phases 02, 04, 07 and 09; copies take Phase
02's route).

- Modules added: `tui/docview/text.rs` (Preview's text, one line per
  layout piece, an image or diagram one character `U+FFFC` so it is
  passed over and selected whole; Diff's, the patch's lines; each a
  read-only `Buffer` made again when its layout or patch stamp changes,
  so Preview and Diff use Source's own motions, word motion, double- and
  triple-click; `spot`/`source_at` between source bytes and the text;
  `cells` and `selected_columns` widen a table's selection to whole
  cells; `preview_copy`, `markdown_copy`, `diff_copy`).
- Modules changed: `tui/document.rs` (`selected` gives way to
  `preview_caret`, `diff_caret`; `recaret` keeps the cursor and the
  selection's anchor at their source bytes when a new layout lands);
  `tui/buffer.rs` (`anchor()`); `tui/docview.rs` (`present` opens Source
  at Preview's cursor; `settle` places `pick` and `recaret`;
  `draw_preview` and `draw_diff` draw the selection on `selection` and,
  focused, the cursor on `cursor`, a visual's in the column left of its
  picture or over its note and stand-in text, and scroll to reveal the
  cursor, sideways too in a wide block or Diff; Preview and Diff rows
  record `Hit::Doc` with their first column and sideways scroll);
  `tui/editing.rs` (`motion_of` and `caret_key` shared by Source, Preview
  and Diff; `preview_key`: Space and Enter act on the cursor's block;
  Diff's keys move its cursor; `selected_target` from the cursor;
  `source_press`, `source_drag` and `document_click` act on whichever
  text the view shows; `copy_selection` copies Preview's rendered text,
  Diff's lines or, for Copy as Markdown, the source lines; `check_editing`
  for Copy and Copy as Markdown in Preview and Diff); `tui/commands.rs`
  (`Cmd::CopyAsMarkdown`, `edit.copy-markdown`, Ctrl+K e m; Preview text
  menu starts Copy, Copy as Markdown; Diff text menu starts Copy;
  Toggle checkbox, Add comment and Reply describe the cursor);
  `tui/actions.rs` (Copy as Markdown runs as an editing command; a
  Preview of a file it does not render gets the Source text menu);
  `tui/app/mouse.rs` (comments: `Hit::Doc` and `Drag::Select` for every
  text view).
- Tests added: `docview::text::tests::preview_text_has_a_line_per_piece_and_a_visual_is_one_character`,
  `a_copy_drops_markers_and_a_table_copies_cell_by_cell`,
  `a_source_byte_and_a_preview_spot_map_to_each_other`;
  `docview::tests::preview_keys_move_a_cursor_through_the_text_and_select_as_source_does`,
  `copy_as_markdown_gives_the_source_lines_and_the_menus_start_with_copy`,
  `preview_mouse_drags_double_triple_and_shift_clicks_select`,
  `diff_keys_and_mouse_select_and_copy_its_lines`,
  `preview_and_diff_draw_the_cursor_and_the_selection_on_their_roles`;
  `tests/editing.rs`
  `preview_copies_rendered_text_and_copy_as_markdown_the_source_lines_through_osc_52`
  (in-process, OSC 52 decoded).
- Existing tests changed: `editing::tests` `select` helper puts Preview's
  cursor on the row (was `doc.selected`); the Preview Copy expectation in
  `cut_copy_and_paste_act_on_the_source_selection_through_the_host` (now
  "select text first": Preview copies its own selection);
  `commands::tests::the_menus_follow_the_specs_table` (Preview's and Diff's
  first groups); `app::tests::the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  (Keyboard shortcuts has one more row, so 51 Downs, not 50);
  `tests/arrangement.rs` `new_agent_here_from_a_documents_right_click_starts_in_its_folder`
  and `new_shell_with_no_shell_profile_says_how_to_add_one` click the
  menu's entry with a new `menu_entry` (the rightmost on screen): the
  Preview menu's new Copy group moved New agent here and New shell here
  below the navigator's rows of the same words; the `21-sideways` capture
  script pages Preview down instead of pressing End, which now keeps to
  the cursor's line (the harness has no Ctrl+End). The existing Preview edit
  tests (checkbox, comments, replies, the stale-target refusal) pass
  unchanged with the cursor in place of the row.
- Test count: 1000 before, 1009 after (`cargo test --workspace`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: copied Preview text joins a wrapped paragraph's (heading's,
  item's, quote's) rows with a space and other rows with a line break, so
  a hard line break inside a paragraph copies as a space; a link copies
  as rendered, `text (url)`. Leading drawn decoration (bullets, a task's
  `[ ]`, quote bars, a code block's indent) is left out of a copy; a
  table's rule row is skipped. A selection's anchor survives a new
  layout through its source byte, so a resize keeps it; a theme change
  does too. Preview and Diff draw their cursor only while focused. Diff's
  Up and Down move its cursor rather than scroll (the wheel still
  scrolls). PageUp and PageDown in Preview move by layout pieces, so a
  picture counts as one.
- Developer observations added to Phase 13: none (Phase 13's Shift-,
  Ctrl+Shift-arrow and double/triple-click observations cover Preview and
  Diff as they do Source).

## Phase 04 - Terminal views: select and copy

Goal: a terminal view selects with the mouse on its screen and history, with the keyboard in its history view, and copies without taking keys a program needs.

### Tasks
- [x] `terminal.rs` `Term`: a selection in absolute rows (history and
      screen), and a history cursor placed on the bottom line shown when the
      history view opens; text taken from rows with trailing blanks
      trimmed and wrapped rows joined.
- [x] `app/mouse.rs`: in a terminal view a drag, double-click,
      triple-click and Shift+click select as Selection 2; release copies
      nothing; the selection stays until the next click or a key sent to
      the program; programs never get the mouse.
- [x] `app/keys.rs` `history_key`: the arrows, Home, End, PageUp, PageDown,
      Ctrl+Home and Ctrl+End move the cursor, scrolling to keep it shown;
      with Shift they extend; Escape clears a selection, then returns to
      the live screen; other keys return there and go to the program.
- [x] Live screen: Shift with the arrows, Home and End extend an existing
      selection; otherwise every key goes to the program as now.
- [x] Ctrl+C with a selection copies and clears it; without one it goes to
      the program. Ctrl+Shift+C copies when it arrives distinct. Ctrl+V goes
      to the program. The agent and shell menus start with Copy, disabled
      with a reason while nothing is selected.
- [x] Draw the selection on `selection` and the history cursor on `cursor`.

### Acceptance criteria
- `app/tests.rs`: each gesture and key above, on the screen and in history;
  Ctrl+C with and without a selection (bytes sent or not); Escape twice.
- `tests/editing.rs` (PTY): with `cat` running, a drag then Ctrl+C says it
  copied and `cat` lives; a second Ctrl+C ends `cat`; a mouse release
  copies nothing (no notice); a program in mouse mode receives no mouse
  bytes.
- `tests/editing.rs` (in-process): a terminal selection copied, decoded from
  OSC 52.

### Out of scope
- Pasting images into agents (`TODO.md`).

### Risks / blockers
- History rows arrive from the daemon as needed; a selection reaching rows
  not fetched yet copies once they arrive, or says it could not.

### Notes
- `tests/tui.rs`'s history-view test shows the keys used today.
- Copies take Phase 02's route (questions 04, 1).

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 04 subagent). Drafts used:
questions 04, 1 (a terminal's copies take the host's route; tests read
them from OSC 52).

- Modules changed: `tui/terminal.rs` (`Spot`, `Selection`, `Move`;
  `Term::selection` and `caret`; `open_history` puts the cursor on the
  bottom line shown; `spot_at`, `press` (a word by Source's classes, a
  row, Shift reaching the click), `drag_to`, `selected`, `selected_text`
  (trailing blanks dropped, wrapped rows joined, an error for history not
  arrived), `move_caret` scrolling to keep the cursor shown, `extend` for
  the live screen; `follow` drops the cursor; `draw_marks` paints the
  selection on `selection` and, focused, the cursor on `cursor`; the
  status says how the history view's keys move and "selected: Ctrl+C
  copies"); `tui/app/keys.rs` (`history_key` reworked to the cursor and
  Shift; Escape clears, then leaves; `terminal_copy_key` for Ctrl+C and
  Ctrl+Shift+C before the program; `copy_terminal`; `NOTHING_SELECTED`;
  `send_input` ends the selection; `enter_history` places the cursor);
  `tui/app/mouse.rs` (`Drag::Terminal`; a left press on a terminal's
  screen focuses it and selects, a drag past an edge scrolls a row or a
  column, the release does nothing; the wheel opens the history view with
  its cursor and leaves through `follow`; `terminal_area`, `terminal_of`);
  `tui/screen.rs` (draws the marks; no program cursor in the history
  view); `tui/commands.rs` (`Needs::Text`, which Copy now needs; the
  agent's and shell's menu starts with Copy, eight entries);
  `tui/actions.rs` (Copy's check and run on a session: its terminal's
  selection); `tui/app.rs` (re-export).
- Tests added: `terminal::tests::selected_text_trims_blanks_joins_wrapped_rows_and_needs_its_history`,
  `clicks_select_a_word_a_run_of_punctuation_or_a_row`,
  `the_history_cursor_opens_on_the_bottom_line_and_scrolls_into_view`,
  `the_selection_and_the_history_cursor_draw_on_their_roles`;
  `app::tests::a_terminal_selects_with_the_mouse_and_ctrl_c_copies_then_interrupts`
  (drag, double-, triple- and Shift+click, Shift+arrows on the live
  screen, Ctrl+C copies then sends 0x03, Ctrl+Shift+C, a key ends the
  selection, no mouse bytes with the program in mouse mode),
  `the_history_view_selects_with_shift_escape_clears_then_leaves_and_the_menu_copies`
  (drawn roles, Escape twice, a drag past the top, the menu's Copy),
  `an_ended_sessions_screen_still_selects_and_copies`; `tests/editing.rs`
  `a_terminal_selection_copies_through_osc_52_and_its_release_copies_nothing`
  (in-process, the fixture agent, OSC 52 decoded; all three systems) and
  `a_terminal_drag_then_ctrl_c_copies_and_the_next_ctrl_c_interrupts`
  (PTY, `cat -v` in mouse mode; Unix only, as the existing `cat -v` keys
  test is).
- Existing tests changed: `app::tests::scroll_history_enters_a_history_view_that_keys_scroll_and_typing_or_escape_leave`
  became `scroll_history_enters_a_history_view_whose_cursor_keys_move_and_typing_or_escape_leave`
  (the keys move the cursor, which this phase changes; the status line's
  text changed); `app::tests::right_click_selects_the_row_under_the_pointer_then_opens_its_context_actions`
  and `commands::tests::the_menus_follow_the_specs_table` (the agent and
  shell menu starts with Copy). `tests/tui.rs`'s history test passes
  unchanged.
- Test count: 1009 before, 1018 after (`cargo test --workspace` on Linux,
  all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: a selection runs between cells as Source's does, so a drag
  takes the cells up to, not under, the pointer; a triple-click takes the
  row without a line break. In the history view, PageUp and PageDown
  scroll a page with the cursor, Ctrl+Home and Ctrl+End scroll to the very
  first and last rows, Left and Right stay on the row (no word motion in
  terminals). Shift+PageUp on the live screen still enters the history
  view a page up. Any Copy (keys or menu) clears the selection; Ctrl+Shift+C
  with nothing selected says so and sends nothing. A selection reaching
  history not fetched says it could not copy rather than waiting. Only a
  click in the terminal's view replaces its selection. The session's
  menu is shared by its navigator row, Attention item and terminal, so
  all three start with Copy, disabled until its terminal has a selection.
  The program's cursor is hidden in the history view; the history cursor
  draws only while focused. Review captures of these states are Phase
  10's `31-selection`.
- Developer observations added to Phase 13: selecting in a terminal view
  with the mouse in each emulator (folded into the Shift+click item).

## Phase 05 - Find and replace in a document

Goal: the find bar finds in Source, Preview and Diff with case and regular expressions, and replaces in Source as one undo step.

### Tasks
- [x] Add `regex` to `scry` (as `scryned` pins it, with its comment), the
      dialect `search.text` uses.
- [x] New `tui/find.rs`: per view, query, `Aa`, `.*`, matches, current, an
      invalid expression's error (matching nothing), an optional
      replacement; matching over the buffer (Source), the shown text
      (Diff) or Preview's rendered text.
- [x] `FindInDocument` runs (Ctrl+F): the bar opens prefilled with a
      one-line selection; matches highlight as typed; Enter and Shift+Enter
      move; Escape closes with the cursor on the current match.
- [x] Replace: the bar's toggle, a palette command, and Ctrl+H when it
      arrives distinct from Backspace; Replace and Replace all, the latter
      one buffer step. Unavailable in Preview and Diff, with a reason.
- [x] Preview's find scrolls to the block holding the match.
- [x] Draw the bar's rows (`input`, `button`, count, `‹` `›`) and matches on
      `search.match`; mouse on its toggles and buttons.

### Acceptance criteria
- `find.rs` tests: case, regex, an invalid regex's error, wraparound.
- `editing/tests.rs`: prefill, Enter and Shift+Enter, Escape's cursor,
  Replace, Replace all undone in one step, Replace refused in Preview.
- `docview/tests.rs`: find in Preview scrolls to the block.

### Out of scope
- Replace in files (Code editing spec).

### Risks / blockers
- Ctrl+H is Backspace without the kitty protocol; the binding only applies
  when the key event says Ctrl and `h`.

### Notes
- Matches recompute on each generation; the bar keeps the query.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 05 subagent). Drafts used:
none (questions 04 concerns Phases 02, 04, 07 and 09).

- Modules added: `tui/find.rs` (`Find`: query, `Aa`, `.*`, the
  replacement, which field typing goes to, whether typing goes to the bar,
  the origin typing finds from; `pattern` built as `search.text` builds
  it, plus multi-line and CRLF `^`/`$`; `refresh` finds again only when
  the text's `Arc` or the pattern changed; `label` ("2 of 3", "3
  matches", "No results", "Invalid: …"); `find_all`, `current`,
  `nearest`, `step` wrapping, `replacement` expanding `$1` with `.*`,
  `line_cells`, `shown`, `release`; on `App`: `findable`, `replaceable`,
  `open_find`, `find_key`, `find_click`, `paste_find`, `close_find`,
  Replace and Replace all, `find_rows`, `finding`, `draw_find` with its
  `Bar`).
- Modules changed: `Cargo.toml` (`regex = "=1.13.1"` in `scry`, with its
  comment; already in the tree through `scryned`); `tui/buffer.rs`
  (`replace_each`: several replacements as one undo step);
  `tui/document.rs` (`Document::find`); `tui/commands.rs`
  (`FindInDocument` runs, `Needs::Document`; new `ReplaceInDocument`,
  `search.replace-in-document`, Ctrl+K s r, Ctrl+H); `tui/editing.rs`
  (`check_editing` and `run_editing` for both; a paste while typing in the
  bar goes there; a press in the text sends keys to the document again;
  `change` visible to `find`); `tui/actions.rs` (routing);
  `tui/app/keys.rs` (a focused document's bar takes its keys before the
  direct bindings, Ctrl keys excepted; Escape closes it from the text
  too); `tui/app/mouse.rs` (`Hit::Find` with hover tips, clicks);
  `tui/docview.rs` (the bar's rows under the header in `draw_document`
  and `shown_documents`; matches on `search.match` in Source, Preview and
  Diff under the selection; no terminal cursor while typing in the bar);
  `tui/navigator.rs` (`marker` shared); `tui/mod.rs` (module table).
- Tests added: `find::tests::case_and_regular_expressions_change_what_matches`,
  `an_invalid_expression_says_why_and_matches_nothing`,
  `stepping_wraps_around_and_starts_from_the_cursor`,
  `a_replacement_expands_groups_only_with_a_regular_expression`,
  `matches_are_kept_until_the_text_or_the_pattern_changes`,
  `typing_goes_to_the_field_of_its_choice`,
  `a_match_paints_the_cells_of_each_line_it_touches`;
  `editing::tests::find_opens_from_the_selection_moves_between_matches_and_escape_keeps_the_match`,
  `replace_takes_the_current_match_and_replace_all_is_one_undo_step`,
  `replace_is_refused_in_preview_where_find_matches_the_rendered_text`,
  `the_find_bars_controls_answer_the_mouse`;
  `docview::tests::find_in_preview_scrolls_to_the_block_holding_the_match`.
  `docview::tests::diff_keys_and_mouse_select_and_copy_its_lines` gained a
  find in Diff and Replace's refusal there.
- Existing tests changed: `app::tests::the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  (Keyboard shortcuts has one more row, Replace in document, so 52 Downs,
  not 51).
- Test count: 1018 before, 1030 after (`cargo test --workspace`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: the current match is the one the selection covers, so
  Enter after moving the cursor goes to the next match from the cursor.
  Typing finds the first match from where the cursor was when the bar
  opened (or the last match moved to); with none, the cursor goes back
  there. Ctrl+F on the current match keeps the query, so an expression is
  never replaced by its match. The bar takes its keys while typing goes
  to it: Tab between its fields, Alt+C, Alt+R and Alt+A (Replace all),
  Enter in the replacement replaces; other cursor keys do nothing there,
  and Ctrl keys run their commands. A press in the text sends keys to the
  document, the bar staying; a click on its field or Ctrl+F takes them
  back. Escape closes the bar from its text too. Its fields are typed at
  the end, as the other prompts are. Beyond the spec's elements the bar
  has the tree's disclosure marker for Replace and a close mark; in Preview
  and Diff the marker is drawn disabled and says why. A match does not
  run across a wrapped Preview row's break, since each laid-out row is a
  line of Preview's text. Replace with `.*` expands `$1` and `${name}`.
  Review captures of the bar are Phase 10's `32-find`.
- Developer observations added to Phase 13: Shift+Enter and Alt+C, Alt+R
  and Alt+A in the find bar, folded into the keys item.

## Phase 06 - Indentation, go to line, line numbers and language

Goal: Enter keeps indentation, selected lines indent, the palette goes to a line, line numbers can be turned off, and a file's language and a project's recent files are kept in client state.

### Tasks
- [x] Enter keeps the line's leading whitespace; with lines selected, Tab
      and Shift+Tab indent and outdent by one level in the file's style
      (tabs, else the width its lines use, else four spaces), as one step.
- [x] Palette: `:42` and `:42:7` move Source's cursor, or scroll Preview to
      the block holding the line; Go to line… opens the palette at `:`.
- [x] `config.rs` `[documents] line-numbers` (default true); `draw_source`
      drops the gutter when false.
- [x] Clicking the presentation row's cursor position opens Go to line…;
      clicking the language chip, or Set language…, lists `highlight.rs`'s
      syntaxes and Auto detect; the choice highlights that file and is kept
      per workspace and path in `persist.rs`.
- [x] Recent files per project in `persist.rs`, newest first, capped;
      Find file with an empty query lists them first.

### Acceptance criteria
- `buffer.rs`/`editing/tests.rs`: indentation in tab, two-space and
  unindented files; outdent past column 0; one undo step.
- `app/tests.rs`: `:42`, `:42:7`, Go to line… in Source and Preview; a
  click on each chip; line numbers off.
- `app/tests.rs`: a file's language set and files opened, the client state
  saved and loaded into a new `App`, both kept (spec acceptance 1).

### Out of scope
- Tabs-to-spaces conversion (Code editing spec, questions 01, 6).

### Risks / blockers
- `document_facts` places the chips; hit areas must match what is drawn.

### Notes
- Old `tui-state.toml` files load with the new fields empty.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 06 subagent). Drafts used:
none (questions 04 concerns Phases 02, 04, 07 and 09).

- Modules added: `tui/goto.rs` (`parse` of `line` and `line:column`;
  `Chip` (the language chip, the position) and the command each runs; on
  `App`: `hint` (a file's chosen language, else its extension or name),
  `check_goto`, `open_go_to_line`, `refresh_go_to_line` (one choice for
  what is typed, disabled with the reason), `go_to_line`,
  `open_languages`, `choose_language`).
- Modules changed: `tui/buffer.rs` (`indent_unit`, `indentation`,
  `spans_lines`, `indent`, `outdent`, `reshape`: line-start changes as one
  step, cursor and anchor moved with their text); `tui/editing.rs` (Enter
  carries the line's indentation; Tab indents lines when the selection
  runs over a line break, else types a tab; Shift+Tab outdents;
  `check_editing` asks `check_goto`; `key_resource` shared);
  `tui/config.rs` (`[documents] line-numbers`, default true);
  `tui/docview.rs` (`DocSettings::line_numbers`; `draw_source` drops the
  gutter when off; `Documents` keeps languages and each project's recent
  files, `RECENT_FILES` = 20; `open_document` records a file opened in its
  project; Source and Diff highlight with the chosen language, which is in
  their stamps; `document_facts` names the chips, `draw_facts` records
  `Hit::Chip` with a hover style); `tui/highlight.rs` (`PLAIN`, `names`,
  `syntax_for` tries an exact syntax name first); `tui/persist.rs`
  (`languages`, `recent_files`, absent in older state);
  `tui/app/focus.rs` (saved and restored); `tui/commands.rs`
  (`Cmd::GoToLine`, `search.go-to-line`, Ctrl+K s l; `Cmd::SetLanguage`,
  `edit.set-language`, Ctrl+K e l); `tui/actions.rs` (both run; `:` after
  `>` or first in Find file opens Go to line, Backspace past its `:`
  lists commands; `Pick::GoToLine` and `Pick::Language`; Find file lists
  the project's recent files first, `recent_of_active`);
  `tui/app/keys.rs` (the two picks); `tui/app/mouse.rs` (`Hit::Chip`:
  click, hover tip, wheel and right-click as the header);
  `tui/places.rs` (`under` shared); `tui/mod.rs` (module table, the
  setting).
- Tests added: `buffer::tests::a_level_of_indentation_follows_the_texts_style`,
  `indentation_is_the_lines_leading_blanks_up_to_the_cursor`,
  `selected_lines_indent_and_outdent_as_one_step_keeping_the_selection`;
  `editing::tests::enter_keeps_indentation_and_tab_indents_selected_lines_in_the_files_style`
  (tab, two-space and unindented files; outdent past column 0; one undo
  step each); `goto::tests::a_line_and_a_column_are_counted_from_one`;
  `highlight::tests::every_listed_syntax_is_found_by_its_name`;
  `app::tests::go_to_line_moves_sources_cursor_and_scrolls_preview_to_the_block`
  (`:42`, `:42:7`, Go to line…, past the end, the position chip, line
  numbers on and off, Preview scrolled to the block, refused in Diff),
  `the_language_chip_sets_a_files_language_and_auto_detect_returns_it`,
  `a_files_language_and_the_recent_files_are_kept_across_a_restart`
  (spec acceptance 1; Find file's `:` too). `config::tests::defaults_parse_and_refusals`
  and `persist::tests::state_round_trips_through_a_file` cover the new
  setting and fields.
- Existing tests changed: `app::tests::the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  (Keyboard shortcuts has two more rows, Go to line… and Set language…, so
  54 Downs, not 52); `integration-tests/tests/tui.rs`'s `DocSettings`
  literal gains `line_numbers: true` (a new field; no expected text
  changed).
- Test count: 1030 before, 1039 after (`cargo test --workspace`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: "lines selected" is a selection running over a line break;
  within one line Tab replaces it with a tab, as typing does, and with no
  selection Tab types a tab. Shift+Tab with no selection outdents the
  cursor's line. Empty lines are not indented. The file's style: a tab
  when more lines start with one than with spaces, else the most frequent
  step in leading spaces (the narrower on a tie), else four spaces, read
  from the first 1000 lines; a level out removes a leading tab or up to
  that many spaces (four in a tab file). Enter with the cursor inside the
  indentation carries only what is before it. `:` typed after the
  palette's `>`, or first in Find file, opens Go to line; Backspace past
  its `:` returns to the command palette. Go to line is refused in Diff
  and on an image; a line past the end goes to the last and says so; in
  Preview the column is ignored and Preview's cursor goes to the line's
  block. No direct key for either command (Ctrl+K s l, Ctrl+K e l). The
  language is kept as the syntax's name and highlights Source and Diff;
  Preview's code blocks keep their fence's language. Recent files: a file
  opened from a project (its tab's home) goes first in that project's
  list, at most 20; Find file shows them as `file · recent` before its
  changed files, a changed file opened lately ranking as recent in its
  change row, and they rank a little higher when a query is typed too.
  With line numbers off, the cursor's line keeps `line.current`. Review
  captures of line numbers on and off are Phase 10's `32-find`, as
  planned.
- Developer observations added to Phase 13: none (Shift+Tab is a key
  every emulator reports alike).

## Phase 07 - Find in files and Reveal in Files

Goal: Find in files searches a project or its workspace on the daemon, fills a results tab as hits arrive, opens hits at their line, and Reveal in Files finds any file in the tree.

### Tasks
- [x] `Cmd::FindInFiles` (`search.in-files`, Ctrl+K s p, palette): a dialog
      with the query, `Aa`, `.*`, include and exclude globs, and a scope
      switch, project or workspace.
- [x] `jobs.rs` `Work::Search`: `search.text` with `projectId`, or no scope
      for every root of the workspace, and `maxResults`; the output stream
      read with `stream.credit` as `git.rs` `text` reads it; hits as news in
      batches; cancel through `operation.cancel`; `partial` as the limit.
- [x] A Find in files tab (`panels.rs` resource; questions 04, 3): a header
      row per file, `line: text` rows with the match on `search.match`,
      filling in; a running line, then a total, "Cancelled", or the limit
      note with the count.
- [x] Enter or a click opens the file at the hit's line and byte column,
      keeping the tab; from the tab, Find in files refines the same query.
- [x] Reveal in Files in a result's context menu, beside the tab's and the
      palette's; it expands the workspace, project and folders, sets a
      hiding filter to All and scrolls the row into view.

### Acceptance criteria
- `jobs.rs` and `app/tests.rs`: stream batches, cancel, partial, refine.
- `tests/editing.rs` (PTY): atlas with a second folder (added with `scry
  project`), a query found in both; workspace scope finding it in notes;
  Enter opens a hit at its line and column; a long search cancelled; a
  file of more matching lines than the limit shows the note and count.
- `tests/editing.rs` (PTY): Reveal in Files from a result and from a tab,
  for `a/b/c/deep.md` in collapsed folders under a name filter that hides
  it, finds it selected and on screen.

### Out of scope
- Replace in files; searching several workspaces.

### Risks / blockers
- Cancelling needs a search slow enough to catch; a large generated tree
  in the test's own root, not the fixtures.

### Notes
- The CLI's `scry search text` stays the model for the stream.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 07 subagent). Drafts used:
questions 04, 3 (one Find in files tab per project; a new search there
replaces its results and cancels one running; from the tab the dialog
refines the same query, toggles and globs; a workspace-wide search uses
the tab of the project it started from). Reveal in Files is 019 Phase
03's command, reused: no second implementation.

- Modules added: `tui/infiles.rs` (the dialog: query, `Aa`, `.*`,
  include and exclude globs separated by commas, the project or workspace
  scope; `Searches`, each project's `Results` and the running jobs; hits
  grouped by file; the status line; the results tab's drawing, keys,
  wheel, scrollbar and mouse rows; opening a hit; `LIMIT` = 1000 hits).
- Modules changed: `tui/jobs.rs` (`Work::Search`, `jobs::Search`,
  `News::Hits`, `News::Searched`, `Searched`; `searching` calls
  `search.text` on a session of its own, reads its output stream with
  `stream.credit` as `git.rs` `text` does, sends each frame's complete
  lines as one batch, polls its stop flag every 100 ms and sends
  `operation.cancel`, and reads the end from `operation.get`; `max` is
  capped by the daemon's `searchResults` limit); `tui/panels.rs`
  (`Resource::Results { workspace, project }`); `tui/commands.rs`
  (`Cmd::FindInFiles`, `search.in-files`, Ctrl+K s p; `Kind::Result`,
  whose menu is Open, Open to the side, Copy path, Reveal in Files);
  `tui/actions.rs` (check and run; Open on a result opens it at its hit;
  a results tab's target is its selected result's file);
  `tui/entries.rs` (a search's news goes to `infiles`);
  `tui/app.rs` (`searches`); `tui/app/keys.rs` (`Overlay::FindInFiles`,
  its keys and paste; the results tab's keys); `tui/app/mouse.rs`
  (`Hit::Result`, `Scrolls::Results`: click opens, right-click opens the
  result's menu, wheel, scrollbar, hover name; dialog rows);
  `tui/app/focus.rs` (closing the tab cancels its search and forgets its
  results); `tui/screen.rs` (the tab's label, search icon, view, the
  dialog, where keys go); `tui/goto.rs` (`go_to_hit`: a byte column to
  cells, then Go to line); `tui/docview.rs` (a hit waits for its
  document's first read); `tui/mod.rs` (module table).
- Tests added: `jobs::tests::hits_stream_in_batches_of_whole_lines`,
  `a_search_ends_complete_at_its_limit_cancelled_or_failed`,
  `a_search_reports_for_its_workspace`;
  `infiles::tests::globs_are_separated_by_commas_and_a_query_builds_as_search_text_does`,
  `hits_group_by_file_and_the_status_line_counts_them`,
  `a_hit_row_highlights_its_match`;
  `app::tests::find_in_files_fills_its_projects_tab_in_batches_opens_hits_and_refines_from_it`
  (batches, Enter at line and byte column once read, refine, a new
  search cancelling one running and dropping its late hits, Escape
  cancelling, the limit note, the workspace scope, closing the tab),
  `a_find_in_files_results_menu_reveals_its_file_in_files_and_opens_it_at_the_hit`;
  `tests/editing.rs` (PTY)
  `find_in_files_searches_two_folders_or_the_workspace_opens_hits_stops_at_its_limit_and_cancels`
  (atlas with a folder added by `scry root add` and `scry project set`;
  an exclude glob; Enter opens `found.txt` at 2:12; workspace scope finds
  notes; 1200 matching lines stop at 1000 with the note; a 2500-file
  generated tree in the test's own folder, cancelled),
  `reveal_in_files_from_a_result_and_from_a_tab_shows_a_file_three_folders_down`.
- Existing tests changed: `app::tests::the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  (Keyboard shortcuts has one more row, Find in files, so 55 Downs, not
  54); `commands::tests`' `targets()` lists the new `Kind::Result`
  (no expected text changed).
- Test count: 1039 before, 1049 after (`cargo test --workspace`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: Find in files searches from a results tab's project, else
  the project of a navigator row or entry selected (as the PTY test's
  click on atlas selects it), else the active project; with none it is
  refused. From elsewhere than its tab the dialog starts from the
  project's last query, the focused document's one-line selection as
  its text. The dialog's scope is a toggle (Alt+W), beside Alt+C and
  Alt+R as the find bar has them; Tab and the arrows move between its
  three text fields; a click on a row focuses a field or switches a
  toggle. A header row opens its file's first hit. Escape in the tab
  cancels a running search; a stop asked for reads as Cancelled even
  when the daemon had finished. The tab routes as a document and is
  kept in client state, showing "No search yet" after a restart; its
  results are not kept. Its status line: "Searching atlas for “x”… N
  results in M files · Esc cancels", then "N results in M files for
  “x” in atlas", "No results for…", "Stopped at the result limit: N
  results in M files; refine the search to see the rest", "Cancelled
  after…", or "Failed after…: reason". Hits show their line number,
  their text without leading blanks, the match on `search.match`, cut at
  the left when the match is past the middle. Opening a hit in Preview
  scrolls to its block, as Go to line does. Review captures of the tab
  are Phase 10's `33-find-in-files`, as planned.
- Developer observations added to Phase 13: none (Alt+W is delivered as
  Alt+C and Alt+R are, already listed for the find bar).

## Phase 08 - Scratches

Goal: New scratch opens a nameless document kept only in the recovery store, hidden when closed, reopened from its project's Scratch group, and discarded for good on request.

### Tasks
- [x] `NewScratch` runs (Ctrl+N, Ctrl+K f n, palette): `Scratch-N` in the
      active project, the next unused N, a record (`Place::Unsaved`)
      written at once, nothing sent to the host.
- [x] `recovery.rs`: the header gains `hidden` (absent in old records);
      closing a scratch's tab sets it without asking; it is restored
      hidden; `guard_close` and Quit never ask about a scratch.
- [x] Scratch tab: its name in italic on the `tab.*` roles.
- [x] `navigator.rs`: the Scratch group under its project after Shells and
      before Files, drawn only while it has a scratch; a row per scratch,
      name on `text`, first line on `text.muted`; choosing one reopens it.
- [x] Find file matches scratch names and opens them.
- [x] Discard scratch… (Scratch row and tab menus, palette): one question
      naming the scratch and its line count, then the record deleted.
- [x] Retire `commands.rs` `SCRATCH` and the scratches' "not in this
      prototype" reasons.

### Acceptance criteria
- `recovery/tests.rs`: an empty scratch's record; `hidden` kept across a
  restore; old records load.
- `app/tests.rs`: Scratch-N numbering; close asks nothing; Quit lists no
  scratch; Discard's question text.
- `tests/editing.rs` (PTY): a scratch typed, closed, `scry tui` killed
  (`Sandbox::crash`) and restarted: still hidden, listed in the Scratch
  group, reopened there with its text; Discard scratch removes another,
  gone after a restart.

### Out of scope
- Save as (09); scratch Trash, Rename, Export copy (later Scratch spec).

### Risks / blockers
- A scratch's `DocKey` must never meet a real path's; key it apart.

### Notes
- Ctrl+K ? s's scripted scratch scenario goes in Phase 09 with Save as.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 08 subagent). Drafts used:
none (questions 04 concerns Phases 02, 04, 07 and 09). Scratches use
016's record with no location (`Place::Unsaved`: name and project)
unchanged; the header gains only `hidden`.

- Modules added: `tui/scratch.rs` (`next_name`, the group's order,
  `Listed`/`Scratches`; `App::scratches`, `new_scratch`, `open_scratch`,
  `scratch_target`, `ask_discard_scratch`, `discard_scratch`,
  `list_scratches`; `is_scratch_view`).
- Modules changed: `tui/document.rs` (`Scratch::path`, `scratch_path`,
  `scratch_of`, `is_scratch`: a scratch's `DocKey` path is
  `scratch:<project>/<name>`, which no POSIX or Windows absolute path can
  be); `tui/recovery.rs` (`Record::hidden`, the header's `hidden` with
  `#[serde(default)]`; `Record::key` keys an unsaved record apart;
  `checkpoint` records a scratch with no tab hidden, a transition, so it
  commits at once; `open_recovery` restores a hidden scratch with no tab
  and closes one the client state kept, opens a shown one with
  `Role::Scratch`, and closes a scratch tab with no record; module docs);
  `tui/docview.rs` (`reconcile_documents` keeps a scratch with no tab and
  makes no document for a scratch path with none); `tui/editing.rs`
  (`Answer::DiscardScratch`; `modified` false for a scratch; `draft_in`
  and `quit` leave scratches out; `NO_FILE` reworded);
  `tui/navigator.rs` (`Group::Scratch`, label `SCRATCH`, its `+` runs New
  scratch; `Key::Scratch`; `Navigator::scratches`; the group after the
  sessions and before Files; `scratch_entry`); `tui/app.rs` (`nav_item`
  of a Scratch row); `tui/app/keys.rs` (Enter opens a Scratch row);
  `tui/app/focus.rs` (`openable` and `open_item` open a scratch in its
  project, never Temporary); `tui/screen.rs` (the navigator's list
  refreshed each draw; a scratch tab italic); `tui/commands.rs`
  (`SCRATCH` retired; New scratch `Needs::Project`; `Cmd::DiscardScratch`
  `file.discard-scratch`, Ctrl+K f z; `Needs::Scratch`; `Kind::Scratch`
  [Open] [Discard scratch…]; a scratch's tab menu has Discard scratch… in
  place of the path commands); `tui/actions.rs` (check and run;
  `context_kind` gives `Kind::Scratch` for a scratch opened on from the
  navigator; Find file lists the active project's scratches; breadcrumb
  `workspace › project › name`; `Needs::Path` refuses a scratch;
  `place_of` a scratch is its project's); `tui/mod.rs` (module table).
- Tests added: `scratch::tests::the_next_name_takes_the_first_number_unused`;
  `commands::tests::a_scratchs_row_and_tab_offer_discard_scratch_and_no_path`;
  `recovery::tests::an_empty_scratch_is_recorded_at_once_and_a_closed_one_stays_hidden_across_restores`,
  `records_from_before_hidden_load_as_shown`;
  `app::tests::new_scratch_takes_the_next_number_closes_without_asking_and_reopens_from_its_scratch_group`
  (numbering, nothing sent, close asks nothing, the group's place and
  rows, reopening, Quit naming no scratch, no path, its project's place),
  `a_scratch_tab_is_italic_and_its_row_shows_its_name_then_its_first_line_muted`,
  `discard_scratch_asks_once_naming_it_and_its_lines_then_deletes_it`,
  `find_file_matches_the_active_projects_scratch_names_and_opens_a_hidden_one`;
  `tests/editing.rs` (PTY)
  `a_closed_scratch_stays_hidden_across_a_crash_reopens_from_its_group_and_discard_removes_another`.
- Existing tests changed: `recovery::tests::records_round_trip_through_their_file_and_a_damaged_one_is_refused`
  and `a_record_with_no_location_is_kept_and_restored_without_review`
  (the unsaved record's key is now `scratch:p1/Meeting notes`, the
  plan's "key it apart"); New scratch is no longer an unavailable
  command, so the tests that used it as one use another:
  `app::tests::unavailable_commands_are_found_with_their_reason_and_never_run`
  (Edit workspace settings…, Ctrl+K p s),
  `menu_and_palette_rows_hover_and_name_themselves_and_why_they_are_unavailable`
  and `a_notice_never_cuts_away_an_open_lists_row_and_a_refused_clicks_clears_with_the_list`
  (Save, with no document), `tests/arrangement.rs`
  `menu_and_palette_rows_show_label_and_key_and_the_status_line_says_the_rest`
  (Save), `captures/19-overlays.capture` (Export draft hovered);
  `the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  (Keyboard shortcuts has one more row, Discard scratch…: 56 Downs);
  the labels check lists `Group::Scratch` too.
- Test count: 1049 before (Phase 07's), 1058 after (`cargo test
  --workspace --no-fail-fast`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: N is the lowest unused in the project, so a discarded
  number is used again. New scratch takes the target's project (a row's,
  or a tab's home) before the active one; with none it says to activate a
  project, and a read-only instance refuses it. A scratch's tab shows its
  close button, never the modified mark, and opens as a kept tab routed
  by the `scratch` role. A Scratch row is its name then its trimmed first
  line, no icon, under a `SCRATCH` label whose `+` runs New scratch; a
  project with no folders or sessions but a scratch no longer shows "No
  folders, agents or shells". A hidden scratch restored is not named in
  the "Restored … from the last run" notice. Discard scratch… asks
  "Discard scratch?" with "Scratch-1 in atlas has 3 lines." and
  "Discarding deletes it for good: it has no file, and no copy is kept.",
  Discard (d) or Cancel (c), then says "Discarded Scratch-1". The
  palette's Discard scratch… needs a scratch's row or tab, else says to
  select one. Save on a scratch is still refused until Phase 09; its
  reason now reads "a scratch has no file yet; it is kept until you
  discard it, and Save as is not here yet". Review captures of the tab and
  group are Phase 10's `34-scratches`, as planned.
- Known, not changed here: Rename workspace counts hidden scratches among
  its "open documents" to close first (a hidden one is opened or
  discarded instead); a shown scratch restored is named in the notice
  that says drafts are "checked against the file once connected".
- Developer observations added to Phase 13: none.

## Phase 09 - Save as, the name step and New file conflicts

Goal: Save as saves any document through the location browser's name step, a scratch becoming the file, and New file's and Save as's conflicts offer another name or Replace.

### Tasks
- [x] `location.rs`: after the folder, a name step (`input`) taking new
      folders (`newfile::parts`), with the path chosen so far above it;
      Move to… and Copy to… keep ending at the folder.
- [x] `Cmd::SaveAs` (palette, tab and document menus' More…): starts at the
      document's folder or a scratch's project; creates the file only if
      absent, making missing folders first, in any connected workspace.
- [x] Confirmed (questions 04, 2): the tab is the new file's; a scratch
      leaves the Scratch group, its record now the file's; an edited
      original returns to Following file and its record is released.
- [x] Conflict, for New file and Save as: a dialog naming the file with
      Another name… (back to the name) and Replace (saved over the file's
      current revision), replacing today's Review path for new files.
- [x] Save on a scratch opens Save as; `editing.rs` `NO_FILE` and
      `scripted.rs` `SaveAs` go.
- [x] Finding (016 Phase 06): a saved restored draft no longer says
      "restored from the last run" when typed in again (`docview.rs:1052`).
- [x] Finding (016 Phase 06): New folder's status line drops "Making folder
      …" when a conflict reopens its dialog (`entries.rs:477`), as Save
      as's reopened name step does.

### Acceptance criteria
- `location.rs` tests: the name step, new folders, the crumb.
- `editing/tests.rs`: Save as of a file and of a scratch; conflict's two
  choices; one test per Finding, red before the fix.
- `tests/editing.rs` (PTY): a scratch saved with Save as into a new folder
  of beacon in beta; the file is there with its text, New agent here in
  that folder starts there and a shell there `cat`s it; the Scratch group
  is gone.

### Out of scope
- Rename of a scratch (later Scratch spec).

### Risks / blockers
- Re-keying a document across workspaces follows `entries.rs`'s moved
  document; the recovery record must move with it.

### Notes
- `tests/tui.rs`'s New file conflict test changes with the new dialog.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 09 subagent). Drafts used:
questions 04, 2 (once Save as is confirmed the tab, with its text and
undo, is the new file's; the original file is untouched and the draft's
recovery record goes with the document; nothing changes until then).

- Modules added: `tui/saveas.rs` (`Target`, `Dialog`, `Stage::Ask` /
  `Conflict`, `Checks`; `check_save_as`, `save_as`, the dialog's keys,
  clicks, rows and drawing; `send_save_as` (create only if absent, or
  over a revision; the name's folders made first); `saved_as` and
  `become_file` (re-keys the document, its tabs, presentation and
  placement, ends the old watch, takes the target's project);
  `check_taken`, `check_conflict`, `conflict_checked`).
- Modules changed: `tui/location.rs` (`Level::Name`, `Browser::name`,
  `naming`, `named`, `in_project`, `in_workspace`, `typing`, `entered`
  through `newfile::parts`; the ✓ row of a naming browser goes on to the
  name; the crumb and rows at the name step; module docs);
  `tui/document.rs` (`Saving::to`, `Saving::workspace`; `saved` clears
  `restored`); `tui/editing.rs` (`NO_FILE` gone; Save on a scratch opens
  Save as; `save_done`, `earlier`, `reconcile_saves`, `saves_lost` find a
  save by the workspace that sent it; a Save as outcome goes to
  `saved_as`; a new file's create conflict checks the name instead of
  Review; `Cmd::SaveAs` checked and run); `tui/recovery.rs` (a Save as in
  flight neither wants nor records a pending save); `tui/fetch.rs`
  (`Probed::Taken` carries a file's revision from `file.stat`);
  `tui/newfile.rs` (a probe not its own goes to `conflict_checked`; the
  taken notice reworded; module docs); `tui/entries.rs` (New folder's
  notice on a name in the way; `Browser::in_workspace`);
  `tui/commands.rs` (`Cmd::SaveAs`, `file.save-as`, Ctrl+K f S, in
  `DOCUMENT` and a file's or scratch's tab More…); `tui/actions.rs`;
  `tui/app.rs` (`checks`); `tui/app/keys.rs` (`Overlay::SaveAs`, its
  keys and paste); `tui/app/mouse.rs` (rows and scrollbar);
  `tui/screen.rs`; `tui/browse.rs` (the browser's folder listed for Save
  as too); `tui/scripted.rs` (the Save as scenario gone); `tui/mod.rs`
  (module table); `integration-tests/src/sandbox.rs`
  (`Sandbox::with_agent_in_beta`).
- Tests added: `location::tests::a_name_step_follows_the_folder_and_takes_new_folders`;
  `saveas::tests::a_target_steps_back_to_its_name_in_its_folder`;
  `commands::tests::save_as_is_in_a_documents_and_its_tabs_more`;
  `editing::tests::save_as_saves_a_file_into_another_projects_new_folder_and_the_tab_becomes_that_file`,
  `a_scratchs_save_is_save_as_and_a_name_in_use_offers_replace_or_another_name`;
  `recovery::tests::save_as_releases_an_edited_originals_record_and_a_scratchs_record_becomes_the_files`,
  `a_restored_draft_saved_then_typed_in_again_no_longer_says_it_was_restored`
  (Finding, red before the fix);
  `entries::tests::a_new_folder_in_the_way_reopens_its_dialog_and_stops_saying_making_folder`
  (Finding, red before the fix); `tests/editing.rs` (PTY)
  `a_scratch_saved_as_into_a_new_folder_of_beacon_is_that_file_where_an_agent_and_a_shell_start`.
- Existing tests changed: `browse::tests::a_create_conflict_keeps_the_draft_and_review_shows_the_existing_file`
  rewritten as `a_create_conflict_keeps_the_draft_and_offers_another_name_or_replace`
  (Review replaced by the conflict dialog, as planned), and its
  `Probed::Taken` given a revision; `tests/tui.rs`
  `unchanged_files_open_from_files_and_find_file_and_new_file_here_creates_once`
  (the second create's conflict opens the dialog and Replace writes, in
  place of Review) and `new_file_here_makes_new_folders_refuses_dotdot_and_reviews_a_create_conflict`
  renamed `..._a_create_conflict_offers_another_name` (Another name… saves
  the draft beside the file in the way); `app::tests::the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  (Keyboard shortcuts has Save as…: 57 Downs); `tui::tests::scripted_dialogs_write_no_destination_or_configuration_file`
  (the Save as scenario gone: 9 paths walked, so `> 8`).
- Test count: 1058 before (Phase 08's), 1067 after (`cargo test
  --workspace --no-fail-fast`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (11 allowed warnings only);
  `cargo deny check licenses` pass.
- Deviations: Save as opens at the folder step, the document's folder
  with its ✓ row selected (a scratch at its project's folders); Enter on
  ✓ goes on to the name, prefilled with the file's or scratch's name; ←
  at the name step goes back to the folder, the name kept. Its menu key is
  Ctrl+K f S, since every lowercase Files letter is taken; no direct key.
  The original's document is not kept open beside the new file: every tab
  showing it shows the new file, and reopening the original reads it in
  Following file. Once confirmed, the new file's project becomes the
  active one, so Focus mode keeps showing the tab (found by the PTY test).
  A tab already showing the destination closes in favour of the saved
  one; a destination open with a draft, or the document's own path, is
  refused at the name step. A conflict is looked at with the existing
  folder check (`file.stat`), whose `Probed::Taken` now carries the
  file's revision for Replace (client only; no protocol change); with no
  revision (not a file) Replace creates only if absent. Replace is the
  same save for New file and Save as, so a New file draft's Replace
  reports "Saved spec.md". Save as's pending save is kept by the
  destination connection's pending store, not in the draft's record: a
  crash during it leaves the draft or scratch, and the outcome is
  reported at connect as any earlier save. The Findings' tests are in
  `recovery/tests.rs` (a restore needs the store) and `entries/tests.rs`
  (New folder), not `editing/tests.rs`. New folder's notice now reads
  "New folder: a file is in the way at …; nothing changed". Review
  captures of the dialog are Phase 10's `35-save-as`, as planned.
- Developer observations added to Phase 13: none.

## Phase 10 - Review captures

Goal: captures show 020's widgets in three themes, and the coverage test maps 020's Values rows.

### Tasks
- [x] Scripts `31-selection` (Source, Preview, Diff, a terminal's
      selection, the history cursor), `32-find` (the find bar with Replace,
      line numbers on and off), `33-find-in-files`, `34-scratches` (a
      scratch tab and the Scratch group), `35-save-as` (the location
      browser's name step); each in `tests/captures.rs`.
- [x] `WIDGETS` gains 020's eight Values rows; the coverage test reads
      020's table too.
- [x] Fix differences from the mockup in 020's elements.

### Acceptance criteria
- Spec acceptance 4 as the coverage test.

### Out of scope
- Visual judgment (Phase 13).

### Risks / blockers
- None known.

### Notes
- `SCRYNE_CAPTURES` per `captures/README.md`.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 10 subagent). Drafts used:
questions 04, 2 (Save as's captures show the browser and the conflict
dialog as Phase 09 built them) and 3 (one Find in files tab for atlas).

- Captures added, each in tokyo-night, catppuccin-latte and terminal and
  checked for RGB under 16 colours and `NO_COLOR`:
  `31-selection` (`source`, `preview`, `diff`, `terminal`, `history`,
  `history-selection`: a drag in each view, a shell's live screen with
  "selected: Ctrl+C copies", the history view's cursor on the bottom
  line shown, a drag there); `32-find` at 172 × 40 (`find`, `replace`,
  `invalid`, `preview`, `go-to-line`, `languages`, and `numbers-off`
  after a restart with `[documents] line-numbers = false`);
  `33-find-in-files` (`dialog`, `results`); `34-scratches`
  (`scratches`: two italic scratch tabs and the Scratch group; `hidden`;
  `scratch-menu`; `discard`); `35-save-as` (`folder`, `workspaces`,
  `name`, `conflict`: New file's and Save as's shared dialog).
- Modules changed: `integration-tests/src/capture.rs` (`Step::Setting`,
  a `setting "LINE"` step appending to the client's `tui.toml` for the
  next `restart` to read; a script with a setting and no later restart
  is refused); `integration-tests/src/sandbox.rs` (`append_setting`,
  `appended`); `captures/README.md` (the step);
  `integration-tests/tests/captures.rs` (the five scripts; `WIDGETS`
  gains Selection, History view cursor, Find bar, Line numbers (020's
  row: on, current, off), Find in files results, Scratch tab, Scratch
  group and Location browser; the coverage test reads 020's Values
  table; `EDITING` maps spec acceptance 4 and 020's pickers, menus and
  dialogs); `tui/find.rs` (Replace's field gives way, down to 8 cells,
  so Replace and Replace all both fit its row); `tui/screen.rs` (the
  status line's input destination says "find bar: Enter next ·
  Shift+Enter previous · Tab next field · Esc closes" while typing goes
  to the bar).
- Tests added: `capture::tests::a_setting_is_appended_for_a_later_restart_to_read`;
  `editing::tests::a_narrow_find_bar_keeps_replace_all_beside_a_shorter_replacement`
  and `the_status_line_says_typing_goes_to_the_find_bar` (both red before
  their fix); `tests/captures.rs` `selections_and_the_history_cursor`,
  `find_bar_replace_and_line_numbers`, `find_in_files_dialog_and_results`,
  `scratch_tabs_and_the_scratch_group`,
  `save_as_location_browser_and_conflict` and
  `selections_the_find_bar_line_numbers_find_in_files_scratches_and_save_as_have_review_captures`
  (spec acceptance 4). `every_widget_state_has_review_captures_in_three_themes`
  now reads 020's table. No existing test's expected text changed.
- Test count: 1067 before, 1076 after (`cargo test --workspace
  --no-fail-fast`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass; wasm32
  builds of `scryne-protocol` and `scryne-client` pass; Windows clippy and
  Windows build pass; `cargo audit` pass (11 allowed warnings only);
  `cargo deny check licenses` pass.
- Compared with the mockup (020's elements only): the mockup draws none
  of 020's elements but Source's gutter, which matches in characters and
  roles; its two cells between number and text and its change-bar
  column stay as 017 Phase 13 and questions 01, 13 left them. Each
  element was checked against 020's Values instead: the selection on
  `selection` in every view; the history cursor one cell on `cursor`;
  the find bar on `surface.raised` with its fields on `input`, `Aa` and
  `.*` as buttons, matches on `search.match`; the gutter on `gutter`
  with the current line on `line.current`; result headers bold
  (`title`), hits with the match on `search.match`; scratch tabs italic;
  Scratch rows the name in `text`, the first line in `text.muted`; the
  location browser on `surface.raised`, the path so far above its list,
  the name on `input`. Two differences, fixed: at the default 120–140
  columns Documents is too narrow for Replace's row, which dropped
  Replace all; and the status line said "type to edit" while typing
  went to the find bar.
- Deviations: `32-find` runs at 172 × 40, since at 140 columns the
  presentation row has no room for the language chip it clicks. Save
  as's dialog shows the sandbox's temporary paths, as the status line
  of other captures does. The harness has no Shift keys, so every
  selection is made by dragging.
- Findings for Phase 11 (not changed here): the find bar's query field
  shrinks to make room for a long "Invalid: …" label, so its row and
  Replace's no longer line up; a terminal selection that runs on to the
  next row highlights the first row's blank cells to the view's edge.
- Developer observations added to Phase 13: none (its captures item
  covers these scripts).

## Phase 11 - Walkthrough and docs

Goal: `docs/tui-walkthrough.md` covers 020 with scenarios that run against a scratch sandbox, and the docs match what shipped.

### Tasks
- [x] Scenarios: selecting and copying in Source, Preview, Diff and a
      terminal; find and replace; go to line and Set language; Find in
      files and Reveal in Files; scratches from New scratch to Save as;
      New file's conflict.
- [x] Update `docs/tui-design.md` (terminal input and mouse: no separate
      select mode; scratch documents; key collisions for Ctrl+H and
      Ctrl+Shift+C), `docs/client-editing.md` where it describes Save as or
      scratches, `TODO.md`, and `tui/mod.rs`'s module table.
- [x] Run every scenario against a scratch sandbox through the terminal
      driver, never the developer's own; list findings.

### Acceptance criteria
- Every scenario runs as written.

### Out of scope
- Getting-started guide (022).

### Risks / blockers
- None known.

### Notes
- Follow 019 Phase 09's way of running scenarios.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 11 subagent). Drafts used:
questions 04, 1 (the walkthrough's "Where copies go", 4.4, tui-design's
copy route and client-editing's Export draft follow the host route), 2
(15.8 and tui-design: Save as on an edited file moves the tab to the new
file, the original keeps its text) and 3 (15.6: one Find in files tab,
refined from itself).

- Walkthrough: new Scenario 15 (15.1 Source selection and copy, 15.2
  Preview and Diff, 15.3 a terminal view and the history cursor, 15.4 find
  and replace, 15.5 indentation, Go to line, Set language and line
  numbers, 15.6 Find in files and Reveal in Files, 15.7 scratches from New
  scratch to Save as, 15.8 New file's conflict and Save as on a file).
  Stale text from earlier phases fixed: the opening (Scenario 15, spec
  020); How to find commands (a terminal's Ctrl+C copies a selection); 4.2
  (the history view's cursor); 4.4 (the copy route by host, the copy
  dialog); 6.1 (Preview's cursor); 6.4 steps 7–8 (New file's conflict
  dialog, not Review); 7 (the Save as script is gone, New scratch works);
  12.3 (clickable chips); 13.1 (the Scratch group); 14.1 step 5 (the text
  menus' Cut, Copy, Paste, Copy as Markdown, greyed with nothing
  selected).
- Docs: `docs/tui-design.md` (context-menu table with Scratch rows, hits,
  session Copy; the copy route by host; terminal mouse and keys with no
  select mode; direct bindings for Replace, Find in files, Go to line, Set
  language, Reveal in Files, Save as…, Discard scratch…, Copy as Markdown,
  indentation; collisions for Ctrl+H, Ctrl+Shift+C, Shift+Home/End and
  Ctrl+Shift+arrows; what 020 shipped for scratches),
  `docs/client-editing.md` (a scratch's record from creation, `hidden`,
  restored with no tab; Discard scratch… and Save as release records;
  Quit never asks about scratches; Export draft takes the host route),
  `TODO.md` (020's entry: questions 04 open; the micro double/triple-click
  candidate removed), `tui/mod.rs` (020 phases in the module table).
- How run: a temporary ignored integration test drove `scry tui` through
  the harness's `Tty` at 172 × 48 (shell inside, `SSH_CONNECTION` set,
  `DISPLAY`, `WAYLAND_DISPLAY`, `TMUX` and `STY` empty), with
  `scripts/tui-sandbox.sh` wrapped to `--dir` a scratch directory; 4.4's
  copy dialog ran with `STY` set for that one launch. The test and the
  scratch sandbox are deleted. Every new or changed scenario ran as
  written; 15.6 step 7's cancel depends on timing (50,000 files, Esc at
  once) and says so.
- Tests added: none. Test count: 1076 before, 1076 after.
- Findings, 020's own (added to Phase 12): the status line's key hints
  for Preview (`↑↓ select · Space checkbox…`) and for Diff and read-only
  documents (`↑↓ PgUp PgDn scroll`) predate Phase 03's cursor; a scratch's
  input destination reads `document Scratch-1 · no project · alpha` though
  it is in atlas; Find in Preview does not match a diagram's stand-in text
  drawn when the terminal has no graphics (README's flowchart:
  `Navigator` finds nothing). Re-seen, already in Phase 12: the find bar's
  rows misalign with a long `Invalid: …` label; a terminal selection over
  a row break highlights to the view's edge; a restored scratch is named
  in the notice about drafts "checked against the file".
- Outside 020: a folder a shell made in atlas after launch (`gen`, 50,000
  files) never showed in atlas's Files tree, even after Reveal in Files
  re-expanded it (018's tree refresh; seen once, cause not checked).
- Not findings: a single click on a Scratch row selects it and Enter
  opens it, as for file rows (spec New file and scratches 3 says
  "selecting … reopens it"); Paste's description names this machine's
  clipboard even over SSH, where running it says to use the terminal's
  paste.
- Checks: `cargo fmt --check`, clippy (Linux), `cargo test --workspace`
  (1076 passed, 0 failed), both wasm32 builds, clippy and the build for
  `x86_64-pc-windows-gnu`, `cargo audit` (11 allowed warnings) and
  `cargo deny check licenses` all pass.
- Deviations: none from the plan. The scenarios ran in a scratch sandbox
  through a temporary test rather than the default sandbox directory, as
  the phase brief requires.
- Developer observations added to Phase 13: none (its items already cover
  key delivery, OSC 52 in a real emulator and mouse timing).

## Phase 12 - Findings from Phase 11

Runs before Phase 13, which stays deferred. Takes the Phase 11 findings
that are 020's own; tasks are filled in when Phase 11 reports.

Goal: editing, scratches and Find in files behave as the walkthrough describes.

### Tasks
- [x] A long "Invalid: …" label keeps the find bar's two rows aligned.
- [x] A terminal selection that continues onto the next row does not
      highlight the first row's blank cells to the view's edge.
- [x] Save as's pending save is written into the draft's recovery record
      (016 Draft recovery 1: a record keeps any pending save).
- [x] Rename workspace does not count hidden scratches as open documents.
- [x] A scratch restored at launch is not named in the notice about
      drafts "checked against the file".
- [x] Phase 07's PTY cancel test does not depend on search timing (a
      seam that holds the search until cancelled, or an equivalent).
- [x] The status line's key hints for Preview, Diff and read-only
      documents say what ↑↓ do now (move the cursor), not `select` or
      `scroll`.
- [x] A scratch's input destination in the status line names its project,
      not `no project`.
- [x] Find in Preview matches a diagram's stand-in text where the terminal
      draws it as text (no graphics).

### Acceptance criteria
- One test per task, red before the fix.

### Out of scope
- Findings outside 020's work (routed to a later spec).

### Risks / blockers
- None known.

### Notes
- None.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 12 subagent). Drafts used:
none new (questions 04, 2 as Phase 09 built it: a Save as confirmed after
a restart still moves the draft or scratch to the new file).

- Modules changed: `tui/find.rs` (one field width for both rows, from the
  controls, a 24-cell `LABEL_ROOM` and Replace's buttons, so the label
  never changes it; a longer label is cut with `…` before `‹ › ×`, Enter
  saying it whole; `Find::refresh` takes Preview's stand-ins, and one that
  matches makes its visual's character a match; module docs);
  `tui/docview/text.rs` (`stand_ins`: each visual with no picture, its
  character's range and its fallback lines); `tui/docview.rs` (a matched
  visual's stand-in rows on `search.match`); `tui/terminal.rs`
  (`Term::marked`: a row not wrapped is drawn selected up to its last
  character, plus one cell for its line break when the selection goes on,
  as it copies); `tui/recovery.rs` (`PendingSave::to` and the header's
  optional `to`, absent in older records; a record keeps any pending save,
  Save as's with its target, restored into `Saving::to`; a scratch
  restored shown is not named in the "Restored … checked against the
  file" notice); `tui/saveas.rs` (`Target` serializes); `tui/screen.rs`
  (key hints `↑↓ move the cursor · Space checkbox · Enter comment or reply
  · Ctrl+Z undoes` in an editable Preview, `↑↓ move the cursor · Shift
  selects · Ctrl+C copies` in Diff and read-only text, `scroll` only for an
  image's Preview; a scratch's input destination names its project);
  `tui/workspaces/manage.rs` (Rename workspace counts no hidden scratch;
  `workspace_renamed` re-keys a workspace's scratches, their records
  following at the next checkpoint); `tui/jobs.rs` (`HOLD_SEARCH`,
  `SCRYNE_TEST_HOLD_SEARCH=1`: a search reads nothing the daemon sends
  until stopped); `tui/actions.rs` (outside 020, below);
  `docs/tui-walkthrough.md` (15.2 the key hints, 15.3 a selection over a
  row break, 15.4 step 5 the bar's width and a new step 8 for the
  flowchart's text, 15.6 step 8 Reveal lists again and `gen` shows, 15.7
  steps 3 and 5); `docs/client-editing.md` (Save as's pending save in the
  record).
- Tests added, each red before its fix:
  `editing::tests::a_long_invalid_label_keeps_the_find_bars_rows_aligned`,
  `terminal::tests::a_selection_over_a_row_break_stops_at_the_rows_text`,
  `recovery::tests::a_save_as_in_flight_is_kept_in_the_drafts_record_and_settled_after_a_restart`,
  `recovery::tests::rename_workspace_takes_hidden_scratches_along_and_their_records_follow`,
  `recovery::tests::a_restored_scratch_is_not_named_among_drafts_checked_against_their_file`,
  `editing::tests::the_status_line_says_the_arrows_move_the_cursor_in_preview_diff_and_read_only_text`,
  `app::tests::a_scratchs_input_destination_names_its_project`,
  `docview::tests::find_in_preview_matches_a_diagrams_stand_in_text_where_it_is_drawn`,
  `browse::tests::reveal_in_files_lists_the_folders_above_again_so_a_folder_made_since_shows`;
  and `tests/editing.rs` (PTY) `find_in_files_cancels_a_search_held_running`,
  the cancel taken out of Phase 07's test into its own sandbox with the
  hold (a timing fix, so not red first).
- Existing tests changed: `tests/editing.rs`
  `find_in_files_searches_two_folders_or_the_workspace_opens_hits_stops_at_its_limit_and_cancels`
  renamed `..._opens_hits_and_stops_at_its_limit`, its cancel and its
  2500-file tree gone (`bulk` keeps one excluded matching file, so the
  exclude glob is still checked);
  `editing::tests::a_narrow_find_bar_keeps_replace_all_beside_a_shorter_replacement`
  (the replacement field is now as wide as the query's, not narrower);
  `terminal::tests::the_selection_and_the_history_cursor_draw_on_their_roles`
  and `app::tests::the_history_view_selects_with_shift_escape_clears_then_leaves_and_the_menu_copies`
  (a row the selection runs on from is drawn to its line break, not to the
  view's edge); `recovery::tests::save_as_releases_an_edited_originals_record_and_a_scratchs_record_becomes_the_files`
  (the draft's record now holds Save as's pending save, the reverse of
  Phase 09's assertion, as this phase's task asks);
  `records_round_trip_through_their_file_and_a_damaged_one_is_refused`
  (a pending save with a Save as target round-trips; one without writes no
  `to`).
- Outside 020, investigated as asked ("a folder a shell made in atlas
  after launch never showed in its Files tree, even after Reveal re-expanded
  it"): real, and not about the 50,000 files. The tree watches no folders.
  A listing is asked for again only when it is stale, and expanding a
  folder marks it so (`folder_opened`). Reveal in Files only added folders
  to the expanded set (`Navigator::reveal_entry`), so an already-listed
  root kept its old listing and the reveal waited for a row that never
  came. Fixed in `App::reveal_in_files`: the folders above the entry are
  marked stale (`relist`), as expanding does; test above (`browse`). Not
  fixed (a spec decision): an expanded tree still does not notice outside
  changes by itself; that needs a folder watch or a Refresh command.
- Test count: 1076 before, 1086 after (`cargo test --workspace
  --no-fail-fast`, all pass).
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (the scry
  crate's 510 run again after the last test edit); wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and Windows
  build pass; `cargo audit` pass (11 allowed warnings only); `cargo deny
  check licenses` pass.
- Deviations: the find bar's fields are one width on both rows at every
  width (Phase 10 made the replacement narrower; now both give way
  together), and the query field is narrower at middling widths to leave
  the label 24 cells. A matched diagram or image counts as one match
  however often its text matches, and is selected whole (Selection 6).
  The hold is a client test seam read from the environment, in place of a
  daemon change, which the run rules forbid. A Save as from a document
  with no draft (Following file) still writes no record, as before: its
  connection's pending store reports it at connect.
- Developer observations added to Phase 13: none.

## Phase 13 - Developer testing

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

Goal: the developer records the observations no test can make.

### Tasks
- [ ] Shift- and Ctrl+Shift-arrows, Ctrl+Shift+C and Ctrl+H, and in the
      find bar Shift+Enter, Alt+C, Alt+R and Alt+A, in Ghostty, Windows
      Terminal, kitty and the macOS terminals. Not automated: which keys
      the emulator keeps for itself, or reports without Shift, is outside
      the test PTY.
- [ ] A copy over SSH and inside tmux lands in the desktop's clipboard
      through OSC 52. Not automated: the emulator's clipboard is outside
      the test PTY.
- [ ] The terminal's own paste (Ctrl+Shift+V, Cmd+V) into Source and a
      terminal view. Not automated: the emulator's paste key is its own.
- [ ] Ctrl+X, Ctrl+C and Ctrl+V reach Source in each emulator (Windows
      Terminal, for one, can keep Ctrl+C and Ctrl+V for its own copy and
      paste). Not automated: which keys the emulator keeps is outside the
      test PTY.
- [ ] Double- and triple-click timing in each emulator. Not automated: the
      emulator's mouse reporting is outside the test PTY.
- [ ] Shift+click in Source extends the selection in each emulator; many
      keep Shift with the mouse for their own selection. Dragging,
      double- and triple-clicking and Shift+clicking in a terminal view
      select there too. Not automated: the emulator's mouse reporting is
      outside the test PTY.
- [ ] The 020 captures against the mockup per theme. Not automated:
      visual judgment.
- [ ] Chosen fixes go to the next daily-use spec not yet planned.

### Acceptance criteria
- Every observation is marked passed, failed or deferred by the developer.

### Out of scope
- Fixes (routed to later specs).

### Risks / blockers
- None.

### Notes
- Review captures: `SCRYNE_CAPTURES` per `captures/README.md`.

## Phase 14 - Questions 04 decisions

Runs after Phase 12; Phase 13 stays deferred.

Goal: every decision of questions 04 is in the code and checked by a test.

### Tasks
- [x] New file and scratches 6 (question 2): a test that, after Save as of
      an edited file is confirmed, opening the original again reads it in
      Following file with the file's own text, no draft, beside the new
      file's tab.

### Acceptance criteria
- The check runs in `editing::tests`' Save as test: the reopened original
  is in Following file with the file's text, no undo history and a tab of
  its own, and the new file keeps the edited text.

### Out of scope
- Clipboard 3–4 and Acceptance 3 (question 1), and Find in files 2 and 4
  (question 3): code and tests already match.

### Risks / blockers
- None.

### Notes
- `tui/saveas.rs` `become_file` removes the original's document, so the
  next open reads the file afresh.

### Evidence
- **Audit.** Question 1 (Clipboard 3, 4; Acceptance 3): `tui/host.rs`
  `over_ssh`, `Host::detect`, `route`, `Host::perform` (clipboard, else
  OSC 52, else the dialog; Paste's `paste_hint`); Copy path and Export
  draft send the same `Action::Copy` (`actions.rs:714`, `editing.rs:1073`,
  `recovery.rs:852`); `integration-tests/src/sandbox.rs:301` sets
  `SSH_CONNECTION` and empties `DISPLAY` and `WAYLAND_DISPLAY`. Tests
  `host::tests::{copies_go_to_scrys_own_clipboard_and_through_the_terminal_without_one,
  ssh_variables_mean_no_clipboard_of_its_own,
  a_host_without_a_clipboard_copies_through_the_terminal_and_paste_says_to_use_its_paste,
  the_real_clipboard_takes_a_copy_and_gives_it_back_to_paste}`,
  `tests/editing.rs`
  `source_copy_goes_through_the_terminal_paste_says_to_use_its_paste_and_the_menu_starts_with_them`.
  Question 2 (New file and scratches 6): `tui/saveas.rs` `saved_as`,
  `become_file`; tests
  `editing::tests::save_as_saves_a_file_into_another_projects_new_folder_and_the_tab_becomes_that_file`,
  `recovery::tests::save_as_releases_an_edited_originals_record_and_a_scratchs_record_becomes_the_files`;
  gap: nothing opened the original again. Question 3 (Find in files 2,
  4): `tui/infiles.rs` (`Resource::Results` per project, `last` query);
  test `app::tests::find_in_files_fills_its_projects_tab_in_batches_opens_hits_and_refines_from_it`.
  Nothing superseded by 021 or 022.
- **Modules changed.** `tui/editing/tests.rs` only (a local `doc` renamed
  `new_doc` so the `doc` helper can be called).
- **Tests added.** None new; the Save as test above now reopens the
  original. A mutation leaving a draft at the original's key failed the
  test, at its existing check that the original's document is gone.
- **Test count.** 1303 before, 1303 after, all pass. No expected text
  changed.
- **Checks.** All nine pass: fmt, clippy, test, both wasm builds, Windows
  clippy and build, `cargo audit` (8 allowed warnings), `cargo deny check
  licenses`.
- **Docs.** None stale; behaviour is unchanged.
- **Deviations.** None.
- **Developer observations.** None added.
