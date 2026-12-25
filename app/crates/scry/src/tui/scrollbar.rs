//! Scrollbars: one column at the right edge of what scrolls up and down,
//! or one row at the bottom of what scrolls sideways, shown only when the
//! content overflows its view. A cell is about twice as tall as wide, so a
//! bar sideways fills only the lower half of its row and looks as thin as
//! one up and down; without colours or in ASCII it fills the row.
//!
//! A [`Bar`] is laid out from its track and an [`Extent`]: how much there
//! is, how much the view shows and where the view starts. The thumb's
//! length is the view's share of the whole and its place the view's
//! offset, both rounded to cells. A click on the track pages one view
//! toward the click ([`Bar::page`]); a thumb dragged moves the view in
//! proportion ([`Bar::drag`]). The thumb is `scrollbar.thumb`, filled with
//! `border.focused` when its group is focused, and `scrollbar.thumb.hover`
//! under the pointer or while dragged; the track is `scrollbar.track`.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::glyphs::GlyphSet;
use super::style::{Role, Styles};

/// How much content there is, how much of it a view shows, and the first
/// row (or column) shown, all in the same unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extent {
    pub total: usize,
    pub view: usize,
    pub offset: usize,
}

impl Extent {
    pub fn new(total: usize, view: usize, offset: usize) -> Self {
        Self { total, view, offset }
    }

    /// Whether there is more than the view shows.
    pub fn overflows(&self) -> bool {
        self.total > self.view
    }

    /// The furthest the view can start.
    pub fn most(&self) -> usize {
        self.total.saturating_sub(self.view)
    }
}

/// Which way a bar runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

/// A scrollbar laid out: its track, one cell across, and what it scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub track: Rect,
    pub axis: Axis,
    pub extent: Extent,
}

/// `area` less the column at its right edge, and that column: where a
/// view that may scroll up and down keeps room for its bar.
pub fn beside(area: Rect) -> (Rect, Rect) {
    let width = area.width.saturating_sub(1);
    let content = Rect { width, ..area };
    let column = Rect { x: area.x + width, width: area.width - width, ..area };
    (content, column)
}

impl Bar {
    /// A vertical bar in `area`'s right column, when the content overflows.
    pub fn vertical(area: Rect, extent: Extent) -> Option<Self> {
        let track = Rect { x: area.right().saturating_sub(1), width: area.width.min(1), ..area };
        Self::new(track, Axis::Vertical, extent)
    }

    /// A horizontal bar on `area`'s bottom row, when the content overflows.
    pub fn horizontal(area: Rect, extent: Extent) -> Option<Self> {
        let track = Rect { y: area.bottom().saturating_sub(1), height: area.height.min(1), ..area };
        Self::new(track, Axis::Horizontal, extent)
    }

    fn new(track: Rect, axis: Axis, extent: Extent) -> Option<Self> {
        (extent.overflows() && !track.is_empty() && extent.view > 0).then_some(Self { track, axis, extent })
    }

    /// The track's length in cells.
    fn length(&self) -> usize {
        usize::from(match self.axis {
            Axis::Vertical => self.track.height,
            Axis::Horizontal => self.track.width,
        })
    }

    /// How far along the track a cell is, from its start, kept on it.
    fn along(&self, (x, y): (u16, u16)) -> usize {
        let (at, start) = match self.axis {
            Axis::Vertical => (y, self.track.y),
            Axis::Horizontal => (x, self.track.x),
        };
        usize::from(at.saturating_sub(start)).min(self.length().saturating_sub(1))
    }

    /// The thumb's start along the track and its length: the view's share
    /// of the content, at least one cell, placed as the view's offset is
    /// among the offsets there can be.
    pub fn thumb(&self) -> (usize, usize) {
        let Extent { total, view, offset } = self.extent;
        let length = self.length();
        let size = ((length * view + total / 2) / total.max(1)).clamp(1, length.max(1));
        let (room, most) = (length - size, self.extent.most());
        let start = (offset.min(most) * room + most / 2).checked_div(most).unwrap_or(0);
        (start, size)
    }

    /// The thumb's cells.
    pub fn thumb_rect(&self) -> Rect {
        let (start, size) = self.thumb();
        let (start, size) = (u16::try_from(start).unwrap_or(0), u16::try_from(size).unwrap_or(1));
        match self.axis {
            Axis::Vertical => Rect { y: self.track.y + start, height: size, ..self.track },
            Axis::Horizontal => Rect { x: self.track.x + start, width: size, ..self.track },
        }
    }

    /// Whether a cell is on the thumb.
    pub fn on_thumb(&self, at: (u16, u16)) -> bool {
        self.thumb_rect().contains(at.into())
    }

