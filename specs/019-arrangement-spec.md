# Spec 019-arrangement: short context menus, tab overflow and a Layout button

## Goal

Every right-click in `scry tui` opens a short menu for what was clicked,
with the rest one step away; creating a file, agent or shell is reachable
from any panel; tabs that do not fit stay reachable; and groups can be
split, joined, maximized and closed from a visible Layout button, not only
from keys.

## Values

| Element | Draw | Roles |
| --- | --- | --- |
| Context menu | At most eight entries, separator lines between groups, then `More…` | `surface.raised`, `text.muted` separators |
| Menu and palette row | The label, then its key at the right; a menu is as wide as its longest label and key | `text`, `text.muted` key, `text.disabled` when disabled |
| Status line buttons | `⊞ Layout`, then keycaps `Ctrl+K Commands` and `Ctrl+P Palette`, at the right end, where the [v3.1 mockup](../prototypes/scry-design-v3/README.md) draws them | `button`, `button.hover`, keycap roles from 017 |
| Tab overflow | `‹` and `›` caps at the strip's ends | `button` |
| Maximized group | Fills everything but the navigator; its tab strip shows a restore mark | `text.accent` |

## Context menus

1. Right-click on a target selects it and focuses its panel, as a click
   does, then opens its context menu: at most eight entries for that
   target, in groups divided by separator lines, then More…, which opens
   the palette filtered to commands on that target.

   | Target | Entries |
   | --- | --- |
   | File | Open, Open to the side, New file here, Rename, Copy path, Show changes · Move to…, Move to Trash |
   | Folder | New file, New folder, New agent here, New shell here · Rename, Copy path · Move to Trash |
   | Project folder | New file, New folder, New agent here, New shell here · Copy path · Remove from project |
   | Project | New agent, New shell, New file · New project…, Add folder…, Rename, Activate · Remove |
   | Workspace | Add workspace…, New project… · Reconnect, Rename, Edit workspace settings… · Remove, Forget and revoke… |
   | Agent, shell, including under `No project` | Copy · Focus, Rename, Move to project…, Scroll history · End, Resume, Remove |
   | Tab | Close, Close others, Keep open · Split right, Split down, Move to group… · Copy path, Reveal in Files |
   | Source text | Cut, Copy, Paste · New file, New agent here, New shell here |
   | Preview text | Copy, Copy as Markdown · Toggle checkbox, Add comment here · New file, New agent here, New shell here |
   | Diff text | Copy · New file, New agent here, New shell here |
   | Empty panel area | New file, New agent, New shell · Layout… |

2. New file, New agent and New shell from a document, agent, shell or empty
   area act in that item's project and folder; from an empty area, in the
   active project.
3. With no launch profile of a kind, New agent or New shell opens a dialog
   saying how to add one: the settings file's path on the workspace's host
   and an example entry to copy.
4. Commands that do not apply to the target are left out, not disabled; a
   command that applies but cannot run now is disabled.
5. Cut, Copy, Paste and Copy as Markdown act on a text selection, which
   [020](020-editing-spec.md) adds; where text cannot be selected, a menu
   leaves them out and begins with its next group.
6. Open to the side opens a file in the group to the right of where it
   would open, splitting one off as Split right does when there is none. A
   file's Show changes opens it in Diff, and is disabled with "no changes:
   Git reports none for it" when Git reports none.

## Menus and buttons

1. The status line ends with Layout and the keycaps `Ctrl+K Commands` and
   `Ctrl+P Palette`, each a button. `Ctrl+K Commands` opens the Ctrl+K root
   as a menu; clicking a category opens its commands. `Ctrl+P Palette` opens
   the palette.
2. The Ctrl+K root lists the categories with their keys, so a mouse user
   reaches every command that a key reaches.
3. In the Ctrl+K root and its categories, the palette's list and context
   menus, a click on a row opens it or runs it, and the wheel over the list
   scrolls that list, never what is behind it. A click outside closes it.
4. Rows in these lists show the label and its key only. The hovered row,
   or with no pointer over the list the selected row, puts in the status
   line its description, or for a disabled row its reason, after the whole
   label when the row ends in `…`. Clicking a disabled row leaves the list
   open and its reason in the status line.
5. While a menu or the palette is open, its key hints show in the status
   line, never as a line at its foot.

## Tabs

1. When a group's tabs do not fit, `‹` and `›` scroll the strip by one tab
   and may scroll the active tab out of view; whenever a group's selected
   tab changes, its strip scrolls just enough to show it.
2. Go to tab lists every open tab across groups with its group and project,
   and switches to the chosen one.
3. A tab closes with Close (Ctrl+W), its `×` or a middle click. There is one
   close command; closing a terminal's tab never ends it.

## Layout

1. The Layout button offers Switch layout…, Split right, Split down, Join,
   Maximize and Reset layout. A tab's More… lists these six among the tab's
   commands, with its resource's, such as Rename for a file or a session.
2. Join merges the focused group into its neighbour, keeping its tabs in
   order after the neighbour's. The neighbour is the group before it in its
   row or column (left or above), else the one after; when that sibling is
   a row or column, the group in it nearest the joined one. Dragging a
   group's last tab out of it joins the emptied group away.

   Join works on any group but the navigator's (Projects, Attention), where
   it is disabled with "the navigator stays; Close area hides it". A
   layout's own group joined away leaves the live layout, its destinations
   and remembered placements moving to the neighbour, until Reset layout or
   Switch layout brings it back.
3. Maximize makes the focused group fill everything but the navigator, until
   Maximize is chosen again or another group is focused. It never resizes
   another client's terminal.
4. Close area (`view.hide-area`) hides a panel area in the active project
   only; the area returns when something routes to it, or with Show hidden
   areas.
5. Closed areas are saved in `tui-state.toml` per workspace and project;
   with no active project, a client-wide set applies, which an older
   client-wide `hidden_areas` loads into. The named layout, its sizes and
   splits are one per client. Maximize is not saved.

## Attention and quitting

1. Go to attention focuses the attention panel with its first item that
   needs input selected; with none, the first item.
2. The Ctrl+K root's Files category includes Quit (Ctrl+K f q), so a mouse
   user quits from a focused terminal through the `Ctrl+K Commands` keycap.
   Ctrl+Q goes to the focused terminal's program.

## Acceptance

1. A test opens every target's context menu and checks it has at most eight
   entries plus More…, and that More… lists only that target's commands.
2. End-to-end tests: New agent here from a right-click on a document starts
   in its folder; New shell with no shell profile shows the how-to dialog;
   tab overflow scrolls and Go to tab switches; Join, Maximize and its exits,
   and Close area with its return on routing; a middle click closes a tab;
   a right-click in an unfocused panel focuses it; Go to attention selects
   the first item that needs input.
3. A test, with the mouse alone and a terminal too short for the lists:
   opens the menu from the `Ctrl+K Commands` keycap, clicks a category,
   wheels to its last command and runs it with a click; wheels the
   palette's list and runs a row with a click; and wheels and clicks a
   context menu's entry. The view behind each list does not scroll.
4. A test hovers and selects rows in a Ctrl+K category, a context menu and
   the palette, and checks the status line shows each row's description or,
   for a disabled row, its reason, before and after a click on it; and that
   no row shows more than its label and key.
5. Review captures show a context menu, the status line buttons, tab
   overflow and a maximized group.
