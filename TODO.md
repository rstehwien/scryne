# Scryne to-do

Written 2026-11-01, at the end of a design session. For a new session, start
with [docs/handoff.md](docs/handoff.md); this list is what to pick up.

## State when this was written

- Phase 0 is built (specs 001 and 002) on branch `phase-0`. That branch,
  with the design sessions of 2026-10-31 and 2026-11-01 and the ADE analysis
  (`docs/comparison.md`), was merged into `main` and pushed on 2026-11-01.
  Pushing was allowed that once; the standing rule is still that the owner
  pushes.
- The owner's first Mac pull passed on 2026-11-02 (66b525b, merged into
  `phase-0`): the window, `devbox claude` and `devbox copilot` profiles,
  rename, Cmd+K and quit-and-restore work. Next is the work-ready path below.

## Decide

- [x] **Question 11: keeping a tunnel quiet in the Inbox** (design section 13).
  The recommendation covers `monitor`, exits, and a watch rule `until` for the
  Okta prompt. Answer it before reviewing spec 006, since accepting it adds
  `until` to spec 006 R2.4. Have the tunnel script's real lines ready: what it
  prints before opening the browser for Okta, and once signed in.
- [x] **Question 12: can a project be empty?** (section 13). The
  recommendation is no: a project always holds a folder or a session. While
  answering, settle the [requirements](docs/requirements.md) line "Allow
  ungrouped sessions and later association with a project": under the
  recommendation every session belongs to a project.
- [ ] **The context rail** on the right (section 6, the right-dock bullet,
  marked [proposal]; Phase 2b, about one more day): the focused session's
  cwd, branch, worktree and repository changes. Accept, change or drop it.
- [ ] **ADE ideas** in [docs/comparison.md](docs/comparison.md), "Ideas to
  take to the plan": choose which go into the design and which phase. None is
  decided yet. The planned new session is for this and the comparison.
- [ ] **Question 16: worktrees by default** (design section 13). The owner's
  direction (2026-11-01): AI work branches by default and likely gets a
  worktree, research needs none, folders outside Git and two agents in one
  place get warnings. The recommendation: agent profiles default to a new
  worktree, `"worktree": false` for research profiles, **git init** offered
  outside Git. Worktrees across a project's repositories wait for the Kepler
  research below.
- [ ] **Question 17: workspace folders after projects, and one Scryne**
  (design section 13). Folders belong only to projects from Phase 1b; state
  stays in the XDG and Application Support directories; a second launch hands
  its folders to the running Scryne and exits (Phase 1c).
- [ ] **Proposals waiting on the owner** (end of design section 13): P1–P14
  in one list by phase. Mark only the ones to change, if the recommendation
  that unmarked ones are accepted at their spec's review stands.
- [ ] **Fold questions 11 and 12** into the design: 11 during spec 006's
  review (its "If accepted" list), 12 with the Phase 1b spec. The owner's
  answer to 12 adds that a project's folder may be just a file.
- [ ] **Levels of agent autonomy** (owner, 2026-11-01; design section 12,
  tenth round; [requirements](docs/requirements.md)). Separate from isolation
  levels: what an agent may do on its own (commit, merge, push) and where a
  human gate sits. Home: agents implement whole specs and commit on a branch,
  maybe push later. Work: agents could commit too, with the human guarding a
  squashed merge, the push, and the hand-made PR to the default branch.
  Decide how a profile or project states its level, and what Scryne shows or
  guards at each gate. Decide it together with worktrees by default (above).
- [ ] **The embedded browser**, later ([decisions](docs/decisions.md),
  "Embedded browser: later"): `wry`, `cef-rs`, or driving the owner's browser
  through the Chrome DevTools Protocol.

## Research

- [ ] **Agentic software factories and agentic development security.** A
  Google search went off the rails; start fresh. What the terms mean and who
  uses them, how the security side works (sandboxing agent actions, policy
  that intercepts tool calls, reviewing code agents write), and what bears on
  Scryne's levels of isolation. Write the result under
  `prototypes/` or as a new section of `docs/comparison.md`, as the docs rule
  allows. Prompt: `Use the deep-research skill to research agentic software
  factories and agentic development security, and how they relate to Scryne
  (docs/comparison.md, docs/requirements.md "Host and sandbox coexistence")`.
