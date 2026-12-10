//! Chrome: what a group is drawn with besides its content. Groups have no
//! boxes: each has one strip row at its top (a title row for the navigator
//! and Attention, a tab strip otherwise), and one-cell dividers separate
//! them, the focused group's edges heavy in `border.focused` with mixed
//! joins (`┨ ┡ ┩`). Also keycaps, the footer row of a session view, and
//! what a dragged tab would land in: a drop zone or a strip's insert mark.

use std::collections::BTreeMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use super::glyphs::{GlyphSet, width};
use super::layout::Divider;
use super::style::{Role, Styles};

/// A group's content: everything under its strip row.
pub fn content(group: Rect) -> Rect {
    let strip = group.height.min(1);
    Rect { y: group.y.saturating_add(strip), height: group.height - strip, ..group }
}

/// A session view's screen: its content but the footer row, so the size
/// Fit asks for leaves the footer room.
pub fn screen(group: Rect) -> Rect {
    let content = content(group);
    Rect { height: content.height.saturating_sub(1), ..content }
}

/// A session view's footer row, under its screen.
pub fn footer_row(group: Rect) -> Option<Rect> {
    let content = content(group);
    (content.height >= 2).then(|| Rect { y: content.bottom() - 1, height: 1, ..content })
}

fn cells(text: &str) -> u16 {
    u16::try_from(width(text)).unwrap_or(u16::MAX)
}

/// A panel's title, at the left of its title row or the right of its tab
/// strip.
pub struct Title<'a> {
    pub name: &'a str,
    pub focused: bool,
    /// The stale mark, when what the panel shows is from a workspace that
    /// is not connected.
    pub stale: Option<&'a str>,
}

impl Title<'_> {
    /// The title's text: the stale mark, then the name.
    fn text(&self) -> String {
        match self.stale {
            Some(mark) => format!("{mark} {}", self.name),
            None => self.name.to_string(),
        }
    }

    /// Draws the title at `x`, at most `room` cells; returns its width.
    fn draw(&self, x: u16, y: u16, room: u16, role: Role, buf: &mut Buffer, styles: &Styles) -> u16 {
        let mut at = x;
        let end = x.saturating_add(room);
        if let Some(mark) = self.stale {
            buf.set_stringn(at, y, mark, usize::from(end.saturating_sub(at)), styles.of(Role::WorkspaceDisconnected));
            at = at.saturating_add(cells(mark) + 1).min(end);
        }
        let role = if self.stale.is_some() { Role::TextMuted } else { role };
        buf.set_stringn(at, y, self.name, usize::from(end.saturating_sub(at)), styles.of(role));
        cells(&self.text()).min(room)
    }
}

/// A title row on `surface.strip`: the title at the left, in `title`, or
/// `title.focused` in the focused group; `right` (counts and toggles)
/// right-aligned in `text.muted`. Returns the title's cells.
pub fn title_row(buf: &mut Buffer, row: Rect, title: &Title<'_>, right: &str, styles: &Styles) -> Rect {
    buf.set_style(row, styles.of(Role::SurfaceStrip));
    if row.width < 2 {
        return Rect { width: 0, ..row };
    }
    let role = if title.focused { Role::TitleFocused } else { Role::Title };
    let x = row.x + 1;
    let shown = title.draw(x, row.y, row.width - 1, role, buf, styles);
    let right_width = cells(right) + 1;
    if !right.is_empty() && x + shown + 1 + right_width <= row.right() {
        buf.set_string(row.right() - right_width, row.y, right, styles.of(Role::TextMuted));
    }
    Rect { x, width: shown, ..row }
}

/// A tab strip's title: the group's name right-aligned in `text.muted`
/// after `used` cells of tabs, when it fits.
pub fn strip_title(buf: &mut Buffer, row: Rect, used: u16, title: &Title<'_>, styles: &Styles) {
    let wanted = cells(&title.text()) + 2;
    if row.width > used.saturating_add(wanted) {
        let x = row.right() - wanted + 1;
        title.draw(x, row.y, wanted - 2, Role::TextMuted, buf, styles);
    }
}

