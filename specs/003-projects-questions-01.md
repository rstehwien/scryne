# Questions for Spec 003-projects

## Repo Context Checked

- `app/src/panels/explorer/model.rs`: `TreeModel` keeps one node per path (`by_path`) and stores `expanded` on the node, so one directory cannot show in two places with its own expansion yet. That is a build task, not a question.
- `app/src/panels/explorer/watch.rs`, `git.rs`: watches and `GitState` are keyed by path and by repository, but `unwatch` and `forget` have no count of places, so removing one place would drop what another still shows. Also a build task.
- `app/src/panels/explorer/mod.rs::repo_for`: a repository is found only by walking up listed nodes to one marked `is_repo` (Q3).
- `app/src/workspace/new_session.rs::default_dir`: the Explorer's selection wins over the focused session, whether or not the Explorer has focus (Q2).
- `app/src/workspace/mod.rs::on_layout_changed`: an exited session is forgotten only when its tab closes (Q1).
- `app/src/main.rs`, `folders.rs`, `picker.rs`: the command-line folder, Open folder…, Close folder and Open recent all act on the folder list that projects replace (Q4, Q5).

## Must Answer

### Topic: when a project loses a session

#### Q1 - Does a session leave its project when its process exits, or when Scryne forgets it (exited and its tab closed)?
**Recommend:** When Scryne forgets it. Until then its row stays, marked exited, and it counts for R1.2 and R2.5; Remove project closes the tabs of its exited sessions. This is the point where Scryne already forgets a session, and it matches Close project in the design.
**If wrong:** As written, a project holding only a tunnel terminal is removed the moment the tunnel exits, leaving its exit tab with no project; on relaunch that terminal restarts and R1.7 puts it in another project.
> Decision: Accept recommendation.

### Topic: which project a new session joins

#### Q2 - When the Projects panel has a selected row but a session has focus, which decides the project and directory?
**Recommend:** Focus decides. Projects panel focused, or a row's menu: that row's project and folder. A session focused: that session's project and its start directory. Otherwise the panel's selection, then the first project. Today any old selection wins, so Ctrl+Shift+N in an agent of project B lands in A whenever a row of A was clicked earlier.
**If wrong:** Keep the spec's order (selection first). One function and its test change either way.
> Decision: Accept recommendation.

### Topic: Git status inside a repository

#### Q3 - Does an item inside a repository whose root is not listed (a project holding `~/src/scryne/app`, or a single file) show Git status?
**Recommend:** Yes. When an item is added, walk up from it to the nearest valid `.git` and track that repository once, shared with every other place. Without it, R1.4 fails: a changed file shows `M` under another project's `~/src` tree and nothing under this item.
**If wrong:** Status shows only below a listed repository root, and R1.4's acceptance is limited to items that are repositories or hold them.
> Decision: Accept recommendation.

### Topic: what replaces the folder list's entry points

#### Q4 - What does `scryne FOLDER` do with projects?
**Recommend:** Select the first project holding FOLDER (as an item or inside one) and reveal it; with none, make a project named after FOLDER holding it, saved like any other. A run-only project would need a temporary state nothing else uses; Remove project undoes it.
**If wrong:** A temporary project needs a flag in the model, left out of `workspace.json` and shown differently.
> Decision: Accept recommendation.

#### Q5 - What happens to Open folder…, Close folder and Open recent in the command palette and the panel?
**Recommend:** The palette offers New project… and Add folder…, which adds to the project New session would pick (Q2). Close folder and Open recent go until Open recent for projects is built; `workspace.json` keeps the old recent list for it.
**If wrong:** Keeping Open recent now means deciding which project a reopened folder joins.
> Decision: Accept recommendation.

## Useful Clarifications

### Topic: links into the tree

#### Q6 - When a link reveals a path that shows in several places, which place?
**Recommend:** The focused session's project first, then projects in panel order; inside a project, the deepest item holding the path. A path in no project keeps today's notice.
**If wrong:** Only the order of a search changes.

#### Q7 - Where does a new project go, and can the owner reorder projects?
**Recommend:** At the end, with no reordering in this spec; "the first project" (R4.1) is the top one. Dragging projects can come with the rest of Phase 1b.
**If wrong:** New at the top changes which project is "first" for R4.1 and R1.7.

## How to Answer

Every question needs an explicit decision, placed directly under the question it answers.

To take the recommendation as written:

> Decision: accept recommendation

To override it:

> Decision: [the answer]

To defer, because it cannot be answered yet:

> Question: [what you need first]

Every question needs an answer. An unanswered question stays open and blocks the fold.

## User gate

- Answer this file directly, then run `fold-questions`.
- Prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 003-projects-questions-01.md into 003-projects-spec.md`