- [ ] **Kepler and tasks across repositories.** GitKraken's
  [Kepler](https://gitkraken.com/blog/introducing-kepler-the-delivery-engine-for-agent-driven-development)
  treats a task, not a repository, as the unit: one task holds branches in
  several repositories (say a DTO library, a server and a client). Scryne's
  projects already span repositories, but a Phase 1d worktree is one
  repository per agent. One question to answer: should **In a new worktree**
  be able to make worktrees in several of a project's repositories on one
  branch name, and where does the agent's cwd sit then? Kepler is closed
  source and free to try; read its pages and watch a video or two, about an
  hour, before Phase 1d, not before. The owner's idea (2026-11-01): New
  project… could make a worktree in each Git repository it picks, so the
  project is the task. Question 16 has the open part. Search notes in
  `tmp/spec-driven-ADE.md` (untracked).
- [ ] **SSH projects.** How a project on a remote machine could show its
  files, agents, diffs and Git status as if local: a small Scryne agent on
  the remote over SSH (the way Zed's remote development and VS Code
  Remote-SSH work), or a mounted file system and remote shells. Orca's SSH
  targets and Arbor's remote daemon are references
  ([comparison](docs/comparison.md)). Not planned; research only.

## Experiment

- [ ] **Sub-agents and background tasks.** How does Claude Code behave while a
  sub-agent or background task runs? Claude Desktop sometimes shows it under
  the main agent and sometimes shows nothing while the prompt is back. Check
  what OSC 7501 reports then (`working`, `idle` or `done`) in a Scryne
  terminal, and whether a Done row would appear too early. The design's hook
  table keeps a session `working` while `background_tasks` is non-empty, but
  only from Phase 3; the 7501 path has no such signal.
- [ ] Phase 0's probe facts (section 13): each agent's `--help` on the Mac,
  whether `agy` accepts a conversation id at launch, and whether OSC 7501
  passes through devbox.

## Build, in order (design section 10, The work-ready path)

The goal is to move to Scryne at work after about 3–4 days. Each spec is
written when its turn comes, against the code as it stands.

- [ ] **Spec 003, projects lite** (part of Phase 1b, about 2.5 days). Spec
  written (`specs/003-projects-spec.md`), waiting for the owner's review.
  Prompt: `Use the human-gated-spec-driven-ai-development skill to
  review-spec 003-projects-spec.md`.
- [ ] **Spec 004, status on collapsed repository rows** (P12's dot and counts,
  part of Phase 2, about 1 day). Not written yet.
- [ ] **Spec 005, diff in context** (Phase 0b, about half a day, lightweight).
  Spec and plan written (`specs/005-diff-spec.md`, `specs/005-diff-plan.md`),
  waiting for the owner's review. Prompt: `Use the
  human-gated-spec-driven-ai-development skill to implement-next-phase for
  005-diff-plan.md`.
- [ ] **Spec 006, attention** (Phase 1a, about 2 days). Written, not yet
  reviewed; question 11 is answered (accepted), so the review folds it in.
  Prompt: `Use the human-gated-spec-driven-ai-development skill to
  review-spec 006-attention-spec.md`.
- [ ] Then use Scryne at work and let daily pain pick the order. The default
  is the rest of Phase 1b (6–7 days less projects lite), 1c, 1d, 2, 2b and 1e.

## Mac follow-ups (first Mac pull, 2026-11-02)

- [ ] **devbox opens Claude in its own directory.** A new `devbox claude`
  session is given a host directory, but Claude starts in devbox's default
  directory, so the owner types `/cd` every time. The host directory never
  reaches the container. Find out what devbox accepts (a flag, an
  environment variable, a working-directory mapping) and pass the session's
  directory through the profile. Hits every work session; worth doing early.
- [ ] **A file can still open beside the Explorer.** `center_target_group`
  now picks only center groups holding a terminal or file, but with none,
  `place()` falls back to the region's first group, which may be the
  Explorer's. Make a new center group instead.
- [ ] **Cmd+B with the Explorer moved right:** confirm whether it was in the
  right dock or a split of the center area.
- [ ] **Shift+drag to copy past Claude's mouse capture:** the owner has not
  confirmed it works on the Mac; it is a bug if it does not.
- [ ] **Terminal tooltip shows the launch directory**, not the current one.
  Following the shell's cwd comes with spec 006 (OSC 7 and 3008); a devbox
  session still cannot report its cwd from inside the container.
- A `block v0.1.6` future-incompatibility warning comes from a dependency;
  nothing to do now.

## Not to forget

- The resize redraw both trials saw is bash behaviour, not the terminal's.
- [RepoSwarm](https://github.com/reposwarm) (open source) crawls many
  repositories into one set of Markdown architecture notes agents can read.
  Not for Scryne: a separate line of inquiry for understanding the work
  architecture without cloning every repository; needs a security review of
  what it exposes first.
- The VS Code hang on pasting a short clone path is still unexplained; do not
  treat it as a large-paste problem.
