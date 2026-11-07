# Questions for Spec 006-attention, first pass

## Repo Context Checked

- `docs/design.md` section 13, question 11: accepted by the owner. If accepted, spec 006 gains `until` in R2.4, `monitor`'s end-of-command status in R2.1, and its unread in R4.1. The spec does not have them yet (Q1).
- `app/src/sessions/terminal.rs`: no OSC scanner yet. The line watcher runs only when a profile has watch rules (`:851`). BEL, pattern matches and exits feed `app/src/attention.rs`, which is keyed by panel, not session.
- `app/src/config.rs:154`, `:220`: `monitor` is parsed and unused. `WatchRule` has `pattern` and an unchecked `state` string.
- `app/src/workspace/mod.rs:1717`: the agent test today is "started from an agent profile and alive". It is used by the quit prompt and by the Projects panel's agents-first session order (`panels/projects/mod.rs:1120`).
- `specs/003-projects-spec.md`: Close folder no longer exists (R1.8). New session's directory has its own rule (R4.2). Projects panel rows show each project's sessions.
- `app/src/panels/inbox.rs`: a placeholder.
- `/etc/profile.d/80-systemd-osc-context.sh`: Ubuntu's login bash sends OSC 3008 `start`/`end` with `cwd`, unless `TERM` is `dumb` or `PROMPT_COMMAND` is cleared. Scryne sets `TERM=xterm-256color`, and the owner's `~/.bashrc` does not touch `PROMPT_COMMAND`. `bash --norc` sources none of this.
- `docs/design.md` section 3: Codex 0.166.0 sends `idle`, `working`, `idle` within 2 s of starting; Claude Code sends `clear` on `/exit`; pi and Antigravity are reported to send 7501 (not verified here).

## Must Answer

### Topic: what the spec still lacks

#### Q1 - Fold design question 11 (`monitor` and `until`) into this spec?
**Recommend:** Yes, as the accepted answer says:
- R2.1 gains `monitor`'s row: a command typed at the prompt that ends unfocused gives `done` for exit 0 and `error` otherwise. An end with code 130 or 143 after the owner typed counts as exit 0.
- R2.4 gains `until`: a watch rule's status also ends when its `until` pattern matches.
- R4.1 makes a monitored command's end unread.
- `monitor` is rejected on a `program` profile.

This adds about 80 words and a config change, with tests.
**If wrong:** the tunnel's Okta prompt stays needs-auth until Enter, and a long build in a plain terminal never says it finished.
> Decision: accept recommendation

#### Q2 - Do the Projects panel's session rows show the badge?
**Recommend:** Yes, from the same helper as the tab (R5.1), since spec 003 lists every session under its project. The design says a session's status drives "its Projects panel row, its tab badge and the title-bar counts" alike. The cost is small: one icon slot per row.
**If wrong:** an agent with no visible tab shows its state only in the title-bar counts.
> Decision: accept recommendation

#### Q3 - With several 7501 ids, does `working` outrank `done`?
**Recommend:** Yes: blocked, error, working, done, idle. A session whose subagent finished while its main task still works is not finished. R2's transitions then apply to the record shown, and the inferred `done` (idle after working, after typing) is the session's, not each record's.
**If wrong:** a finished subtask marks the session done and unread mid-turn, and typing turns it `idle` while it still works.
> Decision: accept recommendation

### Topic: agreeing with spec 003

#### Q4 - Which directory does New session offer once a live cwd exists?
**Recommend:** Keep spec 003 R4.2, with one change: where it offers "the focused session's start directory", it offers that session's live cwd, else its start directory. R1.7's last sentence becomes that.
**If wrong:** R1.7 and 003 R4.2 disagree on the default, and the higher number would silently win over the project rules.
> Decision: accept recommendation

#### Q5 - What replaces "Close folder's warning" in R3.1?
**Recommend:** "the Projects panel's agents-first order". Close folder no longer exists. Remove project refuses while any session runs, agent or not, so it needs no agent test. R3.1 then names the quit prompt, the Projects panel's order, and where a new agent's tab opens.
**If wrong:** the list names a feature that is gone, and a hand-typed agent sorts with the terminals.
> Decision: accept recommendation

## Useful Clarifications

### Topic: status

#### Q6 - What leaves an abnormal exit's `error`?
**Recommend:** Only restart or close. R2.1's `error` row says "as `done`", which includes typing. But an exited session takes no input, so typing has nothing to leave. R2.1's `exited` row says that R2.6's exits show as `error`, and are left by restart or close.
**If wrong:** the implementation must invent a meaning for typing into a dead session.
> Decision: accept recommendation

#### Q7 - Which states may a watch rule set?
**Recommend:** `needs-permission`, `needs-input` (the default) and `needs-auth`. Any other value is rejected at load, with its line, like other settings errors.
**If wrong:** a typo in `state` silently gives `needs-input`, or an unknown status the badges cannot draw.
> Decision: accept recommendation

#### Q8 - Does the Inbox stay a placeholder in this spec?
**Recommend:** Yes. The Inbox by project is Phase 1b's. This spec's indicators are the tab, the Projects panel rows (Q2) and the title bar.
**If wrong:** about a day more here, for rows and their order.
> Decision: accept recommendation

### Topic: testing

#### Q9 - How do the trial's fake agents get command boundaries?
**Recommend:** They print OSC 3008 `start` and `end` themselves, since `bash --norc` sources nothing that sends them. The owner checks the real login shell by hand: `claude` typed, then `/exit`, returns the session to the shell.
**If wrong:** the trial cannot check "a hand-typed agent from report to relaunch", or depends on the machine's `/etc/profile.d`.
> Decision: accept recommendation

#### Q10 - Apply these wording fixes while folding?
**Recommend:** Yes:
- R2.1: `unknown` and `idle` are left by "any 7501 report or a watch pattern", not "any report".
- R1.3: name the mapping, `kind=question` to `needs-input`.
- R2.2: lines Scryne types include a profile's `command` and resume lines.

**If wrong:** each is a small ambiguity the implementer resolves alone.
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
- Prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 006-attention-questions-01.md into 006-attention-spec.md`
