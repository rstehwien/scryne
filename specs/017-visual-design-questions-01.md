# 017-visual-design questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

Questions 1–4 are about the whole set of specs to daily use (016–023), asked
here because 017 is the first new one. The set is listed in `TODO.md`.

## The set of specs to daily use

Checked: `TODO.md` item 4 (the 017 daily-use scope, which said to split it),
the [015 final review](015-groundwork-final-review.md) debt register,
[016 plan](016-file-operations-plan.md), `docs/tui-design.md` decisions.

1. Which specs come before daily use starts?

   **Recommendation:** 016 file operations, 017 visual design, 018 navigator
   and management, 019 menus and arrangement, 020 editing, 021 protocol 0.3
   and 022 getting started. 023 previews runs after daily use starts: Preview
   already shows Markdown, images and diagrams, and the rest opens in a
   default app. If wrong: 023's daemon thumbnails add a protocol change and a
   cycle before daily use.

   > Decision: accept recommendation

2. Is this the right order?

   **Recommendation:** the order above. Visual design first because every
   later spec draws with its roles; the navigator next because finding and
   opening files is the most-used path; protocol 0.3 before getting started,
   so the guide can say agents and shells are detected rather than teach
   hand-written profiles. If wrong: putting 021 first makes New agent work
   without settings sooner but delays every visible change.

   > Decision: accept recommendation

3. Does 016 take the two debt items the 015 review gave it?

   **Recommendation:** yes, as two tasks in 016 Phase 01: `live_cwd` skips a
   report that repeats the last one, so a stale mount cannot stall a session
   (T2), and the protocol reference says when `liveCwd` is null or kept (T3).
   Both are small and touch the daemon 016 already changes. If wrong: they
   wait for a later daemon spec.

   > Decision: accept recommendation

4. When do you first try daily use?

   **Recommendation:** after 022, with the hand-testing pass, as planned. If
   018 or 020 shows the design is wrong, stop there and correct course; no
   spec waits on a manual check before that. If wrong: an early trial after
   018 catches problems sooner and costs a round of hand testing.

   > Decision: accept recommendation

## Themes

Checked: `docs/tui-design.md` Themes and Decisions V1–V3; `tui/config.rs`
(no theme setting today); 31 `Color::` uses across `tui/`; syntax themes in
`two-face` 0.5.3 (Catppuccin, Gruvbox, Solarized, Nord, Dracula; no Tokyo
Night); Fresh's theme files (Tokyo Night, Nord, Dracula, Gruvbox; no
Catppuccin).

5. Which built-in themes ship in 017?

   **Recommendation:** `terminal`, `tokyo-night` (dark), `catppuccin-latte`
   (light) and `high-contrast`; no Scry-made `scry-dark` or `scry-light`. A
   known family comes with a syntax theme and a 16-colour terminal palette
   made to go together, so code, chrome and agent output match; a Scry-made
   theme pairs with nothing. `tokyo-night` is the mockup's look; its syntax
   theme is bundled because `two-face` lacks it. Catppuccin Mocha, Gruvbox,
   Nord, Dracula and Solarized come later as theme files. (Revised after
   your question; you had accepted `scry-dark` and `scry-light`.) If wrong:
   Scry designs its own dark and light themes, or the light one is Tokyo
   Night Day, a second bundled syntax theme.

   > Decision: accept recommendation

6. What format are theme files?

   **Recommendation:** TOML, like `tui.toml` and layouts, with one table of
   roles and an optional `extends`. Fresh's JSON themes are converted when
   adapted. If wrong: a JSON reader beside the TOML one.

   > Decision: accept recommendation

7. Does Scry pick a light theme on a light terminal?

   **Recommendation:** no. The default is `tokyo-night` (or `terminal`);
   Theme… switches. Asking the terminal for its background (OSC 11) adds
   another startup reply to wait for and misreads under tmux. If wrong: the
   startup query gains OSC 11 and picks `catppuccin-latte` when the
   background is light.

   > Decision: accept recommendation

## Chrome

Checked: `tui/screen.rs` (boxes around every panel today), `tui/panels.rs`,
Fresh `view/shell/tabs.rs` and `app/tab_drag.rs`, and the [v3.1
mockup](../prototypes/scry-design-v3/README.md), whose values the spec now
carries.

8. Which panels get a title row?

   **Recommendation:** the navigator and Attention get a title row; a group
   with tabs uses its tab strip as its title, with the group's name
   right-aligned in the strip, so documents and terminals lose no row. The
   mockup draws exactly this. If wrong: every group spends a row on a title
   above its tabs.

   > Decision: accept recommendation

