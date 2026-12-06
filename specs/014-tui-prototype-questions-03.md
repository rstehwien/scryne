# 014-tui-prototype questions 03

From the Phase 08 findings in the [plan](014-tui-prototype-plan.md#findings)
and the [Visual design](../docs/tui-design.md#visual-design) draft, whose
open questions V1–V10 moved here (questions 19–28). Decided already: daily
use is the next spec, and 014 takes no new features. Folded 2026-12-06
into the spec, plan Phase 09, `docs/tui-design.md` and `TODO.md`; every
question was answered.

## Scope

Checked: the Phase 08 findings; `TODO.md` (TUI prototype workstream,
Worktrees, CLI sessions); 015 is file operations, so daily use is likely 016.

1. Which findings does 014 Phase 09 fix?

   | Finding | Phase 09 fix |
   | --- | --- |
   | Legacy keys lose Shift; Ghostty keeps history keys | Keyboard disambiguation and history view (already tasks) |
   | Palette hard to reach | Ctrl+P palette (question 4) |
   | Source, Preview and Diff not seen as clickable | Draw the strip as tabs, clickable, with hover |
   | Right-click block edits do nothing | Right-click selects the block or row under the pointer first; a refusal also shows in the menu's place |
   | New shell here: blank `>` line over a `>` row | A picker with one choice runs it; the filter prompt gets its own glyph |
   | Shell tab titles show full paths | Tab title is the profile name and last folder |
   | Shell and Session both used | Labels say Agent and Shell (question 5) |
   | No source code in the fixtures | Add a Rust and a Python file to `scripts/tui-fixtures/repo` |

   **Recommendation:** these eight; everything else goes to the daily-use
   spec or a later spec (questions 2, 3). Each is a small change to what 014
   built. If wrong: Phase 09 grows toward the daily-use spec and delays it.
   
  > Decision: accept recommenations.  The Source/Preview/Diff may need a slightly different style from a tab.  Tabs imply to me the ability to close, drag, etc.  The source/preview/diff is more like a `segmented control` or `button group`.  For extra controls like this we want to style them to be thin, like a single row, but distinct enough to be clearly a control not just text.  It wasn't any discussion on how to make workspaces distinct from the projects and folders under them.  Is it just glyphs or do we plan to have a different look like accordion vs tree?
  
2. What does the daily-use spec cover?

   | Area | Contents |
   | --- | --- |
   | Visual design | Style roles, themes, tabs, dividers, drop zones, scrollbars, hover, icons (questions 19–28) |
   | Navigator | One Files tree with filters; names, not paths; workspace and project bands |
   | Management | Add, rename and remove workspaces, projects and project folders |
   | Agents and shells | Names, End, Remove |
   | Files | New file as scratch until saved; scratch documents |
   | Previews | Images, media thumbnails, PDF, archives, JSON/YAML/CSV |
   | Menus and tabs | Shorter context menus; tab overflow |
   | Startup | Terminal check (questions 6–8); empty start |
   | Daily-use list | Arrangements, attention, Markdown preview, focus mode, follow mode, editing with highlighting |

   **Recommendation:** this table, as the spec's first draft. If wrong: the
   spec is drafted from the findings alone and these decisions come back as
   its questions.
   
   > Decision: accept recommendation

3. Which work waits for its own later spec?

   | Spec | Contents |
   | --- | --- |
   | Markdown | Hybrid editing (edamame, markdown-reader); Mermaid as text or themed images |
   | Code editing | Editor quality for small and large edits; completion later |
   | Git and worktrees | `git.write-v1`: Create worktree across every project folder, its link to the original project, Finish |
   | Agent conversations | List a tool's past conversations, start an agent from one, reopen the latest rather than the original |
   | Split tabs | Separator line and sizing for views inside a tab |

   **Recommendation:** these five, each a `TODO.md` entry. The GPUI client's
   reopening of the original conversation is recorded there too. If wrong:
   the daily-use spec absorbs one of them and grows past one cycle.
   
   > Decision: Accept recommendation.  Splits can be removed until they have their own deficated spec (better no split than a bad split, tabs are good enough for daily use).  Git functionality can go beyond just worktrees. For the dialy use having git status clearly indicated in the folder tree and the ability to filter the folder tree to only show changed and git operations require a terminal panel is sufficient.  Later a more complete git interaction can be added so you don't need to go to a terminal window as much.

## Keys and naming

Checked: `tui/commands.rs` bindings; `tui/palette.rs`; Fresh
`docs/features/command-palette.md`.

4. How does Ctrl+P work?

   **Recommendation:** Ctrl+P opens the palette with `>` typed, listing
   commands; deleting `>` makes it Find file, as in Fresh. Ctrl+K's root
   gets a Command palette row. F1 and Ctrl+Shift+P stay aliases. If wrong:
   Ctrl+P stays Find file and the palette is reachable only by F1 and
   Ctrl+K, which is hard in Ghostty on a Mac.
   
  > Decision: accept recommendation

5. What are agents and shells called together?

   **Recommendation:** the UI says Agent and Shell, never Session. Commands
   that act on either name the target ("End shell"); the navigator groups
   them as Agents and Shells. Protocol and code keep `session`. If wrong:
   "session" stays the umbrella word in the UI and readers keep meeting
   three names.
   
  > Decision: What about separate groups for Agents and Shells and don't show empty groups (including files/folders).  If you need to add something that doesn't have a group yet, the project menu/commands would always allow adding a new agent, shell, or file/folder.

## Terminal support

Checked: `tui/mod.rs` startup (graphics detection already queries the
terminal); Fresh `services/terminal_modes.rs`; `docs/tui-design.md`
collisions tables.

6. What happens in a terminal without the kitty keyboard protocol?

   **Recommendation:** Scry runs, and says so once. Its startup query adds
   the kitty keyboard query beside the graphics one, so no extra wait; when
   unsupported, a one-time notice names the keys that will not work and the
   recommended terminals, and About keeps the line. Refusing to run would
   lock out tmux, the Linux console and SSH from a borrowed machine, where a
   working Ctrl+K menu still beats nothing. If wrong: Scry refuses to start
   and tells the user to use a recommended terminal or the desktop client.
   
  > Decision: accept recommendation

7. What does Scry promise about terminals?

   **Recommendation:** the README and `scry tui --help` name the recommended
   setup: Ghostty, kitty, WezTerm or iTerm2 with a Nerd Font such as
   `JetBrainsMono Nerd Font Mono`, images on. Others work with less. Each
   listed terminal is checked with `scripts/keyprobe.py` first. Unicode and
   ASCII glyph sets stay, but new icons are designed for Nerd only, with a
   generic fallback. If wrong: every new icon needs three designs.

  > Decision: accept recommendation

8. Should the first-start check include an image?

   **Recommendation:** yes. Beside the glyph samples it draws a small image
   with the detected protocol and asks whether it shows; "no" turns images
   off, which a setting can undo. Remote desktop and tmux can hide images the
   detection believed in. If wrong: images follow detection alone, and a
   blank area is the only sign.

  > Decision: accept recommendation

## Navigator and management

Checked: `docs/tui-design.md` Navigator (Sessions, Changes, Files, Scratch);
`tui/navigator.rs`; spec 007's Files tree; `docs/scryned-protocol.md`
(projects hold several roots).

9. How do Changes and Files combine?

   **Recommendation:** one Files tree per project with Git status on each
   entry, and a filter bar: All, Changed, and a name filter. Changed shows
   only changed files and their folders. The Changes section goes. If wrong:
   the sections stay and the tree gets status only.

  > Decision: accept recommendation
  
  > Note: even when not in changed only mode, the changed files should be indicated by color (new/changed)

10. How are long paths shown?

    **Recommendation:** rows and tab titles show the last folder or name;
    the full path shows in the status line on selection or hover and in Copy
    path. Two items with one name get their parent folder added. If wrong:
    paths cut from the left, keeping the end visible.

  > Decision: accept recommendation

11. What can be managed from the TUI?

    **Recommendation:** add, rename and remove workspaces (connection
    profiles), projects and project folders, from right-click and the
    palette. Removing asks for confirmation naming what it affects: a
    project's removal affects every client, deletes no files and ends no
    sessions without saying so. If wrong: management stays in the `scry`
    CLI and the TUI only browses.

  > Decision: accept recommendation

12. How does an agent or shell go away?

    **Recommendation:** End terminates it, with confirmation while it runs;
    Remove clears an exited one from the navigator; Rename sets its name,
    shown in tabs. If wrong: exited sessions linger until the daemon prunes
    them.

  > Decision: accept recommendation

13. How should New file behave?

    **Recommendation:** New file opens an untitled scratch draft without
    asking a name. The first Save asks for the name, starting in the folder
    where New file was run, and the file then shows in the tree. Is this
    what you expected? If wrong: keep asking the name first (as now) and
    show the unsaved file in the tree marked as a draft.

  > Decision: accept recommendation.  this is more like what I recommended

14. How are context menus kept calm?

    **Recommendation:** at most about eight entries for the target, in
    groups with separator lines, then "More…" opening the palette filtered
    to that target. If wrong: every applicable command, grouped.

  > Decision: accept recommendation

15. What happens when tabs do not fit?

    **Recommendation:** arrows at the strip's ends scroll it, the active tab
    stays visible, and a Go to tab palette command lists all. If wrong: tabs
    shrink to their icons first.

  > Decision: accept recommendation

16. Is block editing in Markdown wasted if hybrid editing comes?

    **Recommendation:** no. Toggle checkbox, Add comment and Reply become
    commands on the block under the cursor in hybrid mode, and the block
    targeting carries over. Keep them; hybrid editing is the Markdown spec's.
    If wrong: freeze block edits now and spend nothing more on them.

  > Decision: accept recommendation

17. Is panel arrangement discoverable enough?

    **Recommendation:** no; the daily-use spec adds a Layout button in the
    status line (Switch layout, Split right, Split down, Join) and a tab
    right-click with the same entries. Join merges a group into its
    neighbour, which today happens only by emptying it. If wrong: the
    menus stay as they are.

  > Decision: accept recommendation
  
  > Note: Fresh and the GPUI version of scryne have the ability to expand/collapse panel (seems like it fills all the space except for what would be our project/attention panel).  We can consider something similar.

18. Do split groups need an Unsplit?

    **Recommendation:** yes, as Join in question 17, also offered when
    dragging a group's last tab out. If wrong: emptying a group stays the
    only way, documented in Help.

  > Decision: accept recommendation

## Visual design

Checked: `docs/tui-design.md#visual-design`; Fresh themes; `ratatui-themes`
0.4.0; `two-face`.

19. V1 Default theme?

    **Recommendation:** a neutral dark RGB theme when truecolor is reported,
    `terminal` otherwise; one palette command switches. If wrong: default to
    `terminal` so Scry matches the terminal's theme until the user picks one.

  > Decision: accept recommendation

20. V2 Theme sources?

    **Recommendation:** Scry's own roles and theme files; adapt Fresh's
    themes for the chrome roles, and take palette values from
    `ratatui-themes` only where Fresh lacks a theme. `opaline` is more engine
    than Scry needs. If wrong: depend on `ratatui-themes` directly and derive
    roles from its seven colours, accepting fewer shades.

  > Decision: accept recommendation

21. V3 Syntax colours?

    **Recommendation:** each built-in theme names a `two-face` syntax theme;
    `terminal` keeps the ANSI one. If wrong: ANSI syntax under every theme,
    which can clash with RGB backgrounds.

  > Decision: accept recommendation

22. V4 Borders?

    **Recommendation:** no full boxes: a title row, background shade and
    single-cell dividers, with the accent on the focused panel's title and
    edge. Saves two columns and rows per panel. If wrong: rounded single-line
    boxes (lazygit), muted when unfocused.

  > Decision: accept recommendation

23. V5 Git status in the tree?

    **Recommendation:** status letters coloured by role, as spec 007 and the
    GPUI client do, with folders above a change marked. If wrong: an icon
    per status.

  > Decision: accept recommendation

24. V6 File-type icons?

    **Recommendation:** yes, in the tree, tabs and Find file. If wrong: the
    generic file icon everywhere.

  > Decision: accept recommendation

25. V7 Hover?

    **Recommendation:** hover highlight on every control and row, and its
    name in the status line, redrawing only when the hovered target changes.
    If wrong: hover on dividers, tabs and buttons only.

  > Decision: accept recommendation

26. V8 Media previews?

    **Recommendation:** the daily-use spec, with thumbnails made by the
    daemon on request; nothing in 014. If wrong: a later previews spec.

  > Decision: accept recommendation

27. V9 Empty start?

    **Recommendation:** the daily-use spec adds `--empty` to
    `scripts/tui-sandbox.sh` (daemons running, no workspaces or projects) and
    a walkthrough scenario. If wrong: empty states are designed on paper
    first.

  > Decision: accept recommendation

28. V10 Where the visual work lands?

    **Recommendation:** all of it in the daily-use spec; Phase 09 makes only
    question 1's fixes. If wrong: roles, the `terminal` theme and one dark
    theme come to Phase 09, delaying handoff.

  > Decision: accept recommendation

