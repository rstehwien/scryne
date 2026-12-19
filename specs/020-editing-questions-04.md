# 020-editing questions 04

Raised while planning. Implementation goes ahead with each recommendation as
a draft. None is folded into the spec until you answer.

## The clipboard route, and tests that stay off it

Checked: `specs/020-editing-spec.md` Clipboard 3 and 4 (line 60: "the
existing host route: this machine's clipboard when `scry tui` runs on the
machine whose display it uses") and Acceptance 3 (line 165: tests stay off
the clipboard because `scry tui` "has no display variables");
`tui/host.rs` `route` (line 181: the route is picked by `local`, which
`tui/actions.rs` line 622 sets when the *workspace* is on this machine,
not by where `scry tui` displays); `arboard`, which on macOS and Windows
reaches the clipboard with no display variable at all;
`integration-tests/src/sandbox.rs` `tui_with` (clears `TMUX` and `STY`,
not `DISPLAY`). All of it is in the client; the daemon is not involved.

1. Which clipboard does a copy or a paste use, and how do tests on macOS
   and Windows stay off the developer's clipboard?

   **Recommendation:** the host decides, not the workspace. `scry tui` has
   a clipboard of its own unless it runs over SSH (`SSH_CONNECTION` or
   `SSH_TTY` set) or the clipboard will not open (no display on Linux).
   A copy goes to that clipboard, else through OSC 52, else the copy dialog,
   as now; Copy path and Export draft take the same route. Paste reads that
   clipboard, else says to use the terminal's own paste. The sandbox runs
   `scry tui` with `SSH_CONNECTION` set and `DISPLAY` and `WAYLAND_DISPLAY`
   empty, so no test reaches a clipboard on any system; the one test of the
   real clipboard drops them when `SCRYNE_TEST_REAL_CLIPBOARD=1`. If wrong:
   the workspace keeps choosing the route for copies, a copy from a remote
   workspace on a desktop always goes through OSC 52, Paste needs a rule of
   its own, and tests on macOS and Windows may copy only from `beta` and
   never paste.

   **Draft in use:** Phases 02 and 04.

   > Decision: accept recommendation

## Save as on a file with a draft

Checked: `specs/020-editing-spec.md` New file and scratches 5 and 6 (line
143: "Save as keeps the original file"; a scratch "becomes that file");
`tui/entries.rs` (an open document follows a rename or move, so a document
can already take a new place); `tui/recovery.rs` (a record goes only on a
confirmed save or a Discard); `file.save` with an absent expectation, as
New file's first save uses. Nothing new is asked of the daemon.

2. After Save as on an edited file, what becomes of its tab and of the
   original's draft?

   **Recommendation:** as in VS Code. Once the new file's save is
   confirmed, the tab, with its text and undo history, is the new file's.
   The original file is untouched on its host; its document returns to the
   file's text in Following file and its recovery record is released, since
   the edits are in the new file. Until the save is confirmed nothing
   changes, and a conflict or a failure leaves the tab as it was. If wrong:
   the original keeps its draft in its own tab and the new file opens in
   another, so the same edits sit in two places, one of them unsaved.

   **Draft in use:** Phase 09.

   > Decision: accept recommendation

## Find in files tabs

Checked: `specs/020-editing-spec.md` Find in files 2 and 4 (line 109:
results "open in a Find in files tab"; line 114: running it again from the
results tab refines the query); `tui/panels.rs` (one tab per resource).
Client state only.

3. Does each search open its own results tab?

   **Recommendation:** no; there is one Find in files tab per project. A
   new search in that project replaces its results, cancelling one still
   running; started from the results tab, the dialog opens with the same
   query, toggles and globs, to refine them. A workspace-wide search uses
   the tab of the project it started from. If wrong: each search opens a
   tab of its own, and old results pile up until they are closed.

   **Draft in use:** Phase 07.

   > Decision: accept recommendation
