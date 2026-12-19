# Spec 020-editing: selection, clipboard, find and replace, Find in files and scratches

## Goal

Editing in `scry tui` covers daily work without another editor.

## Values

| Element | Draw | Roles |
| --- | --- | --- |
| Selection | Background over the selected cells | `selection` |
| History view cursor | One cell, on the bottom line shown when the history view opens | `cursor` |
| Find bar | One row at the top of the document: query, `Aa`, `.*`, match count, `‹` `›`; a second row for Replace | `input`, `button`, `search.match` |
| Line numbers | Right-aligned gutter in Source | `gutter`, `line.current` |
| Find in files results | A tab: one header row per file, then `line: text` rows with the match highlighted | `title`, `search.match` |
| Scratch tab | `Scratch-N` in italic | `tab.*` |
| Scratch group | Under its project after Shells and before Files, drawn only while it has a scratch; one row per scratch: its name, then its first line | `text`, `text.muted` |
| Location browser | A dialog with one list per step (workspace, project, folder) and then a name field; the path chosen so far above the list | `surface.raised`, `input` |

## Selection

1. In Source, Shift with the arrows, Home, End, PageUp, PageDown,
   Ctrl+Home and Ctrl+End extends a selection; Ctrl+Shift+Left and Right
   extend by word; Ctrl+A selects all.
2. With the mouse: drag selects, double-click selects a word, triple-click a
   line, and Shift+click extends to the click.
3. Typing or pasting replaces the selection; Backspace and Delete remove it.
   Moving without Shift clears it.
4. Ctrl+Left and Right move by word in Source, Preview and Diff.
5. Preview and Diff select as Source does, by character with the keys in 1
   and with the mouse, for copying only. Their cursor moves through the text
   shown; in Preview, Space toggles the checkbox and Enter adds a comment at
   the cursor's block.
6. In a Preview table a selection runs cell by cell in reading order; an
   image or diagram is selected whole.
7. In a terminal view the mouse selects as in 2, on its screen or in its
   history view, and the selection stays until the next click or a key sent
   to the program. Releasing the mouse copies nothing. Programs that ask for
   the mouse do not get it.
8. On a terminal's live screen keys go to the program, except that Shift
   with the arrows, Home and End extends a selection that already exists.
9. A terminal's history view shows a cursor. The arrows, Home, End, PageUp,
   PageDown, Ctrl+Home and Ctrl+End move it, scrolling to keep it shown, and
   with Shift extend a selection. Escape clears a selection, then returns to the live
   screen; keys Scry does not use return there and go to the program.

## Clipboard

1. Cut (Ctrl+X), Copy (Ctrl+C) and Paste (Ctrl+V) act on the selection in
   documents and are in the document-text context menu; Preview and Diff
   offer Copy only.
2. In a terminal view, Ctrl+C with a selection copies it and clears it;
   without one, Ctrl+C goes to the program, so a second press interrupts.
   Ctrl+V goes to the program; text pastes with the terminal's own paste.
   Ctrl+Shift+C copies where the terminal delivers it distinctly, and the
   context menu's Copy always does.
3. `scry tui` has a clipboard of its own unless it runs over SSH
   (`SSH_CONNECTION` or `SSH_TTY` set) or the clipboard will not open. A
   copy, Copy path and Export draft go to that clipboard, else through
   OSC 52, else the copy dialog.
4. Paste reads that clipboard; without one it says to use the terminal's
   own paste, which arrives as bracketed paste.
5. Copying from Preview copies the rendered text without Markdown markers, a
   table's cells separated by tabs and an image as its alt text; Copy as
   Markdown, in its context menu, copies the source lines behind the
   selection.

## Find and replace

1. Find (Ctrl+F) opens the find bar on the focused document, prefilled with
   the selection when it is on one line. Matches highlight as the query is
   typed; Enter and Shift+Enter move between them; Escape closes the bar and
   keeps the cursor on the current match.
2. `Aa` toggles case sensitivity and `.*` regular expressions. An invalid
   expression shows its error in the bar and matches nothing.
3. Replace (a toggle on the find bar, the palette, and Ctrl+H where the
   terminal delivers it distinctly from Backspace) adds a replacement field
   with Replace and Replace all. Replace all is one undo step. Replace is
   unavailable in Preview and Diff.
4. Find in Preview matches the rendered text and scrolls to the block.

## Indentation