/// A session view's footer on `surface.strip`: `text` right-aligned in
/// `text.muted`, keeping its start when it does not fit.
pub fn footer(buf: &mut Buffer, row: Rect, text: &str, styles: &Styles) {
    buf.set_style(row, styles.of(Role::SurfaceStrip));
    let room = row.width.saturating_sub(1);
    let shown = cells(text).min(room);
    let x = row.x + room - shown;
    buf.set_stringn(x, row.y, text, usize::from(shown), styles.of(Role::TextMuted));
}

/// A keycap in `rect` ([`keycap_width`] cells): the key on
/// `surface.selected` in `text.accent`, padded, then its label in
/// `text.muted`, or in `text` on `surface.hover` while hovered.
pub fn keycap(buf: &mut Buffer, rect: Rect, key: &str, label: &str, hovered: bool, styles: &Styles) {
    let key = format!(" {key} ");
    let cap = styles.of(Role::SurfaceSelected).patch(styles.of(Role::TextAccent));
    buf.set_stringn(rect.x, rect.y, &key, usize::from(rect.width), cap);
    let label = format!(" {label}");
    let style =
        if hovered { styles.of(Role::SurfaceHover).patch(styles.of(Role::Text)) } else { styles.of(Role::TextMuted) };
    let x = rect.x.saturating_add(cells(&key));
    buf.set_stringn(x, rect.y, &label, usize::from(rect.right().saturating_sub(x)), style);
}

/// The cells a keycap takes.
pub fn keycap_width(key: &str, label: &str) -> u16 {
    cells(key) + cells(label) + 3
}

/// A dragged tab's drop zone: `rect` washed in `dropzone`, keeping the
/// text under it, inside a light box in `dropzone.border`.
pub fn drop_zone(buf: &mut Buffer, rect: Rect, set: GlyphSet, styles: &Styles) {
    let rect = rect.intersection(buf.area);
    if rect.is_empty() {
        return;
    }
    buf.set_style(rect, styles.of(Role::Dropzone));
    if rect.width < 2 || rect.height < 2 {
        return;
    }
    let border = styles.of(Role::DropzoneBorder);
    let (left, right, top, bottom) = (rect.left(), rect.right() - 1, rect.top(), rect.bottom() - 1);
    for y in top..=bottom {
        for x in left..=right {
            let (up, down) = (y > top, y < bottom);
            let (back, on) = (x > left, x < right);
            let arms = match (x == left || x == right, y == top || y == bottom) {
                (false, false) => continue,
                // Corners reach along both edges; edges along their own.
                (true, true) => [up, down, back, on],
                (true, false) => [true, true, false, false],
                (false, true) => [false, false, true, true],
            };
            let arms = arms.map(|arm| if arm { Arm::Light } else { Arm::None });
            buf[(x, y)].set_char(line(arms, set)).set_style(border);
        }
    }
}

/// Where a dragged tab would go in among a strip's tabs: a bar in
/// `dropzone.border` on `dropzone`, in the cell between two tabs.
pub fn insert_mark(buf: &mut Buffer, (x, y): (u16, u16), set: GlyphSet, styles: &Styles) {
    if !buf.area.contains((x, y).into()) {
        return;
    }
    let style = styles.of(Role::Dropzone).patch(styles.of(Role::DropzoneBorder)).add_modifier(Modifier::BOLD);
    let mark = if set == GlyphSet::Ascii { '|' } else { '┃' };
    buf[(x, y)].set_char(mark).set_style(style);
}

/// How heavy a line leaving a cell is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Arm {
    None,
    Light,
    Heavy,
}

impl Arm {
    fn index(self) -> usize {
        match self {
            Self::None => 0,
            Self::Light => 1,
            Self::Heavy => 2,
        }
    }
}

