//! The Inbox's height (spec 010 R5.2), worked out, not drawn: it follows
//! the lines it draws (its rows, and project headers when they show), from
//! one line up to half its split or up to a height the owner dragged, and
//! it changes only while the pointer is away.

use gpui_kit::{Pixels, px};

use super::ROW_HEIGHT;

/// The `INBOX` line at the top of the Inbox.
pub const HEADER_HEIGHT: Pixels = px(30.);
/// The list's padding, top and bottom.
pub const LIST_PADDING: Pixels = px(4.);
/// The dock draws no split slot shorter than this.
pub const SLOT_MIN: Pixels = gpui_kit::base::PANEL_MIN_SIZE;

/// The height the Inbox's slot needs for `rows` lines under `tab_bar`, the
/// `INBOX` line and the list's padding: at least one row's (and the dock's
/// [`SLOT_MIN`]), at most the owner's `dragged` height, else half the
/// `group`, and never more than the group.
pub fn height(rows: usize, tab_bar: Pixels, group: Pixels, dragged: Option<Pixels>) -> Pixels {
    let chrome = tab_bar + HEADER_HEIGHT + LIST_PADDING * 2.;
    let one = (chrome + ROW_HEIGHT).max(SLOT_MIN);
    let wanted = (chrome + ROW_HEIGHT * rows.max(1) as f32).max(one);
    let max = dragged.unwrap_or(group / 2.).max(one);
    wanted.min(max).min(group)
}

/// The split's slot sizes with slot `ix` at `height`: the others share the
/// rest of `group` in the proportions they have. A slot with no size yet
/// counts as the others' average, or as an equal share when none has one.
pub fn split_sizes(current: &[Option<Pixels>], ix: usize, height: Pixels, group: Pixels) -> Vec<Pixels> {
    let others: Vec<Pixels> =
        current.iter().enumerate().filter(|(i, _)| *i != ix).filter_map(|(_, size)| *size).collect();
    let average = match others.is_empty() {
        true => px(1.),
        false => others.iter().fold(px(0.), |sum, size| sum + *size) / others.len() as f32,
    };
    let weight = |size: Option<Pixels>| size.unwrap_or(average).max(px(0.));
    let total = current.iter().enumerate().filter(|(i, _)| *i != ix).fold(px(0.), |sum, (_, size)| sum + weight(*size));
    let rest = (group - height).max(px(0.));
    current
        .iter()
        .enumerate()
        .map(|(i, size)| match (i == ix, total > px(0.)) {
            (true, _) => height,
            (false, true) => rest * (weight(*size) / total),
            (false, false) => rest / (current.len() - 1) as f32,
        })
        .collect()
}

/// Whether the Inbox lays out `rows` lines now (R5.1, R5.2): only when the count
/// differs from the one it was laid out for, and not while the pointer is
/// over it or the panels sharing its split.
pub fn applies(laid: usize, rows: usize, pointer_over: bool) -> bool {
    laid != rows && !pointer_over
}

/// A split as the layout holds it: its id and its children's, in order.
pub type SplitIds = (u64, Vec<u64>);

/// The Inbox's slot as Scryne last saw or set it, to tell a height the
/// owner drags from one Scryne gave it (R5.2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    pub split: Option<SplitIds>,
    pub height: Option<Pixels>,
}

impl Slot {
    /// Scryne gives the slot `height`.
    pub fn set(&mut self, height: Pixels) {
        self.height = Some(height);
    }

