# Final Review 024-markdown

Reviewed 2026-12-26 on `024-markdown` (`9458e8f..01dba70`) against
[the spec](024-markdown-spec.md), [questions 01](024-markdown-questions-01.md),
[the plan](024-markdown-plan.md) and `AGENTS.md`. The reviewer wrote none of
the code. Paths are under `app/crates/scry/src/tui/` unless they start with
`docs/`, and `^` marks the cursor.

## Executive summary

- The spec is met but for the items below. No critical issue: no panic, no
  wrong undo, and no byte changed far from the edit was found.
- Six items should be fixed before the merge:
  - I1, I2: Tab in a list often makes a line Markdown no longer reads as an
    item, so Shift+Tab cannot take it back.
  - I3, I4, I5: three ways a table or its line endings are damaged.
  - I6: a comment with no label is drawn in the wrong place and scrolls the
    question away.
- Four items are the developer's to decide and are marked **Developer**: C6,
  T1, and open points 2 and 8. The fixing phase must not change those.

## Verification

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass, 1543 tests, 0 ignored, as Evidence says |
| The `scry` unit tests held to 4 cores | pass, 38.5 s; the timing test's slowest median was 6.9 ms of its 30 ms |

"Reproduced" below means by a throwaway test in a copy of the tree, driving
the app by keys, clicks and pastes. The copy is deleted.

## Spec compliance

| Statement | Result |
| --- | --- |
| Values | Met, but an open block has no background of its own (open point 3) |
| The Edit view 1, 4 | Met |
| The Edit view 2 | Met for Edit and Source; Diff does not keep the top line (T1) |
| The Edit view 3 | Met but for I4 |
| What opens 1 to 3, 5 to 7 | Met |
| What opens 4 | Partly: I3, I5, C1, C2 |
| Moving and scrolling | Met, but see I6 and C6 |
| Editing 1, 4, 6, 7 | Met |
| Editing 2 | Partly: Enter on some empty items does not end the list (I1) |
| Editing 3 | Partly: I1, I2 |
| Editing 5 | Met but for I6, C3 and C4; Reply is under More… (open point 2) |
| Changes from outside | Met |
| Speed | Met on the developer's machine; the slowest daily one is Phase 10's |
| Acceptance 1 to 7 | Each has its test. The tests for 4 miss I1, I2 and I6, as those items say |

## Architecture assessment

- `Live` (what is drawn), `splice` (following an edit), `lists` and `cell`
  (what a key writes) are separate, small, and testable without a screen.
- One buffer holds the cursor, selection and undo of Edit and Source, so no
  position is kept twice. The kept rows and widths can change only through
  `Document::lay` and `Document::follow`.
- No `#[allow]`, `#[expect]`, `as` cast, `unsafe` code or new dependency was
  added.

## Critical issues

None.

## Important improvements

- [x] **I1 Tab on an empty item makes it plain text unless its bullet is `-`.**
  - Where: `docview/lists.rs:121` (`started`), used by `enter` and `shift`.
  - Input: `* a⏎* ^`, then Tab. The same with `+` and `1.`, and in a quote.
  - Result: `* a⏎  * ^`, which Markdown reads as the text `a *`, since an
    empty item cannot interrupt a paragraph. Shift+Tab then does nothing.
    Enter writes `* a⏎  * ⏎* ^`, leaving a stray `*`.
  - Spec: Editing 2 (Enter on an empty item ends the list) and Editing 3.
  - Cause: `started` knows only `- `, which is read as a heading's underline.
  - Reproduced.
  - Fix: let `started` recognise any bullet or number with no text, inside an
    item's paragraph. Test Tab, Shift+Tab and Enter for each kind of bullet.
  - Fixed in Phase 08. Test:
    `an_item_with_no_text_yet_is_one_for_tab_and_enter_whatever_its_bullet`.
- [x] **I2 Tab on a numbered item joins it to the item above.**
  - Where: `docview/lists.rs:379` (`shift`).
  - Input: `1. a⏎2. b^`, then Tab.
  - Result: `1. a⏎   2. b`, drawn as one item, `1. a 2. b`. A list that
    interrupts a paragraph must start at 1. Shift+Tab does not undo it, and
    Enter starts another outer item.
  - Spec: Editing 3.
  - `tab_and_shift_tab_indent_and_outdent_an_item_with_what_is_in_it`
    (`docview/tests/lists.rs:195`) expects this text and never looks at how
    it is drawn.
  - Reproduced.
  - Fix: when the moved item starts a new list right under text, write its
    number as 1. Decision 9 is against changing lines the user did not touch;
    this is the line being edited, so the spec needs no change. Make the test
    check that the result is an item, and that Shift+Tab takes it out.
  - Fixed in Phase 08. Tests:
    `tab_leaves_a_numbered_item_an_item_and_shift_tab_takes_it_out`, and the
    one named above, which held the defect.
