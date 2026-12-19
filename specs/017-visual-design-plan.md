# Plan 017-visual-design

Spec: [017-visual-design-spec.md](017-visual-design-spec.md).
Status: Phases 01–14 and 16 complete (2026-12-10); Phase 15 deferred by the developer until the daily driver is ready. `017-visual-design-questions-03.md` folded (2026-12-19), every recommendation accepted; Phase 17 (2026-12-19) checked those decisions against code and tests and closed the gaps; Phase 18 (2026-12-19) keeps a path's end wherever a row or the status line cuts one.

## Run rules

Phases 01–14 run one at a time, each in a fresh subagent; Phase 15 is the
developer's. Every agent phase follows these rules.

- Pass all nine checks in `AGENTS.md`, the Windows cross-build and
  `cargo audit` included, before marking a phase complete.
- No new crate. `syntect`'s `plist-load` (already on through
  `default-fancy`) loads the bundled Tokyo Night `.tmTheme`; `toml` reads
  themes. The bundled theme and the icon table adapted from Fresh
  (GPL-3.0) keep their notices and name their source repository and commit;
  confirm the theme's licence is GPL-3.0-compatible before adding it. Stop
  and report if a crate seems needed or a licence fails.
- Tests never touch the user's own daemon, client directories (`tui.toml`,
  `themes/`) or Trash: they use temporary client directories, the sandbox
  and temporary daemons, and set `COLORTERM` and `NO_COLOR` themselves.
- A check a test can make is a test, run by `cargo test --workspace` on
  Linux, macOS and Windows. Model tests use `TestBackend` beside their
  module (`tui/app/tests.rs`, `tui/docview/tests.rs`, …); end-to-end tests
  go in `app/integration-tests/tests/tui.rs` with `Sandbox` and `Tty`;
  each new widget state gets review captures in `app/integration-tests/captures/`
  listed in `tests/captures.rs`.
- Each phase ends with an Evidence block under its heading: modules added
  or changed, tests added, check results, deviations, and any developer
  observations added to Phase 15.
- A developer observation is never marked passed by an agent and never
  stops the run.

## Gaps

- `specs/017-visual-design-spec.md:102`: `high-contrast` has no colours, syntax theme or terminal palette in the spec or mockup; Phase 04 drafts them and `017-visual-design-questions-03.md` asks the developer to confirm.
- `specs/017-visual-design-spec.md:194`: the mockup's Documents-focused screen draws 018's navigator and 019's Layout button and has no `high-contrast` version; Phase 13 compares only 017's elements and gives `high-contrast` no reference.
- `app/crates/scry/src/tui/app/mouse.rs:76`: `Drop` has no tab-strip insert and `drop_at` (line 119) splits only right and bottom; Phase 09 adds the insert, and the edge bands stay right and bottom.
- `app/integration-tests/src/capture.rs:274`: a capture script cannot choose a theme or environment; Phase 03 adds it.

## Phase 01 - State ownership

Goal: each TUI module's state is private to it and written only through its owner's methods (015 debt T1).

### Tasks
- [x] List every `pub(super)` field on `App` (`tui/app.rs`) and the modules
      writing it (`editing`, `actions`, `entries`, `docview`, `screen`,
      `recovery`, `newfile`, `buffer`, `scripted`, `attachments`, `browse`).
- [x] Move each concern's fields into a struct in its own module with
      private fields, as `Pointing` in `app/mouse.rs` does: documents and
      reads (`docview`), drafts and Review (`editing`), file jobs
      (`entries`), probes (`newfile`), recovery, the finder (`browse`).
- [x] Shared fields (`notice`, `overlay`, `menu`, `focus`, `hits`, `dirty`,
      `cursor`) stay with `app` and change through named methods
      (`notify`, `open_overlay`, `mark_dirty`, …).
- [x] A source test in `tui/app/tests.rs` fails when `App` or a concern's
      state struct declares a field wider than private; privacy then makes
      the compiler refuse writes from other modules.
- [x] Tick T1 in `specs/015-groundwork-final-review.md`.

### Acceptance criteria
- The ownership test passes; behaviour is unchanged: every existing unit,
  `tests/tui.rs` and capture test passes with no edits to its assertions.

### Out of scope
- Any visual change; new state for themes or hover.

### Risks / blockers
- About 200 writes across 11 modules; if the diff gets large, land it module
  by module inside the phase, running the tests after each.

### Notes
- Keep the integration-test accessors (`App::workspaces` and the like) as
  read-only methods.

### Evidence

- **Fields found.** 32 of `App`'s 36 fields were `pub(super)` (all but
  `overrides`, `focusing`, `pointing` and `syncing`).
  Outside `app/`, `actions`, `docview`, `editing`, `entries`, `browse`,
  `newfile`, `recovery`, `screen`, `scripted` and `mod.rs` wrote them
  (`notice`, `overlay`, `dirty`, `hits`, `cursor`, `width`, `next_request`,
  `docs`, `reads`, `documents`, `picker`, `finder`, `probes`, `jobs`,
  `queued`, `recovery`, `creating`, `live`, `nav`, `panels`, `panel`,
  `stats`, `workspaces`, `focus`), and their tests wrote `now`, `dirty` and
  `workspaces`. `buffer` and `attachments` hold fields of the same names on
  their own types, not `App`'s.
- **Modules changed.** `tui/app.rs`: every field private; read accessors
  (`nav`, `panel`, `glyphs`, `menu`, `stats`, `color`, `now`, `nav_width`,
  `layouts`, `live`, `arranged`, `recent`, `creating`, `cursor`,
  `graphics`, `documents`, `operations`, `probes`, `finder`, `recovery`)
  and named changes (`notify`, `open_overlay`, `close_overlay`,
  `take_overlay`, `overlay_mut`, `mark_dirty`, `take_dirty`, `clear_hits`,
  `record`, `set_cursor`, `set_nav_width`, `new_request`, `queue`,
  `set_graphics`, `start_finder`, `close_finder`); `_mut` accessors only for
  parts that change through their own types' methods (`nav_mut`,
  `panel_mut`, `panels_mut`, `stats_mut`, `workspace_mut`, `documents_mut`,
  `operations_mut`, `probes_mut`, `recovery_mut`, `finder_mut`).
  New state structs with private fields: `docview::Documents` (documents,
  settings, reads; `remove` also forgets a document's reads,
  `forget_reads`, `toggle_graphics`), `entries::Operations`,
  `newfile::Probes`; `browse::Finder`'s fields made private with
  `Finder::new`. `app/focus.rs` gains `show_areas`, `hide_area`,
  `use_group_for`, `return_focus` (what `actions` and `recovery` wrote into
  `live` and `focus`); `app/connection.rs` gains `expect_session`
  (`creating`); `app/keys.rs`'s private `close_overlay` is now
  `dismiss_overlay`. Call sites changed in `actions`, `browse`, `docview`,
  `editing`, `entries`, `newfile`, `places`, `recovery`, `screen`,
  `scripted`, `mod.rs` and the unit tests beside them.
- **Tests added** (`tui/app/tests.rs`):
  `app_and_each_concerns_state_keep_their_fields_private` (reads `App`,
  `Syncing`, `Focusing`, `Pointing`, `Documents`, `Operations`, `Probes`,
  `Recovery`, `Finder` from source; fails on a `pub` field or a missing
  struct) and `the_ownership_check_reads_struct_fields`. It failed before
  the change (`docview.rs declares no struct Documents`).
- **Test count:** 694 before, 696 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.** `editing` gets no state struct: drafts live in each
  `Document` and Review in `Overlay::Review`, so `App` held no editing
  fields to move. Unit tests in `browse`, `docview`, `editing`, `entries`
  and `recovery` are outside `app`, so their reads changed form with no
  change to what they assert (`app.notice.as_deref()` is `app.notice()`,
  `app.jobs.is_empty()` is `app.operations().is_empty()`, `app.now = t` is
  `app.set_now(t)`, `app.dirty = false` is `app.take_dirty()`); two
  test-only accessors are `#[cfg(test)]` (`App::hits`, `App::add_workspace`).
  `tests/tui.rs` and the capture tests are untouched.
- **Developer observations added to Phase 15:** none.

## Phase 02 - Style roles and the style module

Goal: every cell is drawn through a named role resolved by one style module, with `terminal` and `NO_COLOR` working.

### Tasks
- [x] `tui/style.rs` (new): `Role` with every role in the spec's table,
      `Theme` (fg, bg, modifiers per role; a missing role takes its group's
      first), `Styles` (the active theme plus `NO_COLOR`), and the built-in
      `terminal` theme from the theme colours table.
- [x] Replace every `Color::`, `Style::new()…` and `dim()` in `screen`,
      `docview`, `markdown`, `highlight`, `summary`, `terminal`, `navigator`,
      `menus`, `palette`, `location`, `entries`, `editing`, `attention`,
      `about`, `newfile`, `scripted` with `Styles::of(Role)`.
- [x] Move into the style module: syntect colour conversion
      (`highlight.rs:61`), session colour mapping (`terminal.rs:188`), the
      diagram background (`render.rs:365`), and `App::color`.
- [x] `NO_COLOR` keeps modifiers and drops every colour in every theme.
- [x] Unit tests: every role resolves in `terminal`; group fallback;
      `NO_COLOR` yields no colour.
- [x] Source test: any file under `src/tui/` but the style module that
      names `Color::` or a colour constructor fails it.

### Acceptance criteria
- Spec acceptance 2 passes; tests compare styles with `Styles::of(Role)`,
  never with a colour.
- Existing captures and `tests/tui.rs` pass; chrome geometry is unchanged.

### Out of scope
- RGB themes, theme files, any new chrome.

### Risks / blockers
- Markdown and Diff use colours no role names; map them as Notes says
  rather than adding roles.

### Notes
- Markdown: headings `title.focused` bold, links `text.accent` underlined,
  quotes and rules `text.muted`, inline code `text.soft`, notes
  `attention.input` italic. Diff lines `diff.added` / `diff.removed`, hunk
  headers `text.accent`. Summary glyphs use their `attention.*` and `git.*`
  roles.

### Evidence

- **Modules added.** `tui/style.rs`: `Role` (the spec's 59 roles in ten
  groups, with `name`, `parse`, `first` and `mono`), `Theme` (a style per
  named role; `lookup` falls back to the group's first role;
  `Theme::terminal()` from the theme colours table, roles the table does
  not list following Fresh's `themes/terminal.json` values), `Styles` (the
  active theme plus `NO_COLOR`: `of`, `content`, `session`, `stamp`),
  `color_from_env`, `syntax` (syntect conversion, from `highlight.rs`),
  `diagram_background` (from `render.rs`); tests in `tui/style/tests.rs`.
- **Modules changed.** `App` holds `Styles` instead of `color`
  (`App::styles()` replaces `App::color()`; `App::new` still takes the
  `NO_COLOR` flag, so `tests/tui.rs` is untouched); `mod.rs` reads
  `NO_COLOR` through `style::color_from_env` and lists `style`.
  `screen`, `docview`, `markdown`, `highlight`, `summary`
  (`summary::role(Glyph)` replaces `summary::style`), `terminal` (session
  runs through `Styles::session`), `navigator` (`Look` carries `&Styles`),
  `menus`, `palette`, `location`, `entries`, `editing` (`choice_dialog`
  takes `&Styles`), `attention`, `about`, `newfile`, `scripted` and
  `render` (`Work::Markdown` and `Work::Diff` carry `Styles`; Preview's
  stamp includes `Styles::stamp`) draw through `Styles::of(Role)`. Markdown
  and Diff map as Notes says; the presentation switch uses `tab.active`,
  `tab.hover`, `text.disabled`; selected rows `surface.selected`; dialog
  buttons and the status line's buttons `button`; Review's change mark
  `git.modified`; Copy's text `selection`; Resize's edge `divider.hover`.
- **Tests added:** `style::tests::{every_role_has_a_unique_name_and_one_group,
  every_role_resolves_in_terminal, terminal_uses_only_the_terminals_sixteen_colours,
  a_role_a_theme_leaves_out_takes_its_groups_first,
  no_color_keeps_modifiers_and_drops_every_colour,
  session_runs_pass_their_colours_through_terminal,
  syntect_styles_convert_by_alpha, only_the_style_module_names_a_colour,
  the_colour_check_finds_each_way_of_naming_one}`,
  `summary::tests::each_token_is_drawn_in_its_glyphs_role`,
  `app::tests::the_screen_draws_through_roles_the_same_with_and_without_colour`
  (same text with and without colour; no coloured cell under `NO_COLOR`;
  the focused tab in `tab.active`), `markdown::tests::markdown_draws_in_roles`.
  Changed to compare with `Styles::of(Role)` instead of colours or
  modifiers: `highlight::tests::a_patch_colors_each_side`,
  `terminal::tests::rows_keep_the_daemons_cell_geometry_and_attributes`,
  `docview::tests::the_presentation_switch_is_a_control_that_hovers_and_switches_on_click`.
  The source check failed against the old `terminal.rs` (`Color as`,
  `Color::`, `Indexed(`, `Rgb(`, `.fg(`).
