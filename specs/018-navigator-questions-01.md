# 018-navigator questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Structure

Checked: [014 questions 03](014-tui-prototype-questions-03.md) 5, 9, 10
(Agents and Shells groups, empty groups hidden, one Files tree, names not
paths, all decided); `tui/navigator.rs` (Sessions, Changes and Files
sections today); `docs/scryned-protocol.md` (`profile.agent`,
`attention.isAgent`, sessions with `projectId: null`).

1. What makes a session an agent rather than a shell?

   **Recommendation:** its launch profile's `agent` flag. A shell where the
   user typed `claude` stays under Shells, even when attention reports an
   agent in it; rows never move between groups while running. If wrong:
   rows follow `attention.isAgent` and can jump from Shells to Agents.

   > Decision: accept recommendation. make this decision clear.  the intent if you want an agent to launch an agent not to repurpose a shell.  if there is an agent we haven't identified, there needs to be a way to add it.

2. Where do sessions outside every project show?

   **Recommendation:** under the workspace, in a `No project` entry drawn only
   when it has any. They appear after Remove project's "keep running", and
   from `scry new` without a project. If wrong: they show only in Attention
   and Go to, and are easy to lose.

   > Decision:
   
   > Question: How does a session get out of a project?  Is this somehow identifying agent sessions launched in some other terminal and adopting it into scry? If it is, we should be able to move agents and shells between projects so you can take the no project agent and put it in a project.

3. Is expansion remembered across restarts?

   **Recommendation:** yes, per workspace, project and folder, with each
   project's filter, in client state (the open question from 015's 014
   observation 30). A tree that collapses on every start makes the user
   re-open the same folders daily. If wrong: everything starts collapsed
   except the active project.

   > Decision: accept recommendation.  the UX presentation settings like this are stored in scry and not scryned.  At some point in the future we might add the ability to sync settings between clients, that isn't today.

4. Does a project with one folder show that folder as an entry?

   **Recommendation:** no: its contents sit at the top of Files, saving a
   level. With several folders, each is a top-level entry named by its last
   folder (parent added when two share a name). If wrong: every project
   shows its folders, one level deeper.

   > Decision: accept recommendation.
   > Question: should this be applied to agents and shells?  if there is only one, they don't need a grouping folder.

## Files tree

Checked: `tui/browse/` (2000-entry cap, Find file over `search.names`),
015 plan Phase 08 rows 25, 29, 30.

5. What does the name filter search?

   **Recommendation:** the project's name index (`search.names`), shown as a
   tree of matching files and their folders, so a file in a collapsed folder
   is found. Find file stays the flat, fuzzy list. If wrong: the filter only
   hides loaded rows, and a match in a collapsed folder is missed.

   > Decision: accept recommendation

6. Does the tree show hidden files (dot files)?

   **Recommendation:** yes, drawn in `text.muted`, with a Show hidden files
   toggle in the filter bar's menu that persists per project. Agents and
   developers edit `.github`, `.env.example` and the like daily. If wrong:
   hidden files appear only when the toggle is on.

   > Decision: accept recommendation

## Management

Checked: `scry login --help` (local, `--ssh`, `--podman`, `--docker`,
`--url`); `docs/scryned-protocol.md` (`root.add` takes a typed native path;
`file.list` lists only inside roots; `project.remove` with `refuse`, `orphan`
or `end`; `terminal.resume`, `terminal.remove`, `token.revoke`).

7. How does Add workspace… run the login?

   **Recommendation:** the dialog collects route and name, then hands the
   terminal to `scry login` (as `git commit` hands it to an editor) and
   returns when it exits. Passwords, host-key prompts and SSH agents work as
   in a shell, and the login code stays in one place. If wrong: logins run in
   the background with SSH `BatchMode`, and anything needing a prompt fails
   with the command to run in a shell.

   > Decision:
   > Question: the login code is there, why can't it bring up a dialog to ask for the auth token rather than you needing to use the cli?  That said it probably isn't bad as long as the terminal comes up in the TUI... having to go to nother terminal wouldn't be a good UX.  Need to consider what happens if you launch scry before you even connected to the local workspace.

