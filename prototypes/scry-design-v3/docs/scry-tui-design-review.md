# Scry TUI: visual design review (v3)

Mockup canvas: https://claude.ai/artifact/VG9pm2eyyoxopgrFgwu84n. The bottom row, **"v3 — scry per tui-design.md"**, is current. The rows above it (shaded v1, bordered v2) are kept for comparison.

Normative source: `docs/tui-design.md` in rstehwien/scryne, especially *Workspaces and the Projects panel*, *Glyph sets*, *Widgets*, *Style roles* and decisions V1–V10. This document only collects visual suggestions against the mockup. Where the two disagree, the spec wins until someone changes it.

## How to comment

Add items under **Suggestions** in each section:

```
- [ ] <change> — <why> (high | med | low)
```

Questions that cut across sections go in §12. Resolved items move to the log in §13.

---

## 1. What v3 shows

| Artboard | Focus | Shows |
|---|---|---|
| Documents focused | Documents | `docview.rs` (the real `draw_switch` code) in Source, Following file; Files filter **All** |
| Claude Code focused | Agents | Claude Code in a PTY; Files filter **Changed** |
| Palette | Overlay | Palette in Files scope over panes dimmed per cell |

- Layout is the default *Documents centered*: Attention above Projects, Documents above Terminals, Agents on the right.
- Mocked at 172 × 48 cells in JetBrainsMono Nerd Font Mono. The canvas uses the `nerd` set; the shared PNGs come in `nerd` and `unicode`.

**Suggestions:**
- [ ]

## 2. Frame and focus (V4)

- No full boxes. Each group has a title row or tab strip on `surface.strip`. Groups are separated by one-cell dividers in `divider` color.
- **Focused group:** the divider segments around it are drawn **heavy and in the accent** (`┃ ━ ┨ ┡ ┩`). Its title or active tab is also in the accent. The `▶` marker was dropped in v3.1.
- Heavy versus light lines are the non-color cue the spec's *Focus indication* section asks for ("use more than color"). They still read in 16-color and `NO_COLOR` terminals, where an accent alone would vanish. Ratatui has `symbols::line::THICK`; mixed-weight joins such as `┨` and `┡` are standard box-drawing characters.
- Unfocused dividers are light and use the faded `divider` color.
- Navigation is shaded `surface` (`#1f2335`); work areas use the base background. Shading is what tells the areas apart.
- Your current prototype still draws full boxes. v2 on the canvas is the bordered version, if you'd rather revisit V4.

**Suggestions:**
- [ ]

## 3. Projects navigator: accordion, not one tree

What v3 draws, following the spec:

```
▣ archology                local ●     ← workspace band (surface.strip), route icon, connection
▾ ◇ tab-strip              ? 1 ± 3     ← active project sub-header (raised shade, accent)
  AGENTS                        +      ← group label, New agent
   ◆ Claude Code                ↻
   ◆ Fixture agent        ? input
  SHELLS                        +
   ❯ zsh                        ↻
  FILES                         +
    All │ Changed   ⌕ filter          ← filter bar replaces Changes
   ▾ scryne             main ↑1       ← folder root 1 (a repo)
     ▾ app …                          ← only Files is an indented tree
   ▸ fresh                  ref       ← folder root 2 (another repo)
   + Add folder…
▸ ◇ protocol-0.2           ● 1 ± 4     ← collapsed project: one row plus summary
▸ ◇ theme-roles

▣ build-host               ssh ●
▸ ◇ nightly-ci                 ✗ 1

▣ devbox             ◌ stale ⊘
```

- A workspace is a machine (one `scryned`). A project is a task: zero or more agents, shells and folder roots. Several roots let a task span repos without adding all of `~/src`.
- In Focus mode, only one project is expanded across the whole window. Every other project collapses to one summary row, which keeps the list short.
- Rows show names; the status line shows the full path of the selected row.

### Alternatives if the accordion still feels like one big tree

| Option | Shape | Pros | Cons |
|---|---|---|---|
| **A. Accordion** (v3) | Workspace bands → project rows → active project's groups inline | Everything in one place; matches spec | Gets long with many workspaces or a deep Files tree |
| **B. Split navigator** | Top: compact Projects list (workspace bands + one row per project). Bottom: a separate **Project** panel showing the active project's Agents / Shells / Files | Projects list never grows with file depth; each part scrolls on its own; looks like Attention-over-Projects already does | One more divider; Files gets fewer rows |
| **C. Workspace switcher** | Title row is a workspace picker (`▣ archology ▾`); only that workspace's projects show | Shortest list; fits "workspace = machine" | Cross-workspace view only through Attention; extra step to switch |
| **D. Drill-in** (yazi / miller style) | Level 1 workspaces, Enter → projects, Enter → project contents; breadcrumb in the title | Never a tree at all | Loses at-a-glance summaries of siblings; more keypresses |

