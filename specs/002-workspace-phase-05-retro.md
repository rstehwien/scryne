# Phase 05 Retrospective - Quit and resume

## What changed
- Quitting asks when agents run, listing each by icon and label beside unsaved files, in a Kit dialog.
- On relaunch, agent sessions follow `restore`: the resume line (with the fallback in bash, zsh and fish), the "agent not running" banner with Resume or Restart, or a plain shell.
- A persisted focus counter picks the one `resume_latest` session per cwd and profile.

## Checklist updates
- completed: all five Phase 05 tasks; review findings 1–7.
- blocked: none.

## Known issues
- A banner session still counts as a running agent in the quit prompt, as R5.1 defines it; real status arrives in Phase 1a.
- The resume fallback also runs when the agent exits non-zero after real use; the exit report replaces this in Phase 1a.

## Risks discovered
- A panel's `on_focus` callback did not fire for focus given through the workspace in the headless trial; focus is counted in the workspace's render instead.
- Kit's dialog `on_close` does not run when another component closes the dialog, so state tied to it must survive a missed close.

## Recommended next step
- Commit Phase 05, then run `final-review` for spec 002.

## Approval state
- draft pending user review