9. How does the focused panel show focus?

   **Recommendation:** as the mockup draws it: the dividers around the
   focused group are heavy (`┃ ━ ┨ ┡ ┩`) and in `border.focused`; every other
   divider is light and in `divider`; its title or active tab is in the
   accent. Heavy against light still shows focus with 16 colours and under
   `NO_COLOR`, where an accent alone vanishes, as TUI design's "use more than
   color" asks. With the `ascii` set the focused edges are `=` and a bold
   `|`. (Revised after the mockup.) If wrong: a one-cell accent edge left of
   the title row, which colour alone carries.

   > Decision: accept recommendation

10. When are scrollbars shown?

    **Recommendation:** whenever content overflows, not only while
    scrolling: a terminal has no overlay scrollbars, and a hidden one teaches
    nothing. A live terminal shows none; its history view does. The mockup
    agrees except for the Agents pane, which has one on a live session; that
    would take a column from the session's width and show a thumb that
    always sits at the bottom. If wrong: scrollbars appear on hover or
    scroll and vanish after a second, or live sessions show their history's
    scrollbar too.

    > Decision: accept recommendation.  make sure there are horizontal as well as vertical scrollbars when needed

11. Where do file-type icons come from?

    **Recommendation:** a table adapted from Fresh's or yazi's icon mapping
    (whichever covers more under a compatible license), with its notice,
    trimmed to about 60 extensions and names. The mockup settles the chrome
    icons' Nerd Font names (its README), not this table. If wrong: a
    hand-made table of the 20 most common types.

    > Decision: accept recommendation

## Code

Checked: [015 final review](015-groundwork-final-review.md) T1 (owner 017).

12. Does 017 start by ending direct writes to `App`'s shared state?

    **Recommendation:** yes, as Phase 01: each module's state is written only
    through its owner's methods, before themes and hover add more state. Every
    later spec grows `App`. If wrong: T1 moves to a later spec and seven
    modules keep writing shared fields.

    > Decision: accept recommendation

## From the v3.1 mockup

Checked: the [mockup](../prototypes/scry-design-v3/README.md) and its
[review notes](../prototypes/scry-design-v3/docs/scry-tui-design-review.md)
§11, §11a and §12; TUI design decision V1 (a neutral dark default);
`tui/terminal.rs` (the session footer exists today).

13. Is `tokyo-night` the default, drawn as the mockup draws it?

    **Recommendation:** yes, with truecolor; `terminal` otherwise. The
    spec's theme colours table maps each palette to Scry's roles, from the
    mockup's screens. TUI design's V1 changes from "a neutral dark theme" to
    `tokyo-night`. If wrong: another family's dark theme is the default.

    > Decision: accept recommendation

14. Do agent and shell output use the theme's colours?

    **Recommendation:** yes in RGB themes: the 16 ANSI colours and the
    default foreground and background come from a `[terminal]` table in the
    theme, so `ls` and agent output match the chrome; colours 16–255 and RGB
    pass through. Under `terminal` everything passes through, and the host
    terminal's palette applies. If wrong: sessions always use the host
    terminal's palette, which can clash with `tokyo-night`'s background.

    > Decision: accept recommendation

15. Is the content of unfocused groups dimmed?

    **Recommendation:** no. Heavy dividers already show focus, and dimming
    side panes makes an agent's output harder to read. Menus, the palette and
    dialogs do dim what is behind them, blending each cell 40 % toward
    `surface`, as the mockup does. If wrong: unfocused
    content blends slightly toward the background, behind a setting.

    > Decision: accept recommendation.  dimmed would be a bad idea

16. What does a document's presentation row show besides the switch?

    **Recommendation:** as the mockup draws it: document state (`Following
    file`), then at the right a language chip, the encoding and line ending
    only when they are not UTF-8 and LF, and the cursor's `line:column`.
    These belong to the view, and several documents can be visible at once,
    so they are not in the one status line. Whether the chip is clickable is
    020's question 12. If wrong: the row holds only the switch and state,
    and the cursor position goes to the status line.

    > Decision: accept recommendation

17. What do `unicode` and `ascii` draw for a workspace's route?

    **Recommendation:** one workspace glyph for every route (`▣`, and `#` in
    `ascii`); the band's right end already names the route in words. Only
    `nerd` gets a laptop, server or container icon. If wrong: four `unicode` route
    glyphs to choose and check in common fonts.

    > Decision: accept recommendation

18. Does `catppuccin-latte` darken colours that are hard to read?

    **Recommendation:** yes, as the spec's table has it. On Latte's
    navigator background its yellow is 2.2:1 and its green 2.8:1, worse on
    a selected row, which the mockup's notes also flag. Badges and Git
    letters use yellow darkened to `#a16615` and green to `#358524`, and the
    selected row and current line use surface0 rather than surface1, so all
    reach 3:1. Syntax colours stay as Latte's syntax theme has them. If
    wrong: Latte's palette as published, with faint `input` badges and `M`
    letters.

    > Decision: accept recommendation