A possible combination is **B plus A's bands**: the upper list stays an accordion of workspaces and projects only (no files), and the lower panel holds the active project's groups and Files. That maps closely to Focus mode, since only one project is active anyway.

**Suggestions:**
- [ ]

## 4. Tab strips

Following the Fresh reference in the spec:
- Active tab in the focused group: accent background with `text.on-accent`. In an unfocused group: `surface.selected` and bold, so each group still shows what's selected.
- Inactive tabs: `text.muted` on the strip. Temporary tab: *italic* (`tui-design.md` in v3). Modified: `●` replaces `×`.
- Group name right-aligned in the strip (`Documents`, `Terminals`, `Agents`).
- Not drawn yet: hover pill on `×`, `‹ ›` overflow caps, drag state.

**Suggestions:**
- [ ]

## 5. Presentation switch (Source | Preview | Diff)

- A one-row segmented control below the tab strip: `{} Source │ ◉ Preview │ ± Diff`.
- Active segment: accent background, or `text.soft` background when the group isn't focused. Others: `surface.selected`. Unavailable segments would use `text.disabled`.
- Document state (`Following file` / `Editing draft`) sits to its right.
- **File type** is on the right of the same row: a `Rust` chip, then `UTF-8 · LF`, then `785:37`. Placement reasoning:
  - It's a property of the document view, and several documents can be visible at once (splits, composites), so it belongs on the view's own row, not in the one global status line.
  - The status line is spoken for: it shows input destination, path, hover names and notices.
  - The chip is a control: clicking it, or `Ctrl+K` › Set language, overrides syntax detection, as in VS Code's language picker.
  - With the `nerd` set, each tab also gets the file-type icon (V6: "in the tree, tabs and Find file"). The `unicode` set has no type icons, so the chip carries it there.
  - Hide `UTF-8 · LF` when it's the default, and show it only when it differs (`CRLF`, `Latin-1`), to save cells.
- The current code draws `[ … ]` with `REVERSED | BOLD`. In v3 the agent is shown moving it to theme roles.

**Suggestions:**
- [ ]

## 6. Scrollbars

- Drawn with background colors only, as in Fresh, because glyph-based thumbs leave gaps between rows. One column at the panel's right edge.
- Thumb in accent when focused, `scrollbar.thumb` otherwise. Track `scrollbar.track` or none.
- Shown on Projects, Documents and Agents in v3. They should appear only when content overflows.

**Suggestions:**
- [ ]

## 7. Sessions: Terminals and Agents

- Both are PTYs. Scry draws only the strip, scrollbar and a session footer (`control free · 81×12 · Ctrl+K commands`). The program draws everything else.
- Terminals: a bash/zsh prompt with `cargo test`. Tabs `zsh`, `cargo watch`.
- Agents: Claude Code with its own header, tool lines, input between rules, and the `auto mode` hint.
- `Ctrl+K` is the only key Scry takes from a focused session. `Ctrl+K Ctrl+K` passes a literal `Ctrl+K` through.

**Suggestions:**
- [ ]

## 8. Attention

- One row per item: glyph by role (`?` input, `✗` error, `●` finished), session, project in muted text, state right-aligned.
- Viewing an item doesn't resolve it. Enter activates the item's project and reveals the item.

**Suggestions:**
- [ ]

## 9. Status line

- Left: `Input → <target> · <project> · <workspace>`, then the full path of the selection in faint text.
- Right: a `⊞ Layout` button and `Ctrl+K Commands` / `F1 Palette` keycaps.
- Not drawn yet: hover names, notices, history-view mode.

**Suggestions:**
- [ ]

## 10. Palette

- Raised surface with a strip title, a target breadcrumb, an input, scope chips (`Files`, `> Commands`, `# Symbols`), match highlights in accent and a hints row.
- Everything behind it is dimmed by blending cells toward the base color. Shadow is one cell, darkened below and to the right.

**Suggestions:**
- [ ]

## 11. Colors and glyphs

**Default theme.** The default dark theme is **`tokyo-night`**, used when the terminal reports truecolor (`COLORTERM` is `truecolor` or `24bit`). The fallback, and the base under `NO_COLOR`, is **`terminal`** (16 ANSI colors). Built-in themes are popular palettes mapped onto Scry's style roles. Scry doesn't invent a palette of its own. This replaces V1's "neutral dark" default.

