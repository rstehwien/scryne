//! Chrome: what a group is drawn with besides its content. Groups have no
//! boxes: each has one strip row at its top (a title row for the navigator
//! and Attention, a tab strip otherwise), and one-cell dividers separate
//! them, the focused group's edges heavy in `border.focused` with mixed
//! joins (`┨ ┡ ┩`). Also keycaps, the footer row of a session view, and
//! what a dragged tab would land in: a drop zone or a strip's insert mark.
//! Menus, the palette and dialogs are [`raised`] with a strip title and a
//! shadow over a dimmed screen, their choices drawn as [`button`]s. Rows
//! that never scroll sideways are fitted: [`fit_end`] ends a row in `…`,
//! and [`fit_path`] cuts a path at its start (`…/src/tui/view.rs`);
//! [`fit_parts`] and [`fit_words`] fit text holding paths, cutting each
//! path at its start before the text at its end. The `ascii` set draws
//! `...` for `…`.

use std::collections::BTreeMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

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

/// A title row on `surface.strip`: the title at the left, in `text.muted`
/// (the Values table's title row, as the mockup draws an unfocused
/// panel's name), or `title.focused` in the focused group; `right` (counts and toggles)
/// right-aligned in `text.muted`. Returns the title's cells.
pub fn title_row(buf: &mut Buffer, row: Rect, title: &Title<'_>, right: &str, styles: &Styles) -> Rect {
    buf.set_style(row, styles.of(Role::SurfaceStrip));
    if row.width < 2 {
        return Rect { width: 0, ..row };
    }
    let role = if title.focused { Role::TitleFocused } else { Role::TextMuted };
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

/// Draws a menu, the palette or a dialog raised over `rect`: cleared to
/// `surface.raised`, its title row on `surface.strip` (`title` at the left
/// in `title.focused`, `right` right-aligned in `text.muted` when it fits),
/// and a one-cell shadow below and to the right, inside `bounds`. Returns
/// its body: the rect less its title row, a bottom row and a one-cell
/// margin at each side, as a bordered block's inside would be.
pub fn raised(
    buf: &mut Buffer,
    rect: Rect,
    bounds: Rect,
    (title, right): (&str, &str),
    styles: &Styles,
    set: GlyphSet,
) -> Rect {
    let rect = rect.intersection(buf.area);
    styles.clear(rect, buf);
    buf.set_style(rect, styles.of(Role::SurfaceRaised));
    let bounds = bounds.intersection(buf.area);
    let below = Rect { x: rect.x.saturating_add(1), y: rect.bottom(), width: rect.width, height: 1 };
    let beside = Rect { x: rect.right(), y: rect.y.saturating_add(1), width: 1, height: rect.height };
    for shade in [below, beside] {
        styles.shadow(shade.intersection(bounds), buf);
    }
    if rect.height == 0 {
        return rect;
    }
    let strip = Rect { height: 1, ..rect };
    buf.set_style(strip, styles.of(Role::SurfaceStrip));
    let room = rect.width.saturating_sub(2);
    let title = fit_end_text(title, usize::from(room), set);
    buf.set_string(rect.x + 1, rect.y, &title, styles.of(Role::TitleFocused));
    let (used, wanted) = (cells(&title), cells(right));
    if !right.is_empty() && used + 2 + wanted <= room {
        buf.set_string(rect.x + 1 + room - wanted, rect.y, right, styles.of(Role::TextMuted));
    }
    Rect {
        x: rect.x.saturating_add(1),
        y: rect.y.saturating_add(1),
        width: rect.width.saturating_sub(2),
        height: rect.height.saturating_sub(2),
    }
}

/// Where the pointer is and which button it holds down, for drawing an
/// overlay's rows and buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pointer {
    pub at: Option<(u16, u16)>,
    /// The key of the button pressed and not yet released.
    pub pressed: Option<char>,
}

impl Pointer {
    /// Whether the pointer is on `rect`.
    pub fn on(&self, rect: Rect) -> bool {
        self.at.is_some_and(|(x, y)| rect.contains((x, y).into()))
    }
}

