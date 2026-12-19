# Plan 019-arrangement

Spec: [019-arrangement-spec.md](019-arrangement-spec.md).
Status: Phases 01–10 complete (2026-12-11); Phase 11 deferred by the developer until the daily driver is ready. `019-arrangement-questions-03.md` folded (2026-12-19), every recommendation accepted. Phase 12 (2026-12-19) checked those decisions, and Tabs 1 as it now agrees with 017, against code and tests and closed the one gap.
Open drafts: [019-arrangement-questions-03.md](019-arrangement-questions-03.md).

Findings from 016, 017 and 018 taken in: Phases 01, 03, 04 and 06 (each marked "Finding").
Not this spec (to 020–022): New folder's stale "Making folder …", the restored-draft notice after a save, SSH BatchMode for the bridge, late messages after Remove, Review changes setting the Changed filter, the glyph override notice overwritten, Attention's `done` for a read exit, and ratatui's `unstable-rendered-line-info`.

## Run rules

Phases 01–10 run one at a time, each in a fresh subagent, with a commit at
each phase's end; Phase 11 is the developer's.

- Pass all nine checks in `AGENTS.md`, the Windows cross-build and
  `cargo audit` included, before marking a phase complete.
- No new crate and no daemon or protocol change: 019 is client-side. Stop
  and report if either seems needed.
- Tests never touch the user's daemon, client directories, secrets,
  `~/.ssh`, clipboard or Trash: temporary worlds, the sandbox,
  `SCRYNE_CREDENTIAL_STORE=file`.
- Model tests sit beside their module (`tui/layout.rs`, `tui/menus.rs`,
  `tui/commands.rs`, `tui/app/tests.rs`, …); end-to-end tests go in a new
  `app/integration-tests/tests/arrangement.rs` with `Sandbox` and `Tty`.
  Each new widget state gets review captures in the three themes of
  `tests/captures.rs`.
- Changing an existing test's expected text is allowed only where the row,
  menu or status line itself changed; Evidence lists each such test.
- Each phase ends with an Evidence block: modules changed, tests added,
  test count, check results, deviations, drafts used, developer
  observations added to Phase 11.
- A developer observation is never marked passed by an agent and never
  stops the run.

## Gaps

- `app/crates/scry/src/tui/layout.rs:738`: `remove_split` removes only split groups; Join on a layout's own group follows questions 03, 1.
- `specs/019-arrangement-spec.md:81`: Layout 1 puts six layout commands in a tab's menu, whose table row (line 36) is already eight; questions 03, 2.
- `specs/020-editing-spec.md:52`: Cut, Copy, Paste and Copy as Markdown act on a selection 020 adds; questions 03, 3.
- `app/crates/scry/src/tui/persist.rs:64`: hidden areas, layout and splits are one per client, not per project; questions 03, 4.
- `specs/019-arrangement-spec.md:30`: Open to the side and a file's Show changes are not in the registry; questions 03, 5.

## Phase 01 - Layout model: Join, Maximize, Close area

Goal: the live layout joins, maximizes, closes areas per project and resets, as model operations with tests, before any of it is drawn.

### Tasks
- [x] `layout.rs` `Live::join(group) -> Option<String>`: removes any group
      but the navigator's, returning the neighbour; destinations and
      placements move to it; boxes collapse as `remove_split` does
      (questions 03, 1).
- [x] `app/focus.rs` `join`: tabs go in order after the neighbour's; focus
      moves to it. `tidy` joins any emptied group away, so dragging out a
      last tab joins (questions 01, 5).
- [x] Maximize: `App` keeps the maximized group; `Live::arrange` gives it
      everything but the navigation area. Choosing Maximize again or
      focusing another group restores. No `Command::Resize` is sent.
- [x] Close area per project (questions 03, 4): hidden areas keyed by
      workspace and project in `persist::State`; today's `hidden_areas`
      loads as the client-wide set. `set_focus` and routing a panel to a
      hidden area show it again.
- [x] Reset layout: `switch_layout` to the current name, the active
      project's closed areas cleared.
- [x] Finding (018 Phase 10): the navigation node's `size` is 34 in the
      three built-in layouts (`layouts.toml`), as the mockup draws.
- [x] Finding (016 Phase 06): a document moved to another workspace takes
      the project of its new place, so Focus mode keeps its tab shown.

### Acceptance criteria
- Layout tests: join of a split, a layout group and a nested box; the
  neighbour rule; the navigator refused; maximize geometry at two sizes;
  per-project closed areas and their return on routing; old state loads.
- App tests: tab order after Join; Maximize's exits; no resize effect;
  navigator 34 columns at 172; the moved document's tab shown.

### Out of scope
- Buttons, menus and commands (02).

### Risks / blockers
- The width change moves columns in `tests/tui.rs`, `tests/navigator.rs`
  and captures; update them here.

### Notes
- Compact collapse's own `maximized` stays separate from the user's.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 01 subagent). Drafts used:
questions 03, 1 (Join, the neighbour rule, layout groups) and 4 (closed
areas per project); questions 01, 5 (an emptied group joins away).

- Modules changed: `tui/layout.rs` (`ProjectKey`; `Live::closed`,
  `hidden_in`, `hidden_in_mut`, `navigator`, `is_navigator`, `join`,
  `neighbour`, `detach` shared with `remove_split`; `arrange` takes the
  active project and the user's Maximize, a maximized copy pruned to the
  focused group and the navigator's area); `tui/layouts.toml` (navigation
  `size = 34` in the three layouts); `tui/app/focus.rs` (`join`,
  `join_group`, `toggle_maximize`, `maximized`, `reset_layout`,
  `hidden_areas`; `tidy` joins; `set_focus` shows the active project's
  closed area and ends Maximize on another group; `switch_layout` keeps
  other projects' closed areas); `tui/persist.rs` (`ClosedAreas`,
  `State::closed_areas`); `tui/actions.rs` (reads the active project's
  closed areas); `tui/entries.rs` (`rehome` after a move).
- Tests added: `layout::tests::joining_a_split_a_layout_group_and_a_nested_box_keeps_a_valid_tree`,
  `the_neighbour_is_before_else_after_and_never_the_navigator`,
  `a_maximized_group_fills_everything_but_the_navigator`,
  `closed_areas_are_kept_per_project`;
  `app::tests::join_puts_the_tabs_after_the_neighbours_and_focuses_it`,
  `dragging_out_a_groups_last_tab_joins_it_away_but_never_the_navigators`,
  `maximize_fills_all_but_the_navigator_until_chosen_again_or_focus_moves`
  (no `Command::Resize`), `the_navigator_is_34_columns_wide_at_172`,
  `closed_areas_are_kept_per_project_and_return_when_something_routes_there`,
  `hidden_areas_saved_before_019_load_as_the_client_wide_set`,
  `reset_layout_brings_back_the_configured_layout_and_the_projects_closed_areas`;
  `entries::tests::a_document_moved_to_another_workspace_takes_the_project_there`
  (red before `rehome`). `persist` round trip covers `closed_areas`.
