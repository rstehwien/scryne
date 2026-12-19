# Spec 017-visual-design: style roles, themes and chrome that looks like controls

## Goal

`scry tui` draws every cell through named style roles, switches between
built-in and user themes from the palette, and draws its chrome as a modern
minimalist workbench: title rows and shades instead of boxes, tabs that look
like tabs, dividers that look draggable, scrollbars wherever content scrolls,
hover on every control and row, and file-type icons. Commands, layout and
keys do not change.

[TUI design](../docs/tui-design.md#visual-design) holds the widget and icon
tables this spec builds; the values below are the ones the code must match.
The [v3.1 mockup](../prototypes/scry-design-v3/README.md) draws them; its
`.txt` screens give exact characters.

## Values

| Element | Draw | Roles | States |
| --- | --- | --- | --- |
| Panel | No box. The navigator and Attention have a title row on `surface.strip` and sit on `surface.navigation`; a group with tabs has no title row, its tab strip serves as its title, and its content sits on `surface` | `title`, `title.focused` | normal, focused (title in `title.focused`), stale (`text.muted` title, `workspace.disconnected` mark) |
| Group divider | One cell between groups: `─` `│` | `divider`, `border.focused`, `divider.hover` | normal; the edges of the focused group are heavy (`━` `┃`, joined with `┨` `┡` `┩`) in `border.focused`; hover; dragging (live resize). In the `ascii` set the focused edges are `=` and a bold `|` |
| Title row | Name left; counts and toggles right-aligned | `text.muted` | normal, focused |
| Tab strip | One row on `surface.strip`; one cell between tabs; each tab has its icon, name and close; the group's name right-aligned | `tab.*` | active in the focused group (`border.focused` background, `text.on-accent`), active in an unfocused group (`surface.selected`, bold), inactive (`text.muted`), hover, temporary (italic), dragging |
| Tab close | `×` on every tab; a modified tab shows `●` in its place | `tab.close.hover`, `tab.modified` | normal, hover (pill), pressed |
| Overflow | `‹` `›` at the strip's ends when tabs do not fit; a click scrolls the strip one tab and may scroll the active tab out of view; whenever a group's selected tab changes, its strip scrolls just enough to show it | `button`, `button.hover` | shown only on overflow |
| Presentation row | One row under a document's tabs: a segmented `Source │ Preview │ Diff` with each segment's icon, then three blank cells and the document state, then at the right the language chip, the encoding and line ending only when they are not UTF-8 and LF, and the cursor's `line:column`. When the group is too narrow, the row drops, in order until the state fits: the `line:column`, the encoding and line ending, the language chip, then the segments' icons, with two cells before the state | `surface.selected` segments and chip, `text.muted` state | active segment (`border.focused` background in the focused group, `text.soft` otherwise, `text.on-accent` text), hover, unavailable (`text.disabled`, reason on hover) |
| Line numbers | Right-aligned gutter in Source; the cursor's line on `line.current` with its number in `text` | `gutter`, `line.current` | normal, current |
| Scrollbar | Vertical: one column at the content's right edge. Horizontal: one row at the content's bottom edge. Background colours only | `scrollbar.track`, `scrollbar.thumb`, `scrollbar.thumb.hover` | shown only on overflow; thumb in `border.focused` when its group is focused; thumb hover, dragging |
| Drop zone | Wash plus border over the target while dragging a tab | `dropzone`, `dropzone.border` | edge band 25 % of the group (split), centre (move), tab strip (insert mark) |
| Menu, palette, dialog | Raised surface with a strip title and a one-cell shadow below and right; everything behind it blends 40 % toward `surface` | `surface.raised`, `surface.selected`, `match` | item normal, hover, selected, disabled (`text.disabled`, reason in the status line) |
| Button | `[ Label ]` | `button`, `button.hover`, `button.default` | normal, hover, pressed, default, disabled |
| Keycap | The key on `surface.selected` in `text.accent`, its label after it in `text.muted` | `surface.selected`, `text.accent` | normal, hover |
| Session footer | Bottom row of a terminal or agent view, right-aligned: control state, size, `Ctrl+K commands` | `surface.strip`, `text.muted` | free, held here, held elsewhere |
| Status line | One row on `surface.strip`: `Input → target · project · workspace`, then the selection's full path in `text.disabled`; keycaps and buttons at the right | `text.muted`, `text` for the target | notice, hover name, input destination, mode |

Drag threshold: 3 cells. Hover redraws only when the hovered target changes.

## Style roles

1. Every cell is styled through one of these roles; no widget names a colour.
   One module maps roles to styles.

   | Group | Roles |
   | --- | --- |
   | Surfaces | `surface`, `surface.navigation`, `surface.raised`, `surface.strip`, `surface.hover`, `surface.selected` |
   | Text | `text`, `text.soft`, `text.muted`, `text.disabled`, `text.accent`, `text.on-accent` |
   | Structure | `border`, `border.focused`, `divider`, `divider.hover`, `title`, `title.focused` |
   | Tabs | `tab.active`, `tab.active.unfocused`, `tab.inactive`, `tab.hover`, `tab.close.hover`, `tab.modified` |
   | Controls | `button`, `button.hover`, `button.default`, `input`, `input.selection`, `match` |
   | Scrolling and drag | `scrollbar.track`, `scrollbar.thumb`, `scrollbar.thumb.hover`, `dropzone`, `dropzone.border` |
   | Text views | `cursor`, `selection`, `search.match`, `gutter`, `line.current` |
   | Git | `git.added`, `git.modified`, `git.deleted`, `git.renamed`, `git.untracked`, `git.conflict`, `git.ignored`, `diff.added`, `diff.removed`, `diff.word` |
   | Attention | `attention.input`, `attention.error`, `attention.finished`, `attention.review`, `attention.running`, `attention.stale` |
   | Workspaces | `workspace.connected`, `workspace.disconnected`, `workspace.route` |

2. A theme gives each role a foreground, background and modifiers. A role a
   theme leaves out takes its group's first role.

## Theme colours

From the mockup's screens and its [review notes](../prototypes/scry-design-v3/docs/scry-tui-design-review.md)
§11. Roles not listed take colours from the same family's palette. Latte's
yellow and green are darkened 28 % and 17 % so that badges reach 3:1 on
every Latte surface.

| Role | `tokyo-night` | `catppuccin-latte` | `terminal` |
| --- | --- | --- | --- |
| `surface` | `#1a1b26` | base `#eff1f5` | default background |
| `surface.navigation` | `#1f2335` | mantle `#e6e9ef` | default background |
| `surface.strip` | `#16161e` | crust `#dce0e8` | default background |
| `surface.raised` | `#24283b` | surface0 `#ccd0da` | default background |
| `surface.selected`, `line.current` | `#292e42` | surface0 `#ccd0da` | selected tree row reversed in blue (4); otherwise none |
| `text` | `#c0caf5` | text `#4c4f69` | default foreground |
| `text.soft` | `#a9b1d6` | subtext1 `#5c5f77` | white (7) |
| `text.muted` | `#828bb8` | subtext0 `#6c6f85` | bright black (8) |
| `text.disabled` | `#565f89` | overlay1 `#8c8fa1` | bright black (8) |
| `gutter` | `#545c7e` | overlay1 `#8c8fa1` | bright black (8) |
| `text.accent`, `border.focused`, `title.focused` | `#7aa2f7` | blue `#1e66f5` | blue (4) |
| `text.on-accent` | `#1a1b26` | base `#eff1f5` | reverse |
| `tab.active` in the focused group | accent background | blue background | reverse and bold, blue (4) |
| `tab.active.unfocused` | `#292e42` background, bold | surface0 background, bold | bold |
| `divider` | `#3b4261` | surface2 `#acb0be` | bright black (8) |
| `attention.input`, `git.modified` | `#e0af68` | `#a16615` | yellow (3) |
| `attention.error`, `git.deleted` | `#f7768e` | red `#d20f39` | red (1) |
| `attention.finished`, `attention.running`, `git.added`, `git.untracked`, `workspace.connected` | `#9ece6a` | `#358524` | green (2) |
| `attention.stale` | `#828bb8` | subtext0 `#6c6f85` | bright black (8) |
| `workspace.route` | `#7dcfff` | sapphire `#209fb5` | cyan (6) |
| `diff.added`, `diff.removed` backgrounds | `#202c26`, `#2d202a` | green 16 %, red 12 % blended into base | none; gutter bar colour only |
| `cursor` | reverse | reverse | reverse |
| `scrollbar.thumb` focused, unfocused | accent, `#565f89` | blue, overlay1 | blue (4), bright black (8), reversed |

## Themes

1. The client setting `theme` in `tui.toml` is a theme name, such as
   `theme = "terminal"`, or a `[theme]` table whose `name` sits beside
   `[theme.roles]`. Unset, it is `tokyo-night` when `COLORTERM` is
   `truecolor` or `24bit`, and `terminal` otherwise.
2. `terminal` uses only the terminal's 16 colours and modifiers, so chrome
   follows the terminal's own palette, and syntax uses `two-face`'s ANSI
   theme. Under `NO_COLOR` every theme draws with modifiers only. With no
   graphics protocol, Preview draws an image as half blocks only when
   `COLORTERM` reports truecolor; otherwise it draws the image's text, as
   with inline graphics off.
3. Built-in RGB themes: `tokyo-night`, `catppuccin-latte` and
   `high-contrast`. Each names the syntax theme it pairs with and carries its
   family's 16-colour terminal palette. `tokyo-night`'s syntax is Tokyo
   Night's own TextMate theme, bundled with its licence notice; the others'
   come from `two-face`. `high-contrast` adapts VS Code's Default High
   Contrast, keeping its notice: black surfaces, white text, a bright focus
   colour and that theme's terminal palette.
4. A user theme is a TOML file in the client configuration directory's
   `themes/` folder, naming roles as the built-ins do and optionally the
   theme it extends; one that extends nothing takes `terminal`'s syntax
   theme and session colours. `[theme.roles]` in `tui.toml` overrides
   single roles of whichever theme is active.
5. A theme file that does not parse, or names an unknown role or colour, is
   not applied; a notice names the file, line and problem, and the previous
   theme stays.
6. The palette's Theme… lists every theme and previews each as the selection
   moves. Enter keeps it and writes its name to `theme`, or to `name` when
   `theme` is a table; Escape restores the theme in use.
7. In an RGB theme, a session's 16 ANSI colours and its default foreground
   and background draw with the theme's `[terminal]` colours; colours 16–255
   and RGB colours pass through. The `terminal` theme passes every colour
   through.
8. A theme changes drawing only, never layout or text.

## Chrome

1. Panels, tabs, the presentation switch, dividers, menus, dialogs and the
   status line draw as the Values table says.
2. Dragging a divider with the mouse resizes the groups live.
3. While a tab is dragged, the zone it would land in is drawn; releasing
   outside any zone leaves it where it was.
4. A scrollbar shows whenever content overflows its view, not only while
   scrolling. Vertical scrollbars: Source, Preview, Diff, the navigator,
   menus, the palette and pickers, Review's columns and the terminal history
   view.
5. Text that does not wrap scrolls sideways, with a horizontal scrollbar
   when it is wider than its view: Source and Diff lines (Source does not
   soft-wrap), Preview's code blocks and tables (Preview's prose wraps),
   Review's columns, and a terminal history view whose screen is wider than
   the view.
