# 024-markdown questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

The editor you were thinking of is
[edamame](https://github.com/mijowi/edamame) ("just the current line is shown
as raw Markdown"). [markdown-reader](https://github.com/leboiko/markdown-reader)
does the same by block. Both are named in `docs/tui-design.md`.

## The view

Checked: `tui/markdown.rs` (every drawn span keeps its source bytes),
`tui/docview.rs` (Source, Preview and Diff), edamame's `docs/editing.md`.

1. Does Edit replace Preview for Markdown, or sit beside it?

   **Recommendation:** replace it. With nothing open, Edit looks the same as
   Preview, so a fourth view would only add a choice. If wrong: the switch
   shows `Edit │ Source │ Preview │ Diff`, and files open in one you choose.
   
   > Decision: accept recommendation

2. Should one line open (edamame), or the whole block (markdown-reader)?

   **Recommendation:** the line, with the exceptions in What opens. It moves
   the text least. If wrong: every paragraph, list and quote opens whole,
   which is simpler to build but makes long lists jump as you move.

   > Decision: accept recommendation

3. Does a paragraph written over several source lines open as a whole?

   **Recommendation:** yes, as edamame does. Its lines are joined when drawn,
   so one of them has no row of its own to open in. If wrong: paragraphs keep
   the file's line breaks when drawn, as ragged short lines in files wrapped
   at 80 columns.

   > Decision: accept recommendation

4. When a document opens, is the first line already raw?

   **Recommendation:** no; nothing opens until you click or press a key in the
   document. You read far more documents than you edit. If wrong: the
   cursor's line is always raw, as in edamame.

   > Decision: accept recommendation

## Tables and pictures

Checked: `tui/markdown.rs` (tables are laid out from cells with source
ranges), `tui/docview.rs` (pictures).

5. Is editing cells in the drawn table part of this spec?

   **Recommendation:** yes, for text in existing cells. Adding, moving and
   deleting rows and columns waits for a later spec; Source does those until
   then. If wrong: a table opens whole as pipes, which saves about one phase.

   > Decision: accept recommendation

6. Is Mermaid drawn as text, or matched to the theme, part of this spec?

   **Recommendation:** no; make it its own small spec. It shares no code with
   editing. If wrong: a phase is added for theme-coloured diagrams.

   > Decision: accept recommendation

## Editing

Checked: `tui/editing.rs` (Add comment and Reply type into a small panel, where
Tab picks no label, Note, Question, Decision or Reply), `docs/requirements.md`,
Markdown and occasional code editing.

7. Do Add comment here and Reply still open the panel?

   **Recommendation:** no; they insert the quote and leave the cursor in it,
   since the view is now an editor. If wrong: the panel stays, and the new
   quote is formatted at once.

   > Decision: accept recommendation

8. Without the panel, how is a comment's label chosen?

   **Recommendation:** a new comment starts with its label selected, and Tab
   changes it until you type, as now. It starts as `Decision:` in a file whose
   name contains `questions`, and with no label elsewhere. If wrong: it always
   starts with no label, as now.

   > Decision: accept recommendation

9. Should ordered lists renumber themselves as you edit?

   **Recommendation:** no. It changes lines you did not touch, which shows up
   in a diff and can break references such as "question 7". If wrong: lists
   renumber after each edit in Edit only.

   > Decision: accept recommendation

10. Are Ctrl+B and Ctrl+I bound to Bold and Italic?

    **Recommendation:** no; the palette and menu have them. Many terminals
    send Ctrl+I as Tab, and tmux takes Ctrl+B. If wrong: they are bound where
    the terminal reports them distinctly.

   > Decision: accept recommendation.  I don't need ctrl commands to edit the markdown like bold and italics.  I just want to be able to edit the line like text without having to jump back to source.  also want to be able to add lines if I need to, delete lines, etc.  just want to see it as formatted text except for what I'm editing and then I see markdown source.

## Building it

11. Is code taken from edamame (Apache-2.0) or markdown-reader (MIT)?

    **Recommendation:** no; read them for behaviour and extend our own
    renderer, which already maps drawn text to source and shares the draft,
    undo and recovery. Both licenses allow adapting code if a piece proves
    worth it, with its notice kept. If wrong: evaluating their editors as a
    base becomes the first phase.

   > Decision: accept recommendation

12. Enter and Space act on Preview's cursor today: Enter adds a comment, and
    Space toggles a checkbox. What do they do in Edit?

    **Recommendation:** they type, as in any editor, except Space on a
    checkbox's marker. Add comment stays in the palette and the context menu.
    If wrong: commenting needs a key of its own that typing never uses.

   > Decision: accept recommendation