- Test count: 922 before, 934 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (934);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass; `cargo deny check licenses` pass.
- Existing tests changed, each because the row or arrangement changed:
  the 34-column navigator moved text in `app::tests::the_default_layout_shows_both_workspaces_attention_and_the_input_destination`,
  `browse::tests` (`row_with` and `navigator_of` read 33 columns; the
  name filter's empty line wraps), `workspaces::tests::the_empty_state_explains_a_workspace_and_offers_to_add_one`,
  `tests/navigator.rs` `add_workspace_for_this_machine_asks_nothing_and_connects`,
  layout tests' widths (34, 124), and captures 01, 08, 17, 20 and 21
  (waits, the divider at 34, the scrollbar at +46, the sideways drag).
  Join: `tests/tui.rs` `a_file_opens_and_typed_and_pasted_edits_save_to_disk`
  and `a_restart_restores_the_layout_a_moved_tab_and_keeps_a_closed_tab_closed`
  (Documents, emptied, joins Terminals), `a_live_terminal_larger_than_its_view_shows_both_bars_and_fit_asks_for_the_full_view`
  (README and a second shell keep Documents and Terminals), captures 09,
  13 and 21 (the same). `app::tests` `group_cycling…` and `hiding_an_area…`
  read closed areas through `hide_area` and `hidden_areas`.
- Deviations: a group splitting off its own last tab (Split right or down
  on a one-tab group) stays, unless it is itself a split, as before; else
  splitting a one-tab layout group would only rename it. Switching layouts
  clears only the active project's closed areas (before, all); Reset
  layout is that switch to the current layout. Maximize on a navigator
  group and Join on one or on a group with no neighbour leave a notice;
  Phase 02 turns these into disabled reasons. A moved document's tab keeps
  its project when that project lists the destination root (a rename
  too). `App::maximized` is `#[cfg(test)]` until Phase 02 draws the
  restore mark from it.
- Developer observations added to Phase 11: none.

## Phase 02 - Layout button and arrangement commands

Goal: Join, Maximize, Reset layout, Close area and the Layout menu are commands, reached from a `⊞ Layout` button in the status line.

### Tasks
- [x] `commands.rs`: `view.join`, `view.maximize`, `view.reset-layout`,
      `view.layout` (Layout…); Hide area's label becomes Close area, ID
      kept. Join disabled on the navigator with its reason.
- [x] Layout menu: Switch layout…, Split right, Split down, Join,
      Maximize, Reset layout, a raised menu over the button; the
      `ContextMenu` machinery with a fixed command list.
- [x] `screen.rs` `draw_status`: `⊞ Layout` (`button`, `button.hover`,
      `Hit::Layout`) before the keycaps, placed as the v3.1 mockup does;
      it goes first when space is short. `glyphs.rs` gains `layout`.
- [x] A maximized group's strip draws a restore mark in `text.accent`
      (`glyphs.rs` `restore`); clicking it runs Maximize.
- [x] `tests/arrangement.rs`: Join from the Layout button; dragging a
      group's last tab out joins it; Maximize and both exits; Close area
      and its return when a file routes there.

### Acceptance criteria
- Spec acceptance 2's Join, Maximize and Close area parts, end to end.
- App tests: status line order at 172 and 80 columns; the mark's hit.

### Out of scope
- Status-line descriptions (04); the tab's menu (06).

### Risks / blockers
- The status line at 80 columns may not fit the button, keycaps and
  indicators; test the drop order.

### Notes
- The ascii set's `layout` and `restore` glyphs are single-width ASCII.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 02 subagent). Drafts used:
questions 03, 1 (Join on any group but the navigator's, its reason) and 4
(Close area per project; Hide area renamed, ID kept).

- Modules changed: `tui/commands.rs` (`Join` `view.join` w j, `Maximize`
  `view.maximize` w a, `ResetLayout` `view.reset-layout` w v,
  `LayoutMenu` `view.layout` Layout… w y; `LAYOUT`, the menu's fixed
  list; labels Switch layout…, Split right, Split down, Close area);
  `tui/actions.rs` (`check`: Join disabled on the navigator and with no
  neighbour, Maximize on the navigator, each with its reason; `run`;
  `open_layout_menu`, raised over the button; the Close area picker's
  title); `tui/menus.rs` (`ContextMenu::title`); `tui/glyphs.rs`
  (`layout` ⊞ ⊞ `#`, `restore` nf-md-window_restore ⊟ `^`, both chrome
  icons); `tui/screen.rs` (`draw_status`: ` ⊞ Layout ` in `button` /
  `button.hover`, two cells before the keycaps, dropped before them when
  short; the restore mark in `text.accent` before a maximized strip's
  last cell; a titled context menu's title and destination);
  `tui/app/mouse.rs` (`Hit::Layout`, `Hit::Restore`, their names and
  clicks; `hit_rect`); `tui/app/focus.rs` (`maximized` no longer
  test-only).
- Tests added: `commands::tests::the_layout_menu_lists_the_arrangement_commands_and_close_area_keeps_its_id`;
  `app::tests::the_status_line_ends_with_the_layout_button_then_the_keycaps_and_drops_the_button_first`
  (172 and 80 columns, maximized; at 80 in the default arrangement the
  compact indicators stay and both go; at 70 the button goes first),
  `the_layout_button_opens_the_layout_menu_whose_join_and_maximize_name_their_reasons`,
  `maximize_from_the_layout_menu_marks_the_strip_whose_restore_mark_restores`
  (the mark's hit, place and role; no `Command::Resize`),
  `join_from_the_layout_menu_joins_the_focused_group_into_its_neighbour`;
  `tests/arrangement.rs` `join_from_the_layout_button_merges_documents_into_terminals`,
  `dragging_out_a_groups_last_tab_joins_the_group_away`,
  `maximize_fills_all_but_the_navigator_until_restored_or_focus_moves`,
  `a_closed_area_returns_when_a_file_routes_there`.
- Test count: 934 before, 943 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (943);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass (warnings only); `cargo deny check licenses` pass.
- Existing tests changed, each because a row or the status line changed:
  `app::tests` `the_palette_matches_shows_keys_and_runs_with_the_captured_target`,
  `the_menu_shows_its_hints_after_the_delay_and_names_the_target` and
  `ctrl_p_opens_the_palette_with_its_prompt_and_deleting_it_finds_files`
  (Switch layout…, Split right); `tests/tui.rs`
  `ctrl_p_opens_the_palette_which_filters_and_runs_a_command` (`layout`
  now ranks Layout… first; Down reaches Switch layout…) and
  `go_to_attention_focuses_the_panel_with_nothing_selected_until_down`
  (the Layout button leaves the destination cut to `Input → shell ask`);
  captures 02 and 19 wait for `› Layout…`. Shortcut help's drag line
  says Split right or down.
- Deviations: Layout… and the new commands' Ctrl+K letters (j, a, v, y)
  are not in the spec; they were the Views letters free. The Layout menu
  is a `ContextMenu` with the title `Layout` (destination `Layout ·
  target …`). Join and Maximize act on the target's group, focusing it
  first. At 80 columns the default arrangement's compact indicators leave
  no room for the button or the keycaps, as 017 drops keycaps before
  indicators; the button shows at 80 when nothing is compact. The nerd
  `layout` glyph is the mockup's ⊞, not a Nerd Font class.
- Developer observations added to Phase 11: none (the ⊞ and restore
  glyph observation is already listed).

## Phase 03 - Tabs, Go to tab and Go to attention

Goal: one Close, middle-click close, the new tab and file commands, Go to tab and Go to attention behave as the spec says.

### Tasks
- [x] One close command: `view.close` labelled Close (Ctrl+W, `×`);
      `view.close-tab` removed, its ID read as `view.close` from recent.
      Closing a terminal's tab never ends it.
- [x] `app/mouse.rs`: a middle press on a tab closes it, drafts asking.
- [x] New commands: Close others (the group's other tabs, drafts asking),
      Open to the side and a file's Show changes (questions 03, 5), Reveal
      in Files (selects the file in its project's Files, folders expanded).
- [x] Open panel picker becomes Go to tab: every tab with its group and
      project; choosing switches to it.
- [x] Go to attention selects the first item needing input, else the
      first (`attention.rs`).
- [x] Tests that Quit is Ctrl+K f q and Ctrl+Q reaches a focused shell.
- [x] `tests/arrangement.rs`: overflow caps scroll and the active tab
      stays in view; Go to tab switches across groups; a middle click
      closes; Go to attention selects the input item.

### Acceptance criteria
- Spec acceptance 2's overflow, Go to tab, middle-click and Go to
  attention parts, end to end; model tests for each command.

### Out of scope
- Menus listing these commands (06).

### Risks / blockers
- Terminals that send no middle button: the test sends SGR button 1.

### Notes
- Overflow caps exist (017 Phase 09); this phase adds the end-to-end test.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 03 subagent). Drafts used:
questions 03, 5 (Open to the side, a file's Show changes); questions 01, 4
(middle click) and 8 (Go to attention).

- Modules changed: `tui/commands.rs` (`CloseView` labelled Close;
  `CloseTab` removed and `RETIRED` maps `view.close-tab` to `view.close`
  in `Cmd::by_id`; new `CloseOthers` `view.close-others` w k,
  `OpenToSide` `file.open-to-side` f b, `RevealInFiles` `file.reveal`
  f g; Open panel picker labelled Go to tab, ID `view.open-panel` kept;
  Show changes' description); `tui/actions.rs` (`check`: Open to the
  side refused on a session, a file's Show changes disabled "no changes:
  Git reports none for it", Reveal in Files refused outside every
  project, Close others refused with no other tab; `run`; `file_changed`,
  `show_file_changes`, `reveal_in_files`; Go to tab's title and
  `Strips::reveal` on its choice; Go to attention selects);
  `tui/app/focus.rs` (`route_new` shared with `open_resource`,
  `open_to_side`, `others`, `close_others`; recent IDs deduplicated on
  load); `tui/app/mouse.rs` (a middle press on a tab runs Close);
  `tui/editing.rs` (`draft_in`, `close_tabs`, `discard_close`;
  `Answer::DiscardAll`, `Answer::SaveCloseAll`, "Close unsaved drafts?");
  `tui/layout.rs` (`Live::right_of`); `tui/navigator.rs`
  (`reveal_entry`, a pending `revealing` row selected once listed);
  `tui/attention.rs` (`Panel::select_first`); `tui/tabstrip.rs`
  (`Strips::reveal`); `tui/screen.rs` (help's mouse line names the
  middle click); `main.rs` (`Box::pin` on `tui::run`, whose future grew
  past clippy's `large_futures` size with the navigator's new field).
- Tests added: `commands::tests::one_close_command_whose_retired_id_reads_as_it_and_quit_is_under_files`;
  `attention::tests::the_first_item_needing_input_is_selected_else_the_first`;
  `layout::tests::the_group_to_the_right_is_in_the_nearest_row_after_it`;
  `app::tests::close_is_one_command_and_an_old_close_tab_in_recent_reads_as_it`,
  `a_middle_press_on_a_tab_closes_it_and_never_ends_its_session`,
  `close_others_closes_the_groups_other_tabs_and_is_refused_on_a_lone_tab`,
  `open_to_the_side_opens_right_of_where_it_would_open_or_splits_one_off`,
  `go_to_tab_lists_every_tab_with_its_group_and_project_and_switches_to_it`,
  `go_to_attention_selects_the_first_item_that_needs_input`;
  `browse::tests::reveal_in_files_selects_a_file_once_listed_and_show_changes_opens_a_changed_one_in_diff`;
  `editing::tests::close_others_closes_clean_tabs_at_once_and_asks_about_drafts`;
  `tests/arrangement.rs` `tabs_that_overflow_scroll_by_their_caps_and_go_to_tab_switches_across_groups`,
  `a_middle_click_closes_a_tab` (SGR button 1),
  `go_to_attention_selects_the_item_that_needs_input`. Ctrl+Q reaching a
  focused shell and Ctrl+K f q quitting from one stay covered by
  `app::tests::a_running_terminal_takes_every_key_but_ctrl_k` and
  `tests/tui.rs`'s Ctrl+Q test; the new registry test checks Quit's keys
  and category. `tabstrip::tests::an_overflowing_strip_scrolls…` gained
  the reveal case.
- Test count: 943 before, 956 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (956);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass (warnings only); `cargo deny check licenses` pass.
- Existing tests changed, each because the behaviour or a row changed:
  `tests/tui.rs` `go_to_attention_focuses_the_panel_with_nothing_selected_until_down`
  removed (spec Attention 1 replaces what it checked; its setup moved to
  `tests/arrangement.rs` `go_to_attention_selects_the_item_that_needs_input`);
  `app::tests::the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  (Close's help row; five more Downs past the two new Files commands);
  `recovery::tests` invokes `CloseView` for the removed `CloseTab`.
- Deviations: Close others closes the clean tabs at once and then asks
  about drafts: one as Close asks, several in one "Close unsaved
  drafts?" (Save and close them, Discard and close them, Cancel keeping
  them open). It closes the tabs the group shows (Focus mode's filter),
  never Projects or Attention. Open to the side moves an open tab there
  (remembered, as a move is); it is refused on an agent or shell. Reveal
  in Files sets a narrowing Files filter (Changed or a name) to All. Go to
  tab keeps the `view.open-panel` ID, as Close area kept Hide area's.
  Choosing a tab in Go to tab scrolls its strip to it even when the caps
  had scrolled it out (spec Tabs 1). The tab's context menu loses Close
  tab only; Phase 06 lists the new commands. The new commands' Ctrl+K
  letters (f b, f g, w k) are not in the spec.
- Developer observations added to Phase 11: none (middle click in real
  emulators is already listed).

## Phase 04 - Menu and palette rows; the status line names them

Goal: rows in the Ctrl+K menus, context menus and the palette show the label and its key only, and the status line carries descriptions, reasons and key hints.

### Tasks
- [x] `menus.rs`, `palette.rs`: each row is the label, its key at the right
      in `text.muted`; disabled in `text.disabled` with no reason; menus as
      wide as the longest label and key. Palette rows drop the category.
- [x] Ctrl+K rows show their letter at the right; context and palette
      rows `Cmd::keys`.
- [x] Key-hint footers and the pending Ctrl+K line move to the status line
      while a menu or the palette is open.
- [x] `screen.rs`: the hovered row, else the selected one, puts its `about`
      or its reason in the status line after the whole label when it ends
      in `…`.
- [x] Finding (017 Phase 14): after `Ctrl+K z is not a command` the menu
      closes, the notice shown.
- [x] Finding (018 Phase 13): in `ascii`, menus, labels and cut rows draw
      `...` for `…` (`chrome::fit_end`, row labels).

### Acceptance criteria
- Spec acceptance 4 as app tests over a Ctrl+K category, a context menu
  and the palette; one in `tests/arrangement.rs`.
- Model tests: row text and width; ascii rows hold no `…`.

### Out of scope
- Clicking and wheeling (05).

### Risks / blockers
- Many `tests/tui.rs` and capture waits read today's ` f  Files` and
  reasons beside rows; update them here.

### Notes
- Status-line fitting reuses `chrome::fit_end_text`.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 04 subagent). Drafts used:
none (questions 02, 1 is answered; questions 03 has nothing for this
phase).

- Modules changed: `tui/menus.rs` (`RowText`: label, key, width, `cut`,
  `line`; `row_text`, `context_row_text`, `rows_of`, `hints`,
  `CONTEXT_HINTS`; `render` and `ContextMenu::render` draw label and key
  rows with no reasons or footers, as wide as the longest row, title or
  target; `Outcome::Cancelled` closes the pending menu);
  `tui/palette.rs` (`Choice::about`; rows never draw a reason; `whole`
  says the reason, else the description, after the whole label when the
  row was cut; `hints`; the footer line gone); `tui/actions.rs` (palette
  rows drop the category, matched through aliases; `about` set);
  `tui/screen.rs` (`list_hints`; while a list is open the status line is
  the destination, the row's description or reason, then the list's
  hints, cut first); `tui/app/mouse.rs` (`command_said`, `row_said`;
  `command_name` removed); `tui/app/keys.rs` (`Cancelled`);
  `tui/chrome.rs` (`ellipsis`, `spelled`; `fit_end`, `fit_end_text`,
  `fit_path` and `raised` take the glyph set and draw `...` in `ascii`);
  callers of those in `attention.rs`, `navigator.rs`, `location.rs`,
  `editing.rs` (`choice_dialog` takes `(styles, set)`), `entries.rs`,
  `newfile.rs`, `projects.rs`, `scripted.rs`, `sessions.rs`,
  `workspaces.rs`, `workspaces/manage.rs`; `integration-tests/src/shot.rs`
  (`Shot::key_after`).
- Tests added: `chrome::tests::in_ascii_a_cut_row_and_a_label_draw_three_dots_for_the_ellipsis`;
  `menus::tests::a_row_is_its_label_and_key_and_a_menu_is_as_wide_as_its_longest_row`,
  `a_narrow_row_drops_its_key_then_cuts_its_label`,
  `in_ascii_no_menu_row_or_context_row_holds_an_ellipsis`;
  `palette::tests::a_row_shows_its_label_and_key_and_the_status_line_its_description_or_reason`,
  `in_ascii_a_picker_row_holds_no_ellipsis`;
  `app::tests::a_cut_row_names_its_whole_label_before_its_reason`;
  `tests/arrangement.rs`
  `menu_and_palette_rows_show_label_and_key_and_the_status_line_says_the_rest`.
  `app::tests::menu_and_palette_rows_hover_and_name_themselves_and_why_they_are_unavailable`
  is rewritten as spec acceptance 4 over a Ctrl+K category, a context
  menu and the palette (hover, selection, a click on a disabled row).
- Test count: 956 before, 964 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (964);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass; `cargo deny check licenses` pass.
- Existing tests changed, each because a row, menu or the status line
  changed: `menus::tests` `backspace_goes_up_slash_searches_and_nonsense_stays_in_the_menu`
  (pending nonsense is `Cancelled`) and `the_root_offers_the_command_palette_first`;
  `app::tests` `ctrl_k_sequences_never_leak_and_ctrl_close_bracket_never_quits`
  (the finding: the menu closes, the notice shown, the next Ctrl+K
  pending), `the_menu_shows_its_hints_after_the_delay_and_names_the_target`
  (hints in the status line; rows by `key_after`),
  `right_click_selects_the_row_under_the_pointer_then_opens_its_context_actions`,
  `theme_previews_the_selection_escape_restores_and_enter_keeps_it_changing_no_text`
  (a broken theme's problem is the status line's),
  `ctrl_p_opens_the_palette_with_its_prompt_and_deleting_it_finds_files`,
  `the_ctrl_k_root_has_a_command_palette_row`; `tests/tui.rs`
  `ctrl_k_opens_the_command_menu_whose_letters_reach_commands`,
  `ctrl_p_opens_the_palette_which_filters_and_runs_a_command`,
  `theme_previews_escape_restores_and_enter_persists_across_a_restart`,
  `backspace_past_the_palettes_prompt_finds_files_and_a_typed_prompt_returns_to_commands`;
  captures 03, 19 and 25 (waits for rows and status text). Unit tests of
  `chrome`, `palette` and `location` pass the glyph set.
- Deviations: every picker, not only the palette, leaves a disabled
  choice's reason to the status line (Theme…'s broken theme, New agent
  here's Add an agent). A row's own `…` (Switch layout…) is not a cut:
  the status line repeats the label only for a row cut to fit. Menus are
  as wide as their longest row, title or Ctrl+K target line. Context
  menus gain status-line hints (`↑↓ choose · Enter run · Esc close`); a
  picker's note comes first in its hints. While a list is open the status
  line keeps `Input → …` first, then the row's text, then the hints, so at
  narrow widths the hints are cut before the description. The Ctrl+K
  root's rows say "Every command, by name; also Ctrl+P" and "Its N
  commands; Enter or KEY opens them" (not in the spec). Only the pending
  Ctrl+K closes on a key that means nothing; a browsed menu stays, as
  before. In `ascii` every fitted line draws `...` for `…` (navigator,
  Attention, the location browser, dialog titles, the status line), not
  only menus; `…` drawn without fitting (`set_string`) is left.
- Developer observations added to Phase 11: none.

## Phase 05 - The mouse in menus and the palette

Goal: a mouse user opens the Ctrl+K menu from its keycap, clicks and wheels every list, and nothing behind a list moves.

### Tasks
- [x] `Ctrl+K Commands` opens the root as a menu; a category click opens
      it; a command click runs it; a disabled click leaves the list open
      with its reason in the status line.
- [x] `app/mouse.rs` `scroll`: the wheel over the Ctrl+K menu, the palette
      or a context menu scrolls that list (`Menu::scroll_to`,
      `ContextMenu::scroll_to`); while one is open no view behind scrolls.
- [x] A click outside any list closes it.
- [x] `tests/arrangement.rs`, at 100 × 14: mouse alone, keycap → category
      → wheel to its last command → click runs it; palette wheel and
      click; context menu wheel and click; the document behind unmoved.

### Acceptance criteria
- Spec acceptance 3, end to end.

### Out of scope
- Context menu contents (06).

### Risks / blockers
- None known.

### Notes
- The palette already steps on wheel; it scrolls the list instead.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 05 subagent). Drafts used:
none (questions 03 has nothing for this phase).

- Modules changed: `tui/app/mouse.rs` (`left_click`: with the Ctrl+K menu
  open a click in it off its rows keeps it, one outside closes it acting
  on nothing else; `menu_click` runs a category's command on the captured
  target, a refused one leaving the menu open with its reason, in place of
  replaying its key; `scroll`: while a menu, the palette or a dialog is
  open nothing behind scrolls; `scroll_list`: the wheel over the Ctrl+K
  menu, a context menu or the palette scrolls that list through its
  recorded scrollbar and `scroll_to`, Shortcut help still scrolls wherever
  the pointer is; the module doc).
- Tests added: `app::tests::the_mouse_alone_opens_wheels_and_clicks_the_menu_the_palette_and_a_context_menu`
  (red before: the navigator behind the open menu stepped on the wheel);
  `tests/arrangement.rs`
  `the_mouse_alone_wheels_and_clicks_the_menu_the_palette_and_a_context_menu`
  (100 × 14: keycap → Views and layout → wheel to Theme… → click runs it;
  the palette keycap, wheel to About, click runs it; README.md's tab menu
  wheeled to its end, Split right clicked; README's text never moves).
- Test count: 964 before, 966 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (966);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass; `cargo deny check licenses` pass.
- Existing tests changed: none.
- Deviations: the keycap, category click and command click existed from
  017; this phase made the command click check and invoke directly. The
  wheel scrolls a list only with the pointer over it (its rows, frame or
  bar); elsewhere, while it is open, the wheel does nothing. The palette's
  wheel scrolls its view, the selection kept in view, where before it
  stepped the selection. A refused click keeps the list's selection where
  it was (the status line names the clicked row while the pointer is on
  it). The app test's context-menu part draws ten rows, where a session's
  ten entries overflow.
- Risk for Phase 06: the end-to-end test's context step right-clicks
  README.md's tab and relies on its menu overflowing fourteen rows with
  Review changes first and Reset placement and Split right after the
  wheel; Phase 06's shorter tab menu changes those entries, so that step
  needs its entries (and perhaps a shorter terminal) updated there.
- Developer observations added to Phase 11: none (the wheel over menus in
  real emulators is already listed).

## Phase 06 - Context menus

Goal: every right-click opens at most eight entries for its target, grouped by separators, then More… with that target's commands.

### Tasks
- [x] `commands.rs` `context` returns groups per target kind: File,
      Folder, Project folder, Project, Workspace, Agent or shell, Tab,
      Source, Preview and Diff text, Empty panel area; the spec's table,
      less Cut, Copy, Paste and Copy as Markdown (questions 03, 3).
- [x] `context_more(target)`: every command that applies; More… opens the
      palette on that list. The tab's has the layout commands (questions
      03, 2).
- [x] `check` splits into applies (left out) and runnable now (disabled).
- [x] `ContextMenu::render`: `text.muted` separator rows; More… last.
- [x] Right-click selects and focuses its panel first, in every panel.
- [x] Empty panel area's Layout… opens the Layout menu.
- [x] Finding (017 Phase 14): a file or session tab's More… lists Rename,
      which runs.

### Acceptance criteria
- Spec acceptance 1: a test opens every target's menu, at most eight
  entries plus More…, More… only that target's commands.
- `tests/arrangement.rs`: a right-click in an unfocused panel focuses it.

### Out of scope
- New file, agent and shell from text targets (07).

### Risks / blockers
- Telling Source, Preview and Diff text apart needs the tab's
  presentation in `Target`.
- `tests/arrangement.rs` `the_mouse_alone_wheels_and_clicks…` (Phase 05)
  wheels README.md's tab menu by today's entries (Review changes, Reset
  placement, Split right); update it to the new tab menu, still longer
  than its room.

### Notes
- None.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 06 subagent). Drafts used:
questions 03, 2 (the tab's menu keeps the table's eight; its More… has
the layout commands and the resource's Rename) and 3 (Cut, Copy, Paste
and Copy as Markdown left out until 020).

- Modules changed: `tui/commands.rs` (`Kind`, its `of` and `label`;
  `CONTEXT_MOST`; `context(kind, item)` returns the table's groups;
  `context_more(kind, item)` and `applies`; the lists `PATH`, `NEW`,
  `SESSION`, `DOCUMENT`, `TAB`; test-only `entries` and `more`);
  `tui/menus.rs` (`Entry`: command, separator, More…; `MORE`;
  `ContextMenu` holds `kind` and `entries`, with `new`,
  `first_available`, `commands`, `current`; `step` and `scroll_to` skip
  separators; `render` draws separators as a rule in `text.muted` and
  More… last, recording no hit on a separator); `tui/actions.rs`
  (`context_kind`: an open file's text by its presentation;
  `open_context_as`; `open_more`; `open_commands` shared with
  `open_palette`; the Layout menu through `ContextMenu::new`; `check`'s
  doc names `applies`); `tui/app/mouse.rs` (`Hit::More`, its name "Every
  command on this …, in the palette"; `right_click` focuses the tab, view
  or group first and opens a tab's strip as `Kind::Tab`; a click on More…
  opens the palette); `tui/app/keys.rs` (Enter on More…); `tui/screen.rs`
  (hits and the selection's status line for entries).
- Tests added: `commands::tests::every_targets_menu_is_at_most_eight_entries_each_among_its_more`,
  `the_menus_follow_the_specs_table`;
  `menus::tests::a_context_menu_divides_its_groups_by_muted_lines_and_ends_in_more`;
  `app::tests::every_targets_context_menu_is_at_most_eight_entries_then_more_with_its_commands_only`
  (spec acceptance 1: every kind's menu opened, More… clicked, the
  palette's list exactly that target's commands),
  `a_right_click_focuses_its_panel_first_and_an_empty_areas_layout_opens_the_layout_menu`,
  `a_file_or_session_tabs_more_lists_rename_which_runs` (the finding);
  `tests/arrangement.rs` `a_right_click_in_an_unfocused_panel_focuses_it`
  (document text, then its tab, from the navigator).
- Test count: 966 before, 972 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (972);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass (warnings only); `cargo deny check licenses` pass.
- Existing tests changed, each because a context menu's entries changed:
  `commands::tests::context_menus_name_distinct_consequences` (replaced
  by the two above); `app::tests`
  `right_click_selects_the_row_under_the_pointer_then_opens_its_context_actions`
  (the session's seven entries, a separator, More… last),
  `menus_the_palette_and_review_scroll_their_lists_by_the_bar` (a page
  on, the selection never on a separator),
  `the_mouse_alone_opens_wheels_and_clicks_the_menu_the_palette_and_a_context_menu`
  (End clicked; Rename scrolls out),
  `a_tab_holds_one_view_and_a_saved_split_tab_restores_as_tabs` (the
  tab's More…), `the_layout_button_opens_the_layout_menu…`
  (`commands()`); `workspaces::manage::tests::a_band_offers_the_workspace_commands_and_settings_waits_for_021`
  (the table's groups); `sessions::tests::the_rows_context_menu_and_a_focused_terminal_offer_the_session_commands`,
  `entries::tests::files_and_folders_offer_the_file_commands_and_a_root_is_not_renamed`,
  `browse::tests` (two), `projects::tests` (three) and
  `editing::tests::right_click_selects_the_preview_block_so_its_menu_acts_on_it`
  (menu or More… lists); `tests/tui.rs`
  `a_right_click_selects_the_row_and_opens_its_context_menu` (Show
  changes through More…); `tests/arrangement.rs`
  `the_mouse_alone_wheels_and_clicks…` (the Phase 05 risk: README.md's
  tab menu, twelve rows at fourteen, wheeled from Close others to
  More…); captures 04 and 19 (the project's menu has Activate project,
  not Show changes) and 14 (New folder on the project through More…).
- Deviations: labels are the registry's, which the table shortens (New
  file here, Rename project…, Move panel to group, End agent or shell…);
  the session's Focus is Open, which shows and focuses its panel. A
  project's Files filter bar, not in the table, keeps a menu of its own
  (Show all files, Show changes, Show hidden files · New file here, New
  folder). More… lists every command that applies, the menu's own
  included, in the palette scoped `Commands › <target>` without the `>`
  prompt. A right-click on a tab, its `×` or its presentation control
  opens the Tab menu; on a document's text or view, its presentation's;
  on a terminal, the session's; on a group with nothing selected, Empty
  panel area. Ctrl+K . and Shift+F10 open the focused item's kind (a
  focused document's text). Applicability is the registry's
  (`context_more`, `applies`) by kind and item, `check` staying the
  runnable-now test. Text targets list New file here, New agent here and
  New shell here; where they act is Phase 07. The Projects `FILES` label
  stands for its project, whose menu has no New folder.
- Developer observations added to Phase 11: none.

## Phase 07 - New file, agent and shell from any panel

Goal: New file, New agent and New shell act in the clicked item's project and folder, or the active project, and explain a missing launch profile.

### Tasks
- [x] Places: a document's, session's or text target's project and folder;
      an empty area's the active project's first folder.
- [x] No profile of a kind: a dialog with `sessions::settings_file` for
      the workspace's host platform and an example entry to copy.
- [x] `tests/arrangement.rs`: New agent here from a document's right-click
      starts in its folder; New shell with no shell profile (a sandbox
      whose settings have none) shows the dialog.

### Acceptance criteria
- Spec acceptance 2's New agent here and how-to parts, end to end.

### Out of scope
- Opening the settings file (021).

### Risks / blockers
- The sandbox needs a settings variant without a shell profile.

### Notes
- The path is the default one; `SCRYNED_CONFIG` on the host is unknown.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 07 subagent). Drafts used:
none (questions 03 has nothing for this phase).

- Modules changed: `tui/places.rs` (`session_place`: the folder an agent
  or shell runs in, `liveCwd` else `cwd`, in its own project);
  `tui/model.rs` (`session_location`, shared by `session_path` and
  `session_folder`); `tui/actions.rs` (`place_of` takes sessions;
  `no_place`, each target's reason; New shell here no longer disabled
  with no shell profile; `profile_picker` opens the how-to dialog when
  the workspace has no profile of the kind); `tui/sessions.rs`
  (`example_profile`, `how_to_lines`, `App::how_to_add_profile`: Add a
  shell profile or Add an agent profile, the settings file for the
  daemon's platform, the example entry, Copy example (Enter) and Close);
  `tui/editing.rs` (`Answer::Copy`); `tui/commands.rs` (an agent's or
  shell's More… lists New file here, New agent here, New shell here);
  `integration-tests/src/sandbox.rs` (`Sandbox::without_a_shell`,
  `Profiles::NoShell`); `captures/19-overlays.capture` (`add-a-profile`).
- Tests added: `sessions::tests::new_file_agent_and_shell_act_in_the_items_folder_and_project_or_the_active_projects`
  (red before `session_place`), `with_no_profile_of_a_kind_new_shell_or_new_agent_says_how_to_add_one`;
  `tests/arrangement.rs` `new_agent_here_from_a_documents_right_click_starts_in_its_folder`
  (the status line names the focused agent's folder, atlas/docs, from the
  daemon's session row), `new_shell_with_no_shell_profile_says_how_to_add_one`.
- Test count: 972 before, 976 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (976);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass (warnings only); `cargo deny check licenses` pass.
- Existing tests changed, each because the behaviour changed:
  `sessions::tests::new_agent_lists_every_agent_profile_and_last_how_to_add_one`
  (its no-agent-profile part, a picker holding only Add an agent, is now
  the dialog, in the new test); `tests/tui.rs`
  `an_agent_started_here_is_answered_in_its_terminal_and_a_second_client_never_resizes`
  (New shell here with no shell profile runs and opens the dialog, where
  it was disabled); capture 19 gains a capture at its end.
- Deviations: the dialog is a question dialog (`Input → Question`); Copy
  example copies as Copy path does (the clipboard for a workspace on this
  machine, else OSC 52). It says to restart scryned, which reads its
  settings at start, names `SCRYNED_CONFIG` as the other place, names both
  platforms' files when the daemon's platform is not known, and for an
  agent says to list the default Shell beside the entry when the file has
  no `profiles` yet. With profiles, New agent here's last row, Add an
  agent, stays. An agent's or shell's own menu keeps the table's entries;
  its More… gains the three New commands (spec Context menus 2). A
  session under No project starts things in no project, not the project
  holding its folder; a session whose folder has a non-UTF-8 name has no
  place. An empty area with no active project disables them with
  "activate a project first".
- Developer observations added to Phase 11: none.

## Phase 08 - Review captures

Goal: captures show a context menu, the status line buttons, tab overflow and a maximized group in three themes, and the coverage test lists 019's rows.

### Tasks
- [x] Scripts `28-context-menus` (file, tab, empty area, More…, a
      disabled row hovered), `29-layout` (status line buttons, the Layout
      menu, a maximized group), `30-tab-overflow`; each in
      `tests/captures.rs`.
- [x] `WIDGETS` gains 019's five Values rows; the coverage test reads 019's
      table too.
- [x] `16-documents-focused` draws the Layout button; fix differences
      from the mockup in 019's elements.

### Acceptance criteria
- Spec acceptance 5 as the coverage test.

### Out of scope
- Visual judgment (Phase 11).

### Risks / blockers
- None known.

### Notes
- `SCRYNE_CAPTURES` per `captures/README.md`.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 08 subagent). Drafts used:
questions 03, 2 and 3 (the tab's and the text's menus as Phase 06 drew
them).

- Modules changed: `integration-tests/captures/28-context-menus.capture`
  (new, 172 × 36: a file's menu, its first entry's description in the
  status line; its More…; an unchanged file's Show changes, disabled,
  hovered and clicked; a tab's, Preview text's and an empty area's
  menus), `29-layout.capture` (new, 172 × 36: the status line buttons, ⊞
  Layout hovered, the Layout menu, Documents maximized with its restore
  mark plain and hovered, Join disabled on the navigator, Close area's
  picker), `30-tab-overflow.capture` (new, 120 × 32: four kept tabs
  overflowing with caps, a cap hovered, scrolled by `‹`, Go to tab,
  Close others asking about two drafts); `16-documents-focused.capture`
  (its comment; waits for `⊞ Layout    Ctrl+K  Commands   Ctrl+P
  Palette` before `screen`); `27-ascii-navigator.capture` (a context menu
  in `ascii` at 140 columns: `More...` and the `#` Layout button, Phase
  04's ellipsis finding); `integration-tests/tests/captures.rs` (the three
  scripts; `WIDGETS` gains Context menu, Menu and palette row, Status line
  buttons, Tab overflow and Maximized group; `ARRANGEMENT`, 019's menus,
  pickers and dialogs from Phases 02, 03, 06 and 07; the coverage test
  reads 019's Values table).
- Tests added: `captures::context_menus`,
  `layout_button_menu_and_maximize`, `tab_overflow_and_tab_commands`,
  `context_menus_the_layout_button_tab_overflow_and_a_maximized_group_have_review_captures`
  (spec acceptance 5). `every_widget_state_has_review_captures_in_three_themes`
  reads 019's table (red before the five rows were mapped);
  `each_built_in_theme_has_the_documents_focused_screen` checks 16 waits
  for the Layout button.
- Test count: 976 before, 980 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (980);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass (warnings only); `cargo deny check licenses` pass.
- Existing tests changed: none (16 and 27 gained steps; 27's
  `navigator` capture is unchanged).
- Mockup: 16's status line matches the v3.1 Documents-focused screens in
  each theme (⊞ at the same offset from the keycaps, `button` on the
  raised surface); the only difference is the spec's `Ctrl+P Palette`
  where the mockup has `F1`. No other 019 element is in the mockup, so
  nothing was fixed.
- Deviations: the disabled row hovered is an unchanged file's Show
  changes (a short target, so its reason fits the status line), not the
  tab's Close others, whose target is long. The Status line buttons row
  reuses `08-hover` `keycap-hover` for a keycap hovered.
- Findings for Phase 09/10 (not fixed here, outside this phase's tasks):
  a tab's, a document text's, the Layout menu's and Go to tab's target
  name an open file by its absolute path (`alpha › /tmp/…/atlas/README.md`,
  `actions.rs` `breadcrumb`, `Item::File`), where a file row's menu says
  `alpha › atlas › README.md`, so the status line cuts the row's
  description; in `ascii` the status line's `Input →` and breadcrumbs'
  `›` are still East Asian ambiguous-width characters.
- Developer observations added to Phase 11: none (the 019 captures
  against the mockup are already listed).

## Phase 09 - Walkthrough and docs

Goal: `docs/tui-walkthrough.md` covers 019 with scenarios that run against a scratch sandbox, and the docs match what shipped.

### Tasks
- [x] Scenarios: context menus and More…; the status line's descriptions;
      the mouse alone through Ctrl+K and the palette; Layout button, Join,
      Maximize, Close area; tabs (overflow, Go to tab, middle click, one
      Close); New agent here from a document; Go to attention. Rewrite 3.2
      and 3.4.
- [x] Update `docs/tui-design.md` (context actions, Arrangement, menus) and
      `tui/mod.rs`'s module table.
- [x] Run every scenario against a scratch sandbox through the terminal
      driver, never the developer's own; list findings.

### Acceptance criteria
- Every scenario runs as written.

### Out of scope
- Getting-started guide (022).

### Risks / blockers
- None known.

### Notes
- Follow 018 Phase 11's way of running scenarios.

### Evidence
- Files changed: `docs/tui-walkthrough.md` (new Scenario 14, 14.1–14.7:
  context menus and More…, the status line, the mouse alone at 100×14,
  the Layout button, tabs, New file/agent/shell from any panel, Go to
  attention and quitting; 3.2 and 3.4 rewritten; "How to find commands";
  3.3, 3.5, 4.3, 4.4, 6.2, 6.4, 9 intro, 9.1, 9.3, 9.4, 9.6, 9.7, 10.2,
  11.1, 11.2, 12.1, 13.1, 13.6, 13.7, 13.8 brought up to 019: Close,
  More…, reasons and footers now in the status line, the `⊞ Layout`
  button, the band and folder menus), `docs/tui-design.md` (Context
  actions table, Join, Maximize, Close area per project, the Layout
  button, menu rows and the status line, Go to tab, direct bindings,
  tab strip, overflow and Arrangement rows), `tui/mod.rs`'s module table
  (019 phase tags).
- How the scenarios ran: a throwaway `#[ignore]` integration test drove a
  `Tty` running `/bin/sh` from a fake repo root whose
  `scripts/tui-sandbox.sh` wrapped the real one with a scratch `--dir`,
  so each scenario's commands ran verbatim; keys, clicks, the wheel,
  drags and resizes went through the terminal driver. The test was
  deleted afterwards and no scratch daemon was left running. Scenarios
  run: 3.2–3.5, 4.3, 4.4, 9.1, 9.3, 9.4, 9.7, 11.1, 11.2, 12.1, 13.1, 13.6,
  13.7, 13.8 step 5, 14.1–14.7, and an `ascii` run; texts were corrected
  to what the runs showed.
- Findings for Phase 10 (019's own):
  1. Confirmed: the targets of a tab, a document's text, the Layout menu,
     the Ctrl+K menu, Find file and Go to tab name an open file by its
     absolute path (`alpha › /tmp/…/atlas/README.md`); the tab and text
     menus and the Ctrl+K menu stretch to that title, nearly full width,
     and the status line cuts row descriptions.
  2. Confirmed: in `ascii` the status line's `Input →` and a context
     menu's title `alpha › atlas › README.md` still use `→` and `›`.
  3. A notice from a refused click (`Save: select an open document
     first`) stays after the list closes, until Esc with nothing open, and
     leads the status line, so at about 100 columns the hovered row's
     description or reason is cut away entirely (spec Menus 4).
- Readings, not findings: the caps can scroll the active tab out of view
  (Phase 03 reveals it only on selection; spec Tabs 1 says "always");
  a hovered disabled row loses its `text.disabled` look in `terminal`;
  Split right on a one-tab layout group leaves it empty (Phase 01).
- Outside 019 (to 020–022): the atlas row reads `? 2` with one agent
  needing input and one done; two agents' tabs both read `Fixture agent ·
  atlas`; with the shell profile removed a lost shell row reads `❯ sh`;
  Attention's `? input` stays for a lost session.
- Tests: none added. Test count 980 before, 980 after.
- Checks: fmt ok; clippy ok; `cargo test --workspace` 980 passed; wasm32
  protocol and client builds ok; Windows clippy and build ok; `cargo
  audit` ok (warnings only); `cargo deny check licenses` ok.
- Deviations: Copy path, Copy example, Copy relative path, Open in
  default app and Show in file manager were not run, since they touch the
  developer's clipboard and desktop; their menus and reasons were. 6.2,
  6.4, 9.6 and 10.2 changed only a command's name (Close) and were not
  rerun. Drafts used: 019 questions 03, items 1–5.
- Developer observations added to Phase 11: none.

## Phase 10 - Findings from Phase 09

Runs before Phase 11, which stays deferred. Takes the Phase 09 findings
that are 019's own; tasks are filled in when Phase 09 reports.

Goal: arrangement, menus and tabs behave as the walkthrough describes.

### Tasks
- [x] An open file's target names it relative to its project
      (`alpha › atlas › README.md`) in a tab's, a document text's, the
      Layout menu's, the Ctrl+K menu's, Find file's and Go to tab's
      breadcrumb, so those menus are no wider than their rows (Phase 09
      finding 1; `actions.rs` `breadcrumb`, `Item::File`).
- [x] In `ascii`, the status line's `Input →` and breadcrumbs' `›` use
      ascii (`->`, `>`) (Phase 09 finding 2).
- [x] While a list is open, the hovered or selected row's description or
      reason is never cut away by an earlier notice: a notice from a
      refused click clears when the list closes, or yields its place
      (Phase 09 finding 3; spec Menus 4).

### Acceptance criteria
- One test per task, red before the fix.

### Out of scope
- Findings outside 019's work (routed to a later spec).

### Risks / blockers
- None known.

### Notes
- None.

### Evidence

Implemented 2026-12-10 (implement-spec, Phase 10 subagent). Drafts used:
none new (questions 03 as earlier phases used them).

- Modules changed: `tui/actions.rs` (`breadcrumb`: an `Item::File` is
  named through `place` as workspace › project › path under its root, as
  a Files row is; a file under no root keeps its host path);
  `tui/chrome.rs` (`spelled`, so `fit_end` and every title and status
  line: `›` is `>` in `ascii`); `tui/screen.rs` (`Input ->` in `ascii`;
  `shown_notice`: while a list is shown, a notice gives way to the row
  the list names unless it is that list's own notice about that row;
  `named_row`); `tui/app.rs` (`list_notice`, `notify_in_list`,
  `settle_list_notice`: a list's own notice clears once no list is open,
  after each key and mouse event); `tui/app/keys.rs` and
  `tui/app/mouse.rs` (the refusals in the Ctrl+K menu, a context menu and
  a picker, by click or Enter, and a browsed menu's invalid key, go
  through `notify_in_list`, the list reopened first); `tui/mod.rs` (module
  table, 019/10); `integration-tests/captures/27-ascii-navigator.capture`
  (waits for `Input -> Context actions · target alpha > atlas`);
  `docs/tui-walkthrough.md` (2.1, 14.1 steps 5–6, 14.2 steps 2–4, 14.5
  step 4); `docs/tui-design.md` (glyph sets, breadcrumbs, menu rows).
- Tests added (`tui/app/tests.rs`), each red before its fix:
  `an_open_files_target_names_it_under_its_project_not_by_its_host_path`
  (finding 1), `in_ascii_the_status_lines_input_arrow_and_breadcrumbs_are_ascii`
  (finding 2),
  `a_notice_never_cuts_away_an_open_lists_row_and_a_refused_clicks_clears_with_the_list`
  (finding 3, at 100 columns; the palette part at 150, where its longer
  target leaves the row room).
- Existing tests changed: `arrangement::the_mouse_alone_wheels_and_clicks_the_menu_the_palette_and_a_context_menu`:
  the Ctrl+K menu, titled `alpha › atlas › README.md`, is now as narrow
  as its rows and no longer reaches over the document, so the wheel turns
  over its rows (the navigator behind, checked unmoved) rather than at
  the document's text.
- Test count: 980 before, 983 after.
- Checks: `cargo fmt --check` pass; `cargo clippy --workspace
  --all-targets -D warnings` pass; `cargo test --workspace` pass (983);
  both wasm32 builds pass; Windows cross clippy and build pass; `cargo
  audit` pass (warnings only); `cargo deny check licenses` pass.
- Deviations: finding 3 takes both remedies the task names: a refused
  click's notice clears when its list closes, and while a list is shown
  any other notice (one from before it opened, or a refusal about a row
  no longer named) gives way to the named row's description. A
  `›` anywhere drawn through `chrome::fit_end` is `>` in `ascii`, so a
  picker's selected-row caret is `>` there too, as the navigator's
  already was. The walkthrough's changed steps were not rerun through the
  terminal driver; the tests above cover what they describe.
- Developer observations added to Phase 11: none.

## Phase 11 - Developer testing

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

Goal: the developer records the observations no test can make.

### Tasks
- [ ] Middle click, right-click and the wheel over menus in Ghostty,
      Windows Terminal and the macOS terminals. Not automated: the
      emulator's mouse reporting is outside the test PTY.
- [ ] The `⊞` and restore glyphs with the Nerd font. Not automated: glyph
      rendering depends on the emulator and font.
- [ ] The 019 captures against the mockup per theme. Not automated:
      visual judgment.
- [ ] Chosen fixes go to the next daily-use spec not yet planned.

### Acceptance criteria
- Every observation is marked passed, failed or deferred by the developer.

### Out of scope
- Fixes (routed to later specs).

### Risks / blockers
- None.

### Notes
- Review captures: `SCRYNE_CAPTURES` per `captures/README.md`.

## Phase 12 - Questions 03 decisions

Runs before Phase 11, which stays deferred. Checks the requirements
`019-arrangement-questions-03.md` folded into the spec, and Tabs 1 as it
now agrees with 017's tab overflow, against the code and its tests;
questions 1, 2 and 5 and Tabs 1 already hold, and question 3 is 020's.

Goal: a test pins what Layout 5 keeps one per client and leaves unsaved.

### Tasks
- [x] Layout 5 (question 4): a test checks that the named layout, its
      sizes and splits stay as they are when the active project changes
      and after a restart with another project active, and that Maximize
      is neither in the saved state nor restored.

### Acceptance criteria
- The new test passes; nothing else changes.

### Out of scope
- Cut, Copy, Paste and Copy as Markdown in context menus: 020 adds the
  selection they act on and owns them.

### Risks / blockers
- None.

### Notes
- `persist.rs` `State` has one `layout`, `definition` and `splits`, and no
  Maximize field.

### Evidence

- **Audit.** Question 1 (Layout 2): `tui/layout.rs` `Live::join`,
  `neighbour`; `tui/app/focus.rs` `join`, `join_group` (placements move),
  `tidy`; `tui/actions.rs` Join's reason;
  `layout::tests::{joining_a_split_a_layout_group_and_a_nested_box_keeps_a_valid_tree,
  the_neighbour_is_before_else_after_and_never_the_navigator}`,
  `app::tests::{join_puts_the_tabs_after_the_neighbours_and_focuses_it,
  dragging_out_a_groups_last_tab_joins_it_away_but_never_the_navigators,
  join_from_the_layout_menu_joins_the_focused_group_into_its_neighbour}`.
  Question 2 (Layout 1): `tui/commands.rs` `LAYOUT`, `TAB`,
  `context_more`; `commands::tests::the_menus_follow_the_specs_table`,
  `app::tests::a_file_or_session_tabs_more_lists_rename_which_runs`.
  Question 3 (Context menus 5): superseded by 020, whose selection puts
  Cut, Copy and Paste in Source text and Copy in Preview, Diff and
  terminals (`commands.rs` `CLIPBOARD`, `context`). Question 4 (Layout 4,
  5): `layout.rs` `hidden_in`, `persist.rs` `ClosedAreas`;
  `app::tests::{closed_areas_are_kept_per_project_and_return_when_something_routes_there,
  hidden_areas_saved_before_019_load_as_the_client_wide_set}`; the gap
  was the layout kept one per client and Maximize left unsaved. Question
  5 (Context menus 6): `focus.rs` `open_to_side`, `actions.rs`
  `file_changed`, `show_file_changes`;
  `app::tests::open_to_the_side_opens_right_of_where_it_would_open_or_splits_one_off`,
  `browse::tests::reveal_in_files_selects_a_file_once_listed_and_show_changes_opens_a_changed_one_in_diff`.
  Tabs 1: `tabstrip.rs` `Strips::fit`, `reveal`;
  `tabstrip::tests::an_overflowing_strip_scrolls_to_a_new_selection_and_the_caps_scroll_it`,
  `tests/arrangement.rs` `tabs_that_overflow_scroll_by_their_caps_and_go_to_tab_switches_across_groups`
  (the caps leave tasks.py out of view; Go to tab scrolls it back).
- **Modules changed.** None; a test only.
- **Tests added:** `app::tests::the_layout_its_sizes_and_splits_are_one_per_client_and_maximize_is_not_saved`.
  It passed at once: the code already held what it checks.
- **Test count:** 1302 before, 1303 after, 0 failed, 0 ignored. No
  capture or doc changed.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.** None.
- **Developer observations added to Phase 11:** none.
