# 020-editing questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Keys

Checked: `tui/commands.rs` (Find in document is a placeholder; no selection,
replace or go to line in `buffer.rs` or `editing.rs`); `tui/host.rs` (copy
through this machine's clipboard or OSC 52); [key
collisions](../docs/tui-design.md#terminal-emulator-collisions); your
`~/src/emacs` CHEATSHEET (shift-select and the system clipboard on; vertico,
consult and recentf).

1. Which keys cut, copy and paste in documents?

   **Recommendation:** Ctrl+X, Ctrl+C and Ctrl+V, as in every desktop editor,
   with Shift-selection. Emacs keys stay a possible optional layer later,
   never the default. If wrong: Emacs bindings (C-w, M-w, C-y, C-SPC) are the
   default, and Ctrl+C keeps no editor meaning.

   > Decision: accept recommendation

2. How is text in a terminal view copied?

   **Recommendation:** a drag selects and copies on release, as Ghostty,
   kitty and tmux do; the context menu also has Copy. Ctrl+Shift+C copies
   only where it arrives distinct from Ctrl+C: without the kitty protocol it
   is Ctrl+C, and sending an interrupt by mistake would be worse than not
   copying. If wrong: copy is only explicit, and select-to-copy users lose
   the habit.

   > Decision:  accept recommendation
   > Question: How does a keyboard user select text?

3. How is Replace reached?

   **Recommendation:** a toggle on the find bar and the palette; Ctrl+H only
   where the terminal sends it distinctly from Backspace (with the kitty
   protocol). If wrong: Ctrl+H is bound anyway and deletes a character in
   terminals that send it as Backspace.

   > Decision: accept recommendation

4. How does the user go to a line?

   **Recommendation:** `:42` (or `:42:7`) in the Ctrl+P palette, as VS Code
   and Fresh do, plus a Go to line… palette command; no new key. If wrong:
   a dedicated Ctrl+G.

   > Decision: accept recommendation

## Editing basics

Checked: `tui/buffer.rs` (one tab width, `TAB`), the Code editing entry in
`TODO.md` (editor quality is a later spec).

5. Are line numbers on by default?

   **Recommendation:** yes in Source, with `[documents] line-numbers = false` to hide
   them; agents and errors name lines. If wrong: off by default, on by the
   setting.

   > Decision: accept recommendation

6. Does this spec include auto-indent and indenting selections?

   **Recommendation:** yes, the minimum: Enter keeps the line's indentation;
   Tab and Shift+Tab indent and outdent selected lines in the file's style.
   Markdown list continuation and language-aware indent stay with the
   Markdown and Code editing specs. If wrong: every new line starts at
   column 1 until the Code editing spec.

   > Decision: accept recommendation
   > Note: we should have something that turns tabs to spaces since that is what most programming editors do.  this can be in code editing spec

7. Does Find file list recent files first?

   **Recommendation:** yes, with an empty query, per project, kept in client
   state (the `recentf` habit). If wrong: an empty query lists files in
   index order.

   > Decision: accept recommendation

## Find in files

Checked: `docs/scryned-protocol.md` `search.text` (job, regex, case, globs,
`maxResults`, streamed results, cancellable); `scry search` in the CLI.

8. What does Find in files search?

   **Recommendation:** the active project's folders, with a scope switch to
   every root of its workspace. Searching several workspaces at once is out.
   If wrong: a workspace-wide default finds more than the project the user
   is in.

   > Decision: accept recommendation

9. Is Replace in files in this spec?

   **Recommendation:** no; it is a bulk write with its own review step and
   belongs with the Code editing spec. Agents do most cross-file edits today.
   If wrong: this spec grows a preview-and-apply flow across files.

   > Decision: accept recommendation

## New file

Checked: [016 spec](016-file-operations-spec.md) draft recovery (the store
untitled drafts use); the Scratch documents entry in `TODO.md`.

10. What is an untitled draft, compared with the later Scratch documents spec?

    **Recommendation:** an untitled draft is a document with no path yet, kept
    in the recovery store until it is saved or discarded; it shows only as a
    tab. The later Scratch spec adds a Scratch list, keeping drafts with no
    intent to save, and scratch Trash. If wrong: this spec also builds the
    Scratch list.

    > Decision:
    > Question: Any reason not to treat an untitles draft as a scratch file?  The typical action for new files would be to right click (or keyboard action) on a location and say `new file` which would prompt you for the file to create.  That file has a known location.  A file without a location is just a scratch file that you can `save as` and put it somewhere in a project.  Note that when doing `save as` there should be a file browser that lets you pick the workspace->project->folder->path

11. Does closing an untitled draft ask?

    **Recommendation:** yes when it has text: Save, Discard or Cancel. An
    empty one closes silently. If wrong: closing keeps it in the recovery
    store and reopens it on the next start.

    > Decision: If we treat untitled drafts as a scratch file, then closing the tab just hides it and it stays in scratch.  You have to explicitly discard a scratch file.

## From the v3.1 mockup

Checked: the [mockup](../prototypes/scry-design-v3/README.md) (presentation
row and Source gutter); [017 question 16](017-visual-design-questions-01.md)
(what the row shows); the Code editing entry in `TODO.md`.

12. Do the presentation row's language chip and cursor position do
    anything when clicked?

    **Recommendation:** yes, both small: the cursor position opens Go to
    line…, and the chip opens Set language…, a list of the syntaxes Scry
    knows plus Auto detect. The choice holds for that file in client state,
    as VS Code's language picker does. If wrong: both are labels only, and
    a misdetected file stays misdetected.

    > Decision: accept recommendation

13. Does Source mark changed lines in its gutter?

    **Recommendation:** not in 020. The mockup draws a `▎` beside changed
    lines in `git.modified`; it needs line-level changes against the base
    kept current while typing, which belongs with the Code editing spec, and
    Diff already shows the changes. It goes to that `TODO.md` entry. If
    wrong: 020 grows a per-line change map refreshed on every edit and
    save.

    > Decision: accept recommendation

## Notes
> Note: add the command to find in folders to select the file in the project folder tree expanding the tree to get there.