# 017-visual-design questions 02

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

Both come from question 10's note in [questions 01](017-visual-design-questions-01.md)
("horizontal as well as vertical scrollbars when needed"). The spec now
gives Source, Diff, Preview's code blocks and tables, Review's columns and
the terminal history view a horizontal scrollbar. These two cases are not
settled by the note.

## Horizontal scrolling

Checked: `tui/navigator.rs`, `tui/menus.rs`, `tui/palette.rs` (long rows are
cut at the edge today, with no mark); `tui/terminal.rs` (`pan` and `left`:
a live screen wider or taller than the view is clipped and scrolls, and the
footer says `clipped: scroll, or Fit`); `tui/app/mouse.rs` (the horizontal
wheel pans terminals only).

1. Do the navigator, menus, the palette and pickers scroll sideways?

   **Recommendation:** no. A row that does not fit ends in `…`, and hovering
   or selecting it names the whole row in the status line (the selection's
   full path is already there). These are lists of names, not text to read
   across; a sideways scroll would move the tree's indentation and icons
   out of view, and a horizontal bar costs a row in every menu. If wrong:
   the navigator (at least) gets a horizontal scrollbar and the horizontal
   wheel, and rows stay uncut.
   
   > Decision: Accept recommendation.  For paths the last item is likely the most important part, if possible put the `...` at the beginning instead of at the end.

2. Does a live terminal view whose screen is larger than the view show
   scrollbars?

   **Recommendation:** yes, on each axis that is clipped, drawn over the
   view's last column or row. Questions 01's "a live terminal shows none"
   was about a screen that fits, where a bar would take a column from the
   session and its thumb would always sit at the bottom; a clipped screen
   already scrolls both ways, and only a bar shows how much is hidden. The
   bars never change the size Fit asks for. If wrong: a clipped live view
   keeps only its footer's `clipped` note, and its bars appear in the
   history view only.

  > Decision: Accept recommendation