6. A live terminal view whose screen is larger than the view shows a
   scrollbar on each axis it clips, drawn over the view's last column or
   row; the bars never change the size Fit asks for. A live view whose
   screen fits shows none.
7. The navigator, menus, the palette and pickers never scroll sideways. A
   row that does not fit ends in `…`, and hovering or selecting it names the
   whole row in the status line. A path that does not fit, in a row or in
   the status line, is cut at its start instead and keeps its end:
   `…/src/tui/view.rs`.
8. A click on a track moves one page toward the click; dragging the thumb
   scrolls proportionally; a horizontal wheel scrolls any view that has a
   horizontal scrollbar.
9. Every control and every row highlights under the pointer and names its
   action in the status line.
10. An unfocused group's content draws in the same colours as a focused
    group's; only menus, the palette and dialogs dim what is behind them.
11. The status line's keycaps read `Ctrl+K Commands` and `Ctrl+P Palette`.

## Icons

1. With the `nerd` glyph set, chrome uses icons for workspace routes,
   projects, branch, expanded folder, presentation segments, close, modified,
   filter, search and history, from the icon table in TUI design and the
   Nerd Font names resolved in the mockup's README. A workspace's icon in
   `nerd` shows its route (laptop, server or container). In `unicode` and
   `ascii` they draw:

   | Icon | `unicode` | `ascii` |
   | --- | --- | --- |
   | workspace, every route | `▣` | `#` |
   | project | `◇` | `*` |
   | branch | `⎇` | `@` |
   | expanded folder (the disclosure marker alone) | `▾` | `v` |
   | Source, Preview, Diff | `≡`, `◉`, `±` | `{}`, `o`, `+-` |
   | close, modified | `×`, `●` | `x`, `+` |
   | filter, search, history | `⌕`, `⌕`, `↺` | `=`, `/`, `<<` |

