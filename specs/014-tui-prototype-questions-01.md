# 014-tui-prototype questions 01

Library choices for the Scry TUI prototype, settled before Phase 01 so phase
subagents add only named dependencies. Answer each with `> Decision:` under it,
then run `fold-questions` for this file. `> Decision: accept recommendation`
takes the recommendation as written.

Checked: the [awesome-ratatui](https://github.com/ratatui/awesome-ratatui)
library list; crates.io for each candidate's license, version, last release and
Ratatui version (December 4, 2026); `docs/tui-design.md` (Ratatui and Crossterm
are decided, `ratatui-markdown` is excluded for its SySL license, product
behavior must not depend on a widget's own state model); `app/Cargo.toml`;
`app/crates/scryne-client/src/terminal.rs` (the client already keeps a replica
of each terminal's screen).

Fixed, not asked: `ratatui` 0.30 and `crossterm` 0.29 are the foundation.
Terminal panels draw the daemon's screen rows from the client's replica, so no
terminal-emulator widget (`tui-term`, `vt100`) is needed. Layout files use `toml`.

## Policy

1. Which licenses may a new dependency carry?

   **Recommendation:** MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib
   and Unlicense, alone or as alternatives, for the crate and everything it pulls
   in. MPL-2.0 is excluded, which rules out `nucleo` in question 8. If wrong:
   allowing MPL-2.0 admits `nucleo-matcher`; nothing else here changes.

  > Decision: accept recommendation

## Documents

2. Which Markdown parser?

   | Crate | License | Release | Notes |
   | --- | --- | --- | --- |
   | `pulldown-cmark` 0.13.6 | MIT | 2026-10 | Event stream with byte ranges per event; GFM tables, task lists, footnotes |
   | `comrak` 1.3.0 | BSD-2 | 2026-12 | Full AST with line/column positions; most complete GFM |
   | `markdown` 1.0.0 | MIT | 2025-04 | mdast with positions; slower release pace |

   **Recommendation:** `pulldown-cmark`. Its byte ranges map rendered blocks
   straight back to source edits, which checkbox and comment edits need.
   If wrong: the renderer's input layer changes; layout and editing do not.

   > Decision: accept recommendation

3. How does Markdown become Ratatui text?

   **Recommendation:** Scry's own renderer over `pulldown-cmark`, keeping each
   span's source range. `tui-markdown` (MIT/Apache) produces plain `Text`
   without source ranges, images or diagrams; use it as a reference only.
   If wrong: a borrowed renderer would need source mapping added to it anyway.

   > Decision: accept recommendation

4. Which image widget?

   **Recommendation:** `ratatui-image` 12.0.0 (MIT, Ratatui 0.30) with `image`
   0.25 for decoding and `resvg` for SVG. It handles the Kitty, Sixel and iTerm2
   protocols and falls back to Unicode half-blocks. It is the only maintained
   candidate. If wrong: there is no alternative to switch to; images would be
   alt text only.

   > Decision: accept recommendation

5. How are Mermaid diagrams drawn?

   | Crate | License | Notes |
   | --- | --- | --- |
   | `mermaid-rs-renderer` 0.3.1 | MIT | Pure Rust, 23 diagram types, renders SVG; uses `resvg` |
   | `boxmaid` 0.1.1 | MIT | Box-character diagrams; Ratatui 0.29 (two Ratatui versions), 1,004 downloads |
   | `mermaid-cli` | MIT | Node and Chromium; external process |

   **Recommendation:** `mermaid-rs-renderer` to SVG, rasterized by `resvg`, shown
   through `ratatui-image`. Terminals without graphics show the source with the
   reason. Revisit `boxmaid` when it moves to Ratatui 0.30. If wrong: text
   diagrams for plain terminals are added later behind the same fallback.

   > Decision: accept recommendation

6. Which syntax highlighter for code blocks, Source and Diff?

   | Option | License | Notes |
   | --- | --- | --- |
   | `syntect` 5.3 + `two-face` | MIT; MIT/Apache | Sublime grammars, bat's extended set; `default-fancy` is pure Rust |
   | `tree-sitter-highlight` or `arborium` | MIT; MIT/Apache | Better incremental parsing; C grammar builds per language |

   **Recommendation:** `syntect` with `default-fancy` plus `two-face`, with
   Scry's own span adapter. Pure Rust keeps the Windows cross-build simple.
   If wrong: only span generation changes; tree-sitter can follow for the editor.

    > Decision: accept recommendation.  there is `syntect-tui` and `tui-syntax-highlight` that both extend `syntect`

7. What holds and edits document text?

   | Option | License | Notes |
   | --- | --- | --- |
   | Own buffer on `ropey` 1.6 | MIT/Apache | Scry owns text, undo and generations |
   | `ratatui-textarea` 0.9.5 | MIT | Widget owns a line vector and its own undo |
   | `rat-text` 3.2.0 | MIT/Apache | Rope-backed text area; rat-salsa focus and event model |
   | `edtui` 0.11.10 | MIT | Vim-style modal editing |
   | `ratatui-code-editor` 0.0.6 | MIT | Tree-sitter editor, early |

   **Recommendation:** Scry's own document buffer on `ropey`, with its own Source
   view. Source and Preview share one buffer, undo history and generation, which
   a widget that owns its text would have to mirror. Modal editing conflicts with
   the nonmodal design. If wrong: more editor code to write (cursor, selection,
   wrapping) than a widget would need.

   > Decision: accept recommendation.

## Chrome

8. Which fuzzy matcher for the palette and file finder?

   | Crate | License | Notes |
   | --- | --- | --- |
   | `frizbee` 0.13.0 | MIT | SIMD Smith-Waterman, typo-tolerant, active |
   | `nucleo-matcher` 0.3.1 | MPL-2.0 | Helix's matcher; last release 2024-02 |
   | `fuzzy-matcher` 0.3.7 | MIT | Last release 2020 |

   **Recommendation:** `frizbee`. If wrong: matching is one function to swap.

   > Decision: accept recommendation.

9. Which widget crates for the navigator, menus, palette, tabs and splits?

   Candidates: `tui-tree-widget` (MIT), `tui-menu`, `tui-popup`,
   `tui-scrollview`, `tui-overlay` (MIT/Apache), `ratatui-interact` (MIT),
   `rat-widget` (MIT/Apache).

   **Recommendation:** none; build them on Ratatui's own `List`, `Scrollbar`
   and `Clear`. They share one command registry, hit testing, focus model and
   wrapping summary cards that these widgets each model differently. If wrong:
   a widget can be adopted later for one surface.

    > Decision: accept recommendation.

10. Which application framework?

    Candidates: `tuirealm` (MIT), `rat-salsa` (MIT/Apache), `ratatui-kit`.

    **Recommendation:** none; Scry's own model, update and view loop, which
    keeps routing and focus testable without a framework's event model.
    If wrong: the loop is small to replace early and costly to replace late.

     > Decision: accept recommendation.

## Host integration and tests

11. Which clipboard and opener crates?

    **Recommendation:** `arboard` 3.7 (MIT/Apache) for the local clipboard;
    Crossterm's `osc52` feature for OSC 52; `opener` 0.9 (MIT/Apache) with its
    `reveal` feature for Open and Show in file manager, which uses the
    freedesktop file-manager call on Linux. `open` lacks reveal. If wrong: the
    opener boundary keeps either swap to one module.

     > Decision: accept recommendation.

12. How are rendered screens tested?

    **Recommendation:** `insta` 1.49 (Apache-2.0) snapshots of `TestBackend`
    buffers, as a dev-dependency, plus plain assertions for models. If wrong:
    snapshots become hand-written buffer assertions.

     > Decision: accept recommendation.
