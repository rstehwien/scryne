# 019-arrangement questions 02

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

The question asked in question 3's decision of [questions
01](019-arrangement-questions-01.md) comes back here as 1.

## Descriptions in menus and the palette

Checked: `tui/menus.rs` (`render` and `ContextMenu::render`); `tui/palette.rs`
(`Picker::render`); `tui/actions.rs` (`open_palette`, `check`);
`tui/commands.rs` (`Meta::about`, `Needs::Later`); `tui/screen.rs`
(`help_lines`, the status line `BUTTONS`); [017](017-visual-design-spec.md)
Chrome 7; [023](023-previews-spec.md) Fallbacks 2.

What eats the space today:

- A command that cannot run draws its reason after its label, in the Ctrl+K
  categories, in context menus and in the palette. Reasons are often a
  sentence: "a folder opens in Projects: Enter or → shows what is in it",
  "… is not on this machine; opening on its host needs the daemon's host
  open request, which the next protocol adds", and the `Needs::Later`
  reasons such as "scratches are not in this prototype; Ctrl+K ? s walks
  through them as a scripted scenario". A menu is as wide as its widest
  line, so one long reason widens the whole menu.
- Each Ctrl+K menu ends with a line of key hints ("↑↓ choose · Enter open ·
  / search · Esc cancel"); while Ctrl+K is pending there is a second one
  about Ctrl+K Ctrl+K. The palette has the same kind of line at its foot.
- Palette rows show the label, the category in dim text and the keys at
  the right.
- Each command's one-line description (`about`, such as "Leave the TUI;
  agents and shells keep running") shows only in Keyboard shortcuts, never
  in a menu or the palette.

017 Chrome 7 already says every control and row names its action in the
status line when hovered, and 023 puts an unavailable preview's full reason
there. Nothing yet says the same for menu rows.

1. Does the status line carry the description and the disabled reason of
   the menu or palette row under the pointer or selected?

   **Recommendation:** yes. Rows in the Ctrl+K menus, context menus and the
   palette show the label and its key only; a disabled row is dimmed. The
   hovered row, or with no pointer over the list the selected row, shows
   in the status line: its description, or for a disabled row its reason.
   Clicking a disabled row leaves the menu open and keeps the reason
   there. The key-hint lines at the foot of the menus and the palette move
   to the status line while one is open. Menus become as wide as their
   longest label. If wrong: a reason is read in the status line, where a
   narrow terminal cuts it with `…`; the alternative is a second dim line
   under the selected row only, which keeps the menus short but makes the
   list jump as the selection moves.

   > Decision: accept recommendation
