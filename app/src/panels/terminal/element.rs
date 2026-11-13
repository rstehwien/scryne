//! The terminal grid element.
//!
//! Prepaint holds the `Term` lock only long enough to walk the visible cells
//! into background rectangles and same-style text segments; shaping and
//! painting happen after the lock is released. Text is shaped with a forced
//! advance of one cell so columns stay aligned whatever the font's fallback
//! glyphs measure; wide characters get their own segment two cells wide.
//! Shaped lines go through GPUI's line-layout cache, so unchanged rows are
//! cheap to redraw.

use std::sync::Arc;

use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line, Point as GridPoint, Side},
    term::cell::Flags,
    vte::ansi::CursorShape,
};
use gpui_kit::component::ActiveTheme;
use gpui_kit::{
    App, BorderStyle, Bounds, ContentMask, DispatchPhase, Element, ElementId, ElementInputHandler, Entity, FocusHandle,
    Font, FontFeatures, FontStyle, FontWeight, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId,
    MouseButton, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Size,
    StrikethroughStyle, Style, TextAlign, TextRun, UnderlineStyle, Window, fill, outline, point, px, quad, relative,
    size, transparent_black,
};

use super::{TerminalPanel, boxdraw, palette::Palette};
use crate::convert;

/// Inner padding between the panel edge and the grid.
pub const PAD_X: Pixels = px(10.);
pub const PAD_Y: Pixels = px(6.);

/// Where the grid sits on screen, for mapping mouse positions to cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    pub origin: Point<Pixels>,
    pub cell: Size<Pixels>,
    pub cols: usize,
    pub rows: usize,
}

impl GridLayout {
    /// Viewport cell under `pos` (clamped into the grid), and which half of
    /// the cell it is on.
    pub fn cell_at(&self, pos: Point<Pixels>) -> (usize, usize, Side) {
        let x = (pos.x - self.origin.x) / self.cell.width;
        let y = (pos.y - self.origin.y) / self.cell.height;
        let col = convert::to_usize(x).min(self.cols.saturating_sub(1));
        let row = convert::to_usize(y).min(self.rows.saturating_sub(1));
        // Left of the grid (the padding) is the left edge of column 0, so a
        // drag started there includes the line's first character.
        let side = if x < 0.0 || x.fract() < 0.5 { Side::Left } else { Side::Right };
        let side = if x >= self.cols as f32 { Side::Right } else { side };
        (row, col, side)
    }

    /// Grid point (scrollback-relative) for a viewport cell.
    pub fn grid_point(row: usize, col: usize, display_offset: usize) -> GridPoint {
        GridPoint::new(Line(convert::line(row) - convert::line(display_offset)), Column(col))
    }
}

/// Insets of the scrollbar track from the panel's top and bottom.
const TRACK_INSET: Pixels = px(4.);
/// The drawn thumb's width and its gap from the panel's right edge.
const THUMB_W: Pixels = px(4.);
const THUMB_GAP: Pixels = px(3.);
const MIN_THUMB: Pixels = px(24.);

/// The scrollbar along the panel's right edge (spec 009 R5.3), for drawing
/// it and for mapping a dragged thumb to a scrollback offset. History and
/// offset are read when needed: output may add history mid-drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollTrack {
    /// The terminal element's bounds.
    pub bounds: Bounds<Pixels>,
    pub screen_rows: usize,
}

impl ScrollTrack {
    /// The strip that takes presses: the grid's right padding, full height.
    pub fn hit(&self) -> Bounds<Pixels> {
        Bounds::new(point(self.bounds.right() - PAD_X, self.bounds.top()), size(PAD_X, self.bounds.size.height))
    }

    fn track_top(&self) -> Pixels {
        self.bounds.top() + TRACK_INSET
    }

    fn track_h(&self) -> Pixels {
        (self.bounds.size.height - TRACK_INSET * 2.).max(px(0.))
    }

    fn thumb_h(&self, history: usize) -> Pixels {
        let total = (history + self.screen_rows).max(1) as f32;
        (self.track_h() * (self.screen_rows as f32 / total)).max(MIN_THUMB).min(self.track_h())
    }