/// Box-drawing characters by their arms: up, down, left and right, at
/// `up * 27 + down * 9 + left * 3 + right` with none 0, light 1, heavy 2.
const LINES: [char; 81] = [
    ' ', '╶', '╺', '╴', '─', '╼', '╸', '╾', '━', //
    '╷', '┌', '┍', '┐', '┬', '┮', '┑', '┭', '┯', //
    '╻', '┎', '┏', '┒', '┰', '┲', '┓', '┱', '┳', //
    '╵', '└', '┕', '┘', '┴', '┶', '┙', '┵', '┷', //
    '│', '├', '┝', '┤', '┼', '┾', '┥', '┽', '┿', //
    '╽', '┟', '┢', '┧', '╁', '╆', '┪', '╅', '╈', //
    '╹', '┖', '┗', '┚', '┸', '┺', '┛', '┹', '┻', //
    '╿', '┞', '┡', '┦', '╀', '╄', '┩', '╃', '╇', //
    '┃', '┠', '┣', '┨', '╂', '╊', '┫', '╉', '╋', //
];

/// The character joining a cell's arms: up, down, left, right. In `ascii`
/// a line is `|`, or `-` (`=` when heavy), and a join `+`.
pub fn line(arms: [Arm; 4], set: GlyphSet) -> char {
    let [up, down, left, right] = arms;
    if set == GlyphSet::Ascii {
        let across = left != Arm::None || right != Arm::None;
        let along = up != Arm::None || down != Arm::None;
        return match (along, across) {
            (true, true) => '+',
            (true, false) => '|',
            (false, _) if arms.contains(&Arm::Heavy) => '=',
            (false, _) => '-',
        };
    }
    LINES[up.index() * 27 + down.index() * 9 + left.index() * 3 + right.index()]
}

/// Whether a cell is on the outline one cell outside `rect`.
fn rings(rect: Rect, (x, y): (i32, i32)) -> bool {
    let (left, top) = (i32::from(rect.x) - 1, i32::from(rect.y) - 1);
    let (right, bottom) = (i32::from(rect.right()), i32::from(rect.bottom()));
    let inside = (left..=right).contains(&x) && (top..=bottom).contains(&y);
    inside && (x == left || x == right || y == top || y == bottom)
}

/// Each divider cell and its arms. A divider's cells reach along it to
/// both ends; a cell also reaches across to a divider cell beside it, so
/// dividers meeting join. An arm is heavy where it runs along the
/// focused group's edge.
pub fn divider_cells(dividers: &[Divider], focused: Option<Rect>) -> BTreeMap<(u16, u16), [Arm; 4]> {
    let mut vertical = BTreeMap::new();
    for divider in dividers {
        let rect = divider.rect;
        for y in rect.top()..rect.bottom() {
            for x in rect.left()..rect.right() {
                vertical.insert((x, y), divider.row);
            }
        }
    }
    let at = |(x, y): (i32, i32)| -> Option<bool> {
        let x = u16::try_from(x).ok()?;
        let y = u16::try_from(y).ok()?;
        vertical.get(&(x, y)).copied()
    };
    let mut cells = BTreeMap::new();
    for (&(x, y), &upright) in &vertical {
        let here = (i32::from(x), i32::from(y));
        let neighbours = [(here.0, here.1 - 1), (here.0, here.1 + 1), (here.0 - 1, here.1), (here.0 + 1, here.1)];
        let mut arms = [Arm::None; 4];
        for (index, next) in neighbours.into_iter().enumerate() {
            let along = (index < 2) == upright;
            if !along && at(next).is_none() {
                continue;
            }
            let heavy = focused.is_some_and(|rect| rings(rect, here) && rings(rect, next));
            arms[index] = if heavy { Arm::Heavy } else { Arm::Light };
        }
        cells.insert((x, y), arms);
    }
    cells
}