Three themes are mapped on the v3.1 Documents-focused screen (`screens/themes/` in the share bundle):

| Role | `tokyo-night` (default) | `catppuccin-latte` | `terminal` (16 ANSI + modifiers) |
|---|---|---|---|
| `surface` | `#1a1b26` | base `#eff1f5` | default bg |
| `surface.navigation` | `#1f2335` | mantle `#e6e9ef` | default bg (no shade) |
| `surface.strip` | `#16161e` | crust `#dce0e8` | default bg (no shade) |
| `surface.raised` | `#24283b` | surface0 `#ccd0da` | default bg (no shade) |
| `surface.selected` | `#292e42` | surface1 `#bcc0cc` | tree row: reverse blue (4); elsewhere none |
| `text` | `#c0caf5` | text `#4c4f69` | default fg |
| `text.soft` | `#a9b1d6` | subtext1 `#5c5f77` | white (7) |
| `text.muted` | `#828bb8` | subtext0 `#6c6f85` | bright black (8) |
| `text.disabled` / gutter | `#565f89` / `#545c7e` | overlay1 `#8c8fa1` | bright black (8) |
| `text.on-accent` | `#1a1b26` | base `#eff1f5` | via reverse |
| `divider` | `#3b4261`, light line | surface2 `#acb0be`, light line | bright black (8), light line |
| `border.focused` | `#7aa2f7`, heavy line | blue `#1e66f5`, heavy line | blue (4), heavy line |
| `tab.active` (focused) | accent bg | blue bg | reverse + bold, blue (4) |
| `tab.active.unfocused` | `#292e42` bg, bold | surface1 bg, bold | bold only |
| tab temporary | italic | italic | italic |
| `attention.input` / `git.modified` | `#e0af68` | yellow `#df8e1d` | yellow (3) |
| `attention.error` / `git.deleted` | `#f7768e` | red `#d20f39` | red (1) |
| `attention.finished`, `.running` / `git.added`, `git.untracked` | `#9ece6a` | green `#40a02b` | green (2) |
| `attention.stale` | `#828bb8` | subtext0 | bright black (8) |
| workspace route icon | `#7dcfff` | sapphire `#209fb5` | cyan (6) |
| `diff.added` / `diff.removed` background | `#202c26` / `#2d202a` | green / red blended into base (16% / 12%) | none; gutter bar color only |
| `line.current` | `#292e42` | surface1 | none |
| `cursor` | reverse | reverse | reverse |
| scrollbar thumb (focused / not) | accent / `#565f89` bg | blue / overlay1 bg | reverse blue (4) / reverse bright black (8) |

Syntax colors:

| Token | `tokyo-night` | `catppuccin-latte` | `terminal` |
|---|---|---|---|
| keyword | `#bb9af7` | mauve `#8839ef` | magenta (5) |
| type | `#7dcfff` | yellow `#df8e1d` | cyan (6) |
| function | `#7aa2f7` | blue `#1e66f5` | blue (4) |
| string | `#9ece6a` | green `#40a02b` | green (2) |
| number | `#ff9e64` | peach `#fe640b` | yellow (3) |
| comment | `#737aa2` italic | overlay2 `#7c7f93` italic | bright black (8) italic |

Notes from drawing them:
- **`terminal`:** no shades, so structure comes from the dividers. Focus is still clear because the heavy/light line carries it, not color. Workspace and project rows lose their bands and rely on bold, icons and indentation. That works, but they're weaker than in the RGB themes. The PNG shows the GNOME Tango palette. The `.ans` file has the real SGR codes, so `cat` it to see the screen in your own terminal's colors.
- **`catppuccin-latte`:** shading works in light mode. The type color (yellow) and `attention.input` are low-contrast on base and on surface1 (the current line); consider peach or a darker yellow for `attention.input` in Latte.
- Diff backgrounds and other blends aren't palette colors. Each theme file states them explicitly.

Glyphs:
- `nerd` (canvas and `-nerd` PNGs) uses scry's `glyphs.rs` codepoints for status, agent, shell, folder and file. All 15 table entries were checked against JetBrainsMono NFM and match. The spec's other candidates were resolved from the font: workspace laptop/server/docker, project `nf-oct-repo`, branch, file types, presentation icons, tab close/modified, filter, search, add.
- `unicode` uses `▣` workspace (a stand-in, since the spec gives no `unicode` route glyphs), `◇` project, `◆` agent, `❯` shell, and `?` `✗` `●` `↻` `◌` `⊘` for status.
- With `nerd`, the Files tree shows folder and file-type icons (V6). With `unicode` it shows arrows only.