/// A button's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Button {
    /// What Enter chooses: drawn in `button.default`.
    pub default: bool,
    pub hovered: bool,
    /// Held down under the pointer.
    pub pressed: bool,
    pub disabled: bool,
}

/// A button's text: `[ Label ]`.
pub fn button_text(label: &str) -> String {
    format!("[ {label} ]")
}

/// The cells a button takes.
pub fn button_width(label: &str) -> u16 {
    cells(&button_text(label))
}

/// Draws a button, `[ Label ]`, at `(x, y)`: `button`, or `button.default`
/// for the default; `button.hover` under the pointer; that colour swapped
/// while pressed; `text.disabled` when it cannot be chosen. The first
/// letter of `label` that is `key` is underlined, so the key that chooses
/// it shows. Returns its rect.
pub fn button(
    buf: &mut Buffer,
    (x, y): (u16, u16),
    label: &str,
    key: Option<char>,
    state: Button,
    styles: &Styles,
) -> Rect {
    let role = match (state.disabled, state.hovered || state.pressed, state.default) {
        (false, true, _) => Role::ButtonHover,
        (false, false, true) => Role::ButtonDefault,
        _ => Role::Button,
    };
    let mut style = if state.pressed && !state.disabled { styles.pressed(role) } else { styles.of(role) };
    if state.disabled {
        style = style.patch(styles.of(Role::TextDisabled));
    }
    let text = button_text(label);
    let rect = Rect { x, y, width: cells(&text), height: 1 }.intersection(buf.area);
    buf.set_stringn(x, y, &text, usize::from(rect.width), style);
    let letter = key.and_then(|key| {
        let at = label.char_indices().find(|(_, c)| c.eq_ignore_ascii_case(&key))?.0;
        Some(cells(&label[..at]) + 2)
    });
    if let Some(offset) = letter.filter(|offset| *offset < rect.width) {
        let cell = &mut buf[(x + offset, y)];
        cell.modifier.insert(Modifier::UNDERLINED);
    }
    rect
}

/// What a cut row ends in, and what a label's `…` is drawn as: `...` in
/// the `ascii` set, whose rows hold no `…`.
pub fn ellipsis(set: GlyphSet) -> &'static str {
    match set {
        GlyphSet::Ascii => "...",
        GlyphSet::Nerd | GlyphSet::Unicode => "…",
    }
}

/// `text` with each `…` and a breadcrumb's `›` drawn as `set` draws them:
/// `...` and `>` in `ascii`, which draws no East Asian ambiguous-width
/// character.
pub fn spelled(text: &str, set: GlyphSet) -> String {
    match set {
        GlyphSet::Ascii => text.replace('…', "...").replace('›', ">"),
        GlyphSet::Nerd | GlyphSet::Unicode => text.to_string(),
    }
}

/// `mark` fitted to `room` cells, as much of it as fits.
fn mark_in(mark: &str, room: usize) -> String {
    let mut kept = String::new();
    let mut used = 0;
    for c in mark.chars() {
        let wide = width(c.encode_utf8(&mut [0; 4]));
        if used + wide > room {
            break;
        }
        used += wide;
        kept.push(c);
    }
    kept
}

