# Handoff: first mac-check run (2026-11-02)

Branch `fix-mac-alt-shift-test` (off `main`), all changes **uncommitted**. The
owner will rebuild on the Mac, test, then commit. The branch name undersells
the contents; the owner may rename it.

`cargo` is not installed in the devbox, so nothing below was compiled here.
Only the keys.rs test change was verified, on the owner's Mac
(`cargo test --lib panels::terminal::keys`: 5 passed). The other three code
changes are untested until the owner's rebuild.

## Changes

1. **Test fix**: `app/src/panels/terminal/keys.rs`,
   `alt_shift_uses_the_shifted_character`.
   The only failure in mac-check's 118 unit tests. On macOS,
   `composes_text` treats `alt-shift-1->!` as Option composing a character
   (key `1` ≠ key_char `!`), so `to_esc` returns `None` and `!` is typed.
   That is correct. Code cannot tell Shift's `!` from an Option-layout
   character (German Option+Shift+7 is `\`), and Option types symbols until
   an "Option as Meta" setting exists. The assertion now expects `None` on
   macOS and `ESC !` elsewhere. Behavior is unchanged. The test only ran on
   Linux before.

2. **First character missing from a copy**:
   `app/src/panels/terminal/element.rs`, `GridLayout::cell_at`.
   A click in the padding left of column 0 (x < 0) gave `Side::Right` on
   column 0, so a drag from the left margin dropped the line's first
   character. x < 0 now gives `Side::Left`.

3. **File opened next to the Explorer**:
   `app/src/workspace/mod.rs`, `center_target_group`.
   The owner dragged the Explorer "to the right" and a double-clicked file
   opened beside it. Most likely the Explorer was dropped into a right-hand
   split of the *center* area, not the right dock (not confirmed with the
   owner). The active panel was the Explorer, so the file joined its group.
   Only center Terminal or File panels are targets now; otherwise the
   first center group holding one is used.
   **Remaining gap:** if no terminal or file is in the center, `place()` still
   falls back to the region's first group, which could be the Explorer's.

4. **Full path as a file tab tooltip** (owner request):
   `app/src/panels/file.rs`, `Panel::title` for `FilePanel`.
   The tab element gets an id and a `Tooltip` with `self.path`. It works the
   same way as the terminal tab. The spec is updated:
   `specs/002-workspace-spec.md` R1 item 7.

## Owner's mac-check results so far

Working: the unit tests pass after fix 1; the window opens; `devbox claude`
runs in a terminal; the status bar shows agent activity; Cmd+K works with a
file focused; the Explorer can be dragged; the Claude tab shows the sparkle;
double-click and F2 rename a tab. The owner added `devbox claude` and
`devbox copilot` profiles and both launch.

Answered, no code change:
- **New terminal:** Cmd+Shift+T (shell, Utilities) or Cmd+Shift+N (profiles).
- **Can't copy while editing a Claude prompt:** Claude grabs the mouse.
  Shift+drag forces local selection (`mouse_mode` in
  `panels/terminal/mod.rs`). This is a bug if Shift+drag also fails; the
  owner has not confirmed.
- **Terminal tooltip shows the launch directory, not a later cwd:** this
  matches the spec. Following the cwd (e.g. OSC 7) would be a new feature.
  It can't see inside `devbox` anyway.

After the rebuild the owner reports that restoration (quit and relaunch)
works, and that the Mac is good enough to continue with the MVP. The owner
did not report on fixes 2–4 one by one.

Known devbox quirk, deferred: a new `devbox claude` session asks for a host
directory, but Claude opens in the devbox's default directory, so the owner
has to `/cd`. The host directory is not passed into the container. This
waits for better Docker/devbox integration.

## Next

The owner's goal is working project management, plus a few other items, so
that Scryne can be used as their ADE. An MVP for that is being defined in
the main session (on another machine), which wanted the Mac confirmed
first. It is confirmed.

## Possible follow-ups

- Close the gap in change 3 by creating a new center group when every
  center group holds only an Explorer or Inbox.
- Cmd+B with the Explorer on the right: confirm whether it was in the dock
  or in the center.
- A `block v0.1.6` future-incompat warning comes from a dependency. Nothing
  to do now.