**Suggestions:**
- [ ]

## 11a. Other suggestions from the review session

These came up while reviewing your bordered prototype and the v1/v2 mockups. They aren't drawn in v3, or only partly.

**Session panes (PTY)**
- [ ] Map each PTY's 16 ANSI colors and its default foreground/background onto the active theme. Agent and shell output then sits in the palette, and truecolor output passes through unchanged.
- [ ] Resize the PTY whenever its view's `Rect` changes (SIGWINCH), and show the size in the session footer (`81×12`).
- [ ] Draw sessions with a VT parser plus a widget (for example `vt100` or `alacritty_terminal` with `tui-term`). Scry then owns every cell, so it can dim, select and scroll history.

**Focus and dimming**
- [ ] Optional: dim the *content* of unfocused groups slightly, by blending cell colors toward the background, not with `Modifier::DIM`, which terminals handle unevenly. It sharpens where keystrokes go, at some cost to readability of side panes. Decide whether it's on, off, or a setting.
- [ ] Modals and the palette dim everything behind them by the same per-cell blend. That is in v3.

**Status line and chrome weight**
- [ ] Keep the status line on `surface.strip` with muted text. Avoid a full reverse-video bar, which in the earlier prototype was the brightest thing on screen and pulled the eye away from the focused panel.
- [ ] Only keycaps get the accent; labels stay muted.

**Empty states**
- [ ] Draw empty-state text (`Documents is empty…`) in `text.muted`, not `text`, so an empty panel reads as empty at a glance. Offer the action as a button (spec: *Empty states and first run*).

**Theme fallbacks**
- [ ] Shades can blend together without truecolor (tmux without `Tc`, 256-color terminals). The `terminal` theme and the heavy/light focus lines keep the layout readable there. Drawn in §11: focus holds up; workspace and project rows are the weakest part without shading.

**Titles and counts**
- [ ] Keep counts and filters right-aligned in title rows (`3`, `Focus mode`, group names). Your prototype already does this well.

## 12. Open questions

- [ ] Navigator shape: A, B, C or D in §3?
- [ ] Keep V4 (no boxes), or reopen it given the current bordered prototype?
- [ ] Should session footers (`control free · …`) sit in the strip, on the bottom row as in v3, or only in the status line?
- [ ] Does `unicode` need its own workspace-route glyphs (`▣` is a placeholder)?
- [ ] Add the icons resolved here (route, project, branch, presentation, tab, filter, file types) to `glyphs.rs` with `unicode` and `ascii` forms?
- [ ] Group labels: `AGENTS` in small caps style, or title case with a count (`Agents 2`)?

## 13. Review log

| # | Date | Note | Status |
|---|---|---|---|
| 1 | 2026-12-08 | Tabs don't stand out | v3: strip with accent pill on the active tab; unfocused active tab on `surface.selected` (§4) |
| 2 | 2026-12-08 | No scrollbars | v3: background-colored scrollbars (§6) |
| 3 | 2026-12-08 | Agents pane runs a CLI agent; Terminals runs a shell | v3 (§7) |
| 4 | 2026-12-08 | Real file, agent and shell content; more tabs | v3 uses scryne's `docview.rs`, Claude Code and a cargo test run |
| 5 | 2026-12-08 | Source / Preview / Diff segmented control | v3 (§5) |
| 6 | 2026-12-08 | Agents and Shells in their own groups; Changes merged into Files with an All/Changed toggle; several folder roots per project | v3 (§3) |
| 7 | 2026-12-08 | Workspace = machine, project = task; accordion, not one giant tree | v3 accordion plus alternatives (§3) |
| 8 | 2026-12-08 | Drop the `▶`; focus shown by a highlighted edge, faded elsewhere | v3.1: heavy accent dividers around the focused group (§2) |
| 9 | 2026-12-08 | Where should the file type go? | v3.1: language chip on the presentation row, plus a type icon in tabs with `nerd` (§5) |
| 10 | 2026-12-08 | Why a custom theme rather than popular ones? | Built-ins are popular palettes mapped to roles; default dark theme is `tokyo-night`, fallback `terminal` (§11) |
| 11 | 2026-12-08 | Draw `terminal` and Catppuccin Latte variants | `screens/themes/`, role table in §11 |
| 12 |  |  |  |