/// `line` fitted to `room` cells: whole when it fits, else cut so that it
/// ends in `…` (`...` in `ascii`), keeping each span's style. In `ascii`
/// its own `…` are `...` too, and its `›` are `>`.
pub fn fit_end(line: &Line<'_>, room: usize, set: GlyphSet) -> Line<'static> {
    let line = Line::from(
        line.spans.iter().map(|span| Span::styled(spelled(&span.content, set), span.style)).collect::<Vec<_>>(),
    )
    .style(line.style);
    if line.width() <= room {
        return line;
    }
    let mark = mark_in(ellipsis(set), room);
    let mut left = room.saturating_sub(width(&mark));
    let mut spans = Vec::new();
    let mut last = line.style;
    for span in &line.spans {
        let mut kept = String::new();
        for c in span.content.chars() {
            let wide = width(c.encode_utf8(&mut [0; 4]));
            if wide > left {
                left = 0;
                break;
            }
            left -= wide;
            kept.push(c);
        }
        last = span.style;
        if !kept.is_empty() {
            spans.push(Span::styled(kept, span.style));
        }
        if left == 0 {
            break;
        }
    }
    if !mark.is_empty() {
        spans.push(Span::styled(mark, last));
    }
    Line::from(spans).style(line.style)
}

/// `text` fitted to `room` cells, ending in `…` (`...` in `ascii`) when cut.
pub fn fit_end_text(text: &str, room: usize, set: GlyphSet) -> String {
    fit_end(&Line::from(text), room, set).spans.iter().map(|span| span.content.as_ref()).collect()
}

/// What separates a path's parts, and a breadcrumb's.
const SEPARATORS: [char; 3] = ['/', '\\', '›'];

/// The cells a path is never cut below by [`fit_parts`]: `…` and its last
/// part from its separator (`…/view.rs`, `…/docs/`); the whole path when
/// it has no separator.
fn floor(path: &str, set: GlyphSet) -> usize {
    let wide = width(path);
    match path.trim_end_matches(SEPARATORS).rfind(SEPARATORS) {
        Some(at) => (width(ellipsis(set)) + width(&path[at..])).min(wide),
        None => wide,
    }
}

/// Text whose parts marked `true` are paths, fitted to `room` cells: whole
/// when it fits, else cut so that it ends in `…` ([`fit_end`]). A path that
/// cut would reach is cut at its start instead ([`fit_path`]): to what
/// leaves room for the text after it, but never below `…` and its last part
/// (`…/view.rs`) while that fits. Each part keeps its style.
pub fn fit_parts(parts: &[(Span<'_>, bool)], room: usize, set: GlyphSet) -> Line<'static> {
    let shown = |text: &str| width(&spelled(text, set));
    let mark = width(ellipsis(set));
    let total: usize = parts.iter().map(|(span, _)| shown(&span.content)).sum();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    // Once a part other than a path is cut, the rest goes.
    let mut cut = total <= room;
    for (at, (span, path)) in parts.iter().enumerate() {
        let text = span.content.as_ref();
        let wide = shown(text);
        let left = room.saturating_sub(used);
        if cut || used + wide + mark <= room || !path || left <= mark {
            cut = cut || used + wide + mark > room;
            spans.push(Span::styled(text.to_string(), span.style));
            used += wide;
            continue;
        }
        let rest: usize = parts[at + 1..].iter().map(|(span, _)| shown(&span.content)).sum();
        let keep = if rest == 0 { left } else { left.saturating_sub(rest).max(floor(text, set)).min(left - mark) };
        let fitted = fit_path(text, keep, set);
        used += shown(&fitted);
        spans.push(Span::styled(fitted, span.style));
    }
    fit_end(&Line::from(spans), room, set)
}

/// `text` in parts, its paths marked `true`: a path is a word holding a
/// `/` or `\`; a single space between two such words joins them, as a
/// folder's name may hold one.
pub fn path_words(text: &str) -> Vec<(String, bool)> {
    let mut parts: Vec<(String, bool)> = Vec::new();
    for piece in text.split_inclusive(' ') {
        let word = piece.trim_end_matches(' ');
        for (bit, path) in [(word, word.contains(['/', '\\'])), (&piece[word.len()..], false)] {
            if bit.is_empty() {
                continue;
            }
            let n = parts.len();
            if path && n >= 2 && parts[n - 1].0 == " " && parts[n - 2].1 {
                parts.pop();
                let (joined, _) = &mut parts[n - 2];
                joined.push(' ');
                joined.push_str(bit);
                continue;
            }
            match parts.last_mut() {
                Some((last, was)) if *was == path => last.push_str(bit),
                _ => parts.push((bit.to_string(), path)),
            }
        }
    }
    parts
}

/// `text` fitted to `room` cells, its paths ([`path_words`]) cut at their
/// start before the text is cut at its end ([`fit_parts`]).
pub fn fit_words(text: &str, room: usize, set: GlyphSet) -> String {
    let parts: Vec<(Span<'_>, bool)> =
        path_words(text).into_iter().map(|(word, path)| (Span::raw(word), path)).collect();
    fit_parts(&parts, room, set).spans.iter().map(|span| span.content.as_ref()).collect()
}

/// A row's text fitted to `room` cells: a path or a breadcrumb (it holds a
/// `/`, `\` or `›`) keeps its end ([`fit_path`]); other text ends in `…`.
/// In `ascii` its `…` and `›` are `...` and `>`.
pub fn fit_row(text: &str, room: usize, set: GlyphSet) -> String {
    if text.contains(SEPARATORS) {
        fit_end_text(&fit_path(text, room, set), room, set)
    } else {
        fit_end_text(text, room, set)
    }
}

/// A path fitted to `room` cells: whole when it fits, else cut at its
/// start, keeping its end from a separator where one fits:
/// `…/src/tui/view.rs` (`.../src/tui/view.rs` in `ascii`). A breadcrumb's
/// `›` is a separator too: `…› README.md`.
pub fn fit_path(path: &str, room: usize, set: GlyphSet) -> String {
    if width(path) <= room {
        return path.to_string();
    }
    let mark = mark_in(ellipsis(set), room);
    if room <= width(&mark) {
        return mark;
    }
    let keep = room - width(&mark);
    // From a separator, the longest end that fits.
    let from_separator = path
        .char_indices()
        .filter(|(_, c)| SEPARATORS.contains(c))
        .map(|(at, _)| &path[at..])
        .find(|end| width(end) <= keep);
    let end = from_separator.map_or_else(
        || {
            let mut end: Vec<char> = Vec::new();
            let mut used = 0;
            for c in path.chars().rev() {
                let wide = width(c.encode_utf8(&mut [0; 4]));
                if used + wide > keep {
                    break;
                }
                used += wide;
                end.push(c);
            }
            end.into_iter().rev().collect()
        },
        str::to_string,
    );
    format!("{mark}{end}")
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

    #[test]
    fn a_row_that_does_not_fit_ends_in_an_ellipsis_keeping_its_styles() {
        use ratatui::style::Style;
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let line = Line::from(vec![Span::raw("▸ docs"), Span::styled("  folder", bold)]);
        assert_eq!(fit_end(&line, 20, GlyphSet::Unicode), line, "a row that fits is whole");
        let cut = fit_end(&line, 9, GlyphSet::Unicode);
        assert_eq!(cut.width(), 9);
        assert_eq!(crate::tui::summary::plain(&cut), "▸ docs  …");
        assert_eq!(cut.spans.last().unwrap().style, bold, "the … takes the cut span's style");
        assert_eq!(
            fit_end_text("a wide 漢字 name", 9, GlyphSet::Unicode),
            "a wide …",
            "a wide character is never split"
        );
        assert_eq!(fit_end_text("abc", 1, GlyphSet::Unicode), "…");
        assert_eq!(fit_end_text("abc", 0, GlyphSet::Unicode), "");
    }

    #[test]
    fn in_ascii_a_cut_row_and_a_label_draw_three_dots_for_the_ellipsis() {
        let ascii = GlyphSet::Ascii;
        let line = Line::from(vec![Span::raw("Switch layout…"), Span::raw("  w l")]);
        assert_eq!(crate::tui::summary::plain(&fit_end(&line, 40, ascii)), "Switch layout...  w l");
        assert_eq!(crate::tui::summary::plain(&fit_end(&line, 10, ascii)), "Switch ...");
        assert_eq!(fit_end_text("Move to…", 6, ascii), "Mov...");
        assert_eq!(fit_end_text("abc", 2, ascii), "..", "as much of the mark as fits");
        assert_eq!(fit_end_text("Move to…", 6, GlyphSet::Nerd), "Move …");
        assert_eq!(fit_path("app/crates/scry/src/tui/view.rs", 20, ascii), ".../src/tui/view.rs");
        assert_eq!(fit_path("app/crates/scry/src/tui/view.rs", 2, ascii), "..");
    }

    #[test]
    fn a_path_that_does_not_fit_keeps_its_end_from_a_separator() {
        let path = "app/crates/scry/src/tui/view.rs";
        assert_eq!(fit_path(path, 40, GlyphSet::Unicode), path);
        assert_eq!(fit_path(path, 18, GlyphSet::Unicode), "…/src/tui/view.rs");
        assert_eq!(fit_path(path, 12, GlyphSet::Unicode), "…/view.rs");
        assert_eq!(fit_path(path, 6, GlyphSet::Unicode), "…ew.rs", "a name too long keeps what fits of its end");
        assert_eq!(fit_path(r"C:\work\atlas\README.md", 12, GlyphSet::Unicode), r"…\README.md");
        assert_eq!(fit_path(path, 0, GlyphSet::Unicode), "");
    }

    #[test]
    fn text_holding_a_path_cuts_the_path_at_its_start_before_cutting_its_own_end() {
        let uni = GlyphSet::Unicode;
        let notice = "Moved a.txt to /s/atlas/docs/drafts/a.txt; press Ctrl+Z to undo";
        assert_eq!(fit_words(notice, 80, uni), notice, "text that fits is whole");
        assert_eq!(
            fit_words(notice, 51, uni),
            "Moved a.txt to /s/atlas/docs/drafts/a.txt; press C…",
            "the cut is past it"
        );
        assert_eq!(fit_words(notice, 38, uni), "Moved a.txt to …/a.txt; press Ctrl+Z …");
        assert_eq!(
            fit_words(notice, 30, uni),
            "Moved a.txt to …/a.txt; press…",
            "the path down to its last part, then the end of the text"
        );
        assert_eq!(
            fit_words("Removed atlas; its folder stays: /s/atlas/docs/", 40, uni),
            "Removed atlas; its folder stays: …/docs/"
        );
        assert_eq!(
            fit_words(r"in C:\Users\Jo Smith\AppData\scryne\settings.toml", 36, uni),
            r"in …\AppData\scryne\settings.toml"
        );
        // A breadcrumb is a path: its parts are cut from the start.
        assert_eq!(fit_row("alpha › atlas › src/tui/view.rs", 16, uni), "…/tui/view.rs");
        assert_eq!(fit_row("alpha › atlas › README.md", 16, uni), "…› README.md");
        assert_eq!(fit_row("alpha › atlas › README.md", 16, GlyphSet::Ascii), "...> README.md");
        assert_eq!(fit_row("Layout of the group", 10, uni), "Layout of…", "a name ends in …");
        let words = path_words("Moved b.md to /s/My Docs/b.md: was  /s/b.md");
        let words: Vec<(&str, bool)> = words.iter().map(|(word, path)| (word.as_str(), *path)).collect();
        assert_eq!(
            words,
            [("Moved b.md to ", false), ("/s/My Docs/b.md:", true), (" was  ", false), ("/s/b.md", true)]
        );
        let parts = [(Span::raw("Target: "), false), (Span::raw("alpha › atlas › src/tui/view.rs"), true)];
        assert_eq!(crate::tui::summary::plain(&fit_parts(&parts, 24, uni)), "Target: …/tui/view.rs");
        assert_eq!(
            crate::tui::summary::plain(&fit_parts(&parts, 14, uni)),
            "Target: …ew.rs",
            "a last path keeps its end"
        );
        let name = "app/docs/notes.md  relative to /s/atlas";
        assert_eq!(fit_words(name, 36, uni), "app/docs/notes.md  relative to …tlas", "the path the cut reaches");
        assert_eq!(fit_words(name, 30, uni), "app/docs/notes.md  relative t…", "a cut past the path");
        assert_eq!(fit_words(name, 16, uni), "…/notes.md  rel…", "down to its last part");
        assert_eq!(fit_words(name, 8, uni), "…tes.md…", "then less, its end kept");
    }

    #[test]
    fn a_raised_surface_has_a_strip_title_a_body_and_a_shadow_inside_its_bounds() {
        let styles = Styles::new(crate::tui::style::built_in("tokyo-night").unwrap(), true);
        let area = Rect::new(0, 0, 20, 8);
        let mut buf = Buffer::empty(area);
        buf.set_style(area, styles.of(Role::Surface));
        let rect = Rect::new(2, 1, 12, 5);
        let body = raised(&mut buf, rect, Rect::new(0, 0, 20, 7), ("Palette", "Files"), &styles, GlyphSet::Unicode);
        assert_eq!(body, Rect::new(3, 2, 10, 3), "less the title row, a bottom row and a margin each side");
        let row: String = (2..14).map(|x| buf[(x, 1)].symbol()).collect();
        assert_eq!(row, " Palette    ", "the right text needs two cells of room");
        assert_eq!(buf[(3, 1)].bg, styles.of(Role::SurfaceStrip).bg.unwrap());
        assert_eq!(buf[(3, 1)].fg, styles.of(Role::TitleFocused).fg.unwrap());
        assert_eq!(buf[(3, 3)].bg, styles.of(Role::SurfaceRaised).bg.unwrap());
        let surface = styles.of(Role::Surface).bg.unwrap();
        assert_ne!(buf[(14, 2)].bg, surface, "the shadow to the right, one row down");
        assert_eq!(buf[(14, 1)].bg, surface);
        assert_ne!(buf[(5, 6)].bg, surface, "the shadow below, one column on");
        assert_eq!(buf[(2, 6)].bg, surface);
        let mut tall = Buffer::empty(area);
        tall.set_style(area, styles.of(Role::Surface));
        raised(
            &mut tall,
            Rect::new(2, 1, 12, 5),
            Rect::new(0, 0, 20, 6),
            ("Wide title here", "x"),
            &styles,
            GlyphSet::Unicode,
        );
        assert_eq!(tall[(5, 6)].bg, surface, "no shadow outside the bounds");
        let row: String = (2..14).map(|x| tall[(x, 1)].symbol()).collect();
        assert_eq!(row, " Wide titl… ");
    }

    #[test]
    fn a_button_draws_each_state_with_its_key_underlined() {
        let styles = Styles::new(crate::tui::style::built_in("tokyo-night").unwrap(), true);
        let draw = |state: Button| {
            let mut buf = Buffer::empty(Rect::new(0, 0, 20, 1));
            let rect = button(&mut buf, (1, 0), "Replace", Some('r'), state, &styles);
            (buf, rect)
        };
        let (buf, rect) = draw(Button::default());
        assert_eq!(rect, Rect::new(1, 0, 11, 1));
        let text: String = (1..12).map(|x| buf[(x, 0)].symbol()).collect();
        assert_eq!(text, "[ Replace ]");
        assert_eq!(buf[(1, 0)].bg, styles.of(Role::Button).bg.unwrap());
        assert!(buf[(3, 0)].modifier.contains(Modifier::UNDERLINED), "r chooses it");
        assert!(!buf[(4, 0)].modifier.contains(Modifier::UNDERLINED));
        let bg = |state| draw(state).0[(1, 0)].bg;
        assert_eq!(bg(Button { default: true, ..Button::default() }), styles.of(Role::ButtonDefault).bg.unwrap());
        assert_eq!(bg(Button { hovered: true, ..Button::default() }), styles.of(Role::ButtonHover).bg.unwrap());
        let (pressed, _) = draw(Button { hovered: true, pressed: true, ..Button::default() });
        assert!(pressed[(1, 0)].modifier.contains(Modifier::REVERSED), "pressed swaps its colours");
        let (disabled, _) = draw(Button { disabled: true, hovered: true, ..Button::default() });
        assert_eq!(disabled[(1, 0)].fg, styles.of(Role::TextDisabled).fg.unwrap());
        assert_eq!(disabled[(1, 0)].bg, styles.of(Role::Button).bg.unwrap(), "a disabled button does not hover");
        // Without colour the states stay apart by modifiers.
        let mono = Styles::terminal(false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 1));
        button(&mut buf, (0, 0), "Cancel", None, Button { default: true, ..Button::default() }, &mono);
        assert!(buf[(0, 0)].modifier.contains(Modifier::REVERSED | Modifier::BOLD));
    }
}
