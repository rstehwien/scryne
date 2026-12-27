# Plan 024-markdown

Spec: [024-markdown-spec.md](024-markdown-spec.md).
Status: Phases 01–09 complete; Phase 10, the developer's observations, waits.

## Run rules

- Phases 01–07 run in order, on one branch, with a commit at each phase's
  end. Between Phases 03 and 06 the Edit view works but lacks what later
  phases add, so the branch is merged after Phase 09. Phase 10 is the
  developer's.
- After Phase 07 a final review of the whole spec is written to
  `024-markdown-final-review.md`. Phase 08 is one round of fixes for it, and
  Phase 09 is what the developer decided on the points it left open.
- Every check in `AGENTS.md` passes before a phase is marked complete. Tests
  come first, and each phase changes the integration tests its behavior
  touches.
- No new crate and no protocol change. Stop and report if either seems needed.
- Each phase ends with an Evidence block: modules changed, tests added or
  changed and why, check results, deviations.

## Design

- The cursor, selection, undo and Find of Edit are those of the document's
  own buffer, as Source's are. Preview's separate caret stays for data files,
  tables and archives only.
- What is drawn is the last finished layout with the open region's source laid
  over it. Edits since that layout shift its byte ranges, so typing never
  waits for a new layout.
- `Presentation::Preview` keeps its name in code and in saved state; only its
  label is Edit for a Markdown file. Saved layouts keep working.

## Gaps

- `app/crates/scry/src/tui/markdown.rs:650`: inline code in a table cell is lost from the cell and drawn after the table; `:532` does the same with a link's address.
- `app/crates/scry/src/tui/markdown.rs:820`: front matter is not recognised; it is drawn as a rule and joined text.
- `app/crates/scry/src/tui/markdown.rs:585`: a highlighted code line maps to its source only as a whole, and inline code's range includes its backticks, so a click cannot find the character.
- `app/crates/scry/src/tui/markdown.rs:315`: blank lines, link definitions, code fences and a table's rule have no drawn row that leads back to their source line.

## Phase 01 - Every drawn character knows its source

Goal: the Markdown layout is correct and maps both ways, before anything is edited through it.

### Tasks
- [x] Inline code, HTML, footnote marks and link addresses in a table cell
      are drawn in that cell.
- [x] Front matter is a block of its own kind, drawn as muted source.
- [x] Each highlighted span of a code line, inline code without its
      backticks, and the parts of a word split across rows carry exact
      source ranges.
- [x] The layout lists, for every source line, the region it belongs to and
      the piece it is drawn at, or between which pieces it falls when nothing
      is drawn for it.

### Acceptance criteria
- Unit tests for each gap above, each failing first.
- A test over every Markdown file in `docs/` and `specs/`: each source line
  has exactly one region, and each exact span's text equals its source bytes.
- Preview's existing tests pass, changed only where the table and front
  matter output was wrong.

### Out of scope
- Anything the user can edit; this phase ships as fixes to Preview.

### Risks / blockers
- Code indented in a list or quote: its text is not one run of source bytes.

### Evidence

