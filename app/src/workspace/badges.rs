//! The badge on a session's icon (spec 006 R5.1): one helper for tabs, the
//! tab menu and the Projects panel's session rows.

use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, TestSupportExt, div, px,
};

use crate::sessions::status::Status;

const LOCK: &[u8] = include_bytes!("../../assets/icons/badges/lock.svg");
const KEY: &[u8] = include_bytes!("../../assets/icons/badges/key.svg");
const CHECK: &[u8] = include_bytes!("../../assets/icons/badges/check.svg");
const CROSS: &[u8] = include_bytes!("../../assets/icons/badges/x.svg");
const QUESTION: &[u8] = include_bytes!("../../assets/icons/badges/question.svg");

/// What a badge shows, from the first row of R5.1 that fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// Amber circle with a lock.
    NeedsPermission,
    /// Amber circle with `?`.
    NeedsInput,
    /// Amber circle with a key.
    NeedsAuth,
    /// Red circle with ✕.
    ErrorUnread,
    /// Red outline with ✕.
    ErrorRead,
    /// Green circle with a check: done or exit 0, not yet looked at.
    DoneUnread,
    /// Blue dot: something else happened (a bell, a pattern).
    Unread,
    /// Green outline with a check.
    DoneRead,
    /// Small grey ring.
    Working,
    /// Grey square.
    Exited,
}

impl Badge {
    /// What a screen reader says of the badge.
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsPermission => "Needs permission",
            Self::NeedsInput => "Needs input",
            Self::NeedsAuth => "Needs authentication",
            Self::ErrorUnread => "Failed, unread",
            Self::ErrorRead => "Failed",
            Self::DoneUnread => "Finished, unread",
            Self::Unread => "Unread",
            Self::DoneRead => "Finished",
            Self::Working => "Working",
            Self::Exited => "Exited",
        }
    }

    /// The badge's name, in the ids of the elements that draw it.
    pub fn name(self) -> &'static str {
        match self {
            Self::NeedsPermission => "needs-permission",
            Self::NeedsInput => "needs-input",
            Self::NeedsAuth => "needs-auth",
            Self::ErrorUnread => "error-unread",
            Self::ErrorRead => "error-read",
            Self::DoneUnread => "done-unread",
            Self::Unread => "unread",
            Self::DoneRead => "done-read",
            Self::Working => "working",
            Self::Exited => "exited",
        }
    }
}

/// The badge for a session with this status and unread mark, if it has one.
pub fn badge(status: Status, unread: bool) -> Option<Badge> {
    match (status, unread) {
        (Status::NeedsPermission, _) => Some(Badge::NeedsPermission),
        (Status::NeedsInput, _) => Some(Badge::NeedsInput),
        (Status::NeedsAuth, _) => Some(Badge::NeedsAuth),
        (Status::Error, true) => Some(Badge::ErrorUnread),
        (Status::Error, false) => Some(Badge::ErrorRead),
        (Status::Done | Status::Exited, true) => Some(Badge::DoneUnread),
        (_, true) => Some(Badge::Unread),
        (Status::Done, false) => Some(Badge::DoneRead),
        (Status::Working, false) => Some(Badge::Working),
        (Status::Exited, false) => Some(Badge::Exited),
        (Status::Unknown | Status::Idle, false) => None,
    }
}

/// How a session's title is set: semibold while unread, dimmed once an
/// exit has been read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleStyle {
    pub semibold: bool,
    pub dimmed: bool,
}

pub fn title_style(status: Status, unread: bool) -> TitleStyle {
    TitleStyle { semibold: unread, dimmed: status == Status::Exited && !unread }
}

/// The badge's side, and the part of it that overhangs the icon's corner.
const SIZE: f32 = 9.;
const OVERHANG: f32 = 3.;

/// A session's icon with its badge at the lower right. `place` and `key`
/// make the badge's element id, `badge-<place>:<key>:<name>`, which the
/// trial reads.
pub fn icon_with_badge(
    place: &str,
    key: &str,
    icon: &[u8],
    tint: Option<Hsla>,
    badge: Option<Badge>,
    cx: &App,
) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .child(Icon::default().data(icon).xsmall().when_some(tint, |icon, tint| icon.text_color(tint)))
        .when_some(badge, |this, badge| this.child(badge_element(place, key, badge, cx)))
}

/// A badge on its own, as a collapsed Inbox header shows it: room for the
/// badge, whose id is made as [`icon_with_badge`]'s.
pub fn badge_alone(place: &str, key: &str, badge: Badge, cx: &App) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .size(px(SIZE - OVERHANG))
        .mr(px(OVERHANG))
        .mb(px(OVERHANG))
        .child(badge_element(place, key, badge, cx))
}

fn badge_element(place: &str, key: &str, badge: Badge, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let (amber, red, green, blue, grey) =
        (theme.warning, theme.danger, theme.green, theme.blue, theme.muted_foreground);
    let id = SharedString::from(format!("badge-{place}:{key}:{}", badge.name()));
    let shape = |side: f32| {
        div()
            .id(id.clone())
            .role(Role::Image)
            .aria_label(badge.label())
            .absolute()
            .right(px(-OVERHANG))
            .bottom(px(-OVERHANG))
            .flex()
            .items_center()
            .justify_center()
            .size(px(side))
    };
    let glyph = |data: &'static [u8], color: Hsla| Icon::default().data(data).with_size(px(6.)).text_color(color);
    let element = match badge {
        Badge::NeedsPermission => shape(SIZE).rounded_full().bg(amber).child(glyph(LOCK, theme.background)),
        Badge::NeedsInput => shape(SIZE).rounded_full().bg(amber).child(glyph(QUESTION, theme.background)),
        Badge::NeedsAuth => shape(SIZE).rounded_full().bg(amber).child(glyph(KEY, theme.background)),
        Badge::ErrorUnread => shape(SIZE).rounded_full().bg(red).child(glyph(CROSS, theme.background)),
        Badge::DoneUnread => shape(SIZE).rounded_full().bg(green).child(glyph(CHECK, theme.background)),
        Badge::ErrorRead => outlined(shape(SIZE), red, theme.background).child(glyph(CROSS, red)),
        Badge::DoneRead => outlined(shape(SIZE), green, theme.background).child(glyph(CHECK, green)),
        Badge::Unread => shape(6.).rounded_full().bg(blue),
        Badge::Working => shape(6.).rounded_full().border_1().border_color(grey),
        Badge::Exited => shape(5.).bg(grey),
    };
    element.test_support().into_any_element()
}

/// `shape`, as a circle with only an outline.
fn outlined(shape: Stateful<Div>, color: Hsla, background: Hsla) -> Stateful<Div> {
    shape.rounded_full().border_1().border_color(color).bg(background)
}

#[cfg(test)]
mod tests {
    use super::{Badge, Status, TitleStyle, badge, title_style};

    const ALL: [Status; 9] = [
        Status::Unknown,
        Status::Working,
        Status::NeedsPermission,
        Status::NeedsInput,
        Status::NeedsAuth,
        Status::Done,
        Status::Error,
        Status::Idle,
        Status::Exited,
    ];

    #[test]
    fn each_row_of_the_table_is_chosen() {
        for (status, unread, want) in [
            (Status::NeedsPermission, false, Some(Badge::NeedsPermission)),
            (Status::NeedsInput, false, Some(Badge::NeedsInput)),
            (Status::NeedsAuth, false, Some(Badge::NeedsAuth)),
            (Status::Error, true, Some(Badge::ErrorUnread)),
            (Status::Error, false, Some(Badge::ErrorRead)),
            (Status::Done, true, Some(Badge::DoneUnread)),
            (Status::Exited, true, Some(Badge::DoneUnread)),
            (Status::Working, true, Some(Badge::Unread)),
            (Status::Unknown, true, Some(Badge::Unread)),
            (Status::Idle, true, Some(Badge::Unread)),
            (Status::Done, false, Some(Badge::DoneRead)),
            (Status::Working, false, Some(Badge::Working)),
            (Status::Exited, false, Some(Badge::Exited)),
            (Status::Idle, false, None),
            (Status::Unknown, false, None),
        ] {
            assert_eq!(badge(status, unread), want, "{status:?} unread={unread}");
        }
    }

    #[test]
    fn the_first_matching_row_wins() {
        // Needs-* shows whatever the unread mark says.
        for status in [Status::NeedsPermission, Status::NeedsInput, Status::NeedsAuth] {
            assert_eq!(badge(status, true), badge(status, false), "{status:?}");
        }
        // An unread error is the red circle, not the blue dot; an unread done
        // the green check, not the dot.
        assert_ne!(badge(Status::Error, true), Some(Badge::Unread));
        assert_ne!(badge(Status::Done, true), Some(Badge::Unread));
        // Unread outranks working, done-read and the read exit.
        assert_eq!(badge(Status::Working, true), Some(Badge::Unread));
    }

    #[test]
    fn every_status_has_a_row_for_both_unread_marks_and_the_names_differ() {
        let mut names = std::collections::BTreeSet::new();
        for status in ALL {
            for unread in [false, true] {
                if let Some(badge) = badge(status, unread) {
                    names.insert(badge.name());
                }
            }
        }
        assert_eq!(names.len(), 10, "ten badges: {names:?}");
    }

    #[test]
    fn an_unread_title_is_semibold_and_a_read_exit_is_dimmed() {
        for status in ALL {
            assert_eq!(title_style(status, true), TitleStyle { semibold: true, dimmed: false }, "{status:?}");
            let read = title_style(status, false);
            assert_eq!((read.semibold, read.dimmed), (false, status == Status::Exited), "{status:?}");
        }
    }
}
