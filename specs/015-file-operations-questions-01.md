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

   > Decision: accept recommendation

2. Does Scry list or restore items from the Trash?

   **Recommendation:** no, not in this cycle. Restoring uses the host's own
   tools. An open document's Save and restore still recreates a deleted file.
   If wrong: Trash browsing adds a daemon method per platform.

   > Decision: accept recommendation

## Move and copy

Checked: `docs/scryned-protocol.md` (create never follows a link; the writer
lock compares names under the volume's case rules).

3. What does a move between two filesystems do, such as between roots on
   different disks?

   **Recommendation:** refuse it with the reason. The TUI offers Copy to…
   followed by Move to Trash, and the CLI's error says so. A daemon-side
   copy-then-delete risks a half-moved folder that is in neither place. If
   wrong: cross-disk moves take two steps.

   > Decision: Within the same workspace the files/folders will be on the same machine and regular file operations could do the move.  If you try to move something from one workspace to another, it should copy to the client (scry in this case) like it was getting a copy for display/edit, then create/save it to the new project like it was making a new file, and only if that is successful remove the original file.  Moving from one workspace to another is probably not something that happens often.  Copying from one workspace to another could be (and the process is the same as a move but without the delete step at the end)

4. Can move or copy cross workspaces, from one daemon to another?

   **Recommendation:** no. Both ends are in one workspace; `scry get` and
   `scry put` cover moving between machines. If wrong: needs a client-driven
   transfer with its own failure handling.

   > Decision:  I would like to support move/copy across workspaces but belive move would be rare.  Within the same workspace a copy/move can be driven entirely by scryned commands.  Between workspaces would have to be coordinated by the client (scry for now).  The client would need to download the files/folders locally, then upload them to the new workspace, and if that succeeds and its a move operation tell scryned to delete the original.  scryned doesn't communicate with other workspaces.

5. Is there an option to replace an existing destination?

   **Recommendation:** no. A conflict offers another name; replacing means
   moving the old one to Trash first. If wrong: adds a revision-checked replace
   mode to rename and copy.

   > Decision:  Offer to replace or rename and do the move to trasg if needed.  The file operations should work as expected like you were using a terminal window.  Someone shouldn't have to go to a terminal window just to perform basic file/folder operations in a familiar manner.

6. On a case-insensitive filesystem (macOS, Windows), is renaming `readme.md`
   to `README.md` allowed?

   **Recommendation:** yes. A rename whose destination is the same entry under
   the volume's case rules changes only the case and is not a conflict. If
   wrong: a case-only rename fails and has to go through a temporary name.

   > Decision: accept decision.

## Editing scope

Checked: `docs/tui-design.md` (scratch documents, merge preview),
`docs/client-editing.md` (editor profile), 014 spec (scratch and merge are out
of scope).

7. Are scratch documents (New scratch, kept with no path until Save as) part of
   this cycle?

   **Recommendation:** no. New file covers starting a document, and scratches
   reuse this cycle's recovery store in a later one. If wrong: adds scratch
   identity, Save as and scratch Trash.

   > Decision: accept decision

8. Does a restored or conflicting draft get a base/local/server merge?

   **Recommendation:** no. Review keeps its keep draft / take server / copy
   draft choices. If wrong: adds merge computation and conflict resolution UI.

   > Decision:
   
   > Question: I didn't under stand this question.  It didn't have enough context on what workflow would be effected and what the user experience would be like.

9. Does `scry edit` use the recovery store?

   **Recommendation:** no. It keeps its current behavior, keeping the edited
   copy on conflict, because its draft already lives in a file the editor
   wrote. If wrong: CLI drafts would also appear in the TUI after a crash.

   > Decision:

   > Question: I didn't under stand this question.  It didn't have enough context on what workflow would be effected and what the user experience would be like.

## Recovery ownership

Checked: `docs/client-editing.md` (one client owns a document's recovery);
014 Phase 03 (a second TUI instance observes sessions).

10. What happens when a second `scry tui` starts on the same machine while one
    is running?

    **Recommendation:** the first instance holds a lock on the recovery store.
    The second opens documents read-only and says another instance holds the
    drafts. If wrong: per-document ownership is finer but needs cross-process
    coordination for every edit.

    > Decision: accept decision.  you really should only be running the `scry tui` once on a machine or things can get confusing and non-determanistic unless access to the recovery store could be stateless and it doesn't matter how many clients are running.
