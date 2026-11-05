# Questions for Spec 007-changes, first pass

## Repo Context Checked

- `app/src/panels/projects/mod.rs::sync` and `model.rs::repo_dirs`: the panel tracks only repositories whose own directory is expanded, plus the repository holding a place's root. A collapsed `repo-001` under the fixture root has no status today.
- `app/src/panels/projects/git.rs:247`: status parsing drops a rename's source path, which R3.3 needs.
- `app/src/panels/file.rs:455`: a panel in Diff with no diff falls back to Source or Preview; a deleted file's panel has neither.
- gpui-kit 0.8.1 `input` and `diff`, and the app's key bindings: nothing binds Alt+↑ or Alt+↓, so R4.1's keys are free.
- `app/src/fixture.rs`: `repo-001` is the fixture's only Git repository, with README.md and App.java modified and NOTES.md untracked.
- `docs/design.md` section 4, Discovery and Refresh: walk to depth 6, skip dot-directories and a list of heavy names, stop at a valid `.git`, budget 20,000 directories or 2 s; edits outside Scryne show within the 60 s sweep, commits and checkouts within the 5 s fingerprint poll; no inotify beyond the folder trees.
- `docs/design.md` section 4, Decided: unpushed commits count as something to review.

## Must Answer

### Topic: finding repositories

#### Q1 - Which spec builds repository discovery, 004 or 007?
**Recommend:** Spec 004. It comes first, it needs the same thing (status for a repository whose row is collapsed), and 007 then counts every repository the panel tracks for a project's folders.
**If wrong:** Spec 007 builds discovery, grows by about half a day, and 004 shrinks to drawing dots and counts.
> Decision: accept recommendation

#### Q2 - Which discovery rules: the spec's 3 levels, or the design's?
**Recommend:** The design's: depth 6, skip dot-directories and its heavy-name list, stop at a valid `.git`, the 20,000-directory or 2 s budget. Phase 2's `Repos` then reuses the walk unchanged.
**If wrong:** With 3 levels, a clone at `~/src/team-a/group/svc` never shows.
> Decision: accept recommendation

#### Q3 - How soon must an edit in a repository the panel has not listed show?
**Recommend:** Within 5 s while Changed only is shown and the window is focused, by re-reading every tracked repository's status every 5 s (about 50 ms warm for 200 repositories). Otherwise the design's 60 s sweep. Commits and checkouts show within 5 s either way, as the design's fingerprint poll does.
**If wrong:** At 60 s, an agent's edit in a collapsed sibling repository takes up to a minute to appear.
> Decision: accept recommendation

### Topic: what counts

#### Q4 - Do files changed only in unpushed commits appear?
**Recommend:** Not in this spec. They need a base (`@{u}` or `HEAD --not --remotes`) and a Range diff, which Phase 2's Commits to review brings, about half a day more.
**If wrong:** Until Phase 2, an agent's committed branch shows nothing here, and at home that is the usual case.
> Decision: accept recommendation

### Topic: opening and stepping

#### Q5 - In the normal tree, does activating a changed file open it in Diff?
**Recommend:** No. Only the changed-only view opens in Diff. The normal tree keeps opening in Source or Preview, because there you are reading code. From the changed-only view, an open panel switches to Diff.
**If wrong:** Reading a modified file from the normal tree takes one more click to reach Source.
> Decision: accept recommendation

#### Q6 - Do Next and Previous file walk one repository or the whole project?
**Recommend:** The whole project, in the changed-only view's order. Agents often edit sibling repositories, and one walk covers a turn's work. A file in several projects uses the first one in panel order.
**If wrong:** At a repository's last file you go back to the panel to pick the next repository.
> Decision: accept recommendation

## Useful Clarifications

### Topic: the view

#### Q7 - Does the changed-only view keep a directory you collapse?
**Recommend:** Until the toggle goes off. Turning it on again shows everything expanded, and the layout does not save it.
**If wrong:** Saving it means a new collapsed list in the layout.
> Decision: accept recommendation

#### Q8 - Does the changed-only view still show sessions?
**Recommend:** Yes, as R2.2 says, so the agent whose changes you are reviewing stays one click away.
**If wrong:** Sessions hidden makes the view a pure file list.
> Decision: accept recommendation

#### Q9 - Should the panels Next and Previous open close behind them (R4.4)?
**Recommend:** Yes, until preview tabs (Phase 1b) replace the rule. Walking 20 files otherwise leaves 20 tabs.
**If wrong:** Tabs pile up, and you close them by hand.
> Decision: accept recommendation

#### Q10 - Should the trial's fixture gain repositories for acceptance?
**Recommend:** Yes, a clean repository and a dirty one under a collapsed directory two levels down. With `repo-001` the only repository, "no clean repository" proves nothing and depth past 1 goes untested.
**If wrong:** Discovery past depth 1 is checked only by hand.
> Decision: accept recommendation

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
- Prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 007-changes-questions-01.md into 007-changes-spec.md`
