# Questions for 010-inbox

The working spec is [010-inbox-spec.md](010-inbox-spec.md). All five answers
are folded into it; this file keeps the clarification history. Q1 to Q4 took
their recommendations. Q4's follow-up question and Q5's answer chose hiding an
empty Inbox, which replaced the "Nothing needs you" message (spec R5.1). One
question that choice raised is in [010-inbox-questions-02.md](010-inbox-questions-02.md).

## Context checked

- `docs/design.md` section 2 (The Inbox panel) and section 6: rows, groups,
  ordering, Dismiss, Clear status, sizing to rows and the minimized strip are
  already the owner's decisions. The spec takes them as written.
- `app/src/panels/inbox.rs`: an 80-line placeholder. `sessions/status.rs` has
  status, unread and time in state, but keeps no 7501 `msg` and has no
  `manual` source.
- `app/src/panels/projects/mod.rs:2006`: a project header shows its name and
  the focus-mode icon only. `panels/projects/git.rs:61,155`: Git dots are
  ranked weakest to strongest, and a collapsed directory already shows its
  strongest child. Git's colors reuse amber (modified) and red (deleted,
  conflict), the same colors as session attention.

## Must answer

### Q1 — How do Git dots rank against session badges on a project header?

R6.2 puts amber needs-* first, then unread errors, then Git conflicts and
in-progress operations, then unread done, and ordinary Git changes below every
unread badge.

**Recommendation:** accept R6.2's order. A blocked agent is the only thing
that stops work, so it always wins. A conflict or a half-finished rebase
outranks a finished agent, because it breaks the next command. An ordinary
modified file is the normal state of active work, so it must not hide a
finished agent. Keeping the glyph versus dot shapes stops a modified file's
amber dot from reading as "needs you". If this is wrong, a header shows the
less useful signal, and the fix is a table edit.

> Decision: accept recommendation

### Q2 — Should the project indicator show when the project is expanded?

R6.1 shows it always. The alternative shows it only when collapsed, as a
collapsed directory's dot does today.

**Recommendation:** always. The header is the summary focus mode jumps
between, and an expanded project with 20 rows can hide its one blocked agent
below the fold. If this is wrong, the header carries a redundant glyph while
expanded.

> Decision: accept recommendation

### Q3 — Does a bell or other unread with no status give an Inbox row?

A BEL in a plain shell makes it unread (blue dot) without a status. R1 gives
it no row; it shows on the tab, in the Projects panel and in the project
indicator (rank 5).

**Recommendation:** no row. The Inbox is for things that need the owner, and
spec 006's `monitor` and watch rules already turn the events that matter
(a tunnel exiting, a password prompt) into statuses that do get rows. If this
is wrong, a bell in an unwatched shell is visible only in the Projects panel.

> Decision: accept recommendation

## Useful clarifications

### Q4 — Keep sizing to rows and the minimized strip in this cycle?

R5 is about a fifth of the spec's work. The Inbox works without it at a fixed,
draggable height.

**Recommendation:** keep it. Without it, an empty Inbox wastes the top of the
left dock, and the owner already decided the strip so the Inbox can't vanish
while minimized. If this is wrong, the cycle runs a phase longer than needed.

> Decision: accept recommendation.
> Question: can an empty inbox just be hidden?  If it can, that would be my preference.  If I had decided differently before, I've decided I was wrong.

Answer: yes. A panel can report itself hidden through GPUI Kit's
`Panel::visible`, the same mechanism design section 6 uses for the minimized
Inbox, so its slot collapses and the Projects panel takes the space. Folded as
spec R5.1, with the pointer rule extended to appearing and hiding (R5.2).

### Q5 — What does the empty Inbox offer?

R2.7 shows "Nothing needs you" and a New session button. Design section 2 also
proposed listing agent profiles as one-click rows.

**Recommendation:** the message and the button. The picker is one keystroke
away, and profile rows add a second kind of row before the first has been
used. If this is wrong, starting a session from the Inbox takes one more
click.

> Decision: accept recommendation or just hide an empty inbox
