//! The global attention panel: every session that needs the user, across
//! workspaces and projects, input and errors first. Arrivals change only
//! this list and the summaries; highlighting an item changes nothing, and
//! opening one deliberately activates its project and reveals the session.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use scryne_protocol::types::Id;

use super::glyphs::{Glyph, Glyphs};
use super::model::{Workspace, field};
use super::style::{Role, Styles};
use super::summary::{self, Need, need};

/// One item: which workspace and session, and what it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub workspace: usize,
    pub session: Id,
    pub need: Need,
    pub since: String,
}

/// Every item, input first, then errors, unread and read completions; the
/// oldest first within each.
pub fn items(workspaces: &[Workspace]) -> Vec<Item> {
    let mut items: Vec<Item> = workspaces
        .iter()
        .enumerate()
        .flat_map(|(index, workspace)| {
            workspace.rows_of("attention").filter_map(move |row| {
                let session = field(row, "sessionId").and_then(|text| Id::new(text).ok())?;
                // A row whose session is gone has nothing to reveal.
                workspace.row("session", &session)?;
                Some(Item {
                    workspace: index,
                    session,
                    need: need(row)?,
                    since: field(row, "since").unwrap_or_default().to_string(),
                })
            })
        })
        .collect();
    items.sort_by(|a, b| {
        a.need
            .cmp(&b.need)
            .then_with(|| a.since.cmp(&b.since))
            .then_with(|| (a.workspace, &a.session).cmp(&(b.workspace, &b.session)))
    });
    items
}

/// The panel's selection, by identity.
#[derive(Clone, Debug, Default)]
pub struct Panel {
    pub selected: Option<(usize, Id)>,
    top: usize,
}

/// One item's line in `width` cells: glyph, workspace · project · session,
/// message, cut to end in `…` when it does not fit; at the right, one cell
/// short of the end, its state word as the session's row says it, after
/// `◌` while the workspace is not live.
pub fn line(workspaces: &[Workspace], item: &Item, glyphs: &Glyphs, styles: &Styles, width: usize) -> Line<'static> {
    let workspace = &workspaces[item.workspace];
    let mark = summary::need_glyph(item.need);
    let session = workspace.row("session", &item.session);
    let label = session.map(|session| workspace.session_name(session)).unwrap_or_default();
    let project =
        workspace.project_of(&item.session).map_or_else(|| "no project".to_string(), |id| workspace.project_name(&id));
    let mut spans = vec![
        Span::styled(glyphs.get(mark).to_string(), styles.of(summary::role(mark))),
        Span::raw(format!(" {} · {project} · {label}", workspace.name)),
    ];
    let message = workspace.attention(&item.session).and_then(|row| field(row, "message")).unwrap_or_default();
    if !message.is_empty() {
        spans.push(Span::styled(format!("  {message}"), styles.of(Role::TextMuted)));
    }
    let mut right = Vec::new();
    if !workspace.live() {
        right.push(Span::styled(format!("{} ", glyphs.get(Glyph::Stale)), styles.of(summary::role(Glyph::Stale))));
    }
    right.push(Span::styled(summary::word(item.need, session), styles.of(summary::role(mark))));
    let right_width: usize = right.iter().map(Span::width).sum();
    let end = width.saturating_sub(1);
    let left = super::chrome::fit_end(&Line::from(spans), end.saturating_sub(right_width + 2), glyphs.set());
    let mut line = left;
    let pad = end.saturating_sub(line.width() + right_width).max(1);
    line.spans.push(Span::raw(" ".repeat(pad)));
    line.spans.extend(right);
    line
}

impl Panel {
    fn index(&self, items: &[Item]) -> Option<usize> {
        let (workspace, session) = self.selected.as_ref()?;
        items.iter().position(|item| item.workspace == *workspace && &item.session == session)
    }