- [x] **I3 In a table without outer pipes, text goes into the next cell.**
  - Where: `docview/cell.rs:68` (`remove`) and `markdown/cells.rs:67`, which
    drops a blank first part.
  - Input: `a | b⏎--|--⏎c^ | d`, Backspace, then type `xy`.
  - Result: ` | xyd`. Emptying the first cell turns its pipe into the row's
    outer pipe, so `d` moves to the first column and takes what is typed. It
    happens in a quote too. In the head row, emptying a cell makes the table
    plain text until something is typed.
  - Spec: What opens 4, the cursor's cell is what is edited.
  - Reproduced.
  - Fix: when a change empties the first cell of a row with no outer pipe,
    write the outer pipe in the same undo step (`| | d`), with the cursor in
    the empty cell.
  - Fixed in Phase 08. Test:
    `an_emptied_cell_stays_one_in_a_table_without_outer_pipes`.
- [x] **I4 A paste over a selection that reaches out of a cell puts LF into a
  CRLF file.**
  - Where: `editing.rs:648`, which passes text with LF breaks to
    `cell::insert`; `docview/cell.rs:43` then inserts it as it is.
  - Input: in a CRLF file, triple-click a table row and paste two rows.
  - Result: `| 1 | 2 |\n| 3 | 4 |\n\r\n`: mixed line endings, not visible in
    the view.
  - Spec: The Edit view 3; Source writes the file's own breaks here.
  - Reproduced, by triple click and by Shift+↑ from below the table.
  - Fix: convert to the buffer's line break when the selection is beyond the
    cell. Test it in an LF and a CRLF file.
  - Fixed in Phase 08. Test: `a_paste_over_rows_has_the_files_line_breaks`.
- [x] **I5 A double click in a compact table selects its pipes.**
  - Where: `editing.rs:1563` (`word_at`).
  - Input: `|one|b|` in a column wider than `one`; double-click right of
    `one`, then type `z`.
  - Result: `|` is selected and replaced, giving `|onezb|`, and the table
    falls apart. On an empty cell `||` both pipes are selected.
  - Spec: What opens 4.
  - Reproduced.
  - Fix: keep a double click's selection within the open cell's bytes.
  - Fixed in Phase 08. Test: `a_double_click_in_a_cell_selects_no_pipe`.
- [x] **I6 A comment with no label is drawn a row too low and scrolls the
  text above away.**
  - Where: `markdown/places.rs`, `fall`: the first blank line takes both gaps
    around an empty quote, so the `>` falls after them.
  - Input: `Why?^⏎⏎End.`, then Add comment here in a file not named
    `questions`.
  - Result: two blank rows above `>` and none below it, and the view scrolls
    down one row. `Why?` is out of sight though the whole document fits.
    Typing one character moves everything back. A `>` typed by hand is also
    drawn there. With a label (`Decision: `) it is right.
  - Spec: Moving and scrolling 3; Editing 5 leaves the user in this state.
  - `docview/tests/comments.rs` compares the text and that the cursor is in
    view, not the rows.
  - Reproduced.
  - Fix: give the blank lines before the mark the first gap, the mark the
    place between the gaps, and those after it the second. Test the rows
    before and after the first character.
  - Fixed in Phase 08. Tests:
    `a_comment_with_no_label_is_drawn_where_it_is_once_typed_in`,
    `a_quote_with_nothing_in_it_falls_between_the_gaps_around_it`.

## Cleanup opportunities

- [x] **C1 The first key in a file that starts with a table can break it.**
  `document.rs:926` (`opens`), `editing.rs:455` (`cell_key`). Nothing is open
  before the cursor is placed, so typing `x`, `|` or Tab first writes at byte
  0, before the table's pipe: `x| a | b |`. Reproduced. Fix: place the cursor
  before asking which cell is open.
  - Fixed in Phase 08. Test:
    `the_first_key_in_a_file_that_starts_with_a_table_goes_into_its_first_cell`.