8. Does removing a workspace revoke its token on the daemon?

   **Recommendation:** yes when connected (`token.revoke` of the profile's own
   credential), then delete the profile and token locally; when not
   connected, delete locally and say the token stays valid on the daemon. If
   wrong: tokens of removed profiles pile up until `scryned token revoke`.

   > Decision: No and removing a workspace shouldn't remove scry's token even locally.  You should be able to add back the workspace just by pointing back at the server.  Permanently removing a workspace and revoking a token should have to be an explicit action and not just "I accidentally removed the workspace and now I have to compeletly authenticate again"

9. How does the user pick a folder outside every registered root?

   **Recommendation:** in 018, type its path on the workspace's host, with
   `~` and completion inside registered roots. 021 adds a daemon listing of
   folders outside roots, for completion anywhere the daemon user can read.
   If wrong: 018 waits for that protocol change, or folders outside roots
   are typed with no completion for good.

   > Decision: 
   > Question: I need this explained to me.  I didn't know that scryned only allowed specific folders.  I suppose I typically use ~/src and then would make projects from repos under that so it might not be too bad.  But the shell or agent you open could access whatever you have permissions for, so restricting to specific folders seems like extra work.

10. What does Remove project do with its agents and shells by default?

    **Recommendation:** the dialog lists them and offers Keep running (they
    move to `No project`) as the default button, and End them as the other.
    With none, it just confirms. If wrong: the default ends them, which loses
    work if pressed by habit.

    > Decision: accept recommendation.  as mentioned before you should be able to move the `No Project` items to a project.

11. Does Resume belong here?

    **Recommendation:** yes: an exited or lost agent row offers Resume
    (`terminal.resume` with `auto`), which picks the profile's resume rule;
    the CLI already has it. Listing past conversations stays with the Agent
    conversations spec. If wrong: an exited agent can only be removed and
    started fresh.

    > Decision: accept recommendation
    > Question: wouldn't scry just always resume the last session so you see all the workspaces and their projects that you had before

## Empty states

Checked: `docs/tui-design.md` Empty states; `scripts/tui-sandbox.sh`.

12. Does the first empty state offer to start a local daemon?

    **Recommendation:** decide it in 022 (startup). Here, with no profiles,
    the empty state offers Add workspace…, and Connect to this machine only
    when a local daemon already answers. If wrong: 018 also starts
    `scryned` locally, ahead of the startup spec.

    > Decision: accept recommendation

## From the v3.1 mockup

Checked: the [mockup](../prototypes/scry-design-v3/README.md), whose rows
the spec's Values table now carries, and its [review
notes](../prototypes/scry-design-v3/docs/scry-tui-design-review.md) §3 and
§12; TUI design's decision on workspace and project expansion (one expanded
project in Focus mode). The mockup only draws a project with two folders, so
it does not settle question 4.

13. Is the navigator one accordion, or split in two?

    **Recommendation:** one accordion (the mockup's option A): workspace
    bands, project rows, and the active project's groups and Files inline.
    Focus mode already keeps only one project expanded, so the list grows
    only with that project's Files. If hand testing finds it too long, the
    split navigator (option B: a project list above, the active project's
    groups and Files in a panel below) is a layout change, not a rewrite. If
    wrong: 018 builds two navigator panels, and Files gets fewer rows.

    > Decision: accept recommendation

14. How are group labels written, and what does their `+` do?

    **Recommendation:** capitals without counts (`AGENTS`), as drawn, so a
    label never reads as a row; counts already show on the collapsed
    project's badges. `+` runs New agent, New shell, or New file in the
    project's first folder; `+ Add folder…` stays the last row of Files. If
    wrong: title case with a count (`Agents 2`), or `+` on Files opens a
    menu of New file, New folder and Add folder….

    > Decision: accept recommendation

15. Does each project folder show its own branch?

    **Recommendation:** yes, as drawn (`main ↑1` on the folder's row), since
    a project's folders can be different repositories; the project row
    shows badges only. A project with one folder shows that folder's branch
    on the project row, where its folder row would have been. If wrong: the
    project row shows its first repository's branch and the others show
    none.

    > Decision: accept recommendation