    /// Moves the selection by `delta` items.
    pub fn step(&mut self, items: &[Item], delta: isize) {
        if items.is_empty() {
            return;
        }
        let next = match self.index(items) {
            Some(index) => index.saturating_add_signed(delta).min(items.len() - 1),
            None => 0,
        };
        self.selected = Some((items[next].workspace, items[next].session.clone()));
    }

    /// The selected item, when it is still listed.
    pub fn current<'a>(&self, items: &'a [Item]) -> Option<&'a Item> {
        self.index(items).map(|index| &items[index])
    }

    /// Draws the items, the chosen one on `surface.selected` focused or
    /// not, another on row `hover` on `surface.hover`; returns each drawn
    /// row and its item's index.
    pub fn render(
        &mut self,
        lines: &[Line<'static>],
        items: &[Item],
        area: Rect,
        buf: &mut Buffer,
        styles: &Styles,
        hover: Option<u16>,
    ) -> Vec<(u16, usize)> {
        let mut rows = Vec::new();
        if area.height == 0 {
            return rows;
        }
        if lines.is_empty() {
            buf.set_stringn(
                area.x + 1,
                area.y,
                "You’re all caught up.",
                usize::from(area.width.saturating_sub(1)),
                styles.of(Role::TextMuted),
            );
            return rows;
        }
        let height = usize::from(area.height);
        let selected = self.index(items);
        if let Some(selected) = selected {
            if selected < self.top {
                self.top = selected;
            } else if selected >= self.top + height {
                self.top = selected + 1 - height;
            }
        }
        self.top = self.top.min(lines.len().saturating_sub(1));
        for (row, (index, line)) in lines.iter().enumerate().skip(self.top).take(height).enumerate() {
            let y = area.y + u16::try_from(row).expect("a row of the area fits u16");
            rows.push((y, index));
            let chosen = selected == Some(index);
            buf.set_string(area.x, y, if chosen { "›" } else { " " }, styles.of(Role::TextAccent));
            buf.set_line(area.x + 1, y, line, area.width.saturating_sub(1));
            let row = Rect { x: area.x + 1, y, width: area.width.saturating_sub(1), height: 1 };
            if chosen {
                buf.set_style(row, styles.of(Role::SurfaceSelected));
            } else if hover == Some(y) {
                super::menus::mark_row(buf, row, false, true, styles);
            }
        }
        rows
    }

    /// The first item drawn last.
    pub fn top(&self) -> usize {
        self.top
    }

    /// Scrolls so that item `offset` is at the top of a view `height`
    /// rows high; a selection scrolled out moves to the nearest item shown.
    pub fn scroll_to(&mut self, items: &[Item], offset: usize, height: usize) {
        if items.is_empty() || height == 0 {
            return;
        }
        self.top = offset.min(items.len().saturating_sub(height));
        if let Some(index) = self.index(items) {
            let kept = index.clamp(self.top, (self.top + height - 1).min(items.len() - 1));
            self.selected = Some((items[kept].workspace, items[kept].session.clone()));
        }
    }

    /// Selects the first item that needs input, else the first item: what
    /// Go to attention selects, so Enter acts at once.
    pub fn select_first(&mut self, items: &[Item]) {
        let first = items.iter().find(|item| item.need == Need::Input).or_else(|| items.first());
        self.selected = first.map(|item| (item.workspace, item.session.clone()));
    }

    /// Selects an item by its index in `items`.
    pub fn choose(&mut self, items: &[Item], index: usize) {
        if let Some(item) = items.get(index) {
            self.selected = Some((item.workspace, item.session.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use super::super::glyphs::GlyphSet;
    use super::super::model::fixtures::*;
    use super::super::model::{Link, Update};
    use super::*;

    #[test]
    fn items_span_workspaces_input_and_errors_first() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                session("s1", Some("p1"), "exited", "build"),
                attention("s1", "done", true, false),
                session("s2", Some("p1"), "running", "idle shell"),
                attention("s2", "idle", false, false),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let mut beta = Workspace::new("beta", id("w2"), false);
        beta.apply(
            Update::Snapshot(vec![
                project("p9", "beacon", &[]),
                session("s9", Some("p9"), "running", "agent"),
                attention("s9", "needsInput", true, true),
            ]),
            now,
        );
        let workspaces = vec![alpha, beta];
        let items = items(&workspaces);
        let order: Vec<(usize, &str)> = items.iter().map(|item| (item.workspace, item.session.as_str())).collect();
        assert_eq!(order, [(1, "s9"), (0, "s1")]);
        let glyphs = Glyphs::new(GlyphSet::Unicode, &BTreeMap::new()).0;
        let styles = Styles::terminal(false);
        let text = summary::plain(&line(&workspaces, &items[0], &glyphs, &styles, 60));
        assert_eq!(text, "? beta · beacon · agent  needsInput message         ◌ input");
        // A 34-column panel, less the caret's column: cut to end in `…`, `input` at the right.
        let text = summary::plain(&line(&workspaces, &items[0], &glyphs, &styles, 33));
        assert!(text.contains('…') && text.ends_with("◌ input"), "{text}");
        assert_eq!(super::super::glyphs::width(&text), 32, "{text}");
        // Narrow: the text is cut to end in `…`, and the state stays at the right.
        let text = summary::plain(&line(&workspaces, &items[1], &glyphs, &styles, 33));
        assert_eq!(text, "● alpha · atlas · build  …  done");
        assert_eq!(super::super::glyphs::width(&text), 32, "one cell short of the end");
        let mut panel = Panel::default();
        panel.step(&items, 1);
        assert_eq!(panel.current(&items).map(|item| item.session.as_str()), Some("s9"));
        panel.step(&items, 1);
        assert_eq!(panel.current(&items).map(|item| item.session.as_str()), Some("s1"));
    }

    /// A read exit is worded as the session's row words it: `ended` for a
    /// session ended on purpose, `done` for one that finished by itself.
    #[test]
    fn a_read_exit_is_worded_as_its_sessions_row_words_it() {
        let now = Instant::now();
        let mut ended = session("s1", Some("p1"), "exited", "reviewer");
        ended.value.insert("exit".into(), serde_json::json!({"code": null, "signal": "SIGHUP", "reason": "ended"}));
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                ended,
                attention("s1", "exited", false, true),
                session("s2", Some("p1"), "exited", "build"),
                attention("s2", "exited", false, false),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let workspaces = vec![alpha];
        let glyphs = Glyphs::new(GlyphSet::Unicode, &BTreeMap::new()).0;
        let styles = Styles::terminal(false);
        let words: Vec<(String, String)> = items(&workspaces)
            .iter()
            .map(|item| {
                let text = summary::plain(&line(&workspaces, item, &glyphs, &styles, 60));
                (item.session.as_str().to_string(), text.rsplit(' ').next().unwrap_or_default().to_string())
            })
            .collect();
        assert_eq!(words, [("s1".to_string(), "ended".to_string()), ("s2".to_string(), "done".to_string())]);
    }

    #[test]
    fn the_first_item_needing_input_is_selected_else_the_first() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                session("s1", Some("p1"), "exited", "build"),
                attention("s1", "error", true, false),
                session("s2", Some("p1"), "running", "asker"),
                attention("s2", "needsInput", true, true),
            ]),
            now,
        );
        let mut panel = Panel::default();
        panel.select_first(&items(std::slice::from_ref(&alpha)));
        assert_eq!(panel.selected, Some((0, id("s2"))), "the item that needs input");
        alpha.apply(
            Update::Snapshot(vec![session("s1", None, "exited", "build"), attention("s1", "error", true, false)]),
            now,
        );
        panel.select_first(&items(std::slice::from_ref(&alpha)));
        assert_eq!(panel.selected, Some((0, id("s1"))), "with none, the first");
        panel.select_first(&[]);
        assert_eq!(panel.selected, None, "nothing listed, nothing selected");
    }
}
