# Spec 020-editing: selection, clipboard, find and replace, Find in files and scratch New file

## Goal

Editing a file in `scry tui` covers what a developer does daily without
another editor: select with keys and mouse, cut, copy and paste, find and
replace in a document, go to a line, find text across a project, reveal a
file in its project's tree, and start a new file without naming it first. Text in Preview, Diff and terminal views
can be selected and copied.

## Values

| Element | Draw | Roles |
| --- | --- | --- |
| Selection | Background over the selected cells | `selection` |
| Find bar | One row at the top of the document: query, `Aa`, `.*`, match count, `‹` `›`; a second row for Replace | `input`, `button`, `search.match` |
| Line numbers | Right-aligned gutter in Source | `gutter`, `line.current` |
| Find in files results | A tab: one header row per file, then `line: text` rows with the match highlighted | `title`, `search.match` |
| Untitled draft tab | `Untitled-N` in italic with the modified dot | `tab.modified` |

## Selection

1. In Source, Shift with the arrows, Home, End, PageUp, PageDown,
   Ctrl+Home and Ctrl+End extends a selection; Ctrl+Shift+Left and Right
   extend by word; Ctrl+A selects all.
2. With the mouse: drag selects, double-click selects a word, triple-click a
   line, and Shift+click extends to the click.
3. Typing or pasting replaces the selection; Backspace and Delete remove it.
   Moving without Shift clears it.
4. Ctrl+Left and Right move by word in Source.
5. In Preview and Diff, drag, double-click and triple-click select the text
   shown and Ctrl+A selects all, for copying only.
6. In a terminal view, a drag selects text on its screen or in its history
   view and copies it on release, as terminal emulators do; the selection
   stays until the next click or key. Programs that ask for the mouse still
   do not get it.

## Clipboard

1. Cut (Ctrl+X), Copy (Ctrl+C) and Paste (Ctrl+V) act on the selection in
   documents and are in the document-text context menu; Preview and Diff
   offer Copy only. In a terminal view,
   Ctrl+C goes to the program; Ctrl+Shift+C copies only where the terminal
   delivers it distinctly, and the context menu's Copy always does.
2. Copying uses the existing host route: this machine's clipboard when
   `scry tui` runs on the machine whose display it uses, otherwise OSC 52
   through the terminal.
3. Paste reads this machine's clipboard when it has one; otherwise it says
   to use the terminal's own paste, which arrives as bracketed paste.
4. Copying from Preview copies the rendered text, without Markdown markers;
   Copy as Markdown, in its context menu, copies the source lines behind
   the selection.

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
2. Results open in a Find in files tab, grouped by file, filling in as the
   daemon reports them. Enter or a click opens the file at the match's line
   and column, keeping the results tab.
3. The search can be cancelled. A search stopped by its result limit says
   so and how many it found.
4. Running Find in files again from the results tab refines the same query.
5. Find file with an empty query lists the files opened most recently in
   that project first; the list is kept per project in client state.
6. Reveal in Files, in a Find in files result's and a document tab's
   context menus and the palette, focuses the navigator with the file
   selected in its project's Files tree, expanding the workspace, project
   and folders above it and scrolling it into view. A filter that would
   hide the file is set to All first.

## New file

1. New file opens an untitled draft in the target folder's project, with no
   name and nothing written to the host. Its record lives in the recovery
   store, so it survives a crash or quit like any draft.
2. The first Save asks for a name, starting in the folder where New file ran;
   a name with new folders creates them. The save creates the file only if
   absent; a conflict offers another name or Replace. The file then shows in
   the tree and the tab takes its name.
3. Closing an untitled draft with text asks to Save, Discard or Cancel.
4. Save as… saves any document under a new name and keeps the original.

## Acceptance

1. Model tests cover each selection key and mouse gesture, replacement by
   typing and paste, word motion, find with case and regex, Replace and
   Replace all as one undo step, and go to line.
   A test sets a file's language and opens files to fill the recent list,
   restarts, and finds both kept.
2. End-to-end tests: copy in Source, Preview and a terminal view, with the
   copied text read from the OSC 52 sequence; Find in files across two
   folders, and with the workspace scope across another project's root,
   opening a result at its line, cancelling, and the limit note;
   Reveal in Files from a result and from a tab, for a file three folders
   down in a collapsed, name-filtered tree, finds it selected and shown;
   New file, typed, killed, restored and saved by name into a new folder,
   then New agent here in that folder reads the file.
3. Tests never reach the developer's clipboard: `scry tui` under test has no
   display variables. A test of this machine's clipboard runs only when
   `SCRYNE_TEST_REAL_CLIPBOARD=1`, which CI sets.
4. Review captures show a selection in each view, the find bar with
   Replace, line numbers, Find in files results and an untitled tab.