    /// The thumb for `history` lines of scrollback seen `offset` lines back.
    pub fn thumb(&self, history: usize, offset: usize) -> Bounds<Pixels> {
        let thumb_h = self.thumb_h(history);
        let below = match history {
            0 => 1.,
            _ => (history - offset.min(history)) as f32 / history as f32,
        };
        let top = self.track_top() + (self.track_h() - thumb_h) * below;
        Bounds::new(point(self.bounds.right() - THUMB_GAP - THUMB_W, top), size(THUMB_W, thumb_h))
    }

    /// The offset that puts the thumb's top at window `y`, clamped to the
    /// track: above it is the oldest line, below it the live bottom.
    pub fn offset_at(&self, history: usize, y: Pixels) -> usize {
        let span = self.track_h() - self.thumb_h(history);
        if history == 0 || span <= px(0.) {
            return 0;
        }
        let below = ((y - self.track_top()) / span).clamp(0., 1.);
        convert::to_usize((history as f32 * (1. - below)).round())
    }
}

/// Font and cell metrics for the current theme.
#[derive(Clone)]
pub struct Metrics {
    pub font: Font,
    pub font_size: Pixels,
    pub cell: Size<Pixels>,
    /// The family has no separate bold face (e.g. a variable font GPUI
    /// cannot instance), so bold is drawn by double-striking.
    pub synthetic_bold: bool,
}

impl Metrics {
    pub fn measure(window: &mut Window, cx: &App) -> Self {
        let theme = cx.theme();
        let font = Font {
            family: theme.mono_font_family.clone(),
            features: FontFeatures::disable_ligatures(),
            fallbacks: None,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        };
        let font_size = theme.mono_font_size.max(px(13.));
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font);
        let width = text_system.advance(font_id, font_size, 'm').map_or(font_size * 0.6, |s| s.width);
        // A little more leading than the font's default makes dense agent
        // output easier to scan; whole pixels keep rows crisp.
        let height = (font_size * 1.32).round();
        let bold = Font { weight: FontWeight::BOLD, ..font.clone() };
        let synthetic_bold = text_system.resolve_font(&bold) == font_id;
        Self { font, font_size, cell: size(width, height), synthetic_bold }
    }

    fn styled(&self, bold: bool, italic: bool) -> Font {
        Font {
            weight: if bold { FontWeight::BOLD } else { FontWeight::NORMAL },
            style: if italic { FontStyle::Italic } else { FontStyle::Normal },
            ..self.font.clone()
        }
    }
}

pub struct TerminalElement {
    panel: Entity<TerminalPanel>,
}

impl TerminalElement {
    pub fn new(panel: Entity<TerminalPanel>) -> Self {
        Self { panel }
    }
}

impl IntoElement for TerminalElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

pub struct Prepainted {
    background: Hsla,
    rects: Vec<(Bounds<Pixels>, Hsla)>,
    /// Shaped text, with whether to double-strike it as synthetic bold.
    lines: Vec<(Point<Pixels>, ShapedLine, bool)>,
    /// Box-drawing and block characters drawn from cell geometry.
    glyphs: Vec<PaintQuad>,
    cursor: Option<CursorPaint>,
    scrollbar: Option<(Bounds<Pixels>, Hsla)>,
    line_height: Pixels,
    focus: FocusHandle,
}

struct CursorPaint {
    bounds: Bounds<Pixels>,
    shape: CursorShape,
    color: Hsla,
    /// The glyph under a filled block cursor, redrawn in the cursor text color.
    glyph: Option<ShapedLine>,
}

/// A run of cells shaped as one line.
struct Segment {
    row: usize,
    col: usize,
    text: String,
    runs: Vec<TextRun>,
    wide: bool,
    /// Synthetic-bold segment (only split out when the font lacks bold).
    bold: bool,
    /// Cells covered by `text` (zero-width marks ride on their base cell).
    cells: usize,
    /// Blank cells seen after the last glyph, appended only if more text follows.
    pending_spaces: usize,
}

