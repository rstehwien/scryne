# Scryne to-do

Written 2026-11-01, at the end of a design session. For a new session, start
with [docs/handoff.md](docs/handoff.md); this list is what to pick up.

## State when this was written

- Phase 0 is built (specs 001 and 002) on branch `phase-0`. That branch,
  with the design sessions of 2026-10-31 and 2026-11-01 and the ADE analysis
  (`docs/comparison.md`), was merged into `main` and pushed on 2026-11-01.
  Pushing was allowed that once; the standing rule is still that the owner
  pushes.

## Decide

- [ ] **Question 11: keeping a tunnel quiet in the Inbox** (design section 13).
  The recommendation covers `monitor`, exits, and a watch rule `until` for the
  Okta prompt. Answer it before reviewing spec 004, since accepting it adds
  `until` to spec 004 R2.4. Have the tunnel script's real lines ready: what it
  prints before opening the browser for Okta, and once signed in.
- [ ] **Question 12: can a project be empty?** (section 13). The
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
- [ ] **Worktrees by default?** The owner now sees worktrees as the minimum
  for agents editing code (2026-11-01, folded into the comparison's
  "Isolation in levels" and the requirements' "Host and sandbox
  coexistence"). The design has a worktree as an option at agent start
  (Phase 1d). Decide whether agent profiles default to one, and how the
  optional human gate on merging back works, then update design section 3
  and Phase 1d.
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

## Build, in order (design section 10)

- [ ] **Spec 003, diff in context** (Phase 0b, about half a day, lightweight).
  Not written yet. Prompt: `Use the human-gated-spec-driven-ai-development
  skill in lightweight mode to write spec 003 for diff in context (design
  section 4, Phase 0b)`.
- [ ] **Spec 004, attention** (Phase 1a, about 2 days). Written, not yet
  reviewed; answer question 11 first. Prompt: `Use the
  human-gated-spec-driven-ai-development skill to review-spec
  004-attention-spec.md`.
- [ ] Then Phase 1b (projects, the Projects panel, the Inbox and tabs; 6–7
  days, two specs), 1c, 1d, 2, 2b and 1e.

## Not to forget

- The Mac: the first macOS build and the Mac checklist (section 10).
- The resize redraw both trials saw is bash behaviour, not the terminal's.
- The VS Code hang on pasting a short clone path is still unexplained; do not
  treat it as a large-paste problem.
