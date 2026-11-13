//! Going to the Inbox and back (spec 010 R4.6, R4.7), its height, hiding
//! and minimizing (R5), and the status bar's short messages.

use std::time::Duration;

use gpui_kit::component::dock::{DockPlacement, NodeId, PaneRef, PanelEvent};
use gpui_kit::{App, Axis, Context, Entity, Focusable, Pixels, SharedString, Window, px};

use super::{PanelEntity, PanelInfo, Workspace, splits};
use crate::panels::{
    InboxPanel, PanelKind,
    inbox::{
        self,
        model::Tree,
        size::{self, SplitIds},
    },
};

/// The tab bar's height until one is drawn in the Inbox's split.
const TAB_BAR: Pixels = px(30.);

/// Where the Inbox sits when it is the only panel of its tab group, in a
/// column with other panels (R5.2).
struct InboxSplit {
    node: NodeId,
    ids: SplitIds,
    /// The Inbox's slot.
    ix: usize,
    sizes: Vec<Option<Pixels>>,
    /// The split's other tab groups.
    others: Vec<NodeId>,
}

/// How long a status bar message shows.
pub const MESSAGE_FOR: Duration = Duration::from_secs(3);

impl Workspace {
    /// Ctrl+Shift+I (R4.7): focus the Inbox, revealing its area; pressed in
    /// the Inbox, return. With no rows, the layout stays and the status bar
    /// says so. A closed Inbox with rows opens again in the left dock.
    pub fn focus_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let inbox = self.panels(cx).into_iter().find(|info| info.kind == PanelKind::Inbox);
        if inbox.as_ref().is_some_and(|info| info.entity.focus_handle(cx).contains_focused(window, cx)) {
            self.return_from_inbox(window, cx);
            return;
        }
        if inbox::row_count(cx) == 0 {
            self.show_message("Nothing needs you", cx);
            return;
        }
        if let Some(info) = self.focused_panel(window, cx) {
            self.before_inbox = Some(info.key);
        }
        if let Some(info) = inbox {
            // Back from its strip, laid out for its rows now (R5.3).
            if let PanelEntity::Inbox(panel) = &info.entity {
                panel.update(cx, |panel, cx| panel.set_minimized(false, cx));
            }
            self.sync_inbox(true, window, cx);
            self.focus_key(&info.key, window, cx);
        } else {
            let inbox = InboxPanel::new(window, cx);
            self.place(&PanelEntity::Inbox(inbox), DockPlacement::Left, None, window, cx);
        }
    }

    /// Esc in the Inbox, or Ctrl+Shift+I there (R4.6, R4.7): focus the panel
    /// focused before it, else the center.
    pub fn return_from_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.before_inbox.clone();
        if !back.is_some_and(|key| self.focus_key(&key, window, cx)) {
            self.focus_center(window, cx);
        }
    }

    /// `inbox.minimize` and the Inbox's minimize button (R5.3): hide it,
    /// leaving the strip at the top of the Projects panel. With the Projects
    /// panel hidden there would be no strip, so nothing happens (R5.4).
    pub fn minimize_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, inbox)) = self.inbox(cx) else { return };
        if inbox.read(cx).is_minimized() || !self.projects_shown(cx) {
            return;
        }
        let focused = inbox.focus_handle(cx).contains_focused(window, cx);
        inbox.update(cx, |inbox, cx| inbox.set_minimized(true, cx));
        if focused {
            self.return_from_inbox(window, cx);
        }
        self.sync_inbox(true, window, cx);
        window.refresh();
    }

    /// The Inbox, wherever it is.
    fn inbox(&self, cx: &App) -> Option<(PanelInfo, Entity<InboxPanel>)> {
        self.panels(cx).into_iter().find_map(|info| match &info.entity {
            PanelEntity::Inbox(inbox) => {
                let inbox = inbox.clone();
                Some((info, inbox))
            }
            _ => None,
        })
    }

    /// Whether the Projects panel is on screen to hold the strip: in the
    /// layout, and displayed in its group (or behind only the Inbox, which
    /// a hidden Inbox gives way to).
    fn projects_shown(&self, cx: &App) -> bool {
        let panels = self.panels(cx);
        panels.iter().any(|info| {
            info.kind == PanelKind::Explorer
                && (info.selected
                    || panels
                        .iter()
                        .any(|other| other.group == info.group && other.selected && other.kind == PanelKind::Inbox))
        })
    }

    /// The split the Inbox's tab group sits in, when the Inbox is alone in
    /// that group and the split stacks its slots top to bottom.
    fn inbox_split(&self, info: &PanelInfo, cx: &App) -> Option<InboxSplit> {
        let area = self.dock_area.read(cx);
        let tree = area.layout(info.placement)?;
        let alone = tree
            .find_node(info.group)
            .is_some_and(|group| matches!(group.kind(), PaneRef::Tabs { panels, .. } if panels.len() == 1));
        if !alone {
            return None;
        }
        let mut found = None;
        tree.root().walk(&mut |node| {
            if let PaneRef::Split { axis: Axis::Vertical, children, sizes } = node.kind()
                && let Some(ix) = children.iter().position(|child| child.id() == info.group)
            {
                let others = children
                    .iter()
                    .filter(|child| child.id() != info.group && matches!(child.kind(), PaneRef::Tabs { .. }))
                    .map(|child| child.id())
                    .collect();
                let ids = (node.id().as_u64(), children.iter().map(|child| child.id().as_u64()).collect());
                found = Some(InboxSplit { node: node.id(), ids, ix, sizes: sizes.to_vec(), others });
            }
        });
        found
    }

    /// Follow the Inbox in the layout: its row changes lay it out again,
    /// and its view changes are saved.
    fn watch_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, inbox)) = self.inbox(cx) else {
            self.inbox_watch = None;
            return;
        };
        if self.inbox_watch.as_ref().is_some_and(|(id, _)| *id == inbox.entity_id()) {
            return;
        }
        let subscriptions = vec![
            cx.observe_in(&inbox, window, |this, _, window, cx| this.sync_inbox(false, window, cx)),
            cx.subscribe(&inbox, |this, _, event: &PanelEvent, cx| {
                if let PanelEvent::LayoutChanged = event {
                    this.schedule_save(cx);
                }
            }),
        ];
        self.inbox_watch = Some((inbox.entity_id(), subscriptions));
    }

    /// After a layout change: keep a height the owner dragged as the
    /// Inbox's maximum (R5.2), bring a minimized Inbox back when the
    /// Projects panel hides (R5.4), and lay it out.
    pub(super) fn on_inbox_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.watch_inbox(window, cx);
        let Some((info, inbox)) = self.inbox(cx) else {
            self.inbox_slot = crate::panels::inbox::size::Slot::default();
            if inbox::set_strip(None, cx) {
                cx.refresh_windows();
            }
            return;
        };
        let split = self.inbox_split(&info, cx);
        let height = split.as_ref().and_then(|split| split.sizes.get(split.ix).copied().flatten());
        let shown = inbox.read(cx).is_shown();
        if let Some(dragged) = self.inbox_slot.read(split.map(|split| split.ids), height, shown) {
            inbox.update(cx, |inbox, cx| inbox.set_max_height(Some(dragged), cx));
        }
        if inbox.read(cx).is_minimized() && !self.projects_shown(cx) {
            inbox.update(cx, |inbox, cx| inbox.set_minimized(false, cx));
            window.refresh();
        }
        self.sync_inbox(false, window, cx);
    }

    /// Lay the Inbox out for the lines its rows draw (R5.1, R5.2): show or
    /// hide it, and size its slot in its split, unless the pointer is over
    /// it or the panels sharing its split. `force`, for the owner's own
    /// action, lays it out regardless. Also shows or hides the strip (R5.3).
    pub fn sync_inbox(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((info, inbox)) = self.inbox(cx) else { return };
        let tree = Tree::build(inbox::entries(cx));
        let (rows, lines) = (tree.row_count(), inbox.read(cx).line_count(&tree));
        let split = self.inbox_split(&info, cx);
        let pointer_over = !force
            && window.is_window_active()
            && (inbox.read(cx).is_frozen() || split.as_ref().is_some_and(|split| splits::is_hovered(split.node, cx)));
        let laid = inbox.read(cx).laid_lines();
        if size::applies(laid, lines, pointer_over)
            && self.size_inbox(lines, &info, split.as_ref(), &inbox, force, window, cx)
        {
            let focused = inbox.focus_handle(cx).contains_focused(window, cx);
            inbox.update(cx, |inbox, cx| inbox.set_laid(lines, cx));
            if lines == 0 && focused {
                self.return_from_inbox(window, cx);
            }
            window.refresh();
        }
        let strip = (inbox.read(cx).is_minimized() && rows > 0).then(|| tree.counts());
        if inbox::set_strip(strip, cx) {
            cx.refresh_windows();
        }
    }

    /// Give the Inbox's slot the height for `rows` lines in its split. Returns
    /// false while the split waits to be drawn, so that the change waits
    /// too; `force` shows the Inbox all the same.
    #[allow(clippy::too_many_arguments)]
    fn size_inbox(
        &mut self,
        rows: usize,
        info: &PanelInfo,
        split: Option<&InboxSplit>,
        inbox: &Entity<InboxPanel>,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(split) = split.filter(|_| rows > 0) else { return true };
        let Some(group) = splits::extent(split.node, cx) else {
            splits::set_waiting(true, cx);
            return force;
        };
        splits::set_waiting(false, cx);
        let tab_bar = std::iter::once(info.group)
            .chain(split.others.iter().copied())
            .find_map(|node| splits::tab_bar(node, cx))
            .unwrap_or(TAB_BAR);
        let height = size::height(rows, tab_bar, group, inbox.read(cx).max_height());
        let sizes = size::split_sizes(&split.sizes, split.ix, height, group);
        self.inbox_slot.set(height);
        let node = split.node;
        self.dock_area.update(cx, |area, cx| area.set_split_sizes(node, sizes, window, cx));
        true
    }

    /// Show `text` in the status bar for [`MESSAGE_FOR`].
    pub fn show_message(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let clear = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MESSAGE_FOR).await;
            _ = this.update(cx, |this, cx| {
                this.message = None;
                cx.notify();
            });
        });
        self.message = Some((text.into(), clear));
        cx.notify();
    }

    /// The status bar's message, while it shows.
    pub fn message(&self) -> Option<&SharedString> {
        self.message.as_ref().map(|(text, _)| text)
    }
}
