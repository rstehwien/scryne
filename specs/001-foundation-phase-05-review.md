# Phase 05 Review - Probe

## Scope compliance
- Stays inside the phase: `app/scripts/ptyprobe.py` (new), the default scrub list (`config::DEFAULT_SCRUB` and its tests), spec R4.3, design section 3's coverage and scrub text, the plan's Phase 05, the README's scripts row and `app/.gitignore`.
- One task was added to the phase: design section 3 asks Phase 0 to check which inherited Claude Code variables affect a child Claude and to extend the list. It changes spec R4.3, now cited in the phase goal.
- New dependencies: none. The probe uses only the Python standard library.
- Reviewed by three independent lenses (the probe, the scrub list, the documents). Each finding was checked by a refuting reviewer: 9 of 15 survived.

## Validation evidence
- `cargo build` clean; `cargo test --lib` 96 passed, 0 failed (it includes 8 tests of the next phase's folder model, which is not yet wired in). `ruff check scripts/ptyprobe.py` passes. The trial runs are in the Phase 05 Notes of `specs/001-foundation-plan.md`.
- Probe runs of Claude Code 2.1.314 and Codex 0.166.0, recorded in the Notes. After the scanner rewrite, a child Claude started with the 30-name scrub list reached `idle` with no warning.
- The review's reproductions (a query split across reads, a title split across reads, a charset escape, a UTF-8 character split across reads) all behave after the fix.

## Acceptance criteria review
- "Notes list the observed states": met for Claude (`idle`, `working`, `blocked` with `kind=permission`, `idle` after a denial, `done`, `clear`). Codex's `blocked` was not observed, and the Notes say why.

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Fixed: the host's login names (`CLAUDE_CODE_ACCOUNT_UUID`, `_ORGANIZATION_UUID`, `_USER_EMAIL`, `_OAUTH_SCOPES`) are in `DEFAULT_SCRUB`.
- [x] 2. Fixed: spec R4.3 is 44 words and names `config::DEFAULT_SCRUB` as the list.
- [x] 3. Fixed: the Notes say how many names were exported, how many are scrubbed, and which stay and why.
- [x] 4. Fixed: `__pycache__/` is deleted and ignored.
- [x] 5. Fixed: a query split across reads is answered. The probe has one tokenizer, which keeps an unfinished sequence for the next read.
- [x] 6. Fixed: the text that steps match no longer picks up the rest of a split escape or title.

## Optional improvements
- [x] 7. Fixed: the host's SDK switches (`CLAUDE_CODE_EAGER_FLUSH` and five more, plus `CLAUDE_PREVIEW_CLASSIFIER_FLOOR`) are in the list. The doc comment now says what stays: `CLAUDE_EFFORT`, `ANTHROPIC_*` and `MCP_*`.
- [x] 8. Fixed: the plan's stale Gaps line is gone, and design section 10's Phase 0 table now names `app/scripts/ptyprobe.py`.
- [x] 9. Fixed: charset selects and DECSC/DECRC (`ESC ( B`, `ESC 7`) are stripped from step text.
- [x] 10. Fixed, though the refuting reviewer judged it not worth a change: design's settings example has no ellipsis inside the JSON array.
- [x] 11. Fixed, though refuted as out of scope: the README's scripts row names `ptyprobe.py`.
- [x] 12. Fixed, though refuted: the Notes record XTVERSION, and `blocked` timing is given from the prompt.
- [-] 13. Will not fix (refuted): a step can't match text from the same read as the previous step's match. That is the intended rule for TUIs that repaint.
- [-] 14. Will not fix (refuted): back-to-back quiet steps do not each wait. None of the recorded runs uses them.
- [-] 15. Will not fix (refuted): a malformed `--size` ends in a traceback.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 05 Notes and the Phase 05 commit. On the work Mac, `ptyprobe.py` under `devbox claude` stays an owner check.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-spec for 002-workspace-plan.md`