- [x] **C2 A `\` can still break a cell in two rare cases.**
  `docview/cell.rs:22`. Deleting or replacing only the `\` of a `\|`, selected
  by Find, leaves a bare pipe that splits the cell. A `\` typed at the end of a
  head row with no closing pipe shows the table as text until the next
  character. Both reproduced. Fix: widen such a selection to the whole `\|`,
  and add the blank at a row's end too.
  - Fixed in Phase 08. Test: `a_backslash_never_breaks_a_cell`.
- [x] **C3 A comment in an unclosed code fence becomes code.**
  `docview/lists.rs:444` (`below`). `` ```⏎code^ `` gives a `> ` line that is
  still inside the fence. The same with an unclosed `<!--`. Reproduced. Fix:
  refuse with a notice when the block has no end.
  - Fixed in Phase 08. Test:
    `a_comment_is_refused_where_a_block_without_an_end_would_take_it_in`.
- [x] **C4 A comment in a footnote's definition ends the footnote.**
  `docview/lists.rs:444`. In `[^n]: note^⏎⏎    more` the quote goes in at the
  margin, and `more` becomes a code block. Reproduced. Fix: indent the quote as
  the footnote's text is, or put it after the whole definition.
  - Fixed in Phase 08. Test:
    `a_comment_in_a_footnotes_definition_leaves_it_whole`.
- [x] **C5 Two documents are off.** `docs/tui-design.md:653` says an open block
  is "on its own background", and it has none; say it is on the view's
  background, once open point 3 is settled. `TODO.md` lost the candidate for
  Enter in Source (open point 11). Read only.
  - Fixed in Phase 08; documents only, so no test holds it.
- [x] **C6 Developer: a short document's first rows can scroll out of sight.**
  `docview/edit.rs:118` (`put`). Shift+Tab on `2. c` in `- a⏎  1. b⏎  2. c`
  adds a gap above the cursor; to keep the cursor's row, `- a` is scrolled off
  although everything fits. Reproduced. Moving 3 asks for both "keeps the
  cursor's row" and "text above it does not move", which cannot both hold
  here. Recommended: when the whole document fits, keep its top. I6 is fixed
  without this.
  - The developer accepted the recommendation; done in Phase 09. Tests:
    `a_document_that_fits_keeps_its_first_row_at_the_top`,
    `the_cursor_stays_in_view_as_a_document_grows_past_the_view_and_shrinks_back`.

## Technical debt register

- [x] **T1 Developer: Diff does not keep the top line.** The Edit view 2 names
  Edit, Source and Diff. Coming back from Diff returns to the earlier line, but
  Diff opens at its own place. The plan records it. Recommended: say in the
  spec that Diff has its own top, as many lines have no row there. Read only.
  - The developer accepted the recommendation. The spec says so since Phase 09,
    and the code did already. Test:
    `diff_keeps_its_own_top_and_coming_back_returns_to_that_of_edit_or_source`.
- [-] **T2 Table rows are split twice.** The parser splits a row, and
  `markdown/cells.rs` splits it again to find the bytes. They agreed in every
  case tried. A test that compares the two on random rows would catch a parser
  update. Owner: whoever next changes tables.
  - Not taken on. Owner: whoever next changes tables.
- [-] **T3 Every caller that moves or edits must follow a sequence.** `relaid`,
  `edit::before`, then `edit::moved` or `edit::changed`, in `editing.rs`,
  `find.rs` and `goto.rs`. A caller that forgets scrolls wrongly without an
  error. Put it behind one method when the next caller comes.
  - Not taken on. Owner: whoever adds the next caller.
- [-] **T4 Large modules.** `docview.rs` has 2,599 lines and `editing.rs` 1,691.
  Split saving and Review out of `editing.rs` when either is next changed.
  - Not taken on. Owner: whoever next changes saving or Review.
- [!] **T5 Test time grows with the documents.** The walk over `docs/` and
  `specs/` takes 43 s of processor time, 21 s on 4 cores, and each new spec
  adds to it; the timing test takes 18 s. Acceptable now.
  - Nothing to do: the time is acceptable now.

## Open points

1. **Enter and Tab only in the paragraph with the mark: accept.** Editing 2 and
   3 say "in a list item". Starting a new question from Enter in a question's
   second paragraph would be worse, and the text under a question is where
   people write. The walkthrough could say so.
