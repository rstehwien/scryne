# 015-file-operations questions 02

[Questions 01](015-file-operations-questions-01.md) is folded into the spec,
except questions 8 and 9, which come back with more context as questions 1 and
2. Questions 3 to 5 come from the answers to 01's questions 3 to 5. Answer with
`> Decision:` under each question, then run `fold-questions` for this file.

## Drafts

Checked: `docs/client-editing.md` (merge preview), `docs/tui-design.md`, the
014 Review flow (`app/crates/scry/src/tui/editing.rs`), `scry edit` in
`app/crates/scry/src/files.rs`.

1. You are editing `spec.md` in `scry tui`, and an agent changes the same file
   on the server before you save. This happens when the agent works while you
   type, and after a crash when your restored draft is older than the server
   file. When you press Save, how do you combine your edits with the agent's?

   Today the save refuses and shows File changed on server · Review changes.
   Review shows three texts side by side: the base your draft started from,
   your draft, and the server's current text. It offers three choices:
   - Keep my draft: the next Save replaces the agent's version.
   - Take server text: replaces your draft, and Undo brings it back.
   - Copy draft: puts your draft on the clipboard, so you can paste your part
     into the server text by hand.

   A merge would add a fourth choice: Merge. It combines your changes and the
   agent's automatically where they touch different lines. It shows the
   places where you both changed the same lines for you to pick one side or
   edit. Applying it is undoable, and Save is still a separate step.

   **Recommendation:** no merge in this cycle; keep the three choices. With
   them, when you and the agent both changed `spec.md`, you either keep one
   version or copy your part across by hand. Merge is designed in
   `docs/client-editing.md` and belongs with the production TUI's editor. If
   wrong: in your draft-then-agent workflow, any edit you make while the agent
   works means copying your part across by hand.

   > Decision: accept recommendation.  we can add merge later acting like a standard merge

2. `scry edit notes.md` downloads the file to a copy in the client state
   directory (`edits/<id>/notes.md`), runs `$EDITOR` on the copy, and saves
   when the editor exits. If the save conflicts or fails, it prints where the
   copy is kept. If the terminal is closed or `scry` is killed while the editor
   is open, the copy stays in that folder, but nothing points you to it later.
   Should these leftover copies show up anywhere?

   **Recommendation:** yes, minimally. `scry edit` with no path lists the kept
   copies with their file and age, and `scry edit --resume ID` saves one at its
   recorded revision. They stay out of the TUI's recovery store, because the
   copy is a file your editor owns, not a TUI draft. If wrong: either the copies
   stay invisible after a crash, which is how it works today, or the TUI also
   has to read and adopt CLI copies.

   > Decision: accept recommendation

## Move, copy and replace

Checked: 01's answers to questions 3 to 5; `scry put` (exit 1 on conflict,
`--rev`/`--create`).

3. In a terminal, `mv a.md b.md` and `cp a.md b.md` replace an existing
   `b.md` without asking. What do `scry mv` and `scry cp` do when the
   destination exists?

   **Recommendation:** refuse with exit 1, naming the existing entry, unless
   `--replace` is given; then the existing entry goes to Trash first. This
   matches `scry put`, which never overwrites silently, and a replaced file
   can always be recovered. If wrong: scripts written for `mv` and `cp` habits
   need `--replace` added.

   > Decision: accept recommendation

4. In a terminal, `mv a.md docs/` moves `a.md` into an existing `docs` folder,
   and `cp -r src/ dest/` copies into an existing `dest`. Do `scry mv` and
   `scry cp` do the same when TO is an existing folder?

   **Recommendation:** yes. An existing folder as TO means into that folder,
   keeping the source's name. A trailing `/` on a TO that does not exist is
   refused rather than creating the folder. `cp` copies folders with or
   without `-r`. If wrong: users must always spell out the full destination
   path.

   > Decision: accept recommendation

5. A move across filesystems in one workspace, and any move between
   workspaces, removes the source only after the copy completes and is checked.
   Does the source then go to Trash, or is it deleted permanently?

   **Recommendation:** permanently, as `mv` does, because the moved copy now
   exists and has been checked. Sending it to Trash would leave a second full
   copy on the source host. If wrong: a move between disks or machines leaves
   the original in Trash, using space until emptied.

   > Decision: accept recommendation