    /// The layout changed: the Inbox's slot is now `height` in `split`.
    /// Returns the height the owner dragged, if this is a drag: the same
    /// split with the same panels, the Inbox shown, and a height that is
    /// not the one Scryne gave it. A new split, a moved panel or a loaded
    /// layout is not a drag.
    pub fn read(&mut self, split: Option<SplitIds>, height: Option<Pixels>, shown: bool) -> Option<Pixels> {
        let same = split.is_some() && self.split == split;
        let moved = match (self.height, height) {
            (Some(was), Some(now)) => (now - was).abs() > px(1.),
            (None, Some(_)) => true,
            (_, None) => false,
        };
        self.split = split;
        self.height = height;
        (same && shown && moved).then_some(height).flatten()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{HEADER_HEIGHT, LIST_PADDING, SLOT_MIN, Slot, applies, height, split_sizes};
    use crate::panels::inbox::ROW_HEIGHT;

    const TAB_BAR: gpui_kit::Pixels = px(30.);

    fn chrome() -> gpui_kit::Pixels {
        TAB_BAR + HEADER_HEIGHT + LIST_PADDING * 2.
    }

    #[test]
    fn the_height_follows_the_row_count() {
        let group = px(1000.);
        assert_eq!(height(3, TAB_BAR, group, None), chrome() + ROW_HEIGHT * 3.);
        assert_eq!(height(4, TAB_BAR, group, None), chrome() + ROW_HEIGHT * 4.);
        assert_eq!(height(0, TAB_BAR, group, None), height(1, TAB_BAR, group, None), "never under one row");
        // The dock draws no slot under its minimum.
        assert_eq!(height(1, TAB_BAR, group, None), SLOT_MIN);
        assert_eq!(height(1, px(60.), group, None), px(60.) + HEADER_HEIGHT + LIST_PADDING * 2. + ROW_HEIGHT);
    }

    #[test]
    fn the_height_stops_at_half_the_group() {
        let group = px(600.);
        assert_eq!(height(10, TAB_BAR, group, None), px(300.));
        assert_eq!(height(50, TAB_BAR, group, None), px(300.));
        assert_eq!(height(2, TAB_BAR, group, None), chrome() + ROW_HEIGHT * 2., "under the cap");
        // A group too short for half to hold one row still shows one.
        assert_eq!(height(5, px(60.), px(200.), None), px(60.) + HEADER_HEIGHT + LIST_PADDING * 2. + ROW_HEIGHT);
        assert_eq!(height(5, TAB_BAR, px(160.), None), SLOT_MIN);
        assert_eq!(height(5, TAB_BAR, px(80.), None), px(80.), "never more than the group");
    }

    #[test]
    fn a_dragged_height_is_the_maximum() {
        let group = px(600.);
        assert_eq!(height(50, TAB_BAR, group, Some(px(450.))), px(450.), "above half");
        assert_eq!(height(50, TAB_BAR, group, Some(px(150.))), px(150.), "below half");
        assert_eq!(height(2, TAB_BAR, group, Some(px(450.))), chrome() + ROW_HEIGHT * 2., "fewer rows shrink it");
        assert_eq!(height(50, TAB_BAR, group, Some(px(900.))), group);
    }

    #[test]
    fn the_other_slots_share_the_rest() {
        assert_eq!(split_sizes(&[None, None], 0, px(100.), px(600.)), vec![px(100.), px(500.)]);
        assert_eq!(split_sizes(&[Some(px(300.)), Some(px(300.))], 0, px(100.), px(600.)), vec![px(100.), px(500.)]);
        assert_eq!(
            split_sizes(&[Some(px(100.)), Some(px(200.)), Some(px(100.))], 1, px(100.), px(400.)),
            vec![px(150.), px(100.), px(150.)]
        );
        assert_eq!(
            split_sizes(&[Some(px(100.)), None, Some(px(300.))], 2, px(200.), px(600.)),
            vec![px(200.), px(200.), px(200.)]
        );
    }

    #[test]
    fn a_change_waits_for_the_pointer() {
        assert!(applies(0, 2, false), "appears");
        assert!(applies(2, 0, false), "hides");
        assert!(applies(2, 3, false), "grows");
        assert!(!applies(2, 3, true), "not while the pointer is over");
        assert!(!applies(0, 1, true), "nor appears");
        assert!(!applies(3, 3, false), "only when the count changes");
    }

    #[test]
    fn only_the_owners_drag_is_kept() {
        let split = Some((7, vec![1, 2]));
        let mut slot = Slot::default();
        assert_eq!(slot.read(split.clone(), Some(px(200.)), true), None, "first sight");
        slot.set(px(120.));
        assert_eq!(slot.read(split.clone(), Some(px(120.)), true), None, "Scryne's own size");
        assert_eq!(slot.read(split.clone(), Some(px(120.4)), true), None, "rounding");
        assert_eq!(slot.read(split.clone(), Some(px(260.)), true), Some(px(260.)), "a drag");
        assert_eq!(slot.read(split.clone(), Some(px(300.)), false), None, "hidden");
        assert_eq!(slot.read(Some((7, vec![1, 3])), Some(px(200.)), true), None, "a panel moved");
        assert_eq!(slot.read(Some((9, vec![4, 5])), Some(px(200.)), true), None, "a loaded layout");
        assert_eq!(slot.read(Some((9, vec![4, 5])), Some(px(180.)), true), Some(px(180.)));
        assert_eq!(slot.read(None, None, true), None, "no split");
    }
}