#[derive(Clone, PartialEq)]
struct RunStyle {
    color: Hsla,
    bold: bool,
    italic: bool,
    underline: Option<bool>,
    strike: bool,
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        style.flex_grow = 1.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepainted {
        let metrics = Metrics::measure(window, cx);
        let palette = Palette::from_theme(cx.theme());
        let (scrollbar_color, scrollbar_drag_color) = (cx.theme().scrollbar_thumb, cx.theme().scrollbar_thumb_hover);
        let cell = metrics.cell;

        let panel = self.panel.read(cx);
        let session = panel.session().clone();
        let focus = panel.focus.clone();
        let marked_text = panel.marked_text.clone();
        let dragging = panel.scroll_drag.is_some();
        let focused = focus.is_focused(window);
        let palette_changed = panel.palette.as_ref() != Some(&palette);

        // Resize only for real layouts; `resize` itself ignores degenerate grids.
        let inner = Bounds::new(
            point(bounds.origin.x + PAD_X, bounds.origin.y + PAD_Y),
            size(bounds.size.width - PAD_X * 2., bounds.size.height - PAD_Y * 2.),
        );
        let cols = convert::to_usize((inner.size.width / cell.width).floor());
        let rows = convert::to_usize((inner.size.height / cell.height).floor());
        session.update(cx, |s, _| {
            s.resize(
                u16::try_from(cols).unwrap_or(u16::MAX),
                u16::try_from(rows).unwrap_or(u16::MAX),
                convert::to_u16(f32::from(cell.width).round()),
                convert::to_u16(f32::from(cell.height)),
            );
            if palette_changed {
                s.set_palette(Arc::new(palette.rgb_table()));
            }
        });
        let (grid_cols, grid_rows) = session.read(cx).grid_size();
        let exited = session.read(cx).exit_info().is_some();
        let layout = GridLayout { origin: inner.origin, cell, cols: grid_cols as usize, rows: grid_rows as usize };
        let track = ScrollTrack { bounds, screen_rows: grid_rows as usize };
        self.panel.update(cx, |p, _| {
            p.layout = Some(layout);
            p.track = Some(track);
            if palette_changed {
                p.palette = Some(palette.clone());
            }
        });

        let cell_bounds = |row: usize, col: usize, cells: usize| {
            Bounds::new(
                point(inner.origin.x + cell.width * col as f32, inner.origin.y + cell.height * row as f32),
                size(cell.width * cells as f32, cell.height),
            )
        };

        let mut rects: Vec<(Bounds<Pixels>, Hsla)> = Vec::new();
        let mut segments: Vec<Segment> = Vec::new();
        let mut glyphs: Vec<PaintQuad> = Vec::new();
        let mut cursor_info = None;
        let mut scrollbar = None;
        {
            let term_arc = session.read(cx).term().clone();
            let term = term_arc.lock();
            let content = term.renderable_content();
            let offset = content.display_offset;
            let colors = content.colors;
            let selection = content.selection;
            let cursor = content.cursor;
            let screen_rows = term.screen_lines();
            let screen_cols = term.columns();

            // Background runs, merged per row while the color repeats.
            let mut bg_run: Option<(usize, usize, usize, Hsla)> = None;
            let flush_bg = |run: &mut Option<(usize, usize, usize, Hsla)>, rects: &mut Vec<_>| {
                if let Some((row, col, cells, color)) = run.take() {
                    rects.push((cell_bounds(row, col, cells), color));
                }
            };

            for indexed in content.display_iter {
                let Ok(row) = usize::try_from(indexed.point.line.0 + convert::line(offset)) else {
                    continue;
                };
                let col = indexed.point.column.0;
                let c = indexed.cell;
                if c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                let wide = c.flags.contains(Flags::WIDE_CHAR);
                let width = if wide { 2 } else { 1 };

                let mut fg = palette.resolve(c.fg, colors);
                let mut bg = palette.resolve(c.bg, colors);
                if c.flags.contains(Flags::DIM) {
                    fg = palette.dim(fg);
                }
                if c.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if c.flags.contains(Flags::HIDDEN) {
                    fg = bg;
                }

                // Backgrounds.
                match &mut bg_run {
                    Some((r, c0, cells, color)) if *r == row && *c0 + *cells == col && *color == bg => *cells += width,
                    _ => {
                        flush_bg(&mut bg_run, &mut rects);
                        if bg != palette.background {
                            bg_run = Some((row, col, width, bg));
                        }
                    }
                }

                // Text.
                let underline = if c.flags.intersects(Flags::ALL_UNDERLINES) {
                    Some(c.flags.contains(Flags::UNDERCURL))
                } else {
                    None
                };
                let strike = c.flags.contains(Flags::STRIKEOUT);
                let blank = (c.c == ' ' || c.c == '\0' || c.c == '\t') && underline.is_none() && !strike;
                let continues = segments
                    .last()
                    .is_some_and(|s| !s.wide && s.row == row && s.col + s.cells + s.pending_spaces == col);
                if !blank && !wide && boxdraw::is_custom(c.c) {
                    boxdraw::quads(c.c, cell_bounds(row, col, 1), fg, &mut glyphs);
                    if continues && let Some(s) = segments.last_mut() {
                        s.pending_spaces += 1;
                    }
                    continue;
                }
                if blank {
                    if continues
                        && !wide
                        && let Some(s) = segments.last_mut()
                    {
                        s.pending_spaces += 1;
                    }
                    continue;
                }
                let style = RunStyle {
                    color: fg,
                    bold: c.flags.contains(Flags::BOLD),
                    italic: c.flags.contains(Flags::ITALIC),
                    underline,
                    strike,
                };
                let mut text = String::new();
                text.push(c.c);
                if let Some(zw) = c.zerowidth() {
                    text.extend(zw.iter());
                }
                let bold = metrics.synthetic_bold && style.bold;
                let reuse =
                    continues && !wide && segments.last().is_some_and(|s| s.pending_spaces <= 6 && s.bold == bold);
                if !reuse {
                    segments.push(Segment {
                        row,
                        col,
                        text: String::new(),
                        runs: Vec::new(),
                        wide,
                        bold,
                        cells: 0,
                        pending_spaces: 0,
                    });
                }
                let seg = segments.last_mut().expect("segment pushed above");
                seg.push(&text, &style, &metrics);
            }
            flush_bg(&mut bg_run, &mut rects);

            // Selection, as translucent spans over the backgrounds.
            if let Some(sel) = selection {
                let first = usize::try_from(sel.start.line.0 + convert::line(offset)).unwrap_or(0);
                if let Ok(last) = usize::try_from(sel.end.line.0 + convert::line(offset)) {
                    let last = last.min(screen_rows.saturating_sub(1));
                    for row in first..=last {
                        let (start, end) = if sel.is_block {
                            (sel.start.column.0, sel.end.column.0)
                        } else {
                            let start = if row == first && sel.start.line.0 + convert::line(offset) >= 0 {
                                sel.start.column.0
                            } else {
                                0
                            };
                            let end = if convert::line(row) == sel.end.line.0 + convert::line(offset) {
                                sel.end.column.0
                            } else {
                                screen_cols - 1
                            };
                            (start, end)
                        };
                        if end >= start {
                            rects.push((cell_bounds(row, start, end - start + 1), palette.selection));
                        }
                    }
                }
            }

            // Cursor.
            if cursor.shape != CursorShape::Hidden
                && !exited
                && let Ok(cursor_row) = usize::try_from(cursor.point.line.0 + convert::line(offset))
                && cursor_row < screen_rows
            {
                let cell_ref = &term.grid()[cursor.point];
                let wide = cell_ref.flags.contains(Flags::WIDE_CHAR);
                let glyph = (cell_ref.c != ' ').then_some(cell_ref.c);
                let bold = cell_ref.flags.contains(Flags::BOLD);
                cursor_info = Some((cursor_row, cursor.point.column.0, wide, glyph, bold, cursor.shape));
            }

            // The scrollbar, while there is scrollback: fainter at the live
            // bottom, stronger while dragged.
            let history = term.grid().history_size();
            if history > 0 {
                let color = match (dragging, offset) {
                    (true, _) => scrollbar_drag_color,
                    (false, 0) => scrollbar_color.opacity(0.5),
                    (false, _) => scrollbar_color,
                };
                scrollbar = Some((track.thumb(history, offset), color));
            }
        }

        // Shape outside the lock.
        let text_system = window.text_system().clone();
        let mut lines = Vec::with_capacity(segments.len());
        for seg in segments {
            if seg.text.is_empty() {
                continue;
            }
            let origin = cell_bounds(seg.row, seg.col, 1).origin;
            let force = if seg.wide { None } else { Some(cell.width) };
            let shaped = text_system.shape_line(seg.text.into(), metrics.font_size, &seg.runs, force);
            let origin = if seg.wide {
                // Center a wide glyph in its two cells.
                point(origin.x + ((cell.width * 2.) - shaped.width).max(px(0.)) / 2., origin.y)
            } else {
                origin
            };
            lines.push((origin, shaped, seg.bold));
        }

        let cursor = cursor_info.map(|(row, col, wide, glyph, bold, shape)| {
            let mut bounds = cell_bounds(row, col, if wide { 2 } else { 1 });
            let shape = if focused { shape } else { CursorShape::HollowBlock };
            let glyph = match (shape, glyph) {
                (CursorShape::Block, Some(ch)) => {
                    let text: SharedString = ch.to_string().into();
                    let run = TextRun {
                        len: text.len(),
                        font: metrics.styled(bold, false),
                        color: palette.cursor_text,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    Some(text_system.shape_line(text, metrics.font_size, &[run], Some(cell.width)))
                }
                _ => None,
            };
            if let Some(marked) = marked_text.as_ref().filter(|m| !m.is_empty()) {
                // IME preedit: show the composition at the cursor, underlined.
                let text: SharedString = marked.clone().into();
                let run = TextRun {
                    len: text.len(),
                    font: metrics.font.clone(),
                    color: palette.foreground,
                    background_color: Some(palette.background),
                    underline: Some(UnderlineStyle { thickness: px(1.), color: Some(palette.cursor), wavy: false }),
                    strikethrough: None,
                };
                let shaped = text_system.shape_line(text, metrics.font_size, &[run], Some(cell.width));
                bounds.size.width = shaped.width.max(cell.width);
                lines.push((bounds.origin, shaped, false));
                return CursorPaint { bounds, shape: CursorShape::Beam, color: palette.cursor, glyph: None };
            }
            CursorPaint { bounds, shape, color: palette.cursor, glyph }
        });

        Prepainted {
            background: palette.background,
            rects,
            lines,
            glyphs,
            cursor,
            scrollbar,
            line_height: cell.height,
            focus,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        state: &mut Prepainted,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.handle_input(&state.focus, ElementInputHandler::new(bounds, self.panel.clone()), cx);

        // Drag-select and release are tracked window-wide so a drag that
        // leaves the panel keeps extending the selection.
        let panel = self.panel.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            if e.pressed_button == Some(MouseButton::Left) {
                panel.update(cx, |p, cx| p.drag_to(e.position, window, cx));
            } else if panel.read(cx).scroll_drag.is_some() {
                // The release happened where this panel never heard it.
                panel.update(cx, |p, cx| p.release_scrollbar(cx));
            }
        });
        let panel = self.panel.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                panel.update(cx, |p, cx| p.mouse_up(e, window, cx));
            }
        });

        window.paint_quad(fill(bounds, state.background));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (rect, color) in state.rects.drain(..) {
                window.paint_quad(fill(rect, color));
            }
            for (origin, line, double_strike) in state.lines.drain(..) {
                let _ = line.paint(origin, state.line_height, TextAlign::Left, None, window, cx);
                if double_strike {
                    let shifted = point(origin.x + px(0.5), origin.y);
                    let _ = line.paint(shifted, state.line_height, TextAlign::Left, None, window, cx);
                }
            }
            for glyph in state.glyphs.drain(..) {
                window.paint_quad(glyph);
            }
            if let Some(cursor) = state.cursor.take() {
                let b = cursor.bounds;
                match cursor.shape {
                    CursorShape::Block => {
                        window.paint_quad(quad(
                            b,
                            px(1.),
                            cursor.color,
                            px(0.),
                            transparent_black(),
                            BorderStyle::Solid,
                        ));
                        if let Some(glyph) = cursor.glyph {
                            let _ = glyph.paint(b.origin, state.line_height, TextAlign::Left, None, window, cx);
                        }
                    }
                    CursorShape::HollowBlock => {
                        window.paint_quad(outline(b, cursor.color, BorderStyle::Solid));
                    }
                    CursorShape::Beam => {
                        window.paint_quad(fill(Bounds::new(b.origin, size(px(2.), b.size.height)), cursor.color));
                    }
                    CursorShape::Underline => {
                        window.paint_quad(fill(
                            Bounds::new(point(b.origin.x, b.bottom() - px(2.)), size(b.size.width, px(2.))),
                            cursor.color,
                        ));
                    }
                    CursorShape::Hidden => {}
                }
            }
            if let Some((thumb, color)) = state.scrollbar.take() {
                window.paint_quad(quad(thumb, px(2.), color, px(0.), transparent_black(), BorderStyle::Solid));
            }
        });
    }
}

