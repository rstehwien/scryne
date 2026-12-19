# 019-arrangement questions 03

Raised while planning. Implementation goes ahead with each recommendation as
a draft. None is folded into the spec until you answer.

## Join and groups the layout names

Checked: `specs/019-arrangement-spec.md` Layout 2; [questions
01](019-arrangement-questions-01.md) 5; `tui/layout.rs` `remove_split`
(line 738: only groups the user split are removed; "configured groups
stay") and `route` (a destination naming a missing group is passed over
with a notice); `tui/app/focus.rs` `tidy` (line 546). All of it is client
state; the daemon is not involved.

1. What does Join do to a group the named layout defines (Documents,
   Terminals, Agents), and which group is "its neighbour"?

   **Recommendation:** Join works on any group but the navigator's
   (Projects, Attention), which list it disabled with "the navigator stays;
   Close area hides it". The neighbour is the group before it in its row or
   column (left or above), else the one after; when that sibling is a row
   or column, the group in it nearest the joined one. A layout group joined
   away leaves the live layout: its destinations and remembered placements
   move to the neighbour, so what routed there opens in the neighbour.
   Reset layout or Switch layout brings it back. Dragging out the last tab
   of a layout group joins it away too. If wrong: Join is offered only for
   groups the user split, as emptying one removes it today; a layout group
   stays, empty, and Join is disabled on it with that reason.

   **Draft in use:** Phases 01 and 02.

   > Decision: accept recommendation

## The tab's context menu

Checked: `specs/019-arrangement-spec.md` Context menus 1 (line 36: the Tab
row lists eight entries, none of them Join, Maximize, Switch layout… or
Reset layout) and Layout 1 (line 81: "a tab's context menu offer[s]
Switch layout…, Split right, Split down, Join, Maximize and Reset layout");
Acceptance 1 (at most eight entries plus More…).

2. Where are Join, Maximize, Switch layout… and Reset layout in a tab's
   context menu, when its eight entries are already used?

   **Recommendation:** the tab's menu keeps the table's eight entries; its
   More… lists the tab's commands, these four among them, with Split right
   and Split down, and its resource's commands (Rename for a file or a
   session, which also answers 017's finding that a tab's menu has no
   Rename). The Layout button offers all six. If wrong: `Move to group…`
   gives its place to `Layout…`, which opens the Layout button's menu, and
   Move to group… goes to More….

   **Draft in use:** Phase 06.

   > Decision: accept recommendation

## Copy, Cut and Paste before 020

Checked: `specs/019-arrangement-spec.md` Context menus 1 (Source, Preview
and Diff text, Agent and shell rows begin with Cut, Copy, Paste or Copy as
Markdown); [020](020-editing-spec.md) Clipboard 1–5 (line 52: these act on
a selection, which 020 adds); `tui/docview.rs`, `tui/editing.rs` and
`tui/terminal.rs`, which have no text selection; `tui/host.rs`, which has
the copy route 020 will use.

3. What do the text targets' and the agent and shell rows' Cut, Copy,
   Paste and Copy as Markdown entries do in 019?

   **Recommendation:** 019 leaves them out of the menus; there is nothing
   for them to act on. The menu tables keep a slot for each, so 020 adds
   them where the spec's table puts them. Until then those menus start with
   their next group (`New file, New agent here, New shell here` for Source
   text). If wrong: they are listed, always disabled with "select text
   first; selecting arrives with 020", which costs a row in every text menu
   for a command that never runs.

   **Draft in use:** Phase 06.

   > Decision: accept recommendation

## Close area and what is saved per project

Checked: `specs/019-arrangement-spec.md` Layout 4 and 5 (line 89: Close
area "in the active project only"; line 91: arrangement "saved per project
in client state, as now"); `tui/persist.rs` (line 61 `layout`, line 64
`hidden_areas`, `splits`: one each per client, not per project);
`tui/layout.rs` `Live::hidden`; `tui/actions.rs` Hide area.

4. Which parts of the arrangement are kept per project?

   **Recommendation:** Close area's hidden areas become per project, keyed
   by workspace and project in `tui-state.toml`; with no active project
   they use a client-wide set, which today's `hidden_areas` loads into. The
   named layout, its sizes and splits stay one per client, as now; Maximize
   is not saved. Hide area is renamed Close area (its ID stays). If wrong:
   the whole arrangement (layout, sizes, splits, hidden areas) is saved and
   switched per project as the active project changes, which needs its own
   answer for what a project never arranged starts with.

   **Draft in use:** Phase 01.

   > Decision: accept recommendation

## File entries the registry does not have

Checked: `specs/019-arrangement-spec.md` Context menus 1 (line 30: the
File row's Open to the side and Show changes); `tui/commands.rs` (Show
changes is `git.changes`, a project's Files filter set to Changed; Diff is
`doc.diff`, an open document's presentation; nothing opens to the side).

5. What do a file row's Open to the side and Show changes do?

   **Recommendation:** Open to the side opens the file in the group to the
   right of where it would open, splitting one off when there is none, as
   Split right does with its tab. Show changes opens the file in Diff, and
   is disabled with "no changes" when Git reports none. If wrong: Show
   changes sets the project's Files filter to Changed with the file
   selected, as on a project; Open to the side always splits a new group.

   **Draft in use:** Phase 03.

   > Decision: accept recommendation
