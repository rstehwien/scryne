# Spec 007-changes: changed files

## Goal

The Projects panel can show only the files with pending Git changes, and the owner steps through a repository's changes one file at a time, each in its Diff.

## Requirements

### R1 What counts as changed

1. A changed file is one that `git status` reports against HEAD: modified, added, deleted, renamed, in conflict, or untracked. Staged and unstaged changes count together. Ignored files, and files changed only in commits not yet pushed, never count.
2. Every repository the Projects panel tracks for a project's folders counts, whether or not its folder is expanded.
3. While the changed-only view is shown and the window is focused, an edit, a commit or a checkout in a counted repository shows in it within 5 s, and a new repository within 60 s.

### R2 The changed-only view

1. The Projects panel header has a **Changed only** toggle. It is off when the panel is first made, and the layout keeps it.
2. With it on, each project shows its sessions as usual. Each folder root keeps its normal open or closed state; opening it shows only changed files and the directories leading to them, those paths initially expanded. Each changed row has the normal tree's status letter and colour.
3. A folder with no changes is hidden. A project with no sessions and no changes is hidden, except a project made while the toggle is on, which shows until the toggle goes off. With nothing to show, the panel says "No changes".
4. An untracked directory is one row; expanding it lists its contents from disk.
5. A deleted file has a row, marked `D`, though it is not on disk.
6. Opening or closing a root or inner directory in the changed-only view does not change the normal tree. It lasts until the toggle goes off, and the layout does not save it; turning the toggle on inherits each root's normal expansion and resets the paths beneath it. Turning it off shows the normal tree with the rows it had expanded before.

### R3 Opening a changed file

1. Activating a changed file's row in the changed-only view opens or focuses its file panel in Diff, switching an open panel to Diff. In the normal tree, activating a file opens it in Source or Preview, changed or not.
2. A deleted file opens as a Diff-only panel: every line removed, no Source or Preview. It refreshes like any Diff, and says "No changes" once Git reports nothing for the path.
3. A renamed file's Diff compares it with the file at its old path, so only changed lines show as added or removed.

### R4 Next and previous file

1. The Diff header has Previous file and Next file buttons. Alt+↑ and Alt+↓ (Option on macOS) do the same while the file panel has focus.
2. They move through the changed files of the current file's project, across its repositories, in the order the changed-only view lists them, whether or not that view is shown. A file in several projects uses the first of them in panel order.
3. Each opens or focuses the file in Diff, in the same tab group.
4. The first file has no Previous and the last has no Next: the button is disabled and the key does nothing. With no Projects panel open, both buttons are disabled and both keys do nothing.
5. The panel they leave closes when Next or Previous opened it and it has no unsaved edits. Panels that were open before stay open.

## Acceptance

- Besides `repo-001`, the fixture holds a clean repository and a dirty one three levels down, under collapsed directories.
- With a project holding the fixture root collapsed, Changed only keeps it closed. Opening the root lists `repo-001`'s `README.md`, `src/main/java/App.java` (modified) and `NOTES.md` (untracked), and the deep repository's changes, and nothing from the clean one. Closing it hides those paths again.
- Activating `README.md` opens Diff from the changed-only view and Source from the normal tree.
- A file deleted in `repo-001` shows as `D`, and opens as a Diff with every line removed.
- A file renamed with `git mv` and one line changed shows a Diff with one line removed and one added.
- From `README.md`'s Diff, Next file walks every changed file of the project, from `repo-001` into the deep repository, and stops at the last; the panels it opened close behind it, and one with unsaved edits stays.
- A shell writes a new file into an unexpanded repository: it appears in the changed-only view within 5 s.
- Turning Changed only off restores the tree's earlier expansion.