2. Files in the navigator, tabs and Find file carry an icon from a table of
   about 60 extensions and names (common languages, data, documents, images,
   archives and configuration files) adapted from Fresh's or yazi's mapping,
   with a generic file icon otherwise. In `unicode` and `ascii` every file
   carries the generic mark, `·` and `-`.
3. Glyph check shows the new icons.

## State ownership

1. Each TUI module's state is private to that module and is written only
   through its owner's methods; no module writes another module's fields
   on `App`.

## Acceptance

1. Tests resolve every role in every built-in theme, and render each review
   capture under `terminal`, 16 colours and `NO_COLOR` with no RGB colour.
2. A test fails when any module but the style module constructs a colour.
3. Tests load a user theme, an override, and a broken theme file whose
   notice names its line.
4. End-to-end tests: Theme… previews, Escape restores and Enter persists
   across a restart; hovering a tab changes its style and names it; dragging
   a divider resizes; a tab drag draws its drop zone; a click on a
   scrollbar's track pages; a long Source line, a wide Diff line and a
   wide Preview table each show a horizontal scrollbar that scrolls
   sideways when dragged; a live terminal screen larger than its view shows
   both scrollbars and Fit asks for the view's full size; a long navigator
   row ends in `…`, a long path in Find file starts with `…`, and hovering
   either names it whole in the status line.
5. Review captures exist for each widget's states in `tokyo-night`,
   `catppuccin-latte` and `terminal`, and one per theme at 172 × 48 cells
   matching the mockup's Documents-focused screen in that theme.
6. A test checks that each built-in theme resolves each role in the theme
   colours table to its listed value, and that a session's ANSI red draws as
   the theme's red under `tokyo-night` and as indexed colour 1 under
   `terminal`.
