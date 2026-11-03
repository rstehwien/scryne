# Questions for Spec 003-projects, second pass

Questions 6 and 7 of the first pass had no decision, so they carry over unchanged. Questions 1–5 are folded into the spec.

## Repo Context Checked

- `app/src/panels/explorer/mod.rs::reveal`: a link reveals a path in the one folder holding it, or says it is outside the workspace folders (Q6).
- `app/src/workspace/folders.rs::add_paths`: a new folder joins the end of the list, and nothing reorders folders (Q7).

## Useful Clarifications

### Topic: links into the tree

#### Q6 - When a link reveals a path that shows in several places, which place?
**Recommend:** The focused session's project first, then projects in panel order; inside a project, the deepest item holding the path. A path in no project keeps today's notice.
**If wrong:** Only the order of a search changes.
> Decision: accept recommendation

### Topic: project order

#### Q7 - Where does a new project go, and can the owner reorder projects?
**Recommend:** At the end, with no reordering in this spec; "the first project" (R4.1, R1.8) is the top one. Dragging projects can come with the rest of Phase 1b.
**If wrong:** New at the top changes which project is "first" for R4.1 and R1.8.
> Decision: accept recommendation.  We can drag later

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
- Prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 003-projects-questions-02.md into 003-projects-spec.md`