impl Segment {
    fn push(&mut self, text: &str, style: &RunStyle, metrics: &Metrics) {
        if self.pending_spaces > 0 {
            let spaces = " ".repeat(self.pending_spaces);
            self.pending_spaces = 0;
            self.text.push_str(&spaces);
            self.cells += spaces.len();
            match self.runs.last_mut() {
                // Gaps after underlined or struck text must not carry the line.
                Some(last) if last.underline.is_none() && last.strikethrough.is_none() => last.len += spaces.len(),
                Some(last) => {
                    let plain = TextRun { len: spaces.len(), underline: None, strikethrough: None, ..last.clone() };
                    self.runs.push(plain);
                }
                None => {}
            }
        }
        self.text.push_str(text);
        self.cells += 1;
        let same = self.runs.last().is_some_and(|r| {
            r.color == style.color
                && (r.font.weight == FontWeight::BOLD) == style.bold
                && (r.font.style == FontStyle::Italic) == style.italic
                && r.underline.map(|u| u.wavy) == style.underline
                && r.strikethrough.is_some() == style.strike
        });
        if same {
            if let Some(last) = self.runs.last_mut() {
                last.len += text.len();
            }
            return;
        }
        self.runs.push(TextRun {
            len: text.len(),
            font: metrics.styled(style.bold, style.italic),
            color: style.color,
            background_color: None,
            underline: style.underline.map(|wavy| UnderlineStyle { thickness: px(1.), color: Some(style.color), wavy }),
            strikethrough: style.strike.then_some(StrikethroughStyle { thickness: px(1.), color: Some(style.color) }),
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{PAD_X, ScrollTrack};

    fn track(height: f32) -> ScrollTrack {
        ScrollTrack { bounds: Bounds::new(point(px(100.), px(50.)), size(px(600.), px(height))), screen_rows: 20 }
    }

    #[test]
    fn the_thumb_runs_from_the_oldest_line_to_the_live_bottom() {
        let t = track(400.);
        let (history, rows) = (380, 20);
        let thumb = t.thumb(history, 0);
        assert_eq!(thumb.bottom(), px(446.), "at the live bottom");
        assert_eq!(t.thumb(history, history).top(), px(54.), "at the oldest line");
        assert_eq!(thumb.size.height, px(392. * rows as f32 / 400.).max(px(24.)));
        assert!(thumb.left() >= t.hit().left() && thumb.right() <= t.bounds.right(), "drawn inside the strip");
        assert_eq!(t.hit().right(), t.bounds.right());
        assert_eq!(t.hit().size.width, PAD_X, "the right padding, never a grid column");
        assert_eq!(t.hit().size.height, t.bounds.size.height);
    }

    #[test]
    fn a_dragged_thumb_maps_back_to_its_offset_and_clamps_to_the_track() {
        for height in [400., 173.] {
            let t = track(height);
            for history in [1, 7, 380, 10_000] {
                for offset in [0, history / 3, history / 2, history] {
                    let top = t.thumb(history, offset).top();
                    let back = i64::try_from(t.offset_at(history, top)).unwrap();
                    // One pixel spans many lines in a long history.
                    let per_px = crate::convert::to_i64((history as f32 / f32::from(t.bounds.size.height)).ceil());
                    let offset = i64::try_from(offset).unwrap();
                    assert!((back - offset).abs() <= per_px, "{height} {history} {offset} -> {back}");
                }
                assert_eq!(t.offset_at(history, px(-500.)), history, "above the track: the oldest line");
                assert_eq!(t.offset_at(history, px(5000.)), 0, "below it: the live bottom");
            }
        }
        assert_eq!(track(400.).offset_at(0, px(60.)), 0, "no history");
    }
}
