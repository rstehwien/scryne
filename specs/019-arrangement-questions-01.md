# 019-arrangement questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Menus

Checked: [014 questions 03](014-tui-prototype-questions-03.md) 14, 15, 17
and 18 (eight-entry menus with More…, overflow arrows, Layout button, Join:
decided); `tui/menus.rs` (the Ctrl+K root); `tui/commands.rs` (Close view
and Close tab both exist); your `~/src/emacs` setup (which-key and
embark-style discovery, no menu bar).

1. How does a mouse user reach every command without the keyboard?

   **Recommendation:** the `Ctrl+K Commands` keycap in the status line
   opens the Ctrl+K root as a clickable menu, plus right-click. The v3.1
   mockup draws the keycap where the draft had a `☰ Menu` button; a keycap
   also teaches the key, so the separate Menu button is gone. A permanent
   menu bar (File, Edit, View…) costs a row on every screen for what the
   keycap gives. If wrong: a one-row menu bar at the top, as Fresh and most
   desktop editors have.

   > Decision: accept recommendation.  the mouse user should also be able to click and scroll in the command list and context menu

2. Are the spec's context-menu entries the right ones?

   **Recommendation:** take the spec's table as the first version and edit it
   in the spec; at most eight per target is what the tests check, not the
   exact list. If wrong: name the entries to change here.

   > Decision: accept recommendation

3. Do commands that do not apply show as disabled?

   **Recommendation:** no: a context menu leaves them out, which keeps it
   short. A command that applies but cannot run now (Save while
   disconnected) shows disabled with its reason. The palette keeps today's
   behavior. If wrong: menus show disabled entries and grow past eight.

   > Decision: accept recommendation.  I noticed that many of the current context menus and commands also have a wordy explanation which just eats up space.  are we going to use the bar at the bottom for "hover" text??

## Tabs and layout

Checked: `tui/layout.rs` (a `maximized` flag already exists for compact
layouts), `tui/actions.rs` (Hide area, Show hidden areas).

4. Does a middle click close a tab?

   **Recommendation:** yes, as in browsers and most editors, when the
   terminal reports the middle button. If wrong: only `×` and Ctrl+W close.

   > Decision: accept recommendation

5. What happens when a group's last tab is dragged out?

   **Recommendation:** the emptied group joins away at once; an empty group
   has no use and needs another step to remove. If wrong: the empty group
   stays and offers Join in its empty state.

   > Decision: accept recommendation

6. Is Maximize in this spec?

   **Recommendation:** yes (your note on 014 question 17): it toggles the
   focused group to fill everything but the navigator, as Fresh and the GPUI
   client do. Escape is not an exit, since terminals need it. If wrong: it
   waits for a later spec and side-by-side work uses Focus mode only.

   > Decision: accept recommendation

7. Does Maximize hide the navigator too?

   **Recommendation:** no; the navigator stays, so files and agents stay one
   click away, and Hide area hides it when wanted. If wrong: Maximize fills
   the whole screen but the status line.

   > Decision: accept recommendation

## Attention and quitting

Checked: the open questions at the end of [By hand](../docs/platform-testing.md#by-hand).

8. What does Go to attention select?

   **Recommendation:** the first item that needs input, else the first item,
   so Enter acts at once; today nothing is selected and Enter does nothing.
   If wrong: it keeps focusing the panel with nothing selected.

   > Decision: accept recommendation

9. Does right-click keep moving focus to the clicked panel?

   **Recommendation:** yes: the menu acts on what was clicked, so focus
   following it keeps the result where the user is looking. If wrong: the
   menu acts on the clicked item and focus stays where it was.

   > Decision: accept recommendation

10. Is quitting from a focused terminal discoverable enough?

    **Recommendation:** yes with the `Ctrl+K Commands` keycap: Quit is
    under File in the menu it opens, and Ctrl+K f q stays. Ctrl+Q goes to the program, as terminals need it.
    If wrong: a dedicated key that terminals rarely use quits, such as
    Ctrl+K Ctrl+Q.

    > Decision: accept recommendation
