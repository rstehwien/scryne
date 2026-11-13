//! What the dock skin measures as it draws, for the Inbox's height (spec
//! 010 R5.2): whether the pointer is over each split, each split's extent,
//! and how tall each tab group's tab bar is. The dock keeps its measured
//! sizes to itself.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::dock::NodeId;
use gpui_kit::{App, Global, Pixels, Window, px};

use super::update_workspace;

#[derive(Default)]
pub struct Measured {
    hovered: HashSet<NodeId>,
    /// Each split's extent along its axis.
    extents: HashMap<NodeId, Pixels>,
    /// Each tab group's height, and its content's below the tab bar.
    groups: HashMap<NodeId, (Pixels, Pixels)>,
    /// The Inbox waits for its split to be measured.
    waiting: bool,
}

impl Global for Measured {}

/// Whether the pointer is over split `node`.
pub fn is_hovered(node: NodeId, cx: &App) -> bool {
    cx.try_global::<Measured>().is_some_and(|measured| measured.hovered.contains(&node))
}

/// Split `node`'s extent along its axis, once drawn.
pub fn extent(node: NodeId, cx: &App) -> Option<Pixels> {
    cx.try_global::<Measured>()?.extents.get(&node).copied().filter(|extent| *extent > px(0.))
}

/// The height of tab group `node`'s tab bar, once drawn.
pub fn tab_bar(node: NodeId, cx: &App) -> Option<Pixels> {
    let (frame, content) = cx.try_global::<Measured>()?.groups.get(&node).copied()?;
    (frame > px(0.) && content > px(0.)).then(|| (frame - content).max(px(0.)))
}

/// Whether the Inbox waits for a split to be drawn before it can size.
pub fn set_waiting(waiting: bool, cx: &mut App) {
    if cx.try_global::<Measured>().map(|measured| measured.waiting) != Some(waiting) {
        cx.default_global::<Measured>().waiting = waiting;
    }
}

/// The pointer came over split `node` or left it. Leaving applies the
/// Inbox changes that waited for it.
pub fn set_hovered(node: NodeId, hovered: bool, window: &mut Window, cx: &mut App) {
    let measured = cx.default_global::<Measured>();
    let changed = if hovered { measured.hovered.insert(node) } else { measured.hovered.remove(&node) };
    if changed && !hovered {
        sync_inbox_later(window, cx);
    }
}

/// Split `node` was drawn `extent` long. A first measurement lets an Inbox
/// that waited for it size.
pub fn set_extent(node: NodeId, extent: Pixels, window: &mut Window, cx: &mut App) {
    if cx.try_global::<Measured>().and_then(|measured| measured.extents.get(&node)) == Some(&extent) {
        return;
    }
    let measured = cx.default_global::<Measured>();
    measured.extents.insert(node, extent);
    if measured.waiting {
        sync_inbox_later(window, cx);
    }
}

/// Tab group `node` was drawn `frame` high, or its content `content` high.
pub fn set_group(node: NodeId, frame: Option<Pixels>, content: Option<Pixels>, cx: &mut App) {
    let was = cx.try_global::<Measured>().and_then(|measured| measured.groups.get(&node).copied()).unwrap_or_default();
    let now = (frame.unwrap_or(was.0), content.unwrap_or(was.1));
    if now != was {
        cx.default_global::<Measured>().groups.insert(node, now);
    }
}

fn sync_inbox_later(window: &mut Window, cx: &mut App) {
    window.defer(cx, |window, cx| {
        update_workspace(window, cx, |ws, window, cx| ws.sync_inbox(false, window, cx));
    });
}