1. Enter keeps the current line's indentation.
2. With lines selected, Tab and Shift+Tab indent and outdent them by one
   level, in the file's own style (tabs or the width its lines use, else
   four spaces).

## Go to line and language

1. Typing `:` and a line number in the palette (Ctrl+P, then `:42`, or
   `:42:7` with a column), or Go to line… in the palette, moves the cursor
   in Source and scrolls Preview to the block holding that line.
2. Source shows line numbers in a gutter; `[documents] line-numbers = false`
   turns them off.
3. Clicking the cursor position on the presentation row opens Go to line….
4. Clicking the language chip, or Set language… in the palette, lists the
   syntaxes Scry knows; the choice highlights that file from then on and is
   kept in client state. Auto detect returns it to detection by name.

## Find in files

1. Find in files (Ctrl+K s p, and the palette) asks for a query with case,
   regular expression, and include and exclude glob fields, then searches
   the active project's folders on its daemon. A scope switch widens the
   search to every root of that workspace.
2. Results open in the project's one Find in files tab, grouped by file,
   filling in as the daemon reports them; a workspace-wide search uses the
   tab of the project it started from. Enter or a click opens the file at
   the match's line and column, keeping the results tab.
3. The search can be cancelled. A search stopped by its result limit says
   so and how many it found.
4. A new search in a project replaces its results, cancelling one still
   running. Started from the results tab, the dialog opens with the same
   query, toggles and globs.
5. Find file with an empty query lists the files opened most recently in
   that project first; the list is kept per project in client state.
6. Reveal in Files, in a Find in files result's and a document tab's
   context menus and the palette, focuses the navigator with the file
   selected in its project's Files tree, expanding the workspace, project
   and folders above it and scrolling it into view. A filter that would
   hide the file is set to All first.

## New file and scratches

1. New file asks for the name first, starting in the folder it ran from (a
   document's own folder; the active project's first folder from the palette
   or an empty area), then opens the empty draft; its first Save creates the
   file only if absent, and a conflict offers another name or Replace.
2. New scratch (Ctrl+N, Ctrl+K f n, the palette) opens `Scratch-N` in the
   active project at once, with no path and nothing written to the host. Its
   record in the recovery store has no location, so it survives a crash or
   quit.
3. Closing a scratch's tab hides it without asking, and it stays hidden
   across restarts. Selecting a scratch in the Scratch group reopens it, and
   Find file matches scratch names.
4. Discard scratch…, in the Scratch row's and the tab's context menus and
   the palette, asks once, naming the scratch and its line count, then
   deletes it for good.
5. Save as… opens Scry's own location browser, which Move to… and Copy to…
   also use. It steps through workspace, project, a folder in that project's
   Files tree, then the name, which may contain new folders, starting at the
   document's folder or a scratch's project.
6. Save as follows New file's create and conflict rules. Once the save is
   confirmed, the tab, with its text and undo history, is the new file's;
   the original file is untouched, its document returns to Following file
   and its recovery record is released. A scratch becomes the file and
   leaves the Scratch group.

## Acceptance

1. Model tests cover each selection key and mouse gesture in Source,
   Preview, Diff and a terminal's history view, replacement by typing and
   paste, word motion, Ctrl+C in a terminal view with and without a
   selection, find with case and regex, Replace and Replace all as one undo
   step, and go to line. A test sets a file's language and opens files to
   fill the recent list, restarts, and finds both kept.
2. End-to-end tests: copy in Source, Preview and a terminal view, with the
   copied text read from the OSC 52 sequence, and a mouse release in a
   terminal view sending none; Find in files across two folders, and with
   the workspace scope across another project's root, opening a result at
   its line, cancelling, and the limit note; Reveal in Files from a result
   and from a tab, for a file three folders down in a collapsed,
   name-filtered tree, finds it selected and shown; a scratch typed, closed,
   killed and restored still hidden, reopened from the Scratch group, then
   saved with Save as into a new folder of another project, where New agent
   here reads the file; Discard scratch removes another for good.
3. Tests never reach a clipboard on any system: `scry tui` under test runs
   with `SSH_CONNECTION` set and `DISPLAY` and `WAYLAND_DISPLAY` empty. The
   one test of the real clipboard drops them and runs only when
   `SCRYNE_TEST_REAL_CLIPBOARD=1`.
4. Review captures show each element in Values, with a selection in each
   view and the find bar with Replace.
