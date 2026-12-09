# Scry TUI visual mockup, v3.1

A mockup of `scry tui`, made in Claude Design on 2026-12-08 for specs
[017](../../specs/017-visual-design-spec.md),
[018](../../specs/018-navigator-spec.md) and
[020](../../specs/020-editing-spec.md). It is reference material: the values
those specs take from it are in their own tables, and
[TUI design](../../docs/tui-design.md) stays normative. The
role colours in 017 come from these PNGs and the review's §11.

## Contents

| File | What it is |
|---|---|
| `docs/scry-tui-design-review.md` | The review document. Sections describe each part of the design and end with a **Suggestions** checklist. §11a lists suggestions not yet drawn. §12 lists open questions. §13 logs decisions made in review. |
| `screens/scry-v3-documents-focused-{nerd,unicode}.png` / `.txt` | Default *Documents centered* layout, Documents focused, Files filter **All** |
| `screens/scry-v3-agent-focused-{nerd,unicode}.png` / `.txt` | Same layout, Claude Code (Agents) focused, Files filter **Changed** |
| `screens/scry-v3-palette-{nerd,unicode}.png` / `.txt` | Palette (Files scope) over the dimmed layout |
| `screens/themes/scry-v3-documents-focused-terminal-{nerd,unicode}.png` / `.txt` / `.ans` | Same Documents-focused screen in the `terminal` theme: 16 ANSI colors plus bold, italic and reverse only. The PNG uses the GNOME Tango palette; `cat` the `.ans` file to see it in your own terminal's colors. |
| `screens/themes/scry-v3-documents-focused-latte-{nerd,unicode}.png` / `.txt` | Same screen in Catppuccin Latte, with Latte syntax colors |

## How the screens were made

- Each screen is a 172 × 48 cell grid, filled the way a Ratatui `Buffer` would be: one character, fg, bg and modifiers per cell.
- The `.png` draws that grid; the `.txt` is the same grid as plain characters. Read the `.txt` for exact characters and alignment.
- Every screen comes in both glyph sets. `-nerd` is scry's default; `-unicode` is the fallback.
- `nerd` status glyphs (input, error, finished, changed, running, stale, disconnected, ahead, agent, shell, folder, file) are the exact codepoints in `app/crates/scry/src/tui/glyphs.rs`. All 15 table entries were checked against the font and match.
- Icons the spec names only by class were resolved from the font's glyph names: workspace `nf-md-laptop` / `nf-md-server` / `nf-md-docker`, project `nf-oct-repo`, branch `nf-dev-git_branch`, `nf-md-folder_open`, file types `nf-dev-rust` / `nf-dev-markdown`, presentation `nf-md-code_braces` / `nf-md-eye` / `nf-md-file_compare`, tab `nf-md-close` / `nf-md-circle_medium`, `nf-md-filter`, `nf-md-magnify`, `nf-md-plus`. A Nerd Font's glyph name is the class without `nf-`.
- The main screens use `tokyo-night`, the default dark theme. §11 of the review maps every style role for `tokyo-night`, `catppuccin-latte` and `terminal`.
- The PNGs use JetBrainsMono Nerd Font Mono (Regular, Bold, Italic). Box-drawing lines are drawn as solid strokes, as a good terminal renders them, so they join without gaps.
- The Claude Code pane uses its own characters (`●`, `⎿`, `⏵⏵`) in both sets, because a PTY draws whatever the program emits.

## Key decisions reflected in v3.1

- V4: no full boxes. Title rows and tab strips sit on `surface.strip`, and one-cell dividers separate groups.
- Focus: the dividers around the focused group are **heavy and in the accent** (`┃ ━ ┨ ┡ ┩`); other dividers are light and faded. There is no `▶` marker. Heavy versus light is the non-color cue.
- Projects navigator as an accordion: workspace = machine (full-width band); project = task (shaded sub-header); AGENTS / SHELLS / FILES are labeled groups; only Files is an indented tree. Files merges Changes, with an All / Changed filter, and supports several folder roots per project. §3 of the review compares alternatives (split navigator, workspace switcher, drill-in).
- Tabs follow Fresh: active tab is an accent pill in the focused group and `surface.selected` otherwise; temporary tabs are italic; modified tabs show `●` in place of `×`.
- Documents: a Source | Preview | Diff segmented control, document state, and a file-type chip (`Rust`) with encoding and cursor position on the same row.
- Scrollbars are drawn with background color only.
- Agents and Terminals are PTYs. Scry draws only the strip, scrollbar and footer (`control free · 81×12 · Ctrl+K commands`).

Mockup canvas (owner access): https://claude.ai/artifact/VG9pm2eyyoxopgrFgwu84n
