# 017-visual-design questions 03

Raised while planning and implementing. Implementation goes ahead with each
recommendation as a draft. None is folded into the spec until you answer.

## Themes

Checked: `specs/017-visual-design-spec.md` Themes 3–4, `docs/tui-design.md`
Themes, the v3.1 mockup. None gives `high-contrast` values, or says what a
user theme without `extends` uses for syntax and session colours.

1. What are `high-contrast`'s colours, syntax theme and terminal palette?

   **Recommendation:** adapt a published high-contrast dark theme with a
   GPL-compatible licence (VS Code's Default High Contrast is MIT): black
   surfaces, white text, a bright focus colour, and its own 16-colour
   palette. Keep the source's notice, and record the values in Phase 04's
   Evidence. If wrong: you supply the values and only the theme file changes.

   **Draft in use (Phase 04),** `app/crates/scry/src/tui/style/themes/high-contrast.toml`,
   adapted from VS Code's Default High Contrast (microsoft/vscode
   `e0f71f5b281a`, MIT; its notice is in the file):

   | Roles | Value | VS Code source |
   | --- | --- | --- |
   | `surface`, `.navigation`, `.raised`, `.strip` | `#000000` bg, `#ffffff` fg | `editor.background`, `foreground` |
   | `surface.hover`, `tab.hover` | `#1a1a1a` | `list.hoverBackground` (white 10 %) |
   | `surface.selected`, `line.current`, `tab.active.unfocused`, `button` | `#383a49` | `actionBar.toggledBackground` (VS Code outlines these) |
   | `text`, `text.soft`, `gutter` | `#ffffff` | `foreground`, `editorLineNumber.foreground` |
   | `text.muted`, `tab.inactive`, `attention.stale` | `#b3b3b3` | `descriptionForeground` (70 %) |
   | `text.disabled`, `workspace.disconnected` | `#a5a5a5` | `disabledForeground` |
   | `text.accent`, `border.focused`, `title.focused`, `tab.active` bg, `button.default`, `match` | `#f38518` | `focusBorder` |
   | `border`, `divider` | `#6fc3df` | `contrastBorder` |
   | `selection`, `input.selection` | `#008000` bg, white | `selection.background` |
   | `scrollbar.thumb`, `.hover` | `#437586`, `#599cb2` | `scrollbarSlider` (60 %, 80 %) |
   | `git.added`, `attention.finished`, `.running`, `workspace.connected` | `#a1e3ad` | `gitDecoration.addedResourceForeground` |
   | `git.modified`, `tab.modified`, `attention.input` | `#e2c08d` | `gitDecoration.modifiedResourceForeground` |
   | `git.renamed`, `git.untracked` | `#73c991` | `gitDecoration` |
   | `git.deleted`, `git.conflict`, `attention.error`, `tab.close.hover` | `#f48771` | `errorForeground` (Git's `#c74e39` is 4.6:1 on black) |
   | `diff.added`, `diff.removed` | `#33ff2e`, `#ff008f` text, no background | `diffEditor.inserted/removedTextBorder` |
   | `attention.review` | `#ff00ff` | terminal bright magenta |
   | `workspace.route` | `#21a6ff` | `textLink.foreground` |

   Syntax: two-face's Catppuccin Mocha, the two-face theme whose every
   colour reaches 7:1 on black (two-face has no high-contrast theme).
   `[terminal]`: VS Code's high-contrast terminal palette, foreground
   `#ffffff`, background `#000000`, 0–7 `#000000 #cd0000 #00cd00 #cdcd00
   #0000ee #cd00cd #00cdcd #e5e5e5`, 8–15 `#7f7f7f #ff0000 #00ff00
   #ffff00 #5c5cff #ff00ff #00ffff #ffffff`. Its blue `#0000ee` is 2.3:1
   on black; VS Code raises such colours with its minimum contrast ratio,
   which Scry does not have.
   
   > Decision: accept recommendation

2. What does a user theme without `extends` use for syntax and session
   colours?

   **Recommendation:** `terminal`'s: the ANSI syntax theme and the
   terminal's own 16 colours. That is the one theme guaranteed to suit any
   terminal. If wrong: a theme file must name a syntax theme and palette,
   and a file that omits them is refused.

   > Decision: accept recommendation

## Images without truecolor

Checked: `specs/017-visual-design-spec.md` Themes 2 and 7 and Acceptance 1.
Preview draws an image as RGB half blocks when the terminal has no graphics
protocol, which breaks the no-RGB rule under `terminal` and 16 colours. The
spec does not say what an image does there.

3. How does Preview draw an image when there is no graphics protocol and
   `COLORTERM` is not `truecolor` or `24bit`?

   **Recommendation:** draw it as it is drawn with inline graphics off: its
   text, with no half blocks. Half blocks are used only when `COLORTERM`
   reports truecolor, whatever the theme. RGB sent to a 16-colour terminal
   comes out in the wrong colours anyway. If wrong: half blocks are reduced
   to the 16 colours, or image cells are exempt as content the way session
   RGB is.

   > Decision: accept recommendation

## Overrides beside the theme's name

Checked: `specs/017-visual-design-spec.md` Themes 1 and 4,
`docs/tui-design.md` Themes and configuration. Raised in Phase 05. The spec
has `theme = "name"` and a `[theme.roles]` table in the same `tui.toml`,
but TOML cannot make `theme` both a string and a table: a file holding both
does not parse.

4. Where does the theme's name go when `tui.toml` also has `[theme.roles]`?

   **Recommendation:** `theme` is either a name, `theme = "dusk"`, or a
   `[theme]` table with `name = "dusk"` beside `[theme.roles]`; Theme…
   writes `name` into the table when there is one. The common case keeps
   the spec's one-line form, and `[theme.roles]` stays as the spec and TUI
   design name it. If wrong: the overrides move to a table of their own,
   such as `[theme-roles]` beside `[glyph-overrides]`, and `theme` is only
   ever a name.

   **Draft in use (Phase 05):** both forms are read (`config.rs`,
   `style::setting_name`); a problem in `[theme.roles]` drops only the
   overrides, with a notice naming `tui.toml`'s line.

   > Decision: accept recommendation

## Icons outside `nerd`

Checked: `specs/017-visual-design-spec.md` Icons 1–2, `docs/tui-design.md`
Icons, the v3.1 mockup's `-unicode` screens and its review §11, §12. Raised
in Phase 06. The spec gives `unicode` and `ascii` forms only for workspaces
(`▣`, `#`); the mockup draws some `unicode` forms but no `ascii` ones, and
its `{}` for Source is two cells, where every glyph is one.

5. What are the `unicode` and `ascii` forms of the new chrome icons?

   **Recommendation:** the mockup's `unicode` forms where it has one-cell
   ones, and short marks in `ascii`, since each icon sits beside a word.
   If wrong: only the table in `glyphs.rs` changes.

   **Draft in use (Phase 06),** `app/crates/scry/src/tui/glyphs.rs`:

   | Name | `unicode` | `ascii` | Note |
   | --- | --- | --- | --- |
   | `workspace-local`, `-remote`, `-container` | `▣` | `#` | the spec's |
   | `project` | `◇` | `*` | mockup; `◇` is also `review`'s |
   | `branch` | `⎇` | `@` | |
   | `folder-open` | `▾` | `v` | drawn as the disclosure marker alone, as `folder`'s `▸` is |
   | `source` | `≡` | `{}` | the mockup's `{}` is two cells |
   | `preview` | `◉` | `o` | mockup |
   | `diff` | `±` | `+-` | mockup; `±` is also `changed`'s |
   | `close` | `×` | `x` | mockup |
   | `modified` | `●` | `+` | mockup; `+` as Vim marks a modified buffer |
   | `filter` | `▽` | `=` | the mockup draws `⌕` for both filter and search |
   | `search` | `⌕` | `/` | mockup |
   | `history` | `↺` | `<<` | `↻` is `running`'s |

   > Decision: accept recommendation

6. Do file tabs and Find file rows carry the generic file mark in
   `unicode` and `ascii`?

   **Recommendation:** yes, as Icons 2 reads ("the `unicode` and `ascii`
   sets use the generic icon only"): a file's tab and Find file row start
   with `·` (`-` in `ascii`), as its navigator row already does. If wrong:
   the mockup's `unicode` tabs have no icon (review: "the `unicode` set has
   no type icons, so the chip carries it there"); tabs and Find file then
   draw an icon only in `nerd`.

   **Draft in use (Phase 06):** the mark is drawn in every set
   (`App::tab_icon`, `icons::file`).

   > Decision: accept recommendation

## Tab strip and presentation row

Checked: `specs/017-visual-design-spec.md` Values (Tab strip, Overflow,
Presentation row), `docs/tui-design.md` Visual design ("Tab overflow"),
the v3.1 mockup and its review §4–§5. Raised in Phase 09.

7. What does the presentation row give up when a document's group is too
   narrow for it? At the default 120 columns Documents is 44 cells wide,
   and the mockup's row (` ≡ Source │ ◉ Preview │ ± Diff`, three cells,
   the state) needs 50 for `Following file`.

   **Recommendation:** in order, until the state fits: the facts at the
   right (the cursor's `line:column` first, then the encoding and line
   ending, then the language chip), then the segments' icons, with two
   cells before the state instead of three. The state says what the
   document is doing, so it outlasts decoration. If wrong: the row keeps
   its icons and the state is cut at the group's edge.

   **Draft in use (Phase 09):** as recommended (`docview.rs`
   `draw_document`, `draw_facts`).

   > Decision: accept recommendation

8. Do the overflow caps scroll the strip away from the active tab?
   TUI design reads "Arrows at the strip's ends scroll it; the active tab
   stays visible".

   **Recommendation:** the caps scroll one tab at a time and may scroll
   the active tab out of view; whenever a group's selected tab changes,
   its strip scrolls just enough to show it. Holding the active tab in
   view always would leave the caps nothing to do when it is at one end.
   If wrong: the caps stop where the active tab would leave the strip.

   **Draft in use (Phase 09):** as recommended (`tabstrip.rs`).

   > Decision: accept recommendation