    /// The offset after a click at `at`: one view toward the click when it
    /// is on the track before or after the thumb, kept within the content;
    /// unchanged on the thumb.
    pub fn page(&self, at: (u16, u16)) -> usize {
        let (start, size) = self.thumb();
        let along = self.along(at);
        let Extent { view, offset, .. } = self.extent;
        if along < start {
            offset.min(self.extent.most()).saturating_sub(view)
        } else if along >= start + size {
            (offset + view).min(self.extent.most())
        } else {
            offset
        }
    }

    /// Where along the thumb a press at `at` holds it.
    pub fn grab(&self, at: (u16, u16)) -> usize {
        self.along(at).saturating_sub(self.thumb().0)
    }

    /// The offset with the thumb, held `grab` cells from its start, moved
    /// to `at`: the thumb's place along the room it has, in proportion.
    pub fn drag(&self, grab: usize, at: (u16, u16)) -> usize {
        let (_, size) = self.thumb();
        let room = self.length() - size;
        if room == 0 {
            return self.extent.offset;
        }
        let start = self.along(at).saturating_sub(grab).min(room);
        let most = self.extent.most();
        (start * most + room / 2) / room
    }
}

/// Draws a bar on `ground` (the surface it lies on): its track, then its
/// thumb, accent-filled when `focused`, lit when `lit` (hovered or held).
/// Every cell becomes a blank, or a lower half block in a bar sideways, so
/// a bar drawn over a view's last column or row hides what was there.
pub fn draw(
    buf: &mut Buffer,
    bar: &Bar,
    (focused, lit): (bool, bool),
    ground: Role,
    (styles, glyphs): (&Styles, GlyphSet),
) {
    let thumb = if lit {
        styles.of(Role::ScrollbarThumbHover)
    } else if focused {
        styles.filled(Role::BorderFocused)
    } else {
        styles.of(Role::ScrollbarThumb)
    };
    let track = styles.of(ground).patch(styles.of(Role::ScrollbarTrack));
    let half = bar.axis == Axis::Horizontal && glyphs != GlyphSet::Ascii;
    let thumb_rect = bar.thumb_rect();
    let area = bar.track.intersection(buf.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            cell.reset();
            cell.set_symbol(" ");
            let style = if thumb_rect.contains((x, y).into()) { track.patch(thumb) } else { track };
            cell.set_style(style);
            if let Some(style) = styles.lower_half(style, ground).filter(|_| half) {
                cell.set_symbol("▄").set_style(style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(height: u16, total: usize, view: usize, offset: usize) -> Bar {
        Bar::vertical(Rect::new(10, 2, 1, height), Extent::new(total, view, offset)).expect("it overflows")
    }

    #[test]
    fn a_bar_shows_only_when_the_content_overflows() {
        let area = Rect::new(0, 0, 20, 10);
        assert_eq!(Bar::vertical(area, Extent::new(10, 10, 0)), None, "content that fits has no bar");
        assert_eq!(Bar::vertical(area, Extent::new(3, 10, 0)), None);
        assert_eq!(Bar::vertical(Rect::new(0, 0, 0, 10), Extent::new(30, 10, 0)), None, "no room, no bar");
        let shown = Bar::vertical(area, Extent::new(11, 10, 0)).expect("one row more overflows");
        assert_eq!(shown.track, Rect::new(19, 0, 1, 10), "the right column");
        let wide = Bar::horizontal(area, Extent::new(40, 20, 0)).expect("wider than the view");
        assert_eq!(wide.track, Rect::new(0, 9, 20, 1), "the bottom row");
        let (content, column) = beside(area);
        assert_eq!((content, column), (Rect::new(0, 0, 19, 10), Rect::new(19, 0, 1, 10)));
    }

    #[test]
    fn the_thumb_is_the_views_share_placed_at_its_offset() {
        // A quarter of the content: a quarter of the track.
        assert_eq!(bar(20, 100, 25, 0).thumb(), (0, 5));
        assert_eq!(bar(20, 100, 25, 75).thumb(), (15, 5), "at the end, the thumb ends with the track");
        assert_eq!(bar(20, 100, 25, 36).thumb(), (7, 5), "in between, in proportion");
        // A tiny share is still one cell, and an offset past the end is the end.
        assert_eq!(bar(10, 1000, 5, 0).thumb(), (0, 1));
        assert_eq!(bar(10, 1000, 5, 5000).thumb(), (9, 1));
        let shown = bar(20, 100, 25, 75);
        assert_eq!(shown.thumb_rect(), Rect::new(10, 17, 1, 5));
        assert!(shown.on_thumb((10, 17)) && shown.on_thumb((10, 21)) && !shown.on_thumb((10, 16)));
        let wide = Bar::horizontal(Rect::new(0, 0, 40, 5), Extent::new(80, 40, 40)).unwrap();
        assert_eq!(wide.thumb_rect(), Rect::new(20, 4, 20, 1));
    }

    #[test]
    fn a_click_on_the_track_pages_toward_it_and_on_the_thumb_does_nothing() {
        let shown = bar(20, 100, 25, 36); // thumb on rows 9..14
        assert_eq!(shown.page((10, 2 + 18)), 61, "below the thumb: one view down");
        assert_eq!(shown.page((10, 2)), 11, "above it: one view up");
        assert_eq!(shown.page((10, 2 + 9)), 36, "on it: unchanged");
        assert_eq!(bar(20, 100, 25, 70).page((10, 21)), 75, "never past the end");
        assert_eq!(bar(20, 100, 25, 10).page((10, 2)), 0, "never before the start");
    }

    #[test]
    fn dragging_the_thumb_scrolls_in_proportion() {
        let shown = bar(20, 100, 25, 0); // thumb 0..5, room 15, most 75
        let grab = shown.grab((10, 4));
        assert_eq!(grab, 2, "held two cells into the thumb");
        assert_eq!(shown.drag(grab, (10, 4)), 0, "not moved");
        assert_eq!(shown.drag(grab, (10, 4 + 3)), 15, "three of fifteen cells: a fifth of the way");
        assert_eq!(shown.drag(grab, (10, 30)), 75, "past the end: the end");
        assert_eq!(shown.drag(grab, (10, 0)), 0, "past the start: the start");
    }

    #[test]
    fn a_bar_draws_in_background_colours_only_lit_and_focused() {
        use super::super::style::{Theme, built_in};
        let styles = Styles::new(built_in("tokyo-night").unwrap_or_else(Theme::terminal), true);
        let shown = bar(10, 40, 10, 0);
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 14));
        buf.set_string(10, 2, "x", styles.of(Role::Text));
        let cell = |buf: &Buffer, y: u16| buf[(10, y)].clone();
        draw(&mut buf, &shown, (false, false), Role::Surface, (&styles, GlyphSet::Unicode));
        assert_eq!(cell(&buf, 2).symbol(), " ", "what was under the bar is blank");
        assert_eq!(cell(&buf, 2).bg, styles.of(Role::ScrollbarThumb).bg.unwrap(), "the thumb");
        assert_eq!(cell(&buf, 9).bg, styles.of(Role::ScrollbarTrack).bg.unwrap(), "the track");
        assert!((2..12).all(|y| cell(&buf, y).symbol() == " "), "no glyph anywhere on the bar");
        draw(&mut buf, &shown, (true, false), Role::Surface, (&styles, GlyphSet::Unicode));
        assert_eq!(cell(&buf, 2).bg, styles.filled(Role::BorderFocused).bg.unwrap(), "focused: the accent");
        draw(&mut buf, &shown, (true, true), Role::Surface, (&styles, GlyphSet::Unicode));
        assert_eq!(cell(&buf, 2).bg, styles.of(Role::ScrollbarThumbHover).bg.unwrap(), "hovered or held");
        // Without colour the thumb is still seen: reversed.
        let mono = Styles::terminal(false);
        draw(&mut buf, &shown, (false, false), Role::Surface, (&mono, GlyphSet::Unicode));
        assert!(cell(&buf, 2).modifier.contains(ratatui::style::Modifier::REVERSED));
        assert!(!cell(&buf, 9).modifier.contains(ratatui::style::Modifier::REVERSED));
    }
    #[test]
    fn a_bar_sideways_is_half_a_row_tall_where_the_glyphs_and_colours_allow() {
        use super::super::style::{Theme, built_in};
        let styles = Styles::new(built_in("tokyo-night").unwrap_or_else(Theme::terminal), true);
        let bar = Bar::horizontal(Rect::new(0, 0, 10, 3), Extent::new(40, 20, 0)).unwrap(); // thumb 0..5
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 3));
        draw(&mut buf, &bar, (false, false), Role::Surface, (&styles, GlyphSet::Unicode));
        let ground = styles.of(Role::Surface).bg.unwrap();
        for (x, role) in [(0, Role::ScrollbarThumb), (9, Role::ScrollbarTrack)] {
            let cell = &buf[(x, 2)];
            assert_eq!((cell.symbol(), cell.bg), ("▄", ground), "the upper half is the surface's");
            assert_eq!(cell.fg, styles.of(role).bg.unwrap());
        }
        // ASCII has no half block, and without colour there is nothing to
        // draw one in: both fill the row.
        draw(&mut buf, &bar, (false, false), Role::Surface, (&styles, GlyphSet::Ascii));
        assert_eq!((buf[(0, 2)].symbol(), buf[(0, 2)].bg), (" ", styles.of(Role::ScrollbarThumb).bg.unwrap()));
        draw(&mut buf, &bar, (false, false), Role::Surface, (&Styles::terminal(false), GlyphSet::Unicode));
        assert_eq!(buf[(0, 2)].symbol(), " ");
        assert!(buf[(0, 2)].modifier.contains(ratatui::style::Modifier::REVERSED));
    }
}
