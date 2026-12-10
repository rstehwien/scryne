# 020-editing questions 02

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

Question 2's follow-up in [questions 01](020-editing-questions-01.md) comes
back here as 1 and 2; questions 10 and 11 come back as 3–6.

## Selecting with the keyboard

Checked: `tui/app/keys.rs` (`history_key`: in the history view the arrows,
PageUp/PageDown and Ctrl+Home/End scroll, Escape returns to the live screen,
and any other key returns to it and goes to the program; nothing selects);
`tui/editing.rs` (`preview_key`: Preview has a selected row that the arrows
move, Space toggles a checkbox and Enter comments; Diff only scrolls);
[tui-design](../docs/tui-design.md#embedded-terminal-input-and-mouse-interaction)
(asks for "an explicit Select/copy output mode" and keeps Ctrl+C as the
program's interrupt).

1. How does a keyboard user select text in a terminal view?

   **Recommendation:** the history view is the select mode; no second
   mode. Entering it (Scroll history, Ctrl+K a h, Shift+PageUp, wheel-up)
   shows a cursor on the last line. The arrows, PageUp/PageDown and
   Ctrl+Home/End move the cursor, and the view scrolls to keep it shown;
   with Shift they extend a selection. With a selection, Ctrl+C copies it,
   as Windows Terminal and VS Code's terminal do; without one, Ctrl+C goes
   to the program as now. Escape clears a selection, then a second Escape
   returns to the live screen. The context menu's Copy also works, reached
   by Shift+F10 or Ctrl+K `.`. If wrong: the arrows scroll the view instead
   of moving a cursor, and a separate Select command adds the mode
   tui-design describes.

   > Decision:  We should use the more common way of keyboard selection. You move the keyboard cursor around like normal (arrows, page up/down, ctrl+home/end) and then select by holding down shift while moving.  I just didn't know what the equivalent would be to yanking a line and adding it to the kill ring to yank multiple lines.  Having to enter select mode in a non-modal application seems odd.  So unless there is something preventing us from doing the modern standard thing for a non-modal app we should do the standard thing.  I wasn't sure what you meant about the history view.  I did notice in the spec saying that releasing a select copies... I didn't know that was standard terminal behavior... certainly isn't standard editor behavior where you expect to use Ctrl+C to copy and Ctrl+V to paste.  I imagine accidentally dragging on the screen and loosing my copy and getting quite irritated.

2. How does a keyboard user select text in Preview and Diff?

   **Recommendation:** by rows. Preview's selected row becomes a range:
   Shift with Up, Down, PageUp, PageDown, Home and End extends it, and
   Ctrl+A selects all. Diff gets the same selected row, which it lacks
   today. Ctrl+C copies the rows' rendered text; Copy as Markdown copies
   the source lines behind them. Selecting part of a line stays with the
   mouse, or with Source. If wrong: Preview and Diff need a character
   cursor mapped through the rendered layout, a larger change to Preview's
   row model.

   > Decision:  In an IDE I have never been forced to select whole rows for diffs or previewing markdown (I used VS Code not long ago in markdown and was able to copy in preview exactly like I expect with the mouse, didn't use the keyboard).  I'd expect selecting in a diff and preview to be the same as in edit mode.  We need a valid reason to defer expected copy behavior.

## Untitled drafts and scratches

Checked: [tui-design](../docs/tui-design.md#scratch-documents-and-view-lifetime)
(Ctrl+N makes a scratch, "not an implicitly located disk file"; closing a
scratch's tab keeps it; Delete scratch goes to Trash; Save as picks workspace
and path); its navigator section (a Scratch group under each project, hidden
while empty); `TODO.md`'s Scratch documents entry; [016](016-file-operations-spec.md)
TUI 1–2 (New file on a folder asks for a name, new folders included) and
Draft recovery (a record holds a workspace and location; only a confirmed save
or Discard releases it); `tui/newfile.rs` (New file here already asks the name
first, then opens an empty draft that its first save creates);
`tui/commands.rs` (`NewScratch` on Ctrl+N, marked not built).

What your model implies: New file is always named, and from a location;
anything without a location is a scratch. Nothing found in the repo argues
against it; tui-design already says so. 020's New file section would become:
New file asks for the name and opens the draft; Ctrl+N makes a scratch;
closing a scratch's tab hides it, so a list must reopen it; Discard is
explicit; Save as uses a picker. That pulls the core of the later Scratch
documents spec into 020 and leaves it scratch Trash and Restore, Rename,
Export copy, unassigned scratches, Show across projects and storage use.

3. Is an untitled document a scratch, with New file always asking for a
   name?

   **Recommendation:** yes. New file, from any location or the palette,
   asks for a name starting in that folder (the active project's first
   folder from an empty area), then opens the empty draft, which its first
   Save creates, as New file here does today. New scratch (Ctrl+N, Ctrl+K
   f n, the palette) opens `Scratch-N` in the active project: no path,
   kept in 016's recovery store, with a record that has no location. If
   wrong: 020 keeps the untitled draft as drafted, and scratches stay with
   the later spec.

   > Decision: accept recommendation

4. Where does a closed scratch go, and how is it reopened?

   **Recommendation:** closing a scratch's tab only hides it; nothing asks.
   The navigator's Scratch group, under its project after Shells and drawn
   only when it has any, lists each scratch with its first line; selecting
   one reopens it. Find file also matches scratch names. If wrong: without
   the group, a closed scratch is reachable only through Find file.

   > Decision: accept recommendation

5. What does Discard do to a scratch in 020?

   **Recommendation:** Discard scratch… (the Scratch row's and the tab's
   context menus, the palette) asks once, naming the scratch and its line
   count, then deletes it for good. Scratch Trash and Restore stay with the
   later Scratch documents spec. If wrong: a mistaken Discard loses the
   text until that spec, or 020 also builds scratch Trash.

   > Decision: accept recommendation

6. How does Save as pick where the file goes?

   **Recommendation:** one picker in steps: workspace, then project, then a
   folder in that project's Files tree, then the name, with the name field
   also accepting new folders. It starts at the document's own folder, or a
   scratch's project. It reuses the folder picker 016 builds for Move to…
   and Copy to…. A scratch saved this way becomes that file and leaves the
   Scratch group. Save as on a file keeps the original. If wrong: Save as
   takes a typed path only, as the first Save of New file does today.

   > Decision: accept recommendation.  we need a custom file browser for the app since everything is over workspaces->project->folder->path

## How to Answer

Every question needs an explicit decision, placed directly under the question
it answers: `> Decision: accept recommendation`, your own answer after
`> Decision:`, or `> Question:` to defer it.

## User gate

- answer this file, then run `fold-questions`
- example prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 020-editing-questions-02.md into 020-editing-spec.md`
