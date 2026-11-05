# Questions for Spec 004-repo-status, first pass

## Repo Context Checked

- `app/src/panels/projects/git.rs::read_status`: status is `--porcelain=v1`, which carries no branch or ahead count, and one `Status` per file, which cannot tell staged from unstaged. The row needs porcelain v2 with `--branch`.
- `git.rs::parse_status`: a repository root already gets the strongest status of its files, so its dot exists once the repository is tracked. A plain folder above a repository gets none.
- `app/src/panels/projects/mod.rs::sync`: the Git directories of tracked repositories are watched today; R2.5 keeps that for listed repositories only, so R2.2 needs a poll for the rest.
- `app/src/config.rs`: `Settings` rejects unknown keys and reloads only on Reload settings, so `discovery` is a new key and takes effect then.
- `app/src/fixture.rs`: `repo-001` is the only Git repository, with no remote, branch `main`, two unstaged modifications and one untracked file.
- `docs/design.md` section 4: the search, refresh, counts and row rules this spec draws on, including the 10 s status timeout.

## Must Answer

### Topic: the search

#### Q1 - When a project's folder is itself a repository, does the search walk inside it?
**Recommend:** No. The repository itself is tracked, and a repository nested inside it is tracked once its directory is listed (R1.1). A big monorepo as a project's folder would otherwise be walked to the budget every 60 s.
**If wrong:** Nested clones in a project that is one repository show only once you expand down to them.
> Decision: accept recommendation

#### Q2 - Which directory does the budget notice (R1.4) name?
**Recommend:** The project folder's direct child whose subtree took the most directories. It is the one an `exclude` entry would name.
**If wrong:** A deeper heavy directory needs you to look for it yourself.
> Decision: accept recommendation

### Topic: the dot

#### Q3 - What dot does a repository with no changed files, only commits ahead or an operation, show?
**Recommend:** An `info` dot when it is only ahead, a `danger` dot for an operation in progress. Then every row that shows something has a dot, and R3.6's folder dot covers every such repository.
**If wrong:** A collapsed folder over a repository that is only ahead shows nothing.
> Decision: accept recommendation

#### Q4 - Does a plain folder show a dot for the repositories below it, and when?
**Recommend:** Yes, only while collapsed, dot only (R3.6). Expanded, the rows below show their own. It stays quiet: no counts, nothing for clean repositories.
**If wrong:** Without it, a dirty repository under collapsed folders has no visible row.
> Decision: accept recommendation

### Topic: slow repositories

#### Q5 - Is a status still running after 10 s stopped, or left to finish?
**Recommend:** Left to finish, with `slow` on the row from 10 s until a status completes under 10 s. Stopping it means a cold repository at work may never show counts.
**If wrong:** Following the design's timeout keeps a stuck Git from holding a pool slot, at the cost of rows that stay empty.
> Decision: accept recommendation

## Useful Clarifications

### Topic: the row

#### Q6 - Do expanded repository rows show the branch and counts too?
**Recommend:** Yes. A row's look does not change when you expand it, and the counts are not repeated anywhere else.
**If wrong:** Expanded rows show only the dot, as they do now.
> Decision: accept recommendation

#### Q7 - Do the counts get hover text in words (R3.4)?
**Recommend:** Yes, as "1 staged, 3 unstaged, 1 untracked, 2 ahead of origin/main". `+ ~ ?` are easy to misread.
**If wrong:** No tooltip, and the upstream's name shows nowhere.
> Decision: accept recommendation

### Topic: settings

#### Q8 - Does the `discovery` setting come with this spec?
**Recommend:** Yes, `max_depth`, `exclude` and `dir_budget`. The budget notice is useless without a way to exclude what it names, and the work Mac's cold disk is unmeasured.
**If wrong:** A heavy folder at work keeps hitting the budget until Phase 2.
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
- Prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 004-repo-status-questions-01.md into 004-repo-status-spec.md`