/// Draws the dividers: light in `divider`, and the focused group's edges
/// heavy in `border.focused` (bold in `ascii`).
pub fn draw_dividers(buf: &mut Buffer, dividers: &[Divider], focused: Option<Rect>, set: GlyphSet, styles: &Styles) {
    let area = buf.area;
    for ((x, y), arms) in divider_cells(dividers, focused) {
        if !area.contains((x, y).into()) {
            continue;
        }
        let heavy = arms.contains(&Arm::Heavy);
        let mut style = styles.of(if heavy { Role::BorderFocused } else { Role::Divider });
        if heavy && set == GlyphSet::Ascii {
            style = style.add_modifier(Modifier::BOLD);
        }
        buf[(x, y)].set_char(line(arms, set)).set_style(style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_join_light_and_heavy_arms() {
        use Arm::{Heavy as H, Light as L, None as N};
        let unicode = |arms| line(arms, GlyphSet::Unicode);
        assert_eq!(unicode([L, L, N, N]), '│');
        assert_eq!(unicode([N, N, L, L]), '─');
        assert_eq!(unicode([H, H, N, N]), '┃');
        assert_eq!(unicode([N, N, H, H]), '━');
        assert_eq!(unicode([H, H, L, N]), '┨');
        assert_eq!(unicode([H, L, N, H]), '┡');
        assert_eq!(unicode([H, L, H, N]), '┩');
        assert_eq!(unicode([L, L, L, N]), '┤');
        assert_eq!(unicode([L, L, N, L]), '├');
        assert_eq!(unicode([N, L, L, L]), '┬');
        assert_eq!(unicode([L, N, L, L]), '┴');
        assert_eq!(unicode([L, L, L, L]), '┼');
        assert_eq!(line([H, H, N, N], GlyphSet::Nerd), '┃');
        assert_eq!(line([H, H, N, N], GlyphSet::Ascii), '|');
        assert_eq!(line([N, N, H, H], GlyphSet::Ascii), '=');
        assert_eq!(line([N, N, L, L], GlyphSet::Ascii), '-');
        assert_eq!(line([H, L, N, H], GlyphSet::Ascii), '+');
    }

    #[test]
    fn every_box_character_names_its_own_arms() {
        // Each entry is distinct and the empty entry alone is blank.
        let mut seen: Vec<char> = LINES.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 81);
        assert_eq!(LINES.iter().filter(|c| **c == ' ').count(), 1);
    }

    #[test]
    fn a_drop_zone_washes_its_rect_inside_a_box_in_each_glyph_set() {
        let styles = Styles::new(crate::tui::style::built_in("tokyo-night").unwrap(), true);
        let (wash, border) = (styles.of(Role::Dropzone).bg, styles.of(Role::DropzoneBorder).fg);
        for (set, rows) in [(GlyphSet::Unicode, ["┌──┐", "│ab│", "└──┘"]), (GlyphSet::Ascii, ["+--+", "|ab|", "+--+"])]
        {
            let mut buf = Buffer::empty(Rect::new(0, 0, 6, 4));
            buf.set_string(1, 2, "ab", ratatui::style::Style::new());
            drop_zone(&mut buf, Rect::new(0, 1, 4, 3), set, &styles);
            let drawn: Vec<String> =
                (1..4).map(|y| (0..4).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect();
            assert_eq!(drawn, rows, "{}", set.name());
            assert_eq!(buf[(1, 2)].bg, wash.unwrap(), "the text under it washed, kept");
            assert_eq!(buf[(0, 1)].fg, border.unwrap());
            assert_eq!(buf[(5, 1)].bg, ratatui::style::Color::Reset, "outside the zone");
            assert_eq!(buf[(0, 0)].symbol(), " ");
        }
    }

    #[test]
    fn a_group_strip_content_screen_and_footer_stack() {
        let group = Rect { x: 3, y: 2, width: 20, height: 10 };
        assert_eq!(content(group), Rect { x: 3, y: 3, width: 20, height: 9 });
        assert_eq!(screen(group), Rect { x: 3, y: 3, width: 20, height: 8 });
        assert_eq!(footer_row(group), Some(Rect { x: 3, y: 11, width: 20, height: 1 }));
        let tiny = Rect { height: 1, ..group };
        assert_eq!(content(tiny).height, 0);
        assert_eq!(footer_row(tiny), None);
    }
}
