# 017-visual-design questions 03

Raised while planning. Implementation goes ahead with each recommendation as a
draft. Neither is folded into the spec until you answer.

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

2. What does a user theme without `extends` use for syntax and session
   colours?

   **Recommendation:** `terminal`'s: the ANSI syntax theme and the
   terminal's own 16 colours. That is the one theme guaranteed to suit any
   terminal. If wrong: a theme file must name a syntax theme and palette,
   and a file that omits them is refused.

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
