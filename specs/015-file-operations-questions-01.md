# 015-file-operations questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Delete and Trash

Checked: `docs/scryned-protocol.md` (the reserved `file.delete` row says it
"reports `unsupported` otherwise"), `docs/client-editing.md` (Deleted on host).

1. What happens when the host has no usable Trash, for example a mount with no
   writable trash folder or a minimal container?

   **Recommendation:** use the platform Trash: the freedesktop Trash on Linux,
   which works without a desktop session, the macOS Trash and the Windows
   Recycle Bin. When it fails, report `unsupported` and offer an explicit
   permanent delete (`scry rm --permanent`; in the TUI, a second confirmation
   naming the item). If wrong: dropping the fallback means some remote hosts
   cannot delete from Scry at all.

   > Decision:

2. Does Scry list or restore items from the Trash?

   **Recommendation:** no, not in this cycle. Restoring uses the host's own
   tools. An open document's Save and restore still recreates a deleted file.
   If wrong: Trash browsing adds a daemon method per platform.

   > Decision:

## Move and copy

Checked: `docs/scryned-protocol.md` (create never follows a link; the writer
lock compares names under the volume's case rules).

3. What does a move between two filesystems do, such as between roots on
   different disks?

   **Recommendation:** refuse it with the reason. The TUI offers Copy to…
   followed by Move to Trash, and the CLI's error says so. A daemon-side
   copy-then-delete risks a half-moved folder that is in neither place. If
   wrong: cross-disk moves take two steps.

   > Decision:

4. Can move or copy cross workspaces, from one daemon to another?

   **Recommendation:** no. Both ends are in one workspace; `scry get` and
   `scry put` cover moving between machines. If wrong: needs a client-driven
   transfer with its own failure handling.

   > Decision:

5. Is there an option to replace an existing destination?

   **Recommendation:** no. A conflict offers another name; replacing means
   moving the old one to Trash first. If wrong: adds a revision-checked replace
   mode to rename and copy.

   > Decision:

6. On a case-insensitive filesystem (macOS, Windows), is renaming `readme.md`
   to `README.md` allowed?

   **Recommendation:** yes. A rename whose destination is the same entry under
   the volume's case rules changes only the case and is not a conflict. If
   wrong: a case-only rename fails and has to go through a temporary name.

   > Decision:

## Editing scope

Checked: `docs/tui-design.md` (scratch documents, merge preview),
`docs/client-editing.md` (editor profile), 014 spec (scratch and merge are out
of scope).

7. Are scratch documents (New scratch, kept with no path until Save as) part of
   this cycle?

   **Recommendation:** no. New file covers starting a document, and scratches
   reuse this cycle's recovery store in a later one. If wrong: adds scratch
   identity, Save as and scratch Trash.

   > Decision:

8. Does a restored or conflicting draft get a base/local/server merge?

   **Recommendation:** no. Review keeps its keep draft / take server / copy
   draft choices. If wrong: adds merge computation and conflict resolution UI.

   > Decision:

9. Does `scry edit` use the recovery store?

   **Recommendation:** no. It keeps its current behavior, keeping the edited
   copy on conflict, because its draft already lives in a file the editor
   wrote. If wrong: CLI drafts would also appear in the TUI after a crash.

   > Decision:

## Recovery ownership

Checked: `docs/client-editing.md` (one client owns a document's recovery);
014 Phase 03 (a second TUI instance observes sessions).

10. What happens when a second `scry tui` starts on the same machine while one
    is running?

    **Recommendation:** the first instance holds a lock on the recovery store.
    The second opens documents read-only and says another instance holds the
    drafts. If wrong: per-document ownership is finer but needs cross-process
    coordination for every edit.

    > Decision:
