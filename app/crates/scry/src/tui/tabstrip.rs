//! Tab strips that overflow: which of a group's tabs fit its strip, from
//! which one it is scrolled to, and the `‹` `›` caps at its ends.
//!
//! A strip has a one-cell margin at its left and one cell between tabs.
//! When every tab fits, all are shown from the margin. When they do not,
//! `‹` takes the margin, `›` the last cell, and the strip shows whole tabs
//! from the first one it is scrolled to. The caps scroll it a tab at a
//! time; whenever a group's selected tab changes, the strip scrolls just
//! enough to show it, so the active tab is in view once chosen.

use std::collections::BTreeMap;

/// How a strip's tabs fit its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fitted {
    /// The first tab shown.
    pub first: usize,
    /// How many tabs are shown from `first`.
    pub shown: usize,
    /// Whether the tabs overflow, so the caps are drawn.
    pub overflow: bool,
}

/// The cells tabs of `widths` take, one cell between each.
fn span(widths: &[u16]) -> u32 {
    let gaps = u32::try_from(widths.len().saturating_sub(1)).unwrap_or(u32::MAX);
    widths.iter().map(|width| u32::from(*width)).sum::<u32>() + gaps
}

/// How many tabs from `first` fit `room` cells whole; at least one, cut,
/// when even that one does not.
fn fitting(widths: &[u16], first: usize, room: u16) -> usize {
    let rest = widths.get(first..).unwrap_or_default();
    let whole = (1..=rest.len()).take_while(|count| span(&rest[..*count]) <= u32::from(room)).last().unwrap_or(0);
    whole.max(rest.len().min(1))
}

/// Each group's strip: where it is scrolled to, and the selected tab it
/// last showed, so a new selection is scrolled into view once.
#[derive(Default)]
pub struct Strips {
    first: BTreeMap<String, usize>,
    revealed: BTreeMap<String, u64>,
}

impl Strips {
    /// Fits a group's tabs, `widths` in order, into `width` cells:
    /// scrolled where the caps left it, or to the selected tab (`selected`,
    /// its index and ID) when that changed since the last fit.
    pub fn fit(&mut self, group: &str, widths: &[u16], selected: Option<(usize, u64)>, width: u16) -> Fitted {
        if span(widths) < u32::from(width) {
            self.first.remove(group);
            self.revealed.remove(group);
            return Fitted { first: 0, shown: widths.len(), overflow: false };
        }
        let room = width.saturating_sub(2);
        // The furthest it scrolls: the last tabs fill the strip.
        let last = (0..widths.len()).find(|first| span(&widths[*first..]) <= u32::from(room)).unwrap_or(widths.len());
        let mut first = self.first.get(group).copied().unwrap_or(0).min(last.min(widths.len().saturating_sub(1)));
        if let Some((index, id)) = selected
            && self.revealed.get(group) != Some(&id)
        {
            if index < first {
                first = index;
            }
            while first < index && span(&widths[first..=index]) > u32::from(room) {
                first += 1;
            }
            self.revealed.insert(group.to_string(), id);
        }
        self.first.insert(group.to_string(), first);
        Fitted { first, shown: fitting(widths, first, room), overflow: true }
    }

    /// The next fit scrolls a group's strip to its selected tab even if
    /// that tab was shown before: a tab chosen again, as Go to tab does.
    pub fn reveal(&mut self, group: &str) {
        self.revealed.remove(group);
    }

    /// Scrolls a group's strip one tab toward its end or its start; the
    /// next fit keeps it in range.
    pub fn scroll(&mut self, group: &str, forward: bool) {
        let first = self.first.entry(group.to_string()).or_default();
        *first = if forward { first.saturating_add(1) } else { first.saturating_sub(1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_that_fit_show_from_the_margin_without_caps() {
        let mut strips = Strips::default();
        // A margin, 5 + 1 + 5 + 1 + 5: 18 cells fit 19.
        let fitted = strips.fit("g", &[5, 5, 5], Some((2, 30)), 19);
        assert_eq!(fitted, Fitted { first: 0, shown: 3, overflow: false });
        assert!(strips.fit("g", &[5, 5, 5], Some((2, 30)), 17).overflow, "17 does not");
    }

    #[test]
    fn an_overflowing_strip_scrolls_to_a_new_selection_and_the_caps_scroll_it() {
        let mut strips = Strips::default();
        let widths = [6, 6, 6, 6, 6];
        // 16 cells: caps at both ends leave 14, two tabs and their gap.
        let fitted = strips.fit("g", &widths, Some((0, 10)), 16);
        assert_eq!(fitted, Fitted { first: 0, shown: 2, overflow: true });
        // Selecting the fourth scrolls just enough to show it.
        assert_eq!(strips.fit("g", &widths, Some((3, 13)), 16).first, 2);
        // The caps scroll; the selection is not forced back into view.
        strips.scroll("g", false);
        strips.scroll("g", false);
        assert_eq!(strips.fit("g", &widths, Some((3, 13)), 16).first, 0);
        // Selecting one before the first scrolls back to it.
        strips.scroll("g", true);
        assert_eq!(strips.fit("g", &widths, Some((3, 13)), 16).first, 1);
        assert_eq!(strips.fit("g", &widths, Some((0, 10)), 16).first, 0);
        // Never past the point where the last tabs fill the strip.
        for _ in 0..9 {
            strips.scroll("g", true);
        }
        assert_eq!(strips.fit("g", &widths, Some((0, 10)), 16), Fitted { first: 3, shown: 2, overflow: true });
        // Once everything fits again, the strip starts over.
        assert_eq!(strips.fit("g", &widths, Some((0, 10)), 40).first, 0);
        assert_eq!(strips.fit("g", &widths, Some((4, 14)), 16).first, 3);
        // The caps scrolled the selected tab out; chosen again, it is shown.
        strips.scroll("g", false);
        strips.scroll("g", false);
        assert_eq!(strips.fit("g", &widths, Some((4, 14)), 16).first, 1);
        strips.reveal("g");
        assert_eq!(strips.fit("g", &widths, Some((4, 14)), 16).first, 3);
    }

    #[test]
    fn a_tab_wider_than_the_strip_is_shown_cut() {
        let mut strips = Strips::default();
        assert_eq!(strips.fit("g", &[30, 4], Some((0, 1)), 12), Fitted { first: 0, shown: 1, overflow: true });
        assert_eq!(strips.fit("g", &[], None, 12), Fitted { first: 0, shown: 0, overflow: false });
    }
}