- **Test count:** 696 before, 708 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - `Role::mono` (not in the spec): under `NO_COLOR` a role adds the
    modifier its colour stood for (dim for `text.muted`, `border`, `gutter`
    and the like; bold for `text.accent`, `border.focused`,
    `attention.input`, `attention.error`; reversed for `selection`,
    `divider.hover`; underlined for `tab.hover`), so `NO_COLOR` reads as
    it did. With colour, `terminal`'s values are the table's.
  - The source check reads production code: test modules and `tests.rs`
    files are skipped, since session fixtures build protocol colours as
    input. It refuses `Color::`, `Color as`, importing `Color` from a
    `style` path, `Rgb(`, `Indexed(`, `.fg(`, `.bg(`, `set_fg(`,
    `set_bg(`, `tiny_skia::Color`, `from_rgba` and Ratatui's colour
    shorthands.
  - Markdown's emphasis, strong and strikethrough, and blank padding,
    keep plain modifier styles: they are the document's formatting, not
    chrome. Dialog and menu borders keep the default style until Phase 10.
  - Visible under `terminal` with colour, as the table gives: muted text,
    inactive tabs and gutters are bright black, not dim; an unfocused
    group's selected tab is bold, not reversed; the status line sits on
    `surface.strip` (the default background) with reversed buttons rather
    than being reversed whole; Changed counts are `git.modified` (yellow);
    headings are `title.focused` (blue) at every level. Under `NO_COLOR`
    inline code is no longer reversed (`text.soft` has no modifier).
- **Developer observations added to Phase 15:** none.

## Phase 03 - Captures across themes

Goal: capture scripts choose a theme and environment, and every capture is checked for RGB under `terminal`, 16 colours and `NO_COLOR`.