Modules changed:
- `tui/markdown.rs`: `Span.exact`, true only when the text is its source
  bytes (before, equal lengths were taken as that); cell text, code, HTML,
  footnote marks and link addresses go to their cell; `Kind::FrontMatter`
  (`---` or `+++` at the document's start only), scrolling sideways as code
  does; exact ranges for highlighted spans, inline code, addresses, HTML
  lines and split words.
- New `tui/markdown/places.rs`: `Rendered.regions` (`Region`: block, source
  lines, pieces) and `Rendered.lines` (`Place`: bytes, region, pieces;
  `n..n` falls before piece `n`), with the lines of `Buffer`.
- `tui/docview/text.rs`: `spot` and `source_at` use `exact`. `data.rs`,
  `table.rs`, `archive.rs`: built through `Span`'s constructors, drawn as
  before.

Tests added; each failed first on the old code, or on an empty list for
`places`:
- `markdown::tests`: `a_table_cell_holds_its_code_html_footnote_marks_and_link_addresses`,
  `front_matter_is_a_block_drawn_as_muted_source`,
  `each_highlighted_span_of_a_code_line_shows_its_own_bytes`,
  `indented_code_whose_tab_is_cut_shows_the_bytes_it_has`,
  `inline_code_shows_its_bytes_without_its_backticks`,
  `a_word_split_across_rows_shows_each_parts_bytes`.
- `markdown::places::tests`:
  `each_source_line_has_its_region_and_the_pieces_it_is_drawn_at`,
  `a_region_is_a_paragraph_or_block_whole_and_else_one_line`,
  `a_gap_and_a_tables_rule_lead_back_to_their_source_lines`,
  `odd_documents_keep_every_line_however_they_end` (every prefix of ten
  documents), and
  `every_document_of_the_project_maps_line_by_line_and_byte_by_byte`
  (`docs/` and `specs/`, at two widths).
- `docview::text::tests::code_a_link_address_and_a_line_break_map_to_the_character_drawn`.
- `tests/tui.rs`
  `front_matter_and_a_tables_code_and_links_are_drawn_where_they_are_written`.
- The last two were written after the code, then run against the old code
  to see them fail.

Existing tests changed: none.

Checks: every check in `AGENTS.md` passes; `cargo test --workspace` 1456
passed, 0 failed (Linux); `cargo audit` 8 allowed warnings. A first full
run failed `a_file_opens_and_typed_and_pasted_edits_save_to_disk`: this
phase had given gaps a source byte in `offset_of`, which moved Source's top
line on a switch of views. That part was taken back.

Deviations and limits:
- `Rendered::offset_of` still gives none for a gap, so switching to Source
  with a gap at Preview's top opens Source where it was. `lines` has the
  gap's blank lines; Phase 03 needs them to keep the top line.
- A picture in a table's cell is still drawn before the table: its piece is
  in the table's region, but no line's `pieces`.
- Not drawn, as before: the label of a `> [!NOTE]` quote and of a footnote
  definition. Long HTML lines are still cut at the view's edge.

## Phase 02 - Open regions and the rows around them

Goal: a module with no screen or app state says what is drawn for a text, its layout and a cursor.

### Tasks
- [x] New `docview/live.rs`: the region open for a cursor (line, whole
      paragraph, whole block), from Phase 01's list. A table opens whole
      until Phase 05.
- [x] Rows: the layout's rows outside the region, and inside it the source
      wrapped by `wrap.rs` and highlighted as in Source; a blank line is an
      empty row.
- [x] Both directions between a source byte and a row and column, for open
      and formatted rows, with wide characters, tabs and links.
- [x] Motions by row that keep the column, over open and formatted rows.

### Acceptance criteria
- Model tests for each kind of block in What opens: cursor outside, on each
  line, and after it leaves.
- Acceptance 2: down and up through every file in `docs/` and `specs/`; each
  source line opens once, and no row is lost.

### Out of scope
- Drawing, keys and the mouse.

### Risks / blockers
- Down must visit each of several blank lines that are drawn as one gap.
  The test over real files finds the cases a list would miss.
- That test is slow if each step lays out the document again; it reuses one
  layout and runs files in parallel.

### Evidence

Modules changed:
- New `tui/docview/live.rs`: `Live`, made from a layout, its rows
  (`Document::rows`), the buffer and a width. `opened` is what is open
  (`Line`, `Paragraph` or `Block`) and its source lines; `row` and `total`
  the rows; `source_line` an open row's highlighted text; `place` and
  `offset_at` map both ways; `motion` is for up, down, Home and End.
- `tui/wrap.rs`: `Rows::part` wraps some lines, `Rows::place` is `cursor`
  for any offset, and plain ASCII is not measured, with the same result.
- `tui/docview.rs`: `source_line` taken out of `draw_source`, unchanged.
- `tui/markdown.rs`: HTML in a CRLF file was drawn with an empty row after
  each line, a bug from before this spec that these tests found.
- The module is `pub`, as the others in `tui` are, so the library exports it
  and it needs no caller yet.

Tests added, each of the first group seen failing on a module that opened
nothing:
- `docview::live::tests`, what opens:
  `a_heading_list_item_or_quote_opens_its_one_line`,
  `a_paragraph_over_several_lines_opens_whole_wherever_it_is`,
  `a_code_block_html_or_a_table_opens_whole`,
  `an_image_or_diagram_opens_with_its_picture_below`,
  `a_blank_line_opens_as_an_empty_row_and_each_of_several_has_one`,
  `an_open_line_wraps_and_is_highlighted_as_in_source`.
- Mapping and motions:
  `a_character_drawn_is_the_one_written_and_the_other_way`,
  `right_of_a_row_is_the_end_of_what_it_shows`,
  `up_and_down_keep_the_column_over_open_and_formatted_rows`,
  `a_page_lands_on_the_row_that_many_rows_away`,
  `home_and_end_go_to_the_ends_of_the_row`,
  `motions_pass_over_formatted_rows_where_nothing_opens`.
- Acceptance 2:
  `down_and_up_through_every_document_opens_each_line_once_and_loses_no_row`
  (`docs/` and `specs/`, two widths and columns, 9 s on 32 threads), and
  `odd_documents_are_walked_and_mapped_however_they_end`.
- `markdown::tests::html_whose_lines_end_in_crlf_is_drawn_line_for_line`,
  which failed first on the old code.
- No integration test: nothing the user sees uses the module yet.

Existing tests changed: none in what they check. The reading of the
project's documents moved from `places.rs` to `markdown/samples.rs`, shared.

Checks: every check in `AGENTS.md` passes; `cargo test --workspace` 1471
passed, 0 failed (Linux); `cargo audit` 8 allowed warnings.

Decisions and limits:
- The spec does not say how several blank lines look while the cursor is on
  one. Each then has a row, though only the cursor's is open, so that the
  cursor is seen to move, also after Enter is pressed twice.
- One row up or down out of what is open goes to the first or last row the
  next lines have once open, at the same column, not to the character drawn
  there. So the column holds, and no row or undrawn line is passed over. A
  page lands on the character drawn, unless on the edge of what opens.
- The picture kept below its source is here, as a kind of block in What
  opens; drawing it again is Phase 05's. Where there is no picture the note
  saying why stays, and the lines standing in for it do not.
- An empty cell's place is the end of the cell before it, until Phase 05.
- A line that ends in a rare break (vertical tab, form feed, U+2028) keeps
  that character in `Buffer::line`, so its end is the next line's start, in
  Source too. Not changed here.

## Phase 03 - The Edit view

Goal: a Markdown file opens in Edit, which can be read, moved through, clicked, selected, searched and typed in.

### Tasks
- [x] The switch shows `Edit │ Source │ Diff` for Markdown; the command, menu
      and help names follow. Other files are unchanged.
- [x] Nothing is open until a click or key places the cursor.
- [x] Drawing with `line.current`, the selection and matches on open and
      formatted rows.
- [x] Keys go to the buffer as in Source, with motions by the rows drawn;
      click, double, triple and Shift click, and drag.
- [x] Opening and closing keep the cursor's row on screen where it was.
- [x] Copy takes source, Copy as text the text shown. Find and Replace work
      on the source; a match in hidden source opens its line.
- [x] Switching views keeps the cursor's character and the top line.
- [x] Read-only and non-UTF-8 files open nothing, and a typed key says why.

### Acceptance criteria
- Acceptance 3, and model tests for The Edit view and Moving and scrolling.
- `tests/tui.rs` and `tests/editing.rs` follow the new switch; one end-to-end
  test types in a paragraph, saves, and compares bytes.
- A saved layout from before this phase restores in Edit.

### Out of scope
- Speed while typing (Phase 04), table cells, list and comment keys.

### Risks / blockers
- The largest phase. If it outgrows one review, selection, copy and Find
  become a phase of their own.

### Notes
- Find in Preview matches the rendered text today, so
  `editing/tests.rs:1314` and `:1979` change by design.

### Evidence

Modules changed:
- New `tui/docview/edit.rs`: lays a changed text out again before anything
  reads its layout (`relay`), keeps rows where they were (`before`, `moved`,
  `changed`, `hold`), and draws Edit.
- `tui/document.rs`: `Showing` (`Source`, `Edit`, `Preview`, `Diff`), from the
  presentation and the path, is what keys, Find, Copy and menus ask;
  `Presentation` is saved as before. `placed` says the cursor was put
  somewhere, `viewed` holds the text of a file that is not UTF-8.
- `tui/docview/live.rs`: `lead`, `cells`, `lines_of`, `gap_in`, `block`.
- `tui/docview.rs`, `docview/text.rs`, `editing.rs`, `find.rs`, `goto.rs`,
  `infiles.rs`, `actions.rs`, `commands.rs`, `screen.rs`, `app/mouse.rs`: Edit
  in place of Markdown's Preview. Commands `doc.edit` (Ctrl+K e e) and
  `edit.copy-text` (in place of Copy as Markdown).

Tests added in `docview/tests/edit.rs`. Thirteen were seen failing first:
- `a_markdown_file_opens_in_edit_and_other_files_keep_source_preview_and_diff`
- `nothing_is_open_until_a_key_or_a_click_places_the_cursor`
- `the_cursors_line_is_on_line_current_and_a_block_on_its_own_background`
- `a_click_puts_the_cursor_on_the_character_clicked`
- `clicks_and_drags_select_the_source_and_open_the_moving_ends_line`
- `the_selection_and_the_matches_are_drawn_on_open_and_formatted_rows`
- `opening_and_closing_keep_the_cursors_row_and_the_text_above_it`
- `copy_takes_the_source_and_copy_as_text_the_text_shown`
- `find_and_replace_work_on_the_source_and_a_match_not_drawn_opens_its_line`
- `switching_views_keeps_the_cursor_and_the_line_at_the_top`
- `a_file_that_cannot_be_edited_opens_nothing_and_a_key_says_why`
- `only_what_is_typed_changes_the_text`
- `a_layout_older_than_the_text_is_never_read`

Three came after the code and passed on it: `another_width_keeps_the_top`,
`a_saved_layout_from_before_edit_restores_in_edit` and
`any_order_of_keys_and_clicks_keeps_the_cursor_in_view_and_undoes`. So did the
end-to-end `typing_in_a_formatted_paragraph_saves_only_what_was_typed` in
`integration-tests/tests/editing.rs`, on a file with bytes a formatter would
tidy.

Tests changed, because what they describe changed:
- The two in Notes: Find and Replace in Edit are on the source
  (`find_and_replace_work_in_edit_on_the_source`); the test of a match that
  comes with a later layout now uses a JSON Preview.
- `docview/tests.rs`, `editing/tests.rs`: Markdown cases of cursor keys,
  mouse, Copy, selection, Find, the switch, right-click and the status line
  follow Edit. Comments and the checkbox are reached by command, since Enter
  and Space type. Text at the cursor is expected as source.
- `app/tests.rs`: `README.md`'s text menu is Edit's; Go to line moves Edit's
  cursor; the help list is one command longer. `commands.rs`: the menu tables.
- `tests/tui.rs`, `tests/editing.rs`, `tests/arrangement.rs`: the switch, Copy
  and Copy as text, the toggled task shown as source, and Source keeping the
  top line where it used to jump to the cursor.
- Eleven capture scripts, in their waits, keys and comments only: `cargo test`
  runs them. New captures are Phase 07's.

Checks: every command in AGENTS.md "Verification" passes; `cargo test
--workspace` has 1488 passed, none failed or ignored.

Deviations and limits:
- Every change lays out the whole document before it is drawn. Phase 04
  replaces this.
- Enter and Space no longer open the comment panel or toggle a checkbox in a
  Markdown file, and a click on a checkbox places the cursor. The commands
  and the menu still do both until Phase 06.
- A short document can be scrolled past its end, by as many rows as keep the
  cursor's row in place, until it is next scrolled.
- Diff's own top line is not mapped to the source; coming back from it
  returns to the line Edit or Source had at the top.

## Phase 04 - Typing at speed, and changes from outside

Goal: a typed character is drawn at once however long the document is, and the file changing on disk never loses the user's place.

### Tasks
- [x] Edits since the last layout shift its ranges, and the open region is
      drawn from the buffer.
- [x] Leaving an edited region before its new layout is ready formats that
      block alone.
- [x] Rows and widths are kept per layout instead of made again several times
      for each draw.
- [x] Undo, redo and Replace all, which edit away from the cursor, use the
      same path or wait for a new layout.
- [x] Following file: the cursor stays on its text where that still exists. A
      draft with a changed file goes to Review.

### Acceptance criteria
- Acceptance 6: the median time from key to finished draw is within 30 ms on
  a generated 5,000-line document.
- A test that holds back the layout job: typing, Enter, Backspace over a line
  break, and leaving the region draw the right text throughout.
- Random edits: after each, the shifted view equals a fresh layout outside
  the edited block and those its meaning reaches.

### Out of scope
- Laying out a document in parts in the background.

### Risks / blockers
- An opening code fence changes everything below it; that part follows with
  the next full layout, as the spec allows.
- CI tests are debug builds on shared machines. If the time limit is not
  steady there, the test also counts the blocks laid out before the draw.

### Notes
- A full layout of 5,000 lines (348 KB) took 16 ms in a release build on the
  developer's Linux machine.

### Evidence

Modules changed:
- New `tui/markdown/splice.rs`: `Rendered::follow` lays out the blocks around
  a change alone and moves the rest by bytes, lines, pieces and blocks; where
  that cannot be told it lays out all of them. Code is not highlighted there:
  unchanged blocks keep their colours, and an edited one gets them when drawn
  and no longer open.
- New `tui/change.rs`: what changed between two texts, and where a place in
  one is in the other.
- `tui/markdown.rs`: `render` lays out a part of a document as well as the
  whole; `Rendered` has its text, link definitions and uncoloured blocks.
- `tui/document.rs`: rows, widths and the open region are kept per layout, so
  `preview` and `pictures` change only through methods. `publish` maps the
  cursor, Edit's top and Source's top to the new text.
- `tui/docview/edit.rs`: `relay` follows the change in place of laying out the
  whole, and stamps the result `partial`, so the job for the whole is still
  asked for. Typing, undo, redo and Replace all go through it. `held` keeps
  the cursor's row, or the top, when the whole arrives or the file changes.
- `tui/docview.rs`, `docview/live.rs`, `docview/text.rs`, `editing.rs`: read
  what is kept.

Time from a key to the finished draw, median / worst of 20 keys (5 in debug
before), layout jobs held back, on the developer's 32-thread Linux machine,
which is not the slowest daily one:

| Cursor in | Debug before | Debug after | Release before | Release after |
| --- | --- | --- | --- | --- |
| paragraph, top | 710.0 / 710.8 ms | 3.1 / 3.4 ms | 73.8 / 75.5 ms | 0.3 / 0.4 ms |
| paragraph, middle | 712.9 / 719.6 ms | 3.5 / 3.5 ms | 74.0 / 74.8 ms | 0.3 / 0.3 ms |
| list, middle | 710.5 / 718.8 ms | 3.3 / 3.4 ms | 73.8 / 75.4 ms | 0.3 / 0.3 ms |
| table, middle | 711.6 / 712.7 ms | 2.9 / 2.9 ms | 72.7 / 74.5 ms | 0.2 / 0.3 ms |
| code block of 300 lines | 722.6 / 723.0 ms | 6.6 / 6.7 ms | 73.2 / 76.2 ms | 0.5 / 0.6 ms |
| end | 712.2 / 717.2 ms | 2.7 / 2.9 ms | 72.6 / 74.3 ms | 0.2 / 0.3 ms |

The slowest place is 60 times under the 30 ms limit in release, and 4 times in
debug. The limit was not loosened, and no count of blocks was needed beside
it. Measured once, not kept as a test: a document that is one block of 5,000
lines takes 5.6 / 6.7 ms (a list) and 2.2 / 3.7 ms (code) in release, and
54.2 / 55.2 ms and 36.0 / 60.0 ms in debug.

Tests added:
- `docview/tests/speed.rs`,
  `a_typed_character_in_a_document_of_5000_lines_is_drawn_within_30_ms`: seen
  failing first, at the times above.
- `docview/tests/edit.rs`:
  `what_is_drawn_is_right_while_the_layout_of_the_whole_is_held_back`,
  `a_file_changed_on_disk_keeps_the_cursor_on_its_text_and_its_row`,
  `a_file_changed_on_disk_keeps_sources_top_line`,
  `a_draft_in_edit_whose_file_changed_goes_to_review`,
  `typing_above_a_block_scrolled_sideways_leaves_it_where_it_is`. The last was
  seen failing and found a fault. The first two came after the code, and were
  seen to fail with the part they hold taken out. The other two passed as
  written; Review was already there.
- `markdown/splice.rs`:
  `after_any_edits_a_layout_is_that_of_the_text_but_where_their_meaning_reaches`
  (24 fixed seeds of 50 edits; a failure prints seed, step, edit and text),
  `a_layout_follows_an_edit_in_every_kind_of_block`,
  `a_short_text_or_one_all_changed_is_laid_out_whole`,
  `code_keeps_its_colours_and_edited_code_gets_them_when_asked`,
  `code_too_long_to_highlight_while_drawing_stays_plain`. The first found
  several faults, among them front matter closed far down, lists that end
  before other text, and a removed link definition still in use. It was also
  run once with 2,000 seeds, and passed.
- `change.rs`: three on changes and following a place.
- `integration-tests/tests/editing.rs`:
  `a_file_changed_on_its_host_keeps_the_cursor_on_its_text_in_edit`.

Tests changed: `any_order_of_keys_and_clicks_keeps_the_cursor_in_view_and_undoes`
also checks that the kept rows and widths are those of the layout. No
expectation changed.

Checks: every command in AGENTS.md "Verification" passes; `cargo test
--workspace` has 1503 passed, none failed or ignored.

Deviations and limits:
- Until the whole layout arrives, a code fence, HTML, or the definition of a
  link or footnote affects only the blocks laid out again, as the spec allows.
- The block after a change is laid out again too, since a list or paragraph
  may join it. An undo or Replace all that touches both ends of a document
  lays out nearly all of it before the draw.
- An edited code block over 32 KiB stays uncoloured until the whole layout.
- When the file changes, the cursor's row stays, so lines added above it are
  scrolled past the top. A selection is dropped, as before.

## Phase 05 - Table cells and pictures

Goal: a table stays drawn while one of its cells is edited, and pictures stay in view while their source is.

### Tasks
- [x] The layout keeps each cell's source range, empty cells included.
- [x] The cursor's cell shows its raw text in place; its column widens as it
      grows, and a wide table scrolls to keep the cursor in view.
- [x] Tab, Shift+Tab and Enter move between cells; Left and Right cross into
      the next cell; `|` types `\|`; Backspace and Delete stop at the cell's
      edges.
- [x] Pasted line breaks in a cell become spaces.
- [x] An image's or diagram's source opens above its picture, which is drawn
      again when the cursor leaves.

### Acceptance criteria
- Model tests for each key at the first and last cell, in an empty cell, and
  in a row with fewer cells than the head; the pipes and spacing around the
  edited cell are unchanged.
- Phase 02's test over real files passes with cells as regions.

### Out of scope
- Adding, moving and removing rows and columns.

### Risks / blockers
- A selection from inside a cell to outside the table is a selection of
  source, and deleting it can break the table. It is one undo step.

### Evidence

Modules changed:
- New `tui/markdown/cells.rs`: a table line's cells, with where each is
  written, empty cells and one missing after a row's last pipe included.
  `tui/markdown.rs` lays tables out with them, and `markdown/splice.rs` moves
  them with an edit.
- New `tui/docview/live/cells.rs`: the open cell, its place on the screen and
  the motions through cells. `docview/live.rs` opens a cell where it opened
  the whole table.
- New `tui/docview/cell.rs`: typing, pasting, cutting and deleting in a cell.
  `editing.rs` sends keys there, and Tab, Shift+Tab and Enter between cells.
- `docview/edit.rs`, `docview.rs`: the open cell is drawn in its row on
  `line.current`, and the table's width counts it for sideways scrolling.
- `document.rs`: an image or diagram typed in keeps the picture it had.
  `docview.rs` asks for the new one, or reads the new path, once the cursor
  leaves.
- `archive.rs`, `data.rs`, `table.rs`: make lines by `Line::new`.

Tests added:
- `markdown/cells.rs`: two, seen failing first.
- `docview/live/tests.rs`:
  `a_tables_cell_opens_in_its_row_and_the_rest_stays_drawn`.
- `docview/cell.rs`: three on typing and deleting in a cell. They were written
  with the code; one failed and found that Backspace in an emptied cell took a
  blank before it.
- `docview/tests/cells.rs`: seven on each key at the first and last cell, in
  an empty cell and in a short row, on pasting, selections, widening and
  sideways scrolling. They came after the code. Four parts of the code were
  then changed on purpose; two changes went unnoticed, so
  `typing_in_a_cell_moves_no_row` and
  `up_and_down_keep_to_the_column_of_the_table` were made stricter, and all
  four are now caught.
- `docview/tests/pictures.rs`: four, seen failing first.
- `integration-tests/tests/editing.rs`:
  `editing_a_tables_cells_saves_only_their_text`, written after the code.

Tests changed:
- `docview/live/tests.rs`: `a_code_block_html_or_a_table_opens_whole` is
  `a_code_block_or_html_opens_whole`, as a table no longer opens whole.
  `a_character_drawn_is_the_one_written_and_the_other_way` and the walk over
  real files expect the open cell in its drawn table, for the same reason.
- `markdown/places.rs` also checks that a cell shows only what is written in
  it. `markdown/splice.rs` and two tests in `docview/tests/edit.rs`,
  `any_order_of_keys_and_clicks_keeps_the_cursor_in_view_and_undoes` and
  `what_is_drawn_is_right_while_the_layout_of_the_whole_is_held_back`, have
  tables with empty, missing and extra cells, and more keys.

Typing in a table cell of the 5,000-line document takes 2.9 / 3.0 ms (median /
worst, debug); the limit is unchanged.

Checks: every command in AGENTS.md "Verification" passes; `cargo test
--workspace` has 1521 passed, none failed or ignored.

Choices the spec leaves open, and limits:
- Tab, Enter, Left and Right pass over the line under the head; Up and Down
  reach it. Tab in the last cell and Enter in the last row change nothing and
  say that rows are added in Source.
- A blank typed before a cell's text is left out. A blank is added after a `\`
  that would otherwise escape the cell's closing pipe.
- Cells past the head's last column are shown with the last cell when it
  opens. In a short row only the first missing cell can be typed in.
- A table that only the open cell makes wider than the view scrolls without a
  bar.
- An image in a table's cell stays drawn above the table, as before. A diagram
  that never had a picture says "drawn once the cursor leaves it".
- A table with a line break inside a row that Markdown does not count as one
  still opens whole.

## Phase 06 - Lists, checkboxes and comments

Goal: the keys and commands that make answering questions quick.

### Tasks
- [x] Enter continues a list item or quote, and ends the list on an empty
      item; Tab and Shift+Tab indent and outdent an item.
- [x] A click on a checkbox toggles it without moving the cursor; Space
      toggles it on the marker and types elsewhere.
- [x] Add comment here and Reply to comment insert the quote with its label
      selected; Tab changes the label until text is typed. `Decision:` comes
      first in a file whose name contains `questions`.
- [x] The comment panel, its keys and its drawing are removed.

### Acceptance criteria
- Acceptance 4: each item in Editing, and lines added and deleted in every
  kind of block, each undone in one step.
- Acceptance 5, end to end on a temporary daemon, with a CRLF file too.

### Out of scope
- Renumbering lists; commands for bold and italics.

### Risks / blockers
- Enter inside a code block in a list must not start a new item; the block
  decides, not the line's first characters.

### Notes
- Tests and capture script 11 of the comment panel change with its removal.

### Evidence

Modules changed:
- New `tui/docview/lists.rs`: what Enter, Tab, Shift+Tab and Space do in a
  list, quote or checkbox, where a comment or reply goes, and its label. It
  goes by the layout's blocks.
- `tui/editing.rs`: `label_key`, `list_key` and `press_checkbox` call it;
  `add_comment` takes the place of the comment panel, which is gone with its
  keys, paste and drawing. `Overlay::Comment` is gone from `app/keys.rs` and
  `screen.rs`, where the status line says that Tab changes the label.
- `tui/document.rs`: `comment` and `labelling`. `Target`, `check`,
  `target_at` and `target_of` are gone: only the panel and the old toggle
  used them, and a layout is now always that of the text.
- `docview/edit.rs`: a change away from the cursor, such as a checkbox
  clicked, leaves the cursor's row where it was; before, it could scroll.
- `tui/markdown.rs`: a list item or quote after a tab starts at its mark. The
  parser put it up to two bytes early, on the line above.
- `buffer.rs` (`reshape` is public), `change.rs`, `app/mouse.rs`.
- The panel left nothing in configuration, key bindings or saved state.

Tests added; all but the last two items were written first and seen failing:
- `docview/tests/lists.rs`, most cases in LF and CRLF and each undone by one
  Ctrl+Z:
  `enter_in_a_list_item_starts_the_next_with_its_bullet_number_or_an_unchecked_box`,
  `enter_on_an_empty_item_ends_the_list`,
  `enter_in_a_quote_continues_its_marks`,
  `enter_and_tab_are_plain_where_no_list_or_quote_is`,
  `tab_and_shift_tab_indent_and_outdent_an_item_with_what_is_in_it`,
  `a_click_on_a_checkbox_toggles_it_and_moves_nothing`,
  `a_checkbox_on_an_open_line_and_presses_after_the_first_toggle_it`,
  `a_click_on_a_checkbox_scrolls_nothing`,
  `space_on_a_checkbox_toggles_it_and_types_elsewhere`,
  `lines_are_added_and_deleted_in_every_kind_of_block`, and
  `tab_with_several_lines_selected_indents_them_as_in_source`, which passed
  on the old code, as that does not change.
- `docview/tests/comments.rs`:
  `a_comment_goes_below_the_cursors_block_and_the_cursor_into_it`,
  `a_reply_goes_into_the_quote_one_level_deeper`,
  `a_comments_label_is_decision_in_a_questions_file`,
  `tab_changes_the_label_until_text_is_typed_as_one_step`,
  `a_label_stays_when_text_is_pasted_or_the_line_broken_and_goes_by_backspace`.
- Acceptance 5, `integration-tests/tests/editing.rs`:
  `a_question_answered_with_add_comment_here_changes_the_file_only_there`, an
  LF and a CRLF file. It came after the code, and was seen failing with LF
  written into the CRLF file.
- More steps in
  `what_is_drawn_is_right_while_the_layout_of_the_whole_is_held_back` and, with
  the comment commands,
  `any_order_of_keys_and_clicks_keeps_the_cursor_in_view_and_undoes`, which
  also passed once with 84 other seeds. Both came after the code.

Tests changed, because what they describe changed:
- `editing/tests.rs`: `comments_and_replies_are_blockquotes_typed_into_the_buffer`,
  `right_click_selects_the_block_in_edit_so_its_menu_acts_on_it` and
  `a_stale_rendered_target_never_edits_another_block` type a comment in the
  text, with no panel and a label that is not bold.
- `docview/tests/edit.rs`: in `only_what_is_typed_changes_the_text`, Enter in
  a list item now writes the next number.
- `document.rs`: `preview_rows_map_to_source` was
  `preview_rows_map_to_source_and_stale_targets_are_refused`, without the
  targets.
- Capture script 11 waits for the label in place of the panel.

Checks: every command in AGENTS.md "Verification" passes; `cargo test
--workspace` has 1538 passed, none failed or ignored; `cargo audit` 8 allowed
warnings.

Choices the spec leaves open, and limits:
- These keys are Edit's. In Source, Enter, Tab and Space type as before.
- Enter and Tab act on the paragraph an item's mark is on. In its later
  paragraphs Enter adds a line at their indent and Tab types a tab, so a
  question's text is not made into a new question.
- Enter on an empty item of a list inside an item makes it the next item of
  the outer list; Enter again ends that one. Where the line above has text, a
  blank line is left between, else what is typed next would join the item.
- Enter in a quote always goes on with it, on an empty line too.
- Tab puts an item, with all that is in it, under the one above. The first
  item of a list has none, so it stays and a notice says so. Several selected
  lines indent as in Source.
- A label is written plain, `Decision: `, as in the spec and the questions
  files; the panel wrote it bold. A reply starts with `Reply: ` in every file.
- "Below the cursor's block" is below its paragraph, inside its list item;
  below a whole table; below a quote, not in it; and from a blank line, below
  the block above it. The panel put it after the whole list.
- Text pasted into a comment is not given `>` marks, as Editing 1 has it.
- An item of only `- `, right under the text of the item it is in, is read by
  Markdown as a heading's line, and is drawn so until it has text. The list
  keys treat it as the item it is.

## Phase 07 - Captures, documentation and the whole spec

Goal: the finished editor is documented, captured and checked against every acceptance item.

### Tasks
- [x] A new capture script with a paragraph, list item, table cell and code
      block open, in the three themes; scripts that show Preview of Markdown
      follow the new switch.
- [x] `docs/tui-walkthrough.md`, `docs/tui-design.md`,
      `docs/requirements.md`, the glossary, in-app help and `TODO.md`.
- [x] Every acceptance item is matched to the test that holds it, in Evidence.

### Acceptance criteria
- Acceptance 7, and `tests/captures.rs` lists the new states.
- No document says a Markdown file is shown in Preview.

### Out of scope
- Mermaid drawn as text or in the theme's colours.

### Evidence

Changed:
- New capture script `46-edit`, in the three themes: README.md with nothing
  open; a paragraph, an image, a task, the item Enter starts from it and a
  code block open; a cell of a table; and a comment in a questions file with
  `Decision:` selected. `tests/captures.rs` maps each row of this spec's
  Values table to its capture.
- Captures of Markdown in scripts 06, 13, 21, 31 and 32 are named and labeled
  Edit. 31 and 32 also show the selection and the find bar in a real Preview,
  of a YAML file, where Replace is unavailable.
- Documents: the walkthrough (5.1, 6.1, 6.3, 6.4, 12.4, 14.1, 15.2, 15.4,
  15.6), `tui-design.md` (a section on Edit in place of the decision on
  Preview's comments), `requirements.md`, `glossary.md`, `design.md`,
  `client-editing.md`, `platform-testing.md` (H10, H12, H17, new H29),
  `comparison.md`, `handoff.md`, `TODO.md`. The steps and texts of 6.1, 15.2,
  15.4 and 15.6 were run through a temporary capture script. Q10 of
  `tui-design.md` stays as the record of its time, marked superseded.
- In-app help: Find in document and Toggle inline graphics no longer speak of
  Preview. The fixture README's tasks say Edit, and `tests/tui.rs` with them.

Defects fixed, each with its test failing first:
- The status line's keys for a comment's label were cut at 120 columns; it
  says `Tab changes the label`.
  `the_status_line_says_whole_that_tab_changes_the_label_at_120_columns`.
- A new Markdown file from New file here opened in Source, against The Edit
  view 1. It opens in Edit with its cursor placed; other files keep Source.
  `new_file_here_checks_the_name_and_folder_then_creates_on_the_first_save`
  (changed, as it expected Source) and
  `a_new_file_that_is_not_markdown_opens_in_source`.

Tests written because nothing held the statement; both passed as written:
- `right_and_left_stop_at_every_character_of_the_source` (Moving 1).
- Reply to comment in the menu's More…, in `commands.rs` (Editing 5).

Acceptance, by the test that holds it (in `docview/` unless named):
1. What opens, per kind of block: `live/tests.rs`
   `a_heading_list_item_or_quote_opens_its_one_line`,
   `a_paragraph_over_several_lines_opens_whole_wherever_it_is`,
   `a_code_block_or_html_opens_whole` (front matter too),
   `a_tables_cell_opens_in_its_row_and_the_rest_stays_drawn`,
   `an_image_or_diagram_opens_with_its_picture_below`,
   `a_blank_line_opens_as_an_empty_row_and_each_of_several_has_one`. Bytes
   unchanged: the test of 2, and `only_what_is_typed_changes_the_text`.
2. `down_and_up_through_every_document_opens_each_line_once_and_loses_no_row`.
3. `a_click_puts_the_cursor_on_the_character_clicked`; tabs, links and wide
   characters also `a_character_drawn_is_the_one_written_and_the_other_way`.
4. `tests/lists.rs` whole, `tests/comments.rs` whole, `cell.rs` and
   `tests/cells.rs`; adding and deleting lines
   `lines_are_added_and_deleted_in_every_kind_of_block`.
5. `integration-tests/tests/editing.rs`
   `a_question_answered_with_add_comment_here_changes_the_file_only_there`.
6. `a_typed_character_in_a_document_of_5000_lines_is_drawn_within_30_ms`.
7. `tests/captures.rs`
   `edit_with_a_paragraph_list_item_table_cell_and_code_block_open_has_review_captures`
   and `edit_with_each_kind_of_block_open`.

Statements, by the test that holds them:

| Statement | Test |
| --- | --- |
| Values: switch | `a_markdown_file_opens_in_edit_and_other_files_keep_source_preview_and_diff` |
| Values: open line, paragraph, block | `the_cursors_line_is_on_line_current_and_a_block_on_its_own_background`, `an_open_line_wraps_and_is_highlighted_as_in_source` |
| Values: table cell | `a_cell_opens_where_it_is_drawn_on_line_current_and_the_table_stays` |
| Edit view 1 | the switch's test, `clicks_and_drags_select_the_source_and_open_the_moving_ends_line`, `copy_takes_the_source_and_copy_as_text_the_text_shown`, `find_and_replace_work_on_the_source_and_a_match_not_drawn_opens_its_line` |
| Edit view 2 | `switching_views_keeps_the_cursor_and_the_line_at_the_top`, `only_what_is_typed_changes_the_text` (undone from Source) |
| Edit view 3 | `only_what_is_typed_changes_the_text`; on disk `typing_in_a_formatted_paragraph_saves_only_what_was_typed` |
| Edit view 4 | `a_file_that_cannot_be_edited_opens_nothing_and_a_key_says_why` |
| What opens 1 to 5 | Acceptance 1; keys and pipes `keys_go_from_cell_to_cell_and_write_nothing`, `what_is_typed_stays_in_the_cell_and_the_pipes_and_blanks_as_they_were`; pictures `a_diagram_typed_in_keeps_its_picture_and_is_drawn_again_when_the_cursor_leaves`, `an_images_path_is_read_when_the_cursor_leaves_its_line_or_its_cell` |
| What opens 6 | the tests of dragging and of Copy above |
| What opens 7 | `nothing_is_open_until_a_key_or_a_click_places_the_cursor` |
| Moving 1 | `up_and_down_keep_the_column_over_open_and_formatted_rows`, `right_and_left_stop_at_every_character_of_the_source` |
| Moving 2 | Acceptance 3 |
| Moving 3, 4 | `opening_and_closing_keep_the_cursors_row_and_the_text_above_it` |
| Editing 1 | `lines_are_added_and_deleted_in_every_kind_of_block`; formatted once left `what_is_drawn_is_right_while_the_layout_of_the_whole_is_held_back` |
| Editing 2 | `enter_in_a_list_item_starts_the_next_with_its_bullet_number_or_an_unchecked_box`, `enter_on_an_empty_item_ends_the_list`, `enter_in_a_quote_continues_its_marks` |
| Editing 3 | `tab_and_shift_tab_indent_and_outdent_an_item_with_what_is_in_it` |
| Editing 4 | `a_click_on_a_checkbox_toggles_it_and_moves_nothing`, `space_on_a_checkbox_toggles_it_and_types_elsewhere` |
| Editing 5 | `a_comment_goes_below_the_cursors_block_and_the_cursor_into_it`, `a_reply_goes_into_the_quote_one_level_deeper`, `tab_changes_the_label_until_text_is_typed_as_one_step` |
| Editing 6 | `a_comments_label_is_decision_in_a_questions_file` |
| Editing 7 | the undo in each test of Editing 1 to 6 |
| Changes 1 | `a_file_changed_on_disk_keeps_the_cursor_on_its_text_and_its_row`; end to end `a_file_changed_on_its_host_keeps_the_cursor_on_its_text_in_edit` |
| Changes 2 | `a_draft_in_edit_whose_file_changed_goes_to_review` |
| Speed 1 | Acceptance 6; that only the blocks around an edit are laid out, the test that holds the whole layout back |

Held by no test: that Speed 1 is met on the slowest daily machine (Phase 10).

The captures, looked at in the three themes with the paragraph, list item,
table cell and code block open: right in each. For the final review:
- Reply to comment is in the context menu only under More…, as the menu holds
  eight entries; Editing 5 names the context menu.
- An open code block has no background of its own in any theme, as a drawn one
  has none, so only its fences and lost indent show that it is open.
- In the `terminal` theme `line.current` has no background, as in Source, so
  an open line or cell shows only by its marks and the cursor.
- In `catppuccin-latte` the selected `Decision:` is pale pink on grey.
- Below a diagram drawn as half blocks there is a dark row, and pale marks
  above it. `render.rs`, which makes the picture, is as it was before this spec.

Checks: every command in AGENTS.md "Verification" passes; `cargo test
--workspace` has 1543 passed, none failed or ignored; `cargo audit` 8 allowed
warnings.

## Phase 08 - Fixes from the final review

Goal: every finding of the final review is fixed, or deferred or declined with its reason.

### Tasks
- [x] I1: Tab, Shift+Tab and Enter treat an item with no text yet as an item,
      whatever its bullet, also in a quote.
- [x] I2: Tab on a numbered item leaves it an item, and Shift+Tab takes it out.
- [x] I3: Emptying a cell of a table without outer pipes keeps the cells.
- [x] I4: A paste over a selection that reaches out of a cell has the file's own
      line breaks.
- [x] I5: A double click in a table's cell selects no pipe.
- [x] I6: A comment with no label is drawn between its blank lines.
- [x] C1: The first key or paste in a file that starts with a table goes into its
      first cell.
- [x] C2: A `\` left or typed in a cell cannot break the table.
- [x] C3: A comment that a block without an end would take in is refused.
- [x] C4: A comment in a footnote's definition stays in it.
- [x] C5: `docs/tui-design.md` and `TODO.md` are right about an open block and
      about Enter in Source.

### Acceptance criteria
- Each fixed bug has a regression test that failed first.
- The final review marks every finding and has a Resolution section.

### Out of scope
- A second review round; what this phase leaves open is listed for the
  developer.

### Risks / blockers
- A finding that needs a change to the spec is deferred to the developer.

### Evidence

Paths are under `app/crates/scry/src/tui/`. Every regression test was run and
seen failing before the code changed, for the reason the review gives. The
second of I6 was written after the code and seen failing with the old
`places.rs` put back. As a test stops at its first failing case, the other
kinds of I1, I3, C1, C2 and C3 were tried one by one on the old code, where
each fails too.

| Finding | Fix | Regression test |
| --- | --- | --- |
| I1 | `docview/lists.rs`: `started` knows any bullet or number with no text. `in_list` reads it as an item only if it is one once it has text | `an_item_with_no_text_yet_is_one_for_tab_and_enter_whatever_its_bullet`: `-`, `*`, `+`, `1.`, `1)`, in and out of a quote, LF and CRLF |
| I2 | `docview/lists.rs`: `renumbered`, used by `shift` | `tab_leaves_a_numbered_item_an_item_and_shift_tab_takes_it_out` |
| I3 | `docview/cell.rs`: `blanked` writes the missing pipe in the step that empties the cell | `an_emptied_cell_stays_one_in_a_table_without_outer_pipes`: body and head rows, in a quote and an item, by Backspace, Delete, Cut and a blank |
| I4 | `docview/cell.rs`: `insert` beyond the cell uses the buffer's line break | `a_paste_over_rows_has_the_files_line_breaks`: LF and CRLF, by triple click and Shift+↑ |
| I5 | `docview/live/cells.rs`: `word_in_cell`; `docview/edit.rs`: `word_at`, used by `source_press` | `a_double_click_in_a_cell_selects_no_pipe` |
| I6 | `markdown/places.rs`: in `fall`, a quote with nothing in it is after its own gap, and the blank lines after it have the next | `a_comment_with_no_label_is_drawn_where_it_is_once_typed_in`, `a_quote_with_nothing_in_it_falls_between_the_gaps_around_it` |
| C1 | `editing.rs`: `open_cell` places the cursor before it asks which cell is open, for keys that type and for a paste | `the_first_key_in_a_file_that_starts_with_a_table_goes_into_its_first_cell` |
| C2 | `docview/cell.rs`: `whole` widens a selection of the `\` alone to the `\|`; `taken` also counts the end of a head row | `a_backslash_never_breaks_a_cell` |
| C3 | `docview/lists.rs`: `comment` lays the text out with the comment in it, and refuses with a notice where that is no quote | `a_comment_is_refused_where_a_block_without_an_end_would_take_it_in`: fences, a diagram, `<!--`, `<script>`, in an item, and a reply |
| C4 | `markdown.rs`: `footnote_at`; `below` indents the quote as the definition's text | `a_comment_in_a_footnotes_definition_leaves_it_whole` |
| C5 | `docs/tui-design.md`, `TODO.md` | None: documents, read again |

Choices for I2, within decision 9:
- Only the moved item's own number changes, and on Tab only right below the
  text of the item above, where another number is no item. Below a blank line
  or beside other items it stays as written.
- Shift+Tab gives the first item of a numbered list the number after the item
  it comes out of, so Tab then Shift+Tab gives back `2.` for `1. a`, `2. b`.
  Any other item, and one coming out of a list of another kind, keeps its
  number.
- When the number has more or fewer digits, the item's other lines move by
  that much less or more, so they stay in it.

Other choices:
- I3 also adds a closing pipe, after the head's last cell or a row's only one,
  as without it the table ends there.
- C2's blank at a row's end is only for the head; other rows are not broken.
- C4: the comment goes below the cursor's paragraph, in the definition.

Tests changed: `tab_and_shift_tab_indent_and_outdent_an_item_with_what_is_in_it`
expected `1. a`, `   2. b`, the defect of I2, in two cases. It now expects `1.`,
and the new test checks that as many items are drawn as before. No other
expectation changed.

No integration test was added: these are edge cases of what
`integration-tests/tests/editing.rs` runs end to end (a comment, table cells),
and the tests above drive the app by keys, clicks and pastes.

Tried once and not kept: the random-edit test of `markdown/splice.rs` with
1,500 seeds, which passed; and Add comment here and Reply from each region of the
93 smaller files of `docs/` and `specs/` and 17 awkward texts, which was refused only
in a footnote defined inside another's list.

Documents: `docs/tui-design.md`, the walkthrough's 6.1 and `TODO.md`. No capture
script shows what changed.

Checks: every command in AGENTS.md "Verification" passes; `cargo test
--workspace` has 1554 passed, none failed or ignored; `cargo audit` 8 allowed
warnings. `docview/tests/speed.rs` passes with its limit unchanged.

Found and not changed:
- With the cursor in the last block of a file that ends in a line break,
  adding a comment scrolls the view down a row, and pressing Enter twice
  scrolls the text out of sight, although all of it fits. A label makes no
  difference. The empty last line has no row in the layout, so its row before
  the change is taken as the row above (`changed` in `docview/edit.rs`). It
  was there before this phase, and is near C6.
- In a footnote defined inside a list of another footnote, a comment is
  refused with the notice for a block without an end.

Deviations: none.

## Phase 09 - The developer's decisions on the review

Goal: the four points the final review left to the developer work as the spec now says.

### Tasks
- [x] C6: while the whole document fits in the view, its first row stays at
      the top, also when a comment or an Enter adds lines at its end.
- [x] T1: Diff keeps its own top line, and coming back from it returns to that
      of Edit or Source.
- [x] Open point 2: in a quote, the context menu shows Reply to comment in
      place of Add comment here.
- [x] Open point 8: each line pasted into a quote continues its marks.
- [x] The final review, `docs/` and `TODO.md` say what became of the four.

### Acceptance criteria
- Model tests for each, failing first where the behavior changes; Diff's holds
  what is there today.
- C6: Tab and Shift+Tab in a list, a comment and Enter at the end of a file
  with and without a final line break, and a document growing past the view
  and shrinking back.
- Pastes: LF and CRLF, blank lines, a quote in a list item, a nested quote,
  and one undo for each.
- An end-to-end test pastes several lines into an answer, saves, and finds
  them all in its quote.

### Out of scope
- T2 to T5 of the review, and new findings.

### Risks / blockers
- A document near the view's height changes between the two rules of Moving 3
  as lines open; the cursor must stay in view through it.

### Evidence

Paths are under `app/crates/scry/src/tui/`.

| Point | Change | Tests |
| --- | --- | --- |
| C6 | `docview/edit.rs`, `draw`: a document whose rows, the open ones included, fit in the view is not scrolled | `a_document_that_fits_keeps_its_first_row_at_the_top`, `the_cursor_stays_in_view_as_a_document_grows_past_the_view_and_shrinks_back` |
| T1 | None: Diff did so already | `diff_keeps_its_own_top_and_coming_back_returns_to_that_of_edit_or_source` |
| Open point 2 | `actions.rs`, `open_context_as`, with `lists::in_quote`, which finds the quote as Reply does | `in_a_quote_the_menu_shows_reply_to_comment_in_place_of_add_comment_here` |
| Open point 8 | `docview/lists.rs`, `quote_marks`, from the parts of `enter`; `editing.rs`, `paste_source` | `lines_pasted_into_a_quote_continue_its_marks`, `a_paste_over_a_quotes_marks_or_outside_it_is_as_it_was_copied`, `a_paste_in_a_quotes_table_keeps_to_the_cell_or_the_quote` |

All but the one for Diff, which passed as written, were seen failing first.
They are in `docview/tests/edit.rs` and `docview/tests/lists.rs`. The paste tests run in LF and CRLF, with the
line breaks a terminal sends, and undo each paste in one step.

End to end, in `integration-tests/tests/editing.rs`:
`several_lines_pasted_into_an_answer_are_all_in_its_quote`, an LF and a CRLF
file, which also looks at the first row and at the menu. It was written after
the code and seen failing with the old code put back.

`any_order_of_keys_and_clicks_keeps_the_cursor_in_view_and_undoes` also pastes
several lines, checks that a paste into a quote ends in one, and that the top
is 0 whenever all fits. Its last seeds have a short text. It failed on the old
code, and passed once with 150 seeds.

What is left of `doc.over`: only a document that does not fit is scrolled past
its end to keep a row, as before. The empty last line still has no row of its
own there, so that a change at the end of a longer document scrolls as it did.

Tests changed, as a short document no longer keeps the row clicked:
`a_click_puts_the_cursor_on_the_character_clicked` and
`clicks_and_drags_select_the_source_and_open_the_moving_ends_line` have a text
longer than the view, and expect what they did.

Choices the spec leaves open:
- A pasted line gets the quote's marks and no indentation of a list item in
  it, so a list pasted in an item goes on beside it. In a code block inside
  such an item it gets that too, else the block would end there.
- A blank pasted line is `> ` with its blank, as Enter leaves it.
- A selection is judged by where it starts. From inside a quote, the lines
  pasted are in the quote, wherever it ends. From outside, or from a line's
  start or its marks, as a triple click selects, the marks are replaced too
  and the text goes in as copied, as Enter there is plain.
- A selection of more than a table's cell, inside a quote, is one in the quote.

Limits: where a short document's rows move up as a paragraph above closes, the
pointer is no longer on the row clicked, so a drag begun by that click selects
from the row now under it. This follows from Moving 3.

Documents: `docs/tui-design.md`, the walkthrough's 6.1 and its context menus,
`TODO.md` and the final review. The in-app help and the capture scripts say
nothing that changed.

Found and not changed:
- Enter in the indentation of a code line in a quote (`> ^  x`) adds a line
  without the `>`, which ends the quote. It was there before this phase.
  Fixed after it, in `docview/lists.rs` (`enter`), with
  `enter_in_the_indentation_of_quoted_code_stays_in_the_quote`, which failed
  first.
- `sessions_take_signals_that_the_daemon_was_started_ignoring`
  (`integration-tests/tests/lifecycle.rs`) failed in the first full run with
  `Text file busy`. It writes a script and runs it at once; a process another
  test starts in between can still hold the file open for writing. The test
  is unchanged since before this branch's code. Fixed after this phase: it
  failed the same way once in 25 runs of `lifecycle.rs`, and now gives the
  script to `/bin/sh` without a file.
- Found by CI after this phase, each fixed with a test that failed first:
  inline code over a CRLF line break led to the whole of the code
  (`inline_code_over_a_crlf_shows_its_bytes`), and a picture made after the
  cursor was placed below it scrolled the cursor away
  (`a_picture_that_comes_late_keeps_the_cursors_row_or_the_text_at_the_top`).
  On CI `speed.rs` holds the blocks laid out, and only prints the times.

Checks: every command in AGENTS.md "Verification" passes; `cargo test
--workspace` has 1562 passed, none failed or ignored, in the second full run,
after the first stopped at the failure above; `cargo audit` 8 allowed
warnings. `docview/tests/speed.rs` passes with its limit unchanged.

Deviations: none.

## Phase 10 - Developer observations

- [ ] Typing in a long document feels immediate on the slowest daily machine,
      over a remote desktop if used. Why by hand: CI does not run there.
- [ ] Moving through a real questions file is not distracting as lines open
      and close. Why by hand: a visual judgment.