2. **Reply to comment under More…: Developer.** Editing 5 names the context
   menu, and More… is a part of it, so this is a narrow reading. The menu holds
   eight entries. Recommended: show Reply in place of Add comment here when the
   cursor is in a quote.
   `[x]` Accepted by the developer; done in Phase 09.
3. **No background for an open code block: accept.** "The block's own
   background" is what a drawn block has, which is none. Correct the document
   (C5).
4. **Tables: accept all four.** The dropped blank is not part of a cell's text;
   decision 5 covers text in existing cells, so a short row's later missing
   cells are for Source; the cursor stays in view without a bar; the image's
   place is from before this spec. I3 and I5 are separate faults.
5. **A row for each blank line while the cursor is on one: accept.** What opens
   1 asks for an empty row, and Moving 4 allows the push.
6. **Plain labels: accept.** The spec writes `Decision:`, and the questions
   files do too.
7. **Every reply starts `Reply: `: accept.** Editing 6 speaks of new comments,
   and Tab changes it.
8. **No `>` marks on pasted lines: Developer.** Editing 1 says plain text, so
   the code follows the spec. But pasting `one⏎⏎two` into an answer under
   `1. Why?` leaves `two` at the margin, outside the quote and the list
   (reproduced). Recommended: a paste in a quote continues its marks, as Enter
   does. That needs a line in the spec.
   `[x]` Accepted by the developer; done in Phase 09, with the line in the spec.
9. **A comment directly under its question: accept.** Lists were drawn without
   their blank lines before this spec, and the file has the blank line.
10. **The dark row under diagrams: not from this change.** The same row, with
    background `#5d5d5d`, is in a capture made from `9458e8f` (reproduced). It
    looks like the unfilled lower half of the picture's last row; that cause
    was not confirmed.
11. **The removed TODO candidate: restore it.** It was about Source, which
    still does not continue lists. Word it "in Source, as Edit does".
12. **Very large single blocks: accept.** By the plan's figures a 5,000-line
    list takes 5.6 ms in release. This was not measured again.

## Checked and found sound

- **Keys:** ten keys at nearly every cursor position of 24 awkward documents
  (CRLF, lone CR, tabs, wide and combining characters, a byte order mark, no
  final newline, empty, nested and unclosed blocks). No panic; one undo gave
  back the text each time; outside table cells a typed character went in
  exactly at the cursor.
- **Clicks:** a click on each cell of the first 24 rows and columns of the same
  documents. The cursor was on the character clicked, but for the byte order
  mark, which cannot be typed at, and an escaped pipe, where it goes before the
  `\` by design. Documents with images were left out of this comparison.
- **Selections:** paste, delete, typing, Enter, Tab and Cut over selections in
  both directions, on part of the same documents. Only I4 was found.
- **Comments and replies:** at every position. Only C3 and C4 were found.
- **By reading:** following a file changed on disk, Review for a draft, the
  layout that follows an edit and its random-edit test, and that an old layout
  is never read after an edit.

## Resolution

Phase 08 of [the plan](024-markdown-plan.md) was the one round of fixes; its
Evidence has each fix. The commit is the one that completes Phase 08.

- **Fixed:** I1 to I6 and C1 to C5. Each bug's test failed first.
- **Decided by the developer, and done in Phase 09:** C6, T1, and open points 2
  (Reply in a quote's menu) and 8 (`>` marks on pasted lines), each as
  recommended. Its Evidence names the tests.
- **Not taken on:** T2, T3 and T4, for whoever next changes that code. Nothing
  is to be done for T5.
- **Found while fixing, and fixed in Phase 09 with C6:** at the end of a file,
  a comment with or without a label, and Enter, scrolled the first rows out of
  sight although all fits.

## Not checked

- macOS and Windows, the WebAssembly builds, the Windows clippy and build,
  `cargo audit` and `cargo deny`. Evidence says they pass; no CI run was
  looked at.
- The random selections were stopped before they had covered every CRLF
  document.
- Real terminals, graphics protocols, a remote desktop, and speed on the
  slowest daily machine (Phase 10).
- The walkthrough's steps were read in part and not performed.

## Go / no-go recommendation

- Go, once Phase 08 has fixed I1 to I6. The cleanup items are small enough to
  go with them, except C6, which waits for the developer.

## User gate

- Decide C6, T1 and open points 2 and 8, then review the implementation, its
  tests and the open risks.
- If approved, treat the work as complete; otherwise start another spec or
  implementation cycle.
