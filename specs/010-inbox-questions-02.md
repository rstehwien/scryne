# Questions for 010-inbox, second pass

The working spec is [010-inbox-spec.md](010-inbox-spec.md). The first pass is
[010-inbox-questions-01.md](010-inbox-questions-01.md). Q6 took its
recommendation and is folded into spec R4.7; this file keeps the history.
Clarification is complete.

## Context checked

- Spec R5.1 now hides an empty Inbox. R4.7 binds Ctrl+Shift+I to focus the
  Inbox and restore it from its strip, which assumed there is always an Inbox
  to show.
- `app/src/workspace/chrome.rs:147`: the status bar exists and can carry a
  short message.

## Must answer

### Q6 — What does Ctrl+Shift+I do when the Inbox is empty?

**Recommendation:** leave the layout alone and show "Nothing needs you" in the
status bar for 3 seconds. Showing an empty Inbox only to hide it again moves
the Projects panel twice for no information, and the message confirms the key
worked. The alternative is to show the Inbox with "Nothing needs you" until
focus leaves it. If this is wrong, the owner who wanted the empty panel (for
example to drag it elsewhere) has to wait for a row.

> Decision: accept recommendation