### Tasks
- [x] Capture format (`src/capture.rs`, `captures/README.md`): leading
      steps `theme NAME` (writes `theme` to the sandbox client's `tui.toml`),
      `env NAME VALUE`, `glyphs SET`, and `themes A B C` to run the script
      once per theme with captures named `<capture>.<theme>`.
- [x] `Sandbox::tui_with` pins `COLORTERM` (empty unless a step sets it).
- [x] `tests/captures.rs`: each script also runs as `theme terminal`, with
      `COLORTERM` empty and no theme, and with `NO_COLOR=1`; each capture's
      runs (`Shot` fg and bg) hold no `Color::Rgb`.
- [x] The HTML index groups a script's captures by theme.

- [x] Preview draws an image as half blocks only when `COLORTERM` reports
      truecolor; otherwise as with inline graphics off (draft answer to
      `017-visual-design-questions-03.md` question 3).

### Acceptance criteria
- Spec acceptance 1's capture half passes for all existing scripts.
- Parser tests cover the new steps and their refusals.

### Out of scope
- New captures for new widgets (each later phase adds its own).

### Risks / blockers
- Three extra runs per script lengthen the suite; reuse one sandbox per
  script and restart only `scry tui` between variants.
- A fixture session emitting RGB would pass through under `terminal`;
  fixtures must stay within 16 colours.

### Notes
- `theme` works only after Phase 04 adds the setting; until then the
  harness writes it and the TUI ignores it.

### Evidence

- **Modules changed.** `integration-tests/src/capture.rs`: `Script` gains
  `setup: Setup` (start size, `theme`, `themes`, `env`, `glyphs`), filled
  by leading steps that must come before every other step (a later `size`
  is still a resize); `Variant` (theme plus the whole pinned environment);
  `Script::runs` (one run, or one per theme of `themes`, grouped under
  that theme) and `Script::checks` (`terminal` theme; no theme and
  `COLORTERM` empty; `NO_COLOR=1` over the first theme); `run` takes a
  variant, writes the theme and starts with the script's glyphs and env,
  restarts included; `check` runs the review runs, then each check variant
  not already run, collects every capture with an RGB cell (capture,
  variant, cell, glyph) and fails after writing the review page; capture
  files are `<script>.<capture>.<theme>.html` for `themes` runs.
  `src/sandbox.rs`: `tui_with` pins `COLORTERM` empty (the host daemon sets
  `truecolor` in every session); `started_with` (glyph set and env);
  `write_theme` (writes `theme` to alpha's client `tui.toml`, keeping other
  keys). `src/shot.rs`: `Shot::rgb`. `src/html.rs`: `Entry::theme`; labels
  and anchors carry the theme. `captures/README.md`: the new steps, file
  names, runs and check. `crates/scry/src/tui/config.rs`: `Settings`
  accepts `theme` (otherwise `deny_unknown_fields` would reject the file
  and show a notice; Phase 04 gives it meaning).
- **Half blocks need truecolor** (the task added after the RGB check found
  Preview's half-block images). `style::truecolor` and
  `truecolor_from_env` read `COLORTERM` (`truecolor` or `24bit`);
  `DocSettings::truecolor` (default true for models; `tui/mod.rs` sets it
  from the environment); `docview::pictures_off` gives Preview's reason
  for drawing no pictures: inline graphics off, or half blocks without
  truecolor ("the terminal has no graphics protocol and does not report
  truecolor (COLORTERM)"). Embedded images, diagrams and image files then
  show their text exactly as with graphics off; a graphics protocol is
  unaffected.
- **Tests added:** `capture::tests::{leading_steps_set_up_the_run_before_scry_tui_starts,
  a_script_runs_once_or_once_per_theme_and_is_checked_without_rgb,
  leading_steps_are_refused_naming_the_line}`,
  `html::tests::a_themed_capture_is_named_and_linked_with_its_theme`,
  `shot::tests::the_first_rgb_cell_is_found_in_either_colour`,
  `config::tests::a_theme_is_accepted`,
  `style::tests::colorterm_reports_truecolor_as_truecolor_or_24bit`,
  `docview::tests::without_truecolor_half_blocks_give_way_to_text_as_with_graphics_off`;
  `a_script_lists_its_steps_and_captures` reads the start size from `setup`.
- **Test count:** 708 before, 716 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Finding (resolved).** With no graphics protocol, Preview drew images as
  RGB half blocks under every theme, failing the check for `06`, `08`,
  `09`, `11` and `13` under `terminal` and 16 colours (`NO_COLOR` passed:
  crossterm writes no colour then). Settled by the task above, the draft
  answer to `017-visual-design-questions-03.md` question 3.
- **Finding (open).** The `NO_COLOR` check looks only for RGB, so it does
  not show that inline Markdown code is no longer marked under `NO_COLOR`
  (Phase 02); that stays open.
- **Deviations.**
  - Each run has its own sandbox rather than one per script: scripts
    change files, drafts and sessions (`11`, `14`, `15`), so a second run
    on the same sandbox would start elsewhere. A check whose variant a
    review run already is reuses it, so a script with no theme runs three
    times. The captures test takes about 40 s locally (11 s before).
  - `tui.toml` accepts `theme` now (`Settings::theme`, unused until Phase
    04): `deny_unknown_fields` would otherwise reject the file.
  - The review captures run without truecolor, so their Preview images now
    show text with the new reason instead of half blocks.
    `13-narrow-column` waits for `↳ ` instead of the external image's
    reason, which every image now shares there. `tests/tui.rs` sets
    `truecolor: true` where it builds `DocSettings` (no assertion changed).
- **Developer observations added to Phase 15:** none.

## Phase 04 - Built-in themes and session colours

Goal: `tokyo-night`, `catppuccin-latte` and `high-contrast` ship with their syntax themes and terminal palettes, chosen by `theme` or `COLORTERM`.

### Tasks
- [x] Built-in themes as TOML in `tui/style/themes/` (included at build),
      the same format as user themes (Phase 05), each with `syntax` and a
      `[terminal]` table of 16 colours plus default foreground and background.
- [x] `tokyo-night` and `catppuccin-latte` role values from the spec's theme
      colours table; unlisted roles from the family's palette.
- [x] `high-contrast` drafted from a published high-contrast theme with a
      GPL-compatible licence (source and notice kept); values recorded in
      `017-visual-design-questions-03.md` for the developer to confirm.
- [x] Bundle Tokyo Night's `.tmTheme` with its licence notice; Latte from
      `two-face`; `terminal` keeps the ANSI theme. `highlight.rs` takes the
      active theme's syntax.
- [x] `config.rs`: `theme` setting; unset, `tokyo-night` when `COLORTERM`
      is `truecolor` or `24bit`, else `terminal` (read in `tui/mod.rs`).
- [x] Session colours: in RGB themes ANSI 0–15 and default fg/bg map to
      `[terminal]`; 16–255 and RGB pass through; `terminal` passes all.
- [x] Tests: spec acceptance 6; every role resolves in every built-in;
      Latte's badge roles reach 3:1 on every Latte surface; default by
      `COLORTERM`.

### Acceptance criteria
- Spec acceptance 6 and the first half of acceptance 1 pass.

### Out of scope
- User themes, overrides, Theme…; more families (later theme files).

### Risks / blockers
- `high-contrast`'s values are a draft until the developer answers
  questions-03; nothing waits on that answer.

### Notes
- Changing themes rebuilds highlighted documents; cache by theme.

### Evidence

- **Theme files.** `tui/style/themes/` (new), included at build:
  `terminal.toml` (Phase 02's `Theme::terminal` moved into the format,
  same values, with the Fresh notice it was adapted under),
  `tokyo-night.toml`, `catppuccin-latte.toml`, `high-contrast.toml`, and
  Tokyo Night's syntax theme `tokyo-night.tmTheme` with
  `tokyo-night.LICENSE`. Format: `syntax`, `[roles]` (quoted role names;
  `fg`, `bg` as `#rrggbb` or the 16 names; `bold`, `dim`, `italic`,
  `underlined`, `reversed`, `crossed-out`), `[terminal]` (`foreground`,
  `background` and the 16 colours by name, `#rrggbb` only). Unknown keys,
  roles, colours and syntax themes are refused; Phase 05 adds `extends`,
  file and line.
- **Sources and licences** (all GPL-3.0-compatible, notices kept):
  Tokyo Night roles, palette and `[terminal]` from folke/tokyonight.nvim
  `d8e9ca64c0b8` (Apache-2.0; the tmTheme is
  `extras/sublime/tokyonight_night.tmTheme`, bundled unchanged; its
  template credits enkia/enki-theme `0b629142733a`, MIT, also in the
  notice); Latte from catppuccin/palette `07d02aa110ef` and
  catppuccin/kitty `177d447f0c36` (MIT); `high-contrast` from
  microsoft/vscode `e0f71f5b281a` (MIT), its values recorded in
  `017-visual-design-questions-03.md` question 1. Syntax: `tokyo-night`
  bundled, `catppuccin-latte` two-face Catppuccin Latte, `high-contrast`
  two-face Catppuccin Mocha (the only two-face theme reaching 7:1 on black
  for every colour), `terminal` ANSI.
- **Modules changed.** `tui/style/themes.rs` (new): parsing, `built_in`,
  `names`, `default_name`, `pick` (setting or `COLORTERM`; an unknown name
  gives the default and a notice), `syntax_theme`. `tui/style.rs`: `Theme`
  carries `syntax` and `Palette`; `Styles::syntax_theme`, `Styles::under`
  (a highlighted span on a role's background, for Diff lines),
  `Styles::clear` (an overlay clears to `surface`); `Styles::session` maps
  ANSI 0–15 and default fg/bg through the palette; under `NO_COLOR` every
  theme takes `terminal`'s modifiers. `highlight.rs`: `lines` takes
  `&Styles`; the syntax set alone is cached. `render.rs`:
  `Work::Highlight` carries `styles`. `docview.rs`: Source and Diff
  highlight stamps include `Styles::stamp`. `markdown.rs`: code blocks in
  the theme's syntax. `app.rs`: `App::set_theme`. `mod.rs`: picks the
  theme. `config.rs`: `theme` documented. `screen.rs`: the frame starts on
  `surface`. `menus`, `palette`, `editing`, `screen` dialogs: `Clear`
  became `Styles::clear`. `captures/12-highlighting.capture` runs under
  `themes tokyo-night catppuccin-latte high-contrast terminal`.
- **Tests added:** `style::tests::{every_built_in_theme_parses_and_resolves_every_role,
  built_in_themes_resolve_the_spec_colour_table,
  latte_badges_reach_three_to_one_on_every_latte_surface,
  a_sessions_ansi_colours_draw_in_the_themes_terminal_palette,
  no_color_draws_every_theme_as_terminal_does_without_colour,
  the_theme_follows_the_setting_or_colorterm,
  syntax_themes_load_and_tokyo_night_is_bundled,
  theme_files_refuse_unknown_roles_colours_and_syntax_themes}`,
  `highlight::tests::code_takes_the_themes_syntax_colours`,
  `app::tests::a_theme_changes_colours_only_and_draws_on_its_surface`;
  `highlight::tests::a_patch_colors_each_side` also checks Diff lines on
  `diff.added`/`diff.removed` under `tokyo-night`.
- **Test count:** 716 before, 726 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - Roles the table does not list: hover `#323852` (halfway between
    `bg_highlight` and `fg_gutter`), Latte's `dropzone` blue 20 % into
    base, and Latte's `git.renamed` blue, since sapphire is 2.0–2.8:1 on
    Latte's surfaces. The 3:1 test covers `attention.*` and `git.*` but
    `git.ignored`, which is faint on purpose.
  - `surface` carries the text colour too, and the screen is filled with
    it before drawing, and overlays clear to it: without that, RGB themes
    showed the terminal's own background wherever nothing was drawn.
    Overlays get `surface.raised` in Phase 10.
  - Under `NO_COLOR` every theme draws with `terminal`'s modifiers, so a
    selected row or active tab stays marked when the theme marks it by
    background only.
- **Developer observations added to Phase 15:** none.

## Phase 05 - User themes, overrides and Theme…

Goal: user theme files and role overrides load or are refused with their line, and Theme… previews, restores and persists.

### Tasks
- [x] Theme files in the client configuration directory's `themes/`, with
      `extends`; `[theme.roles]` in `tui.toml` overrides the active theme.
- [x] A file that does not parse, or names an unknown role or colour, is
      not applied; the notice names file, line and problem (`toml` spans);
      the previous theme stays.
- [x] `Cmd::Theme` (Views category) opens a picker of every theme; moving
      the selection previews; Enter saves `theme` (`config::save_theme`,
      keeping other keys, as `save_glyphs` does); Escape restores.
- [x] Unit tests: a user theme, `extends`, an override, broken files.
- [x] `tests/tui.rs`: Theme… previews, Escape restores, Enter persists
      across a restart (spec acceptance 3 and its acceptance 4 Theme part).

### Acceptance criteria
- The tests above pass; a theme switch changes no text or layout (a test
  compares `screen::text` before and after).

### Out of scope
- Reloading theme files while running; a theme editor.

### Risks / blockers
- Picker preview needs a selection-moved hook in `palette.rs`; keep it to
  `Pick::Theme`.

### Notes
- A user theme without `extends` takes `terminal`'s syntax and session
  colours.

### Evidence

- **Modules added.** `tui/theming.rs`: `Theming` (the `Catalogue` and the
  theme in use while Theme… is open, fields private) and `App::theme_picker`
  (every theme, the one in use selected, `built-in` or its file and
  `· current` as detail, a broken file listed disabled with its problem),
  `App::preview_theme` (after each key, click and paste: draws with the
  selected theme while Theme… is open, with the theme in use when the
  selection is none or broken, and restores it once the picker closed
  without a choice, by Escape, Ctrl+K or a click outside) and
  `App::keep_theme` (draws with it and returns `Effect::SaveTheme`).
- **Modules changed.** `style/themes.rs`: theme files take `extends`
  (built-in or user theme, chains resolved, circles refused) and an
  optional `syntax`; without `extends` a theme starts from no roles and
  `terminal`'s syntax theme and session colours (questions-03 question 2);
  `Problem` (line from the `toml` span, and the problem); colours, roles,
  syntax and `extends` are read with their spans, and the first problem in
  file order is reported; `Theme::read` (with a base), `Theme::overridden`;
  `Overrides` (`[theme.roles]` read from `tui.toml`'s text; a problem drops
  them all); `setting_name` (`theme = "name"` or `[theme] name`);
  `Catalogue` (`load` of `themes/*.toml`, `from_files`, `list`, `theme`,
  `pick`, which replaces the free `pick` and returns every notice). A user
  file with a built-in's name is refused, the built-in kept. `style.rs`:
  exports and module doc. `config.rs`: `Settings::theme` reads either form,
  `Settings::theme_roles`; `save_theme` (sets `name` in a `[theme]` table
  when there is one) beside `save_glyphs`, both through `save`; module doc.
  `app.rs`: `theming` field, `set_themes`, `theming`/`theming_mut`,
  `Effect::SaveTheme`; `set_theme` no longer marks the client state dirty
  (the theme is a setting, and previews would write the state each step).
  `app/keys.rs`: `Pick::Theme`; `key` and `paste` end with `preview_theme`.
  `app/mouse.rs`: `mouse` ends with it. `actions.rs`: `Cmd::Theme`,
  `Pick::Theme`. `commands.rs`: `Cmd::Theme` (`view.theme`, "Theme…",
  Ctrl+K w t). `mod.rs`: loads the catalogue from `themes/` beside
  `tui.toml`, writes `SaveTheme`, lists `theming`. `themes/terminal.toml`:
  the format note covers `extends`. `captures/02-palette.capture`: a
  `theme` capture of Theme… open on the theme in use.
- **Tests added:** `style::tests::{a_user_theme_extends_a_theme_or_takes_terminals_syntax_and_session_colours,
  overrides_change_single_roles_of_whichever_theme_is_active,
  a_broken_theme_file_is_not_applied_and_its_notice_names_file_line_and_problem,
  broken_overrides_are_not_applied_and_name_their_line,
  user_theme_files_are_read_from_the_themes_folder}`,
  `config::tests::{a_theme_table_names_the_theme_beside_its_role_overrides,
  saving_the_theme_keeps_other_keys_and_the_theme_table}`,
  `app::tests::theme_previews_the_selection_escape_restores_and_enter_keeps_it_changing_no_text`
  (compares `screen::text` before and after a switch),
  `tests/tui.rs::theme_previews_escape_restores_and_enter_persists_across_a_restart`
  (a user theme and a broken one in the sandbox client's `themes/`).
  Changed: `style::tests::theme_files_refuse_unknown_roles_colours_and_syntax_themes`
  no longer expects a file without `syntax` to be refused (question 2);
  `style::tests::the_theme_follows_the_setting_or_colorterm` calls
  `Catalogue::pick`; the ownership test also reads `Theming`.
- **Test count:** 726 before, 735 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - `theme = "name"` and `[theme.roles]` cannot share one TOML file, so
    `theme` is also read as a `[theme]` table with `name` beside
    `[theme.roles]`; raised as `017-visual-design-questions-03.md` question
    4, with this as its draft.
  - A problem in `[theme.roles]` drops only the overrides, with a notice
    naming `tui.toml`'s line; other settings still apply. A wrong shape of
    `[theme]` itself (an unknown key) refuses the settings as any unknown
    key does.
  - At start, besides the configured theme's problem, every user file not
    applied is told in the notice, so a broken file is seen before Theme…
    is opened.
- **Developer observations added to Phase 15:** none.

## Phase 06 - Icons

Goal: chrome icons and file-type icons exist in all three glyph sets and show in Glyph check.

### Tasks
- [x] `glyphs.rs`: workspace by route, project, branch, folder-open,
      source/preview/diff, close, modified, filter, search, history, with
      the mockup README's Nerd names; `unicode` and `ascii` forms; one
      workspace glyph (`▣`, `#`) outside `nerd`.
- [x] `tui/icons.rs` (new): about 60 extensions and names adapted from
      Fresh's `view/file_icons.rs` (commit `c3b9259846fd`), with its notice;
      generic file icon otherwise and in `unicode` and `ascii`.
- [x] Use file icons in the navigator, tabs (label) and Find file.
- [x] Glyph check (`screen.rs` `glyph_check`) shows the new icons.
- [x] Tests: every icon is one cell and has three forms; lookups by name and
      extension; Glyph check lists them.

### Acceptance criteria
- The tests above pass; a capture shows Glyph check with the icons.

### Out of scope
- Git status icons (letters stay); navigator accordion (018).

### Risks / blockers
- Fresh's table may name icons outside the Nerd Font Mono width rules;
  keep only one-cell codepoints.

### Notes
- The width test in `glyphs.rs` covers the new entries.

### Evidence

- **Modules added.** `tui/icons.rs`: `BY_NAME` (15 names) and
  `BY_EXTENSION` (86 extensions), 63 distinct icons, adapted from Fresh's
  `view/file_icons.rs` (sinelaw/fresh `c3b9259846fd`, GPL-3.0-or-later,
  "Copyright (c) Noam Lewis" kept in the module doc with the repository,
  path and commit); `nerd` (name wins over extension, case and path
  ignored, `.env*`), `file` (the type's icon in `nerd`, else the glyph
  table's `file`, overrides included), `distinct`, `sample_rows`. Every
  code point was checked against JetBrainsMono Nerd Font Mono's glyph
  names, as were the 14 chrome icons.
- **Modules changed.** `glyphs.rs`: 14 entries (`workspace-local`,
  `workspace-remote`, `workspace-container`, `project`, `branch`,
  `folder-open`, `source`, `preview`, `diff`, `close`, `modified`,
  `filter`, `search`, `history`) with the mockup README's Nerd classes;
  `Glyph::ICONS`; `icon_sample`. `navigator.rs`: file rows in Files and
  Changes draw `icons::file`; an expanded folder or root draws
  `folder-open`. `screen.rs`: `App::tab_icon` and file tabs drawn
  ` icon name `; the opening file view's heading; Glyph check shows each
  set's chrome icons under its status marks and three rows of `nerd`
  file-type icons. `palette.rs`: `Choice::icon`, drawn before the label
  and never matched. `actions.rs`, `browse.rs`: Find file's changed files,
  roots (`folder`) and name matches carry icons. `mod.rs`: module table.
  `captures/05-about.capture`: `glyph-check`, then nerd chosen there,
  `find-file-icons` and `file-icons` (Changes rows and a tab).
- **Tests added:** `glyphs::tests::chrome_icons_are_the_mockups_nerd_font_classes_with_one_workspace_mark_elsewhere`;
  `icons::tests::{every_file_icon_is_one_cell_without_emoji_or_selectors,
  the_table_covers_about_sixty_kinds_of_file,
  names_win_over_extensions_case_and_path_ignored,
  only_nerd_draws_file_types_and_others_draw_the_generic_file_glyph,
  sample_rows_keep_their_bars_aligned}`;
  `browse::tests::files_tabs_and_find_file_carry_file_type_icons`;
  `app::tests::glyph_check_shows_the_chrome_and_file_type_icons`.
  `glyphs::tests::samples_keep_their_bars_aligned` also checks
  `icon_sample`; the existing one-cell test covers the new entries.
- **Test count:** 735 before, 743 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - The spec gives `unicode` and `ascii` forms only for workspaces; the
    other forms are drafts raised as `017-visual-design-questions-03.md`
    question 5 (Source is `≡`, since the mockup's `{}` is two cells).
  - File tabs and Find file rows carry the generic mark (`·`, `-`) in
    `unicode` and `ascii`, as Icons 2 reads, where the mockup's `unicode`
    tabs have none; raised as question 6.
  - From Fresh's table: colours dropped (cells are styled through roles);
    Markdown uses `nf-dev-markdown` as the mockup does, so `README.md`
    takes it rather than Fresh's book; Fresh's default and folder icons
    give way to the glyph table's `file`, `folder` and `folder-open`.
    Fresh's table is kept whole: "about 60" is its 63 distinct icons.
  - Only `folder-open` is drawn by existing chrome; the other chrome icons
    are in the table and Glyph check for Phases 07–12 and 018 to draw.
  - Glyph check's review capture joins `05-about` rather than a new script,
    so Phase 13's `16-documents-focused` keeps its number.
- **Developer observations added to Phase 15:** none (Phase 15's first task
  already covers Nerd icons in the four terminals).

## Phase 07 - Panels, dividers and status line

Goal: groups draw without boxes, separated by one-cell dividers with heavy focused edges, over the new status line and session footer.

### Tasks
- [x] `tui/chrome.rs` (new): title row, divider, keycap.
- [x] `layout.rs`: groups separated by one divider cell instead of two
      borders; `Divider::rect` is that cell.
- [x] `screen.rs` `draw_group`: no `Block`; the navigator and Attention get
      a title row on `surface.strip` over `surface.navigation` (counts and
      toggles right); a group with tabs uses its strip as title; drop `▶`.
- [x] Focused group's edges heavy in `border.focused` with `┨ ┡ ┩` joins;
      `ascii` uses `=` and bold `|`; stale panels per the Values table.
- [x] Status line on `surface.strip`: `Input → target · project ·
      workspace`, the selection's path in `text.disabled`, keycaps `Ctrl+K
      Commands` and `Ctrl+P Palette`.
- [x] Session footer as the view's bottom row (free, held here, held
      elsewhere); Fit asks for the view minus the footer.
- [x] Tests: divider geometry, focused edges in each glyph set, unfocused
      content styled as focused, status line text, footer states.
- [x] Captures in the three themes: panels focused, unfocused, stale.

### Acceptance criteria
- The tests pass; existing tests updated only where geometry changed.

### Out of scope
- Tabs, hover, menus, scrollbars; the Layout button (019).

### Risks / blockers
- Groups grow (one divider cell for two borders, no top or bottom border); size assertions in `tests/tui.rs` and
  `layout.rs` thresholds shift; check compact collapse still triggers.

### Notes
- A group holding the navigator or Attention with other tabs keeps a strip.

### Evidence

- **Modules added.** `tui/chrome.rs`: `content` (a group less its strip
  row), `screen` and `footer_row` (a session view's screen and footer),
  `Title`, `title_row`, `strip_title`, `footer`, `keycap`, `Arm`, `line`
  (every light/heavy arm combination of U+2500–U+257F; `ascii` `|`, `-`,
  `=` and `+`), `divider_cells` (a divider cell reaches along its divider
  to both ends and across to a divider cell beside it; an arm is heavy
  where both its cells lie on the outline one cell outside the focused
  group) and `draw_dividers` (`border.focused` heavy, bold in `ascii`;
  `divider` light).
- **Modules changed.** `layout.rs`: siblings are placed one cell apart
  (`spacing(1)`); `Divider::rect` is that cell across the node; a row's or
  column's minimum counts its dividers. `screen.rs`: `draw_group` draws no
  `Block` and no `▶`: a title row (`Projects` with `Focus mode`,
  `Attention` with its count; the name is the panel's tab hit) when the
  navigator or Attention is alone in its group, else `draw_strip` (tabs on
  `surface.strip`, the group's name right-aligned, `◌` in
  `workspace.disconnected` and the name in `text.muted` when the selected
  view's workspace is not live); content on `surface.navigation` or
  `surface`; dividers drawn after the groups and hit as the cell itself; a
  session view's bottom row is its footer (`terminal::status`, right-aligned
  on `surface.strip`); the status line starts with a space, `Input →` in
  `text.muted` and the target in `text`, then the selection's path
  (`App::place` of the captured target) in `text.disabled`, indicators,
  and keycaps `Ctrl+K Commands` and `Ctrl+P Palette` (hits `Commands`,
  `Palette`); help says divider for border. `app/focus.rs`:
  `shown_terminals` takes `chrome::screen`, `edge` finds the one-cell
  dividers. `app/mouse.rs`: a dragged divider follows the pointer.
  `docview.rs` `shown_documents` and `actions.rs` `size_for` take
  `chrome::content` and `chrome::screen`. `navigator.rs`, `attention.rs`,
  `docview.rs`: the selected row is on `surface.selected` whether or not
  its group is focused (Chrome 10; the mockup's unfocused navigator shows
  it so), and their `focused` parameters are gone. `mod.rs`: module table.
  `integration-tests/src/capture.rs` and `captures/README.md`: a `stop
  beta` step (beta's daemon stops, so its views go stale; once per
  script). `captures/17-panels.capture` (new, 140 × 32, `themes
  tokyo-night catppuccin-latte terminal`): `navigator-focused`,
  `terminal-focused` (footer `control yours`), `navigator-unfocused`,
  `stale`; `09-tab-drag` and `13-narrow-column` drag `"README.md"`.
- **Tests added:** `chrome::tests::{lines_join_light_and_heavy_arms,
  every_box_character_names_its_own_arms,
  a_group_strip_content_screen_and_footer_stack}`;
  `app::tests::{groups_are_one_divider_cell_apart_with_strips_and_no_boxes,
  the_focused_groups_edges_are_heavy_in_each_glyph_set,
  an_unfocused_groups_content_draws_as_a_focused_groups_does,
  the_status_line_names_where_input_goes_the_selections_path_and_has_keycaps,
  a_session_footer_sits_under_its_screen_in_each_control_state_and_fit_leaves_it_room,
  a_panel_showing_a_disconnected_workspace_is_marked_stale}`;
  `captures::panels_dividers_and_status_line`. `layout::tests::groups_fill_the_screen_with_preferred_sizes_and_weights`
  also checks each divider is the cell between its children; the capture
  parser tests cover `stop beta` and its refusals.
- **Updated for geometry only:** `layout` (122 → 120 cells beside
  Projects), `app::tests` (title rows for `▶ Projects`, the status line's
  leading space and keycaps, the divider dragged at `projects.right()`, the
  Agents strip found by its right-aligned name, the picker's own `›`, a new
  shell's size less strip and footer, the focused title in
  `title.focused`), `tests/tui.rs` (no `┏▶`, `┃›` or `━` after a tab; tabs
  found on the top row by `tab_at`; keycap and `Input →` columns;
  `left_column` stops at any vertical divider character).
- **Test count:** 743 before, 753 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - Footer wording is unchanged: held here reads `control yours`, held
    elsewhere `view only: another client has control` (as `tests/tui.rs`
    waits for). A footer too long for its view keeps its start.
  - Stale applies to tab groups (the selected view's workspace is not
    live); the navigator's and Attention's title rows span every workspace
    and are never stale. A strip too full for the group's name drops it,
    stale mark included, so `17-panels` runs at 140 × 32.
  - Projects' toggle stays the words `Focus mode` / `Focus mode off`; the
    mockup's `◉` has no glyph-table entry or `ascii` form.
  - An empty group's name moves to the right of its strip, as every
    strip's. The status line drops its `│` separators; F1 still opens the
    palette though the keycap reads Ctrl+P.
  - New script number 17: 16 stays Phase 13's `16-documents-focused`.
- **Developer observations added to Phase 15:** none (its first task
  already covers the heavy joins in the four terminals).

## Phase 08 - Hover and drag

Goal: every recorded hit highlights under the pointer and names itself, redrawing only when the target changes, and drags follow the spec's threshold and zones.

### Tasks
- [x] `app/mouse.rs`: `Pointing` keeps the hovered `Hit`; `Hit::name()`
      gives the status-line name; a move that keeps the target returns no
      redraw, and the event loop (`tui/mod.rs`) skips that draw.
- [x] Hover states for nav and Attention rows (`surface.hover`), keycaps,
      segments, dividers (`divider.hover`).
- [x] 3-cell drag threshold for tabs; divider drag resizes live (exists).
- [x] Drop zones: wash and border (`dropzone`, `dropzone.border`) over the
      target, right and bottom 25 % bands split, centre moves; release
      outside any zone leaves the tab.
- [x] Tests: hover redraw decision; names; threshold; zones.
- [x] `tests/tui.rs`: dragging a divider resizes; a tab drag draws its zone.
- [x] Captures (three themes): hover, divider hover and drag, each zone.

### Acceptance criteria
- Spec acceptance 4's divider and drop-zone parts pass.

### Out of scope
- New drop targets beyond the spec's; arrangement commands (019).

### Risks / blockers
- Terminals that report motion only with a button held send no hover;
  that is a developer observation.

### Notes
- `08-hover` and `09-tab-drag` captures are updated, not replaced.

### Evidence

- **Modules changed.** `tui/app/mouse.rs`: `Hit::hovers` (tabs and
  title rows, navigator and Attention rows, dividers, presentation
  segments, the keycaps), `Hit::name(&App)` (a tab's label with "click to
  show, drag to move"; a navigator row's path, or its breadcrumb when it
  has none; an Attention row's breadcrumb; a divider's direction; a
  segment's action or reason; what a keycap opens), `Hit::is_row`;
  `Pointing` keeps `hovered` (settled by each draw, `settle_hover`) and
  `quiet`; `hover_point` (none while an overlay, the Ctrl+K menu or a drag
  is up), `hovering`, `hover_hit`, `take_quiet` (a move whose target equals
  the one last drawn, with no effects); `Drag::Tab` carries `from` and
  moves once the pointer is `DRAG_THRESHOLD` (3) cells away on either axis;
  `Drag::holds`. `tui/mod.rs`: the event loop skips the draw after a quiet
  move. `screen.rs`: a hovered or held divider in `divider.hover`;
  `App::drop_zone` (a move's whole content, a split's right or bottom
  half) drawn over the groups; the status line records its keycaps before
  its text, names a hovered control before `Input →` and a hovered row's
  whole name where the selection's path goes, and says "Resizing: release
  to keep the new sizes" while a divider is held; `indicators` split from
  `status_text`. `chrome.rs`: `keycap` takes its rect and a hovered flag
  (label in `text` on `surface.hover`); `drop_zone` (wash in `dropzone`,
  light box in `dropzone.border`, `+ - |` in `ascii`). `navigator.rs`,
  `attention.rs`: `render` takes the hovered row; that entry (every line
  of it) is on `surface.hover` unless selected. `docview.rs`: segments
  hover through `hovering`. Captures: `08-hover` (now `themes tokyo-night
  catppuccin-latte terminal`: `row-hover`, `keycap-hover`,
  `divider-hover`, `divider-drag`, `hover`) and `09-tab-drag` (same themes:
  `dragging`, `dropped`, `split-down`, `split-right`).
- **Tests added:** `app::tests::{a_pointer_move_redraws_only_when_the_hovered_target_changes,
  hovered_rows_and_controls_highlight_and_name_themselves_in_the_status_line,
  a_pressed_tab_moves_only_once_dragged_three_cells,
  a_dragged_tab_draws_its_drop_zone_where_it_would_land,
  a_held_divider_stays_lit_and_resizes_live}`,
  `chrome::tests::a_drop_zone_washes_its_rect_inside_a_box_in_each_glyph_set`,
  `tests/tui.rs::dragging_a_divider_resizes_and_a_held_tab_draws_its_drop_zone`
  (spec acceptance 4's divider and drop-zone parts: the divider follows
  the pointer before the release; a held tab's box and `dropzone` wash
  over Agents; released off every group, the tab stays).
- **Test count:** 753 before, 760 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - `Hit::name` takes `&App`: a hit holds ids, and its name needs labels
    and paths.
  - A hovered row's name stands where the selection's path does (as TUI
    design's "the status line shows the full path of the selected or
    hovered row"), so a long path never pushes `Input →` off the line; a
    control's name leads, as the segment's did. Cutting a long path at its
    start is Phase 10's.
  - Tabs hover only by name here; their hover style is Phase 09's. Menu,
    palette, picker and dialog rows do not hover yet (Phase 10), and
    nothing under an overlay hovers.
  - The drop zone washes the half a split would take, as Fresh draws it,
    and a move's whole content; the 25 % bands are still measured over
    the whole group, strip included, until Phase 09 gives the strip its
    insert.
  - The threshold counts 3 cells on either axis (Fresh starts past 3).
- **Developer observations added to Phase 15:** none (its second task
  already covers hover with no button held).

## Phase 09 - Tab strip and presentation row

Goal: tabs look like tabs and documents get the presentation row and current-line gutter.

### Tasks
- [x] Tab strip on `surface.strip`: icon, name, close; one cell between
      tabs; group name right; active focused, active unfocused, inactive,
      hover, temporary, dragging; `×` with hover pill and pressed, `●` when
      modified; `‹` `›` overflow keeping the active tab visible.
- [x] Tab-strip insert: a tab dragged over a strip shows an insert mark and
      drops at that position (`Drop::Insert`).
- [x] `docview.rs` `draw_switch`: segmented `Source │ Preview │ Diff` with
      icons; active, hover, unavailable (reason on hover); state, language
      chip, encoding and line ending only when not UTF-8 and LF, `line:column`.
- [x] Source gutter in `gutter`; the cursor's line on `line.current`.
- [x] Tests: tab states and close, overflow, insert, segments, chip text,
      current line; `tests/tui.rs`: hovering a tab changes its style and
      names it.
- [x] Captures (three themes) for each tab, close, overflow and segment state.

### Acceptance criteria
- Spec acceptance 4's tab-hover part passes.

### Out of scope
- Clickable language chip (020); tab reordering commands.

### Risks / blockers
- The chip needs the syntax name from `highlight::syntax_for`.

### Notes
- Shortest unique tab names stay as today.

### Evidence

- **Modules added.** `tui/tabstrip.rs`: `Strips` (each group's first
  shown tab and the selected tab it last showed; private fields, in the
  ownership check) with `fit` (all tabs from a one-cell margin when they
  fit; otherwise `‹` and `›` take the margin and the last cell and whole
  tabs show from where the strip is scrolled, a new selection scrolled
  just into view, never past where the last tabs fill it) and `scroll`.
- **Modules changed.** `screen.rs`: `draw_strip` draws each tab as
  ` icon name close ` (`TabFace`, `tab_face`, `draw_tab`) one cell apart:
  `tab.active` focused, `tab.active.unfocused`, `tab.inactive`, `tab.hover`
  on an inactive tab under the pointer, italic while Temporary, washed in
  `dropzone` while dragged; `×` (`Hit::TabClose`) with its pill in
  `tab.close.hover`, swapped while pressed (`Styles::pressed`), `●` in
  `tab.modified` for a document with unsaved changes until hovered;
  Projects and Attention have no close; overflow caps in `button`,
  `button.hover`, `text.disabled` at an end (`Hit::Overflow`); the strip
  no longer shows `~` (`tab_label` keeps it for text, `tab_name` is the
  strip's); `tab_icon` gives sessions the agent or shell mark;
  `drop_zone` and the drag status text cover `Drop::Insert`; help names
  the close button, caps and strip insert. `app/mouse.rs`: `Hit::TabClose`
  and `Hit::Overflow` (hover, names, right-click), `Drag::Close` (closes
  through Close view, so a draft asks first, only when released over its
  button), `Drop::Insert { group, before }`, `drop_at` (a strip row
  inserts; the split bands are 25 % of the content, no longer of the
  whole group), `strip_tabs`, `insert_at` (no drop where the tab already
  is), `pointer`. `app/focus.rs` `insert_tab`; `panels.rs`
  `Panels::insert_tab`; `editing.rs` `modified`; `app.rs` `strips` and
  `strips_mut`. `chrome.rs` `insert_mark` (`┃`, `|` in `ascii`, in
  `dropzone.border` on `dropzone`). `docview.rs`: `draw_switch` after a
  one-cell margin, ` icon Label ` segments joined by `│` on
  `surface.selected`'s ground (`Styles::ground`): active `tab.active` in
  the focused group, else `text.soft` filled under `text.on-accent`
  (`Styles::filled`), hovered on `surface.hover`, unavailable in
  `text.disabled`; the state three cells on; `document_facts` and
  `draw_facts` (the language chip from `highlight::syntax_for`, `Image`
  or `Binary`; `UTF-8 · CRLF` or `not UTF-8 · LF` only when either is not
  the default; `line:column` in Source); `draw_source` puts the cursor's
  line on `line.current` with its number in `text`. `style.rs`:
  `ground`, `filled`, `pressed`. Themes: `tab.close.hover` gains a pill
  background (`#414868`, Latte surface2 `#acb0be`, high-contrast
  `#383a49`, `terminal` reversed red); Latte's `tab.hover` is surface0
  `#ccd0da`, since crust is the strip's own colour. `mod.rs` module
  table. Captures: `18-tab-strip.capture` (new, 172 × 48, `themes
  tokyo-night catppuccin-latte terminal`): `tabs`, `tab-hover`,
  `close-hover`, `close-pressed`, `source-and-unavailable`,
  `segment-hover`, `unfocused`, `modified`, `insert`, `overflow` (at
  80 × 32), `overflow-hover`; scripts 06, 08, 09, 11, 13 and 15 wait for
  the new row.
- **Tests added:** `tabstrip::tests::{tabs_that_fit_show_from_the_margin_without_caps,
  an_overflowing_strip_scrolls_to_a_new_selection_and_the_caps_scroll_it,
  a_tab_wider_than_the_strip_is_shown_cut}`,
  `panels::tests::a_tab_inserted_goes_before_its_neighbour_or_last`,
  `app::tests::{tabs_draw_active_inactive_hovered_and_temporary_with_a_close_button_that_closes_on_release,
  tabs_that_do_not_fit_scroll_between_caps_and_a_new_active_tab_scrolls_into_view,
  a_tab_dropped_on_a_strip_goes_in_at_its_insert_mark,
  a_session_tab_carries_its_agent_or_shell_mark_and_fixed_panels_no_close}`,
  `docview::tests::{the_presentation_row_shows_segments_with_icons_the_language_line_endings_and_the_cursor,
  a_modified_tab_shows_its_mark_until_its_close_button_is_hovered}`,
  `tests/tui.rs::hovering_a_tab_changes_its_style_and_names_it` (spec
  acceptance 4's tab-hover part), `captures::tab_strip_and_presentation_row`.
- **Updated:** the switch's text and hover style
  (`docview::tests::the_presentation_switch_is_a_control_that_hovers_and_switches_on_click`,
  `tests/tui.rs`), a Temporary tab checked italic instead of `~`, tab text
  with marks and `×` (`app`, `browse` tests), the drop-zone test (the
  dragged tab is washed).
- **Test count:** 760 before, 772 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - A group too narrow for the row's state drops the facts, then the
    segments' icons, with two cells before the state
    (`017-visual-design-questions-03.md` question 7). At 120 columns the
    default Documents is 44 cells, so the 120-column tests and scripts
    wait for `Source │ Preview │ Diff   Following file`; the new script
    runs at 172 × 48 to show the icons.
  - The caps scroll a tab at a time and may scroll the active tab away;
    a change of selection scrolls it back into view (question 8).
  - The strip draws no `~`; a Temporary tab is italic alone, as the
    mockup draws it. Names in text (hover, Go to tab) keep `~`.
  - The close pill needs a background the theme table does not list, so
    `tab.close.hover` gained one in each built-in theme. A pressed
    button is its hover style with reversing toggled.
  - The active tab does not change under the pointer (it already has
    the accent); it still names itself.
  - Session tabs carry the agent or shell mark, as the mockup draws.
  - Docs (`tui-walkthrough.md`, `platform-testing.md` H17) still show
    `[ Source │ Preview │ Diff ]`; Phase 14 updates them.
- **Developer observations added to Phase 15:** none.

## Phase 10 - Menus, palette, dialogs and row fitting

Goal: overlays draw raised with a shadow over a dimmed screen, controls look like controls, and long rows end in `…`.

### Tasks
- [x] `menus.rs`, `palette.rs`, `location.rs`, `entries.rs`, `editing.rs`,
      `newfile.rs`, `screen.rs` dialogs: `surface.raised`, strip title,
      one-cell shadow, items normal, hover, selected, disabled with reason in
      the status line; `match` characters.
- [x] Behind an overlay, every cell blends 40 % toward `surface` (style
      module); in 16 colours and `NO_COLOR` it adds `DIM`.
- [x] Buttons `[ Label ]`: normal, hover, pressed, default, disabled.
- [x] Rows in the navigator, menus, palette and pickers end in `…`; paths
      cut at the start (`…/src/tui/view.rs`) in rows and the status line;
      hover or selection names the whole row.
- [x] Tests for each; `tests/tui.rs`: a long navigator row ends in `…`, a
      long Find file path starts with `…`, hovering names each whole.
- [x] Captures (three themes): menu, palette, dialog, button states.

### Acceptance criteria
- Spec acceptance 4's row and path parts pass.

### Out of scope
- New commands or menu entries (019).

### Risks / blockers
- Blending needs RGB for both cells; indexed cells take `DIM`.

### Notes
- Ctrl+K root keeps its "Command palette" row.

### Evidence

- **Modules changed.** `style.rs`: `Styles::dim_behind` (each RGB colour
  blends `BEHIND` = 40 % toward `surface`'s background; a foreground that
  is not RGB, and every cell in `terminal` or under `NO_COLOR`, takes
  `DIM`; text unchanged), `Styles::shadow` (RGB colours `SHADOW` = 35 %
  toward black, text kept; nothing where nothing blends), `Styles::on`,
  integer `blend`. `chrome.rs`: `raised` (cleared to `surface.raised`,
  title row on `surface.strip` with the title in `title.focused` and an
  optional right text in `text.muted`, shadow below and right clipped to
  the bounds; the body is the rect less title row, bottom row and a
  one-cell margin each side, as a bordered block's inside was), `Pointer`,
  `Button`, `button` (`[ Label ]` in `button`, `button.default`,
  `button.hover`, pressed as its hover reversed, `text.disabled`; the
  key's letter underlined), `button_text`, `button_width`, `fit_end`,
  `fit_end_text`, `fit_path`. `menus.rs`: the Ctrl+K menu and context
  menus raised (the context menu's breadcrumb is its title row), rows
  fitted, `mark_row` (selected `surface.selected`; hovered
  `surface.hover`, text the hover colour would hide turned to `text`).
  `palette.rs`: raised; the scope right of the filter; rows fitted
  (`Choice::path` labels keep their end, others end in `…`); matched
  characters in `match` (frizbee's byte offsets into the haystack);
  hover; `Picker::whole`. `location.rs`: rows fitted, hover. `editing.rs`:
  `choice_dialog` raised with `choice_buttons` (Enter's is the default; a
  letter not in its label goes before it); Review and the comment surface
  raised. `entries.rs`, `newfile.rs`, `scripted.rs`: buttons and pointer.
  `screen.rs`: what is behind a menu, the palette or a dialog is dimmed
  (not behind Resize or the comment surface); `dialog` raised; the status
  line is drawn last so that it names overlay rows and buttons; it names
  an open menu's or picker's selected row (an unavailable command with its
  reason) as it names a hovered row, and fits that name or path to the
  room left, a path cut at its start. `app.rs`: `tips`,
  `record_buttons`, `tip`. `app/mouse.rs`: menu, picker, context and
  button hits hover and name themselves while an overlay is open (only
  they); `overlay_pointer`; `Drag::Press` (a button acts on its release
  over it); `command_name`; a navigator row cut to fit is named by its
  whole text. `navigator.rs`: rows end in `…`; a Files root and a Changes
  path too long keep their end. `navigator.rs`, `attention.rs`: hover
  through `mark_row`. `actions.rs`, `browse.rs`: Find file choices are
  paths. Captures: `19-overlays.capture` (new, `themes tokyo-night
  catppuccin-latte terminal`): `menu-unavailable-hover`, `palette-match`,
  `context-hover`, `dialog`, `button-hover`, `button-pressed`.
- **Tests added:** `style::tests::{behind_an_overlay_rgb_blends_toward_surface_and_the_rest_dims,
  a_shadow_darkens_rgb_and_keeps_text}`,
  `chrome::tests::{a_row_that_does_not_fit_ends_in_an_ellipsis_keeping_its_styles,
  a_path_that_does_not_fit_keeps_its_end_from_a_separator,
  a_raised_surface_has_a_strip_title_a_body_and_a_shadow_inside_its_bounds,
  a_button_draws_each_state_with_its_key_underlined}`,
  `palette::tests::{matched_characters_draw_in_match,
  a_long_row_ends_in_an_ellipsis_and_a_long_path_keeps_its_end}`,
  `menus::tests::a_hovered_row_keeps_its_text_readable_and_the_selected_row_its_mark`,
  `app::tests::{menus_the_palette_and_dialogs_rise_over_a_dimmed_screen_with_a_shadow,
  menu_and_palette_rows_hover_and_name_themselves_and_why_they_are_unavailable,
  dialog_buttons_hover_press_and_choose_on_release_over_them,
  a_long_navigator_row_ends_in_an_ellipsis_and_a_long_path_keeps_its_end}`,
  `tests/tui.rs::long_rows_end_in_an_ellipsis_long_paths_keep_their_end_and_hover_names_them_whole`
  (spec acceptance 4's row and path parts), `captures::menus_palette_and_dialogs`.
- **Updated:** button text (`[ Keep my draft ]`, `[ Replace ]`, `[ Move to
  Trash ]`, `[ Delete permanently… ]`) in `editing`, `entries` and
  `recovery` tests; Glyph check's samples matched without their trailing
  space (rows are trimmed now that no border follows them); the New shell
  here test counts the selected profile row instead of `│›` and reads the
  filter up to the scope beside it.
- **Test count:** 772 before, 787 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - In `terminal`, `high-contrast` (all surfaces black) and under
    `NO_COLOR` a raised surface has no shade of its own and the shadow
    draws nothing (the screen behind is already `DIM`): an overlay stands
    out by the dimmed screen and its `title.focused` strip title. A box
    would change text between themes (Themes 8).
  - The comment surface is raised but dims nothing: the text it adds to
    is behind it. Resize draws no overlay and dims nothing.
  - Choice keys stay visible: a button underlines its key's letter, or
    shows the letter before its label when the label has none; Enter's
    choice is the default button, Escape's is labelled as before. A
    button acts on its release over it (as the tab close does), so it
    can show pressed. Its hover name is `Click: Label (key)`.
  - The palette keeps its `Target:` and `Search:` lines; its scope moved
    from the title row to the right of the filter, where a long one is
    cut at its end. Menu footers stay text, not keycaps (Phase 13 compares
    with the mockup).
  - A hovered row's text that the hover colour would hide turns to
    `text` (`terminal` draws disabled and muted text and hover alike in
    bright black); applied to navigator and Attention rows too.
  - A navigator row cut to fit is named by its whole text on hover; one
    that fits keeps Phase 08's name (its path or breadcrumb). Navigator
    roots and Changes paths keep their end.
  - The end-to-end test runs at 250 × 40: the sandbox's breadcrumb (a
    temporary path) leaves too little of the status line at 120 columns to
    name a long path whole.
  - The `NO_COLOR` inline-code finding (Phase 02) stays open: this phase
    does not touch `text.soft`.
- **Developer observations added to Phase 15:** none (its captures task
  covers the overlays' look per theme).

## Phase 11 - Vertical scrollbars

Goal: everything that scrolls vertically shows a scrollbar on overflow, with track paging and thumb dragging.

### Tasks
- [x] `tui/scrollbar.rs` (new): vertical and horizontal bars in background
      colours only; shown only on overflow; thumb `border.focused` in the
      focused group; hover and dragging; `Hit::Scrollbar` and `Drag::Thumb`.
- [x] Vertical bars on Source, Preview, Diff, the navigator, menus, the
      palette and pickers, Review's columns and the terminal history view.
- [x] Track click pages toward the click; thumb drag scrolls proportionally.
- [x] Tests: thumb size and place, overflow only, paging, dragging;
      `tests/tui.rs`: a click on a track pages.
- [x] Captures (three themes): track, thumb, hover, focused and unfocused.

- [x] Phase 02 finding: under `NO_COLOR`, inline Markdown code is marked
      again (a modifier on its role), with a test.

### Acceptance criteria
- Spec acceptance 4's track part passes.

### Out of scope
- Horizontal bars (Phase 12).

### Risks / blockers
- The bar takes a column from Source and Preview; Preview's wrap width and
  image fit shrink by one.

### Notes
- Live terminal bars come in Phase 12.

### Evidence

- **Modules added.** `tui/scrollbar.rs`: `Extent` (total, view, offset;
  `overflows`, `most`), `Axis`, `Bar` (`vertical` in an area's right
  column and `horizontal` on its bottom row, each only on overflow;
  `thumb`: the view's share of the track, at least one cell, placed as the
  offset is among the offsets there can be; `thumb_rect`, `on_thumb`;
  `page`: one view toward a click on the track, kept within the content,
  unchanged on the thumb; `grab` and `drag`: the thumb held where pressed
  moves the offset in proportion), `beside` (an area less its right
  column), `draw` (every cell a blank on the ground's surface with
  `scrollbar.track`; the thumb `scrollbar.thumb`, `border.focused` filled
  as an active tab is when its group is focused, `scrollbar.thumb.hover`
  hovered or held).
- **Modules changed.** `app/mouse.rs`: `Scrolls` (Document, Terminal,
  Navigator, Attention, Menu, Context, Picker, Browser, Review),
  `Hit::Scrollbar { scrolls, bar, thumb }` (hovers; names itself;
  overlay bars answer while their overlay is open), `Drag::Thumb`; a press
  on a track pages, on a thumb starts the drag, which scrolls on each
  move; the wheel over a bar moves the view by 3; `scroll_to` per target;
  `draw_bar` draws and records track and thumb. `docview.rs`: Source,
  Preview and Diff keep their last column for the bar (`Shown::area`
  less it, so Preview lays out and fits pictures one cell narrower); the
  draws return what they scrolled, the bar drawn under Diff's header line.
  `terminal.rs`: `Term::extent`, `Term::scroll_to`; the history view's bar
  over the view's last column (`screen.rs`), the cursor hidden under it.
  `navigator.rs`: `extent`, `scroll_to` (the entry holding the line at the
  top). `attention.rs`: `top`, `scroll_to`. `palette.rs`:
  `Picker::scroll_to`; `render` returns the list's bar in the raised
  surface's right margin. `menus.rs`: the Ctrl+K menu's and context
  menus' rows scroll, keeping the selection in view (they were cut
  before); `Menu::scroll_to`, `ContextMenu::top` and `scroll_to`; bars
  in the right margin. `location.rs`: `Browser::scroll_to`; `render`
  returns its bar (`entries.rs` draws it). `editing.rs`: Review's three
  columns each draw a bar in their last cell, scrolling together.
  `screen.rs`: bars on the navigator and Attention (rows one cell
  narrower only when they overflow), the menus, palette and context menu;
  the status line says "Scrolling: drag along the bar, release to stop"
  while a thumb is held; help mentions the bars. `mod.rs`: module table.
  `style.rs`: `text.soft`'s `Role::mono` is reversed (the Phase 02
  finding). Capture `20-scrollbars.capture` (new, `themes tokyo-night
  catppuccin-latte terminal`): `focused`, `thumb-hover`, `track-hover`,
  `paged`, `unfocused`, `palette`.
- **Tests added:** `scrollbar::tests::{a_bar_shows_only_when_the_content_overflows,
  the_thumb_is_the_views_share_placed_at_its_offset,
  a_click_on_the_track_pages_toward_it_and_on_the_thumb_does_nothing,
  dragging_the_thumb_scrolls_in_proportion,
  a_bar_draws_in_background_colours_only_lit_and_focused}`,
  `terminal::tests::the_history_views_extent_runs_from_the_oldest_row_to_the_screens_bottom`,
  `navigator::tests::scrolling_to_a_line_moves_the_top_and_keeps_the_selection_in_view`,
  `location::tests::a_long_list_shows_a_bar_beside_it_and_scrolling_keeps_the_selection_shown`,
  `docview::tests::source_preview_and_diff_show_a_bar_in_their_last_column_only_when_they_overflow`
  (overflow only, track paging both ways, thumb hover, drag to the end
  and back, focused and unfocused thumbs, Preview's narrower layout,
  Diff under its header), `app::tests::{the_navigator_and_attention_show_bars_on_overflow_that_page_and_keep_the_selection_shown,
  menus_the_palette_and_review_scroll_their_lists_by_the_bar,
  reviews_columns_scroll_together_by_their_bars,
  a_terminals_history_view_shows_a_bar_over_its_last_column_and_the_live_screen_none}`,
  `markdown::tests::without_colour_inline_code_is_still_marked_as_code`,
  `tests/tui.rs::a_click_on_a_scrollbars_track_pages_the_view` (spec
  acceptance 4's track part), `captures::scrollbars`.
- **Test count:** 787 before, 803 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - Source, Preview and Diff always keep their last column for the bar,
    drawn only on overflow, so text never reflows as a document starts
    or stops overflowing. The navigator and Attention give up their last
    column only while they overflow. Menus, the palette and pickers put
    the bar in the raised surface's right margin and lose no width.
  - Lists that keep their selection in view (navigator, Attention,
    palette and pickers, menus, the location browser) move a selection
    that paging or a drag scrolls out to the nearest row shown, as Vim's
    Ctrl+E does. The Ctrl+K menu and the location browser derive their
    view from the selection, so there the selection is the last row shown.
  - Beyond the spec's list: Attention and Move to…/Copy to…'s location
    browser have bars; Keyboard shortcuts (Help) scrolls without one.
  - Review draws a bar per column; the three move together.
  - The wheel over a bar scrolls the view by three, not a selection.
  - Under `NO_COLOR` the thumb is reversed and the track not drawn; a
    focused thumb looks like an unfocused one there.
  - The `NO_COLOR` fix reverses everything in `text.soft` without colour:
    inline code, and a code block's lines when they are drawn
    unhighlighted.
- **Developer observations added to Phase 15:** none (its captures task
  covers the bars' look per theme).

## Phase 12 - Horizontal scrolling

Goal: text that does not wrap scrolls sideways with a horizontal scrollbar, and clipped live terminals show their bars.

### Tasks
- [x] Horizontal bars and sideways scroll: Source (`doc.hscroll` exists),
      Diff, Preview's code blocks and tables (per block; prose wraps),
      Review's columns, the terminal history view wider than its view.
- [x] A live terminal larger than its view draws a bar on each clipped
      axis over its last column or row; Fit asks for the full view.
- [x] The horizontal wheel scrolls any view with a horizontal bar
      (`app/mouse.rs` `ScrollLeft`/`ScrollRight`).
- [x] Tests for each view; `tests/tui.rs`: a long Source line, a wide Diff
      line and a wide Preview table each show a bar that scrolls when
      dragged; a larger live screen shows both bars and Fit asks the full size.
- [x] Captures (three themes): Source, Preview table, clipped terminal.

### Acceptance criteria
- Spec acceptance 4's horizontal and live-terminal parts pass.

### Out of scope
- Soft wrap in Source (020).

### Risks / blockers
- Preview has no per-block scroll state; add it to `Document` keyed by
  block, reset when the rendering changes.

### Notes
- The navigator, menus and pickers never scroll sideways (Phase 10).

### Evidence

- **Modules changed.** `terminal.rs`: `Clip` and `clip` (a view's screen
  cells and its bars: a screen wider than the view gets a horizontal bar
  over the last row, and the rows above it scroll; the history view, or a
  live screen taller than those rows, a vertical bar over the last
  column; with both, the columns left of it scroll), `Term::screen_extent`
  and `scroll_screen_to` (the live view scrolls through the screen alone),
  `columns`, `pan_to`; `draw` keeps `left` within the screen.
  `screen.rs`: a terminal view draws in `clip`'s cells and both bars
  (`Scrolls::Terminal`), the cursor hidden under either; help names the
  horizontal wheel. `app/focus.rs`: `terminal_view` (the cells a
  terminal's screen is drawn in), used by the wheel and history keys;
  Fit still uses `pane`. `app/mouse.rs`: `Scrolls::Block(tab, block)`;
  `scroll_to` takes the bar and scrolls along its axis (Source and Diff
  sideways, a Preview block, a terminal's pan, Review's `left`); a held
  thumb lights only its own axis; `sideways`: the horizontal wheel over a
  horizontal bar, Review, a document (in Preview the block under the
  pointer) or a terminal. `app/keys.rs`: `Overlay::Review { left }`.
  `document.rs`: `diff_hscroll`, `block_hscroll` (cleared by each new
  Preview layout), `widest` (Source's widest line, per generation),
  `set_sideways`; `Row::Bar { piece, block }` under each code block or
  table wider than the layout. `markdown.rs`: `Rendered::width`,
  `Rendered::wide` (code blocks and tables wider than the layout, by
  block). `docview.rs`: `Scrolled` (rows and extent, and bars sideways);
  Source's and Diff's lines shift by their own offset, with a bar on the
  bottom row while a line is wider than the view (Source's under the text,
  right of the gutter); Preview shifts each wide block's lines and draws
  its bar on its `Row::Bar`; `scroll_document_sideways`; `shift` is
  shared. `editing.rs`: Review's three columns scroll sideways together,
  a bar under each. `mod.rs`: module table. Fixture
  `integration-tests/fixtures/repo/docs/design.md`: a wide Routes table.
  Capture `21-sideways.capture` (new, 160 × 40, `themes tokyo-night
  catppuccin-latte terminal`): `source`, `source-scrolled`,
  `preview-table`, `clipped-terminal`.
- **Tests added:** `terminal::tests::a_screen_larger_than_its_view_has_a_bar_on_each_axis_it_clips`,
  `document::tests::a_code_block_or_table_wider_than_the_layout_has_a_bar_row_under_it_and_a_new_layout_resets_it`,
  `docview::tests::{source_and_diff_lines_wider_than_the_view_scroll_sideways_by_their_bar_and_the_wheel,
  a_wide_preview_table_or_code_block_scrolls_sideways_on_its_own_while_prose_wraps}`,
  `app::tests::{a_live_screen_larger_than_its_view_shows_both_bars_that_scroll_it_and_fit_asks_for_the_whole_view,
  a_history_view_wider_than_its_view_scrolls_sideways_too,
  reviews_columns_scroll_sideways_together_when_a_line_is_wider}`,
  `tests/tui.rs::{a_long_source_line_a_wide_diff_line_and_a_wide_preview_table_scroll_sideways_by_their_bars,
  a_live_terminal_larger_than_its_view_shows_both_bars_and_fit_asks_for_the_full_view}`
  (spec acceptance 4's horizontal and live-terminal parts),
  `captures::sideways_scrolling`. Changed: Phase 11's
  `source_preview_and_diff_show_a_bar_in_their_last_column_only_when_they_overflow`
  (its 300-cell lines now also have a bar sideways, so the view is one
  row shorter).
- **Test count:** 803 before, 813 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Deviations.**
  - Source and Diff give up their bottom row to the bar only while a line
    is wider than the view. The vertical bar keeps the full height, the
    corner included, so its track does not move as the bar sideways comes
    and goes. Source's width counts the cursor after a line's end.
  - Preview's bar for a wide code block or table is a row of its own,
    right under the block (`Row::Bar`), so no line is hidden. A block's
    quote or list indent scrolls with it. The horizontal wheel scrolls the
    block under the pointer; prose rows scroll nothing.
  - Terminals: the bar over the last row shortens the rows the view
    scrolls through by one, so the screen's last row can be shown; with
    both bars the columns likewise. A vertical bar alone (the history
    view, or a screen taller only) is drawn over the last column without
    narrowing the view, as in Phase 11, so a screen exactly the view's
    width keeps that column under the bar rather than gaining a bar
    sideways. The live view's vertical bar scrolls through the screen
    only; the history view's through history too.
  - Review draws a bar sideways under each column; the three move
    together, and the horizontal wheel anywhere over Review scrolls them.
    Its lines now draw tabs as spaces.
  - No keys scroll sideways (spec Goal: keys do not change).
  - The `docs/design.md` fixture gained a table, used by the capture and
    the end-to-end test.
- **Developer observations added to Phase 15:** none (the horizontal
  wheel and trackpad observation is already listed).

## Phase 13 - Mockup captures

Goal: every widget state has captures in three themes, and each built-in theme has a 172 × 48 capture of the Documents-focused screen.

### Tasks
- [x] `captures/16-documents-focused.capture`: 172 × 48, the mockup's
      arrangement (navigator, Attention, Documents with three tabs, Agents
      with the fixture agent), run for each built-in theme.
- [x] A test in `tests/captures.rs` maps each Values-table widget to its
      capture names and fails when one is missing in any of the three themes.
- [x] Fix differences from the mockup in 017's elements found on review.

### Acceptance criteria
- Spec acceptance 5 passes as the test above.

### Out of scope
- The navigator accordion (018) and Layout button (019) seen in the mockup.

### Risks / blockers
- The comparison is a visual judgment (developer observation).

### Notes
- Second Gap applies.

### Evidence

- **Modules changed.** `integration-tests/src/sandbox.rs`:
  `Sandbox::with_agent` (alpha's daemon also offers the fixture agent's
  launch profile, as `scripts/tui-sandbox.sh` does; `.sh` through
  `/bin/sh`, `.ps1` through PowerShell on Windows). `src/capture.rs`: a
  leading `agent` step (`Setup::agent`) that runs the script on that
  sandbox; `captures/README.md` documents it. `crates/scry/src/tui/screen.rs`:
  a document's input destination names its project (`Input → document
  routes.rs · atlas · alpha (…)`) where it named the presentation, as the
  Values table's `target · project · workspace` and the mockup read.
  `crates/scry/src/tui/chrome.rs`: an unfocused title row names its panel
  in `text.muted` (the Values table's title row role; the mockup draws
  Attention and Projects so in every theme) instead of `title`, which
  stays the bold heading role elsewhere. Captures:
  `16-documents-focused.capture` (new, 172 × 48, `glyphs nerd`, `agent`,
  `themes tokyo-night catppuccin-latte high-contrast terminal`): the
  fixture agent asking in Agents, a shell in Terminals, Documents focused
  with `routes.rs` (Source, line 13 current), `README.md` and a modified
  `tasks.py`; captures `notice` (Kept open in the status line) and
  `screen`. `21-sideways.capture` gains `thumb-drag` (the thumb held
  mid-drag), the one widget state no capture showed.
- **Tests added:** `captures::{documents_focused,
  every_widget_state_has_review_captures_in_three_themes,
  each_built_in_theme_has_the_documents_focused_screen}`. The coverage
  test reads the Values table's widget names from the spec, maps each
  state to a script and capture, and fails when a widget is unmapped or a
  capture is missing or not run under `tokyo-night`, `catppuccin-latte`
  and `terminal` (spec acceptance 5). Changed:
  `app::tests::the_status_line_names_where_input_goes_the_selections_path_and_has_keycaps`
  (a document names its project),
  `app::tests::the_screen_draws_through_roles_the_same_with_and_without_colour`
  (an unfocused title row in `text.muted`), the capture parser tests (the
  `agent` step and its refusals), `tests/tui.rs` waits for `Input →
  document README.md · atlas`.
- **Test count:** 813 before, 816 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (warnings only);
  `cargo deny check licenses` pass.
- **Compared with the mockup** (017's elements only, per the second
  Gap): title rows, tab strips with icons and close or modified marks,
  group names right-aligned, the presentation row and chip, the gutter
  and current line, heavy focused edges with `┨ ┡ ┩`, scrollbars in
  background colours, footers and the status line's keycaps match in
  characters and roles. Not changed, as not 017's or not in the spec:
  the navigator (018); the Layout button (019); the navigation column's
  width (38 cells in `layouts.toml`, 34 in the mockup); the mockup's
  `UTF-8 · LF`, which Values shows only when not the default; the change
  bars (`▎`) in the gutter (020).
- **Findings (open, not 017's Values):**
  - Attention's rows are cut at the panel's edge without `…`
    (`alpha · atlas · Fixture agent  Cont`), and the mockup draws the
    state right-aligned (`input`) where Scry draws the message. Chrome 7
    names the navigator, menus, palette and pickers, not Attention; route
    to 018 or 019.
  - Two Values states have no review capture, listed in the coverage
    test's `NOT_DRAWN`: Button disabled (no dialog draws a button that
    cannot be chosen; `chrome::tests` covers the style) and Session footer
    held elsewhere (a capture script drives one client;
    `app::tests::a_session_footer_sits_under_its_screen_in_each_control_state_and_fit_leaves_it_room`
    covers it).
- **Deviations.**
  - Source's gutter puts one cell between the number and the text; the
    mockup has two (and a change-bar column). Left as is: Values does not
    give the gutter's spacing, and moving the text shifts columns other
    tests and scripts click at. For the developer's comparison in Phase 15.
  - The Agents tab reads `Fixture agent · atlas` (shortest unique names
    stay as they were, Phase 09 Notes); the status line keeps its kind
    (`document`, `agent`) and key hints, as TUI design's example does.
  - The fixture agent needed a launch profile the capture sandbox did not
    have, so the `agent` step was added rather than giving every sandbox
    the profile.
- **Developer observations added to Phase 15:** none (its captures task
  already covers the 172 × 48 comparison per theme).

## Phase 14 - Walkthrough and docs

Goal: `docs/tui-walkthrough.md` covers themes and the new chrome with scenarios that run against the sandbox.

### Tasks
- [x] Scenarios: Theme… preview, Escape and Enter; a user theme in the
      sandbox's `themes/`, an override and a broken file; `COLORTERM` and
      `NO_COLOR` launches; hover names; divider drag; drop zones and strip
      insert; tab overflow and close; presentation row; scrollbars and
      sideways scrolling; clipped live terminal; row `…`; Glyph check icons.
- [x] Update `docs/tui-design.md` where shipped behaviour differs, the
      `tui.toml` keys in `config.rs`'s doc and the walkthrough's settings,
      and `tui/mod.rs`'s module table.
- [x] Run every scenario against the sandbox through the terminal driver.

### Acceptance criteria
- Every scenario runs against the sandbox as written.

### Out of scope
- Empty-start sandbox (022).

### Risks / blockers
- None known.

### Notes
- Follow 016 Phase 06's way of running scenarios without touching the
  developer's own sandbox.

### Evidence

- **Files changed.** `docs/tui-walkthrough.md`: the intro names 017; How to
  find commands clicks the `Ctrl+P Palette` and `Ctrl+K Commands` keycaps
  (was `F1 Palette`); the launch section says how `COLORTERM` and `theme`
  choose the colours; new Scenario 11, Themes (11.1 Theme… preview, Escape
  and Enter across a restart; 11.2 a user theme with `extends`, a broken
  file, a `[theme.roles]` override beside `[theme] name`, Theme… writing
  `name` into that table, a broken override; 11.3 `COLORTERM`, `NO_COLOR`,
  a session's ANSI red and colour 208, the `theme` setting over
  `COLORTERM` and `NO_COLOR` over the setting) and Scenario 12, Chrome
  (12.1 panels, heavy joins, keycaps, hover names, divider drag, focus;
  12.2 tab hover, close, modified, 3-cell threshold, drop zones, strip
  insert, release off every group, overflow caps, close; 12.3 the
  presentation row, chip, CRLF, `line:column`, gutter, narrowing; 12.4
  vertical and sideways bars in Source, Diff, a Preview table, the history
  view and the palette, track paging, thumb drag, horizontal wheel; 12.5 a
  clipped live terminal and Fit; 12.6 a long row's `…` and a path cut at
  its start; 12.7 Glyph check's chrome and file-type icons, nerd and
  unicode file marks). Stale text from earlier phases fixed: 3.1 (heavy
  edges, no `▶`), 3.2 (`Ctrl+P Palette`), 3.4 (divider, the drop zone,
  italic Temporary tab), 4.3 (divider; Fit with the shell focused), 5.1
  (the presentation row without `[ ]`, the accent-filled segment, half
  blocks only with truecolor), 5.2 and 9.2 (italic instead of `~`).
  `docs/tui-design.md`: the glyph table gains the 14 chrome icons with
  their Nerd classes and `unicode`/`ascii` forms (drafts, questions-03
  question 5); Direction drops the `▶` arrow; the Tab strip's caps are `‹`
  `›` and the presentation switch row's facts and narrowing (question 7);
  Themes and configuration gain user theme files, `extends`, broken files,
  `[theme] name` beside `[theme.roles]` (question 4), Theme…, session
  colours, `NO_COLOR` and images without truecolor (question 3); Icons
  says which icons are drawn now and which wait for 018; Tab overflow
  follows question 8's draft. `docs/platform-testing.md`: H17 (the
  presentation row, captures `18-tab-strip`), H6 (half blocks or text) and
  H18 (themes; colour indices under `terminal`). `tui/config.rs` module
  doc: the theme file format, overrides dropped alone, and `save`
  rewriting the file. `tui/mod.rs` module table: `config`, `glyphs` and
  `style` rows brought up to date; `jobs`, `location`, `entries` (016
  Phase 04) were missing and are listed.
- **How each was run.** A throwaway integration test (deleted afterwards)
  ran the real `scripts/tui-sandbox.sh --dir <scratch> --bin
  app/target/debug` in a session of a temporary host daemon, one scratch
  sandbox per scenario under the session's scratchpad (never the
  developer's `app/target/tui-sandbox` or daemons; each was stopped with
  `--stop --dir` after its run), and replayed every step of 11.1–11.3,
  12.1–12.7 and the changed 3.1–3.4, 4.3 (a second `scry tui` with the
  printed environment), 5.1, 5.2 and 9.2: keys, clicks, pointer moves,
  drags, resizes and the horizontal wheel (SGR 67), waiting for each
  Expected text and checking colours and attributes in the daemon's rows
  (backgrounds `#1a1b26` and `#eff1f5`, Tokyo Night's red `#f7768e` against
  indexed 1, colour 208 passed through, no colour at all under `NO_COLOR`,
  bold edges, reversed selection, dim muted text, italic Temporary tabs,
  thumbs). The shell commands (theme files, `tui.toml`, the CRLF file, the
  deep folder, `cat`, `sed -i.bak`) ran against `--reset --no-tui`
  sandboxes; `COLORTERM` and `NO_COLOR` were set per run as written. As in
  016 Phase 06, runs passed `-- --glyphs unicode` where a scenario starts
  past the Glyph check. All passed as finally written; text fixed after
  the runs: 11.1's ↑ first (the list does not wrap), 11.2's picker order
  (`broken` before `dusk`), the override written back as a
  `[theme.roles."tab.active"]` table and its notice naming `tab.active`,
  12.1's joins (`┪` `┠`; the navigator reaches the status line), 12.2's
  overflow (the navigator hides at 80 columns; caps may scroll the active
  tab away), 12.3 (the CRLF file made before the first Find file; Documents
  widened so the facts fit; narrowing hides the navigator before the icons
  go), 12.4's palette opened by its keycap (the focused shell takes
  Ctrl+P), 12.5's footer cut at the view's edge, 12.6's status-line path
  cut at its start beside the sandbox's long target until about 300
  columns, 12.7's Glyph check rows as drawn. Not run: the Windows `.ps1`
  variants and a real Nerd Font's rendering (Phase 15).
- **Tests added:** none kept (the scenario runs were throwaway). **Test
  count:** 816 before, 816 after, 0 failed, 0 ignored.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (the 11 allowed
  warnings, none new); `cargo deny check licenses` pass.
- **Findings (not fixed here):**
  1. Theme… and the glyph check save `tui.toml` through `config::save`,
     which parses and re-serialises the whole file: comments and layout go,
     and `[theme.roles]` comes back as `[theme.roles."tab.active"]` tables
     (pre-existing for `glyphs` since 014). Keys and values are kept.
  2. Find file's name search does not see a file created within 10 s of
     the last search of its root (`scryned` keeps each root's index for
     `INDEX_AGE`), and the same query is not asked again; 12.3 makes its
     file before the first search.
  3. A Temporary file's context menu from its tab offers no Rename (9.2
     right-clicks the Changes row, as written).
  4. After `Ctrl+K z is not a command`, the Ctrl+K menu stays pending
     (`Input → Ctrl+K menu`) until Esc, so the next Ctrl+K is taken as
     Ctrl+K Ctrl+K (3.2 step 6, unchanged; its text says nothing else
     happens).
  5. The status line cuts a notice plus hover name without `…`, and the
     compact indicator then runs into the cut text (`Input →
     dCompact: navigation hidden` at 80 columns, 12.2 step 7).
- **Deviations.** The scenarios run as one person would at the sizes they
  name; spec acceptance 4's end-to-end parts stay the `tests/tui.rs` tests
  of Phases 05–12.
- **Developer observations added to Phase 15:** none (its tasks already
  cover Nerd icons and joins, hover and the horizontal wheel in real
  terminals, `terminal` following the host palette, and the 172 × 48
  comparison).

## Phase 15 - Developer testing

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

Goal: the developer records the observations no test can make.

### Tasks
- [ ] Nerd icons and heavy joins (`┨ ┡ ┩`) in Ghostty, kitty, WezTerm and
      iTerm2 with JetBrainsMono Nerd Font Mono. Not automated: glyph
      rendering depends on the emulator and font.
- [ ] Hover with no button held, and the horizontal wheel or trackpad, in
      those terminals and Windows Terminal. Not automated: the emulator's
      mouse reporting is outside the test PTY.
- [ ] `terminal` follows the host terminal's own palette (a Ghostty theme).
      Not automated: the PTY records indices, not the host's colours.
- [ ] The 172 × 48 captures against the mockup per theme, and Latte's
      readability. Not automated: visual judgment.
- [ ] Chosen fixes go to the next daily-use spec not yet planned.

### Acceptance criteria
- Every observation is marked passed, failed or deferred by the developer.

### Out of scope
- Fixes (routed to later specs).

### Risks / blockers
- None.

### Notes
- Review captures: `SCRYNE_CAPTURES` per `captures/README.md`.

## Phase 16 - Findings from Phase 14

Runs before Phase 15, which stays deferred. Takes the two Phase 14 findings
that are 017's own; the others (Find file's 10 s index, tab Rename, a
pending Ctrl+K after an unknown key) go to the specs that own those areas.

Goal: settings writes keep the user's `tui.toml`, and the status line fits at any width.

### Tasks
- [x] Theme… and Glyph check change only their own key in `tui.toml`:
      comments, order and the `[theme.roles]` table's form survive. A
      direct dependency on `toml_edit` is allowed if needed (already in the
      tree through `toml`; check its licence).
- [x] At 80 columns the status line ends in `…` and keeps a cell before the
      compact indicator.

### Acceptance criteria
- A test writes `theme` and `glyphs` into a commented `tui.toml` and finds
  every other line unchanged.
- A test draws the status line at 80 columns with a long target and finds
  `…` and the gap.

### Out of scope
- The other Phase 14 findings.

### Evidence

- **Modules changed.** `tui/config.rs`: `save` edits the file with
  `toml_edit::DocumentMut` instead of parsing and re-serialising a
  `toml::Table`; `put` sets one key and keeps the comment beside a value it
  replaces; `save_theme` writes `name` into a `[theme]` table (a standard
  table, an inline `theme = { … }`, or the implicit one `[theme.roles]`
  alone makes, whose header then goes in) and `theme` otherwise; module
  doc updated. `tui/screen.rs` `draw_status`: the left text goes through
  `chrome::fit_end`, so a cut ends in `…`, and a cell is kept clear before
  the indicators (the keycaps already had one). `tui/mod.rs` module table
  (`config` row). `crates/scry/Cargo.toml`: direct dependency `toml_edit
  0.25` (`parse`, `display`), MIT OR Apache-2.0, both in `deny.toml`; it
  was in the tree through `proc-macro-crate` (zbus, Linux), not `toml`;
  `display` adds `toml_writer`, already in the tree through `toml`.
  `docs/tui-walkthrough.md` 11.2 steps 2 and 5, `docs/tui-design.md`
  Switching and the Status line row.
- **Tests added:** `tui::config::tests::saving_changes_only_its_own_key_in_a_commented_file`
  (a commented `theme = "…"` file, a `[theme]` + `[theme.roles]` file and
  a `[theme.roles]`-only file; each output compared whole with the input
  plus only the changed or added lines),
  `tui::app::tests::a_long_status_line_ends_in_an_ellipsis_a_cell_before_the_indicators`
  (80 × 24, the long agent target alone, then with a long notice; red
  before the fix: `…themes/dCompact: navigation hidden`). **Test count:**
  816 before, 818 after, 0 failed, 0 ignored. No capture changed.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (the 11 allowed
  warnings, none new); `cargo deny check licenses` pass.
- **Deviations.** With `[theme.roles]` alone, the added `[theme]` header and
  `name` (and an added `glyphs`) go in above the file's first line, with no
  blank line between; no existing line changes.
- **Developer observations added to Phase 15:** none.

## Phase 17 - Questions 03 decisions

Runs before Phase 15, which stays deferred. Checks the requirements
`017-visual-design-questions-03.md` folded into the spec against the code
and its tests; questions 2, 3, 4 and 8 already hold.

Goal: the presentation row drops its pieces in the spec's order, and tests pin `high-contrast` and the icons' `unicode` and `ascii` forms.

### Tasks
- [x] Values, Presentation row (question 7): once the segments drop their
      icons, no fact shows (a one-letter language chip could show beside a
      compact switch); a test narrows a row and checks `line:column`, then
      the encoding and line ending, then the language chip, then the icons
      go, with two cells before the state.
- [x] Themes 3 (question 1): a test pins `high-contrast`'s black surfaces,
      white text, `#f38518` focus colour, VS Code's terminal palette and the
      kept MIT notice.
- [x] Icons 1 (question 5): a test pins the spec's `unicode` and `ascii`
      table for every chrome icon.
- [x] Icons 2 (question 6): the generic mark `·`, `-` is pinned, and the
      Find file and tab test also runs in `ascii`.

### Acceptance criteria
- The new tests pass; the presentation-row test fails before the fix.

### Out of scope
- Anything the questions did not settle; 019's Tabs 1, whose own test
  already checks the caps as question 8 reads.

### Risks / blockers
- None.

### Notes
- `docview.rs` `draw_document` decides `compact` before `draw_facts` fits
  the facts after the state.

### Evidence

- **Audit.** Question 2: `style/themes.rs` `Theme::read` (no `extends`
  starts from `terminal`), `style::tests::a_user_theme_extends_a_theme_or_takes_terminals_syntax_and_session_colours`.
  Question 3: `docview.rs` `pictures_off`,
  `docview::tests::without_truecolor_half_blocks_give_way_to_text_as_with_graphics_off`.
  Question 4: `style/themes.rs` `setting_name`, `config.rs` `save_theme`,
  `config::tests::{a_theme_table_names_the_theme_beside_its_role_overrides,
  saving_the_theme_keeps_other_keys_and_the_theme_table}`. Question 8:
  `tabstrip.rs` `Strips::fit`, `scroll`, `reveal`;
  `tabstrip::tests::an_overflowing_strip_scrolls_to_a_new_selection_and_the_caps_scroll_it`,
  `app::tests::tabs_that_do_not_fit_scroll_between_caps_and_a_new_active_tab_scrolls_into_view`,
  `tests/arrangement.rs` `tabs_that_overflow_scroll_by_their_caps_and_go_to_tab_switches_across_groups`.
- **Modules changed.** `docview.rs` `draw_document`: a compact row (no
  icons) draws no facts. At exactly one width a one-letter language chip
  (`C`) showed beside the compact switch.
- **Tests added:** `docview::tests::a_narrow_presentation_row_drops_the_facts_and_then_the_icons`
  (red before the fix: `(false, 1)` in the sequence),
  `style::tests::high_contrast_is_vs_codes_black_white_and_terminal_palette_with_its_notice`,
  `glyphs::tests::chrome_icons_and_the_file_mark_have_the_specs_unicode_and_ascii_forms`.
  Extended: `browse::tests::files_tabs_and_find_file_carry_file_type_icons`
  runs Find file and the tab in `unicode` and `ascii`.
- **Test count:** 1298 before, 1301 after, 0 failed, 0 ignored. No
  capture or doc changed (`docs/tui-design.md` already gives the order).
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (8 allowed
  warnings); `cargo deny check licenses` pass.
- **Deviations.** None.
- **Developer observations added to Phase 15:** none.

## Phase 18 - Paths keep their end

Runs before Phase 15, which stays deferred. Scrollbars 7: a path that does
not fit, in a row or in the status line, is cut at its start and keeps its
end. An audit found rows and status texts that still cut a path at its end.

Goal: every row or status text that holds a path keeps the path's end when it does not fit.

### Tasks
- [x] `chrome`: one helper fits text holding paths: a path the end cut
      would reach is cut at its start instead, down to `…` and its last part
      while that fits; a notice's paths are its words that hold a separator.
- [x] Status line: a notice's paths (daemon reasons included), a picker's
      or context menu's target breadcrumb, and an open list's row name.
- [x] `Target:` rows of the palette and the Ctrl+K menu, the context
      menu's breadcrumb title, and a picker's breadcrumb scope.
- [x] The folder browser's rows.
- [x] Find in files: a file's header drops its root before its path is cut.
- [x] Copy relative path's choices are paths.
- [x] A settings document's state line keeps its file's end.
- [x] New agent here's Add an agent row ends in its settings file, which
      keeps its end.

### Acceptance criteria
- For each task a test draws a long path at a narrow width and finds its
  end; each fails before its fix.

### Out of scope
- Rows that show only a name (a file, folder, tab or dialog title): they
  end in `…`.

### Risks / blockers
- A notice carries no mark for its path, so its paths are found by their
  separators: a word holding `/` or `\`, two such words joined by one
  space. A word such as `P/Z/F` counts too, but is cut only where the end
  cut reaches it.

### Notes
- `chrome::fit_path` already keeps a path's end; Phase 10 used it for
  picker labels and the status line's row name.

### Evidence

- **Modules changed.** `chrome.rs`: `fit_parts` (text in parts, paths
  marked), `path_words`, `fit_words`, `fit_row` (a path or breadcrumb keeps
  its end, other text ends in `…`); `fit_path` treats `›` as a separator.
  `screen.rs`: `status_text` returns parts, a notice's paths through
  `path_words`; `destination` returns a picker's or context menu's
  breadcrumb apart; `draw_status` fits the parts, then the row name with
  `fit_words` (hints branch too), then the hints only where room is left.
  `palette.rs` `Target:` row (`fit_parts`) and scope (`fit_row`);
  `menus.rs` `Target:` row and the context menu's title; `location.rs`
  rows (`fit_words`); `infiles.rs` `file_head` (root cut first, then
  `fit_path`); `actions.rs` Copy relative path `choice.path = true`;
  `docview.rs` state line (`fit_words`); `sessions.rs` `add_agent_choice`.
  Docs: `docs/tui-design.md` Scrollbar and Status line rows,
  `docs/tui-walkthrough.md` 13.1 step 3 (Add an agent).
- **Tests added:** `chrome::tests::text_holding_a_path_cuts_the_path_at_its_start_before_cutting_its_own_end`,
  `app::tests::a_notice_holding_a_path_keeps_the_paths_end_in_the_status_line`,
  `app::tests::a_pickers_rows_target_and_status_line_keep_their_paths_end`,
  `palette::tests::a_pickers_target_and_scope_keep_their_paths_end`,
  `menus::tests::a_menus_target_and_a_context_menus_title_keep_their_paths_end`,
  `location::tests::a_row_too_long_keeps_its_paths_end`,
  `infiles::tests::a_file_header_drops_its_root_then_keeps_its_paths_end`,
  `editing::tests::a_settings_documents_state_keeps_its_files_end`,
  `sessions::tests::add_an_agents_row_keeps_the_settings_files_end`. All
  but the `chrome` and `sessions` tests failed before their fix (the
  `chrome` one did not compile; the `sessions` fix went in with its test).
  Changed: `sessions::tests::new_agent_lists_every_agent_profile_and_last_edit_workspace_settings`
  (new detail), `tests/protocol.rs` `edit_betas_settings` (the cut state
  now ends in `…`: `beta's daemo`).
- **Test count:** 1308 before, 1317 after, 0 failed, 0 ignored. No
  capture changed.
- **Checks** (Linux): `cargo fmt --check` pass; clippy (pedantic, `-D
  warnings`) pass; `cargo test --workspace` pass; wasm32 builds of
  `scryne-protocol` and `scryne-client` pass; Windows clippy and build
  (`x86_64-pc-windows-gnu`) pass; `cargo audit` pass (8 allowed
  warnings); `cargo deny check licenses` pass.
- **Deviations.** Add an agent's detail no longer says `on {workspace}'s
  host`: at the picker's widest (90 columns) the text before the file left
  it no room. It reads `Edit workspace settings…: a profile with agent =
  true in {file}`; an unknown file with no platform is `{workspace}'s
  settings.toml`. A path cut below its last part, with text after it,
  ends in `…` (`….toml…`). The status line's key hints show only where room
  is left after the row name.
- **Developer observations added to Phase 15:** none.
