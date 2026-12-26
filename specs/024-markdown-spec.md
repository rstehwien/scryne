# Spec 024-markdown: editing Markdown while it stays formatted

## Goal

A Markdown file in `scry tui` is read and edited in one view. The document
stays formatted; the line the cursor is on shows its Markdown source and is
edited there; it is formatted again when the cursor leaves it. Answering a
question in an agent's document needs no switch of views.

## Values

| Element | Draw | Roles |
| --- | --- | --- |
| Presentation switch | `Edit │ Source │ Diff` for a Markdown file; other files keep `Source │ Preview │ Diff` | as today |
| Open line | The source line, highlighted as in Source, wrapped at words | `line.current` |
| Opened paragraph | Its source lines as written, the cursor's on `line.current` | `line.current` |
| Opened block | A code block, front matter or HTML: its source, fences included, on the block's own background | as the block |
| Table cell | The cell's raw text in place in the drawn table | `line.current` |

## The Edit view

1. A Markdown file opens in Edit. It draws what Preview draws, and takes the
   cursor, typing, selection, the clipboard, undo and Find as Source does.
2. Edit, Source and Diff share one text, one undo history and one draft.
   Switching views keeps the cursor on the same character. Edit and Source
   also keep the line at the top of the view; Diff has its own, and coming
   back from it returns to theirs.
3. The file's bytes change only where the user edits. Opening, moving and
   formatting never rewrite the text; line endings, trailing spaces and list
   numbers stay as written.
4. A read-only file, or one with bytes that are not UTF-8, shows formatted
   with nothing open, and says why it cannot be edited when a key is typed.

## What opens

1. The cursor's source line is open, a blank one as an empty row. In a heading, list item or quote that
   is one source line, the marker (`##`, `-`, `>`) shows with it.
2. In a paragraph written over several source lines, every line of the
   paragraph opens as written, and it joins and wraps again when the cursor
   leaves.
3. In a fenced code block, front matter or HTML, the whole block opens.
4. In a table, the cursor's cell opens and the rest stays drawn. Tab and
   Shift+Tab move between cells, and Enter to the row below. Typing `|`
   writes `\|`. Rows and columns are added, moved and removed in Source.
5. An image or a Mermaid diagram opens as its source with the picture still
   drawn below. The picture is drawn again when the cursor leaves.
6. A selection opens only the line its moving end is on. Copy takes the
   Markdown source; Copy as text, in the context menu, takes the text as
   shown.
7. Nothing is open until the document has the focus and the cursor has been
   placed by a click or a key, so a document only being read has no raw line.

## Moving and scrolling

1. Up and Down move by the rows drawn, keeping the column. Left and Right
   move by source character, so every marker of an open line can be reached.
2. A click puts the cursor on the character clicked, also where opening the
   line moves the text.
3. Opening or closing a line keeps the cursor's row where it was on screen;
   text above it does not move. While the whole document fits in the view, its
   first row stays at the top instead.
4. A line that opens to more rows than it had pushes the text below down.

## Editing

1. The open text is edited as plain text, as in Source. Enter splits a line
   or adds one, Backspace at a line's start joins it to the line above, and
   deleting a selection removes every line in it. What is typed is Markdown
   source, formatted once the cursor leaves.
2. Enter in a list item starts the next one with the same bullet, the next
   number or an unchecked box; on an empty item it ends the list. In a quote
   it continues the `>`.
3. Tab and Shift+Tab in a list item indent and outdent it.
4. Clicking a checkbox toggles it without moving the cursor. Space toggles it
   when the cursor is on the marker, and types a space elsewhere.
5. Add comment here and Reply to comment, in the palette and the context menu,
   insert a blockquote below the cursor's block and leave the cursor in it.
   Its label is selected, and Tab changes it until text is typed. In a quote,
   the context menu shows Reply to comment in place of Add comment here.
6. A new comment's label is `Decision:` in a file whose name contains
   `questions`, and none elsewhere.
7. Each line pasted into a quote, blank ones included, continues the quote's
   marks as Enter does.
8. Each of these is one undo step.

## Changes from outside

1. While nothing is edited the view follows the file on disk, keeping the
   cursor on the text it was on where that text still exists.
2. A draft with a changed file on disk goes to Review, as in Source.

## Speed

1. In a 5,000-line document a typed character is drawn within 30 ms on the
   developer's slowest daily machine. Only the edited block is laid out
   before the draw; the rest follows.

## Acceptance

1. Model tests cover each kind of block in What opens: what is drawn with the
   cursor outside, on each line and after it leaves, and that the bytes are
   unchanged after moving through the whole document.
2. A test over every Markdown file under `docs/` and `specs/` moves the cursor
   down and up through each and finds every source line open once, no row
   lost, and the text byte for byte the same.
3. Model tests click each kind of text and find the cursor on the character
   clicked, with wide characters, tabs and links.
4. Model tests cover each item in Editing, adding and deleting lines in every
   kind of block, and undo each in one step.
5. An end-to-end test opens a questions file on a temporary daemon, answers a
   question with Add comment here, saves, and finds the file changed only
   there.
6. A timing test holds Speed 1 on a generated 5,000-line document.
7. Review captures show a document with a paragraph, a list item, a table
   cell and a code block open.
