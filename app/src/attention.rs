//! What needs the owner (spec 006 R4, R5): a view over each session's status
//! and unread mark, which the session keeps. Nothing is stored here; the
//! global entity only tells observers (the workspace, which counts and
//! sorts) that some session changed.

use std::time::Instant;

use gpui_kit::{App, AppContext as _, Entity, Global};

use crate::sessions::{
    TerminalSession,
    status::{Model, Source, Status},
};

/// A session's status and unread mark, as the indicators and Next attention
/// read them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttentionEntry {
    pub status: Status,
    pub source: Source,
    pub unread: bool,
    /// When the status was entered.
    pub since: Instant,
}

impl AttentionEntry {
    pub fn of(model: &Model) -> Self {
        Self { status: model.status(), source: model.source(), unread: model.unread(), since: model.since() }
    }

    /// Whether the session needs the owner: it waits for something, it
    /// failed, or something happened since the owner last looked.
    pub fn is_attention(&self) -> bool {
        self.status.is_needs() || self.status == Status::Error || self.unread
    }

    /// Counted amber in the title bar: it waits for the owner or failed.
    pub fn needs_owner(&self) -> bool {
        self.status.is_needs() || self.status == Status::Error
    }

    /// Counted green in the title bar: it finished and the owner has not
    /// looked (an exit 0 included).
    pub fn finished_unread(&self) -> bool {
        self.unread && matches!(self.status, Status::Done | Status::Exited)
    }

    /// Where Next attention puts it: needs-* first, then `error`, then `done`
    /// (unread first) or an unread exit 0, each oldest first. `None` when
    /// Next attention skips it.
    fn order(&self) -> Option<(u8, bool, Instant)> {
        let (group, read) = match self.status {
            s if s.is_needs() => (0, false),
            Status::Error => (1, false),
            Status::Done => (2, !self.unread),
            Status::Exited if self.unread => (2, false),
            _ => return None,
        };
        Some((group, read, self.since))
    }
}

/// The two counts in the title bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Sessions waiting for the owner, or failed (amber).
    pub needs: usize,
    /// Sessions that finished and are unread, an exit 0 included (green).
    pub finished: usize,
}

impl Counts {
    pub fn of(entries: impl IntoIterator<Item = AttentionEntry>) -> Self {
        entries.into_iter().fold(Self::default(), |counts, entry| Self {
            needs: counts.needs + usize::from(entry.needs_owner()),
            finished: counts.finished + usize::from(entry.finished_unread()),
        })
    }
}

/// The entry for a session that needs the owner, if it does.
pub fn entry(session: &TerminalSession) -> Option<AttentionEntry> {
    Some(AttentionEntry::of(session.status())).filter(AttentionEntry::is_attention)
}

/// Next attention (R4.3): of the `sessions` that are worth showing, the one
/// after `focused` in the order, wrapping; the first when nothing in the
/// order has the focus.
pub fn next<K: Clone + PartialEq>(sessions: &[(K, AttentionEntry)], focused: Option<&K>) -> Option<K> {
    let mut ordered: Vec<_> = sessions.iter().filter_map(|(key, entry)| Some((entry.order()?, key))).collect();
    ordered.sort_by_key(|(order, _)| *order);
    let at = focused.and_then(|focused| ordered.iter().position(|(_, key)| *key == focused));
    let ix = at.map_or(0, |at| (at + 1) % ordered.len());
    ordered.get(ix).map(|(_, key)| (*key).clone())
}

struct GlobalAttention(Entity<Attention>);
impl Global for GlobalAttention {}

/// Tells observers that a session's status or unread mark changed.
pub struct Attention;

pub fn init(cx: &mut App) {
    let attention = cx.new(|_| Attention);
    cx.set_global(GlobalAttention(attention));
}

impl Attention {
    pub fn global(cx: &App) -> Entity<Attention> {
        cx.global::<GlobalAttention>().0.clone()
    }

    /// Some session's status or unread mark changed.
    pub fn changed(cx: &mut App) {
        Self::global(cx).update(cx, |_, cx| cx.notify());
    }
}

#[cfg(test)]
mod tests {
    use super::{AttentionEntry, Counts, Instant, Source, Status, next};
    use std::time::Duration;

    fn entry(status: Status, unread: bool, at: Instant, secs: u64) -> AttentionEntry {
        AttentionEntry { status, source: Source::Report, unread, since: at + Duration::from_secs(secs) }
    }

    #[test]
    fn what_counts_as_attention() {
        let at = Instant::now();
        for (status, unread, want) in [
            (Status::NeedsAuth, false, true),
            (Status::Error, false, true),
            (Status::Done, true, true),
            (Status::Done, false, false),
            (Status::Working, true, true),
            (Status::Idle, false, false),
            (Status::Unknown, true, true),
            (Status::Exited, false, false),
        ] {
            assert_eq!(entry(status, unread, at, 0).is_attention(), want, "{status:?} unread={unread}");
        }
        assert!(entry(Status::NeedsInput, false, at, 0).needs_owner());
        assert!(entry(Status::Error, true, at, 0).needs_owner());
        assert!(!entry(Status::Done, true, at, 0).needs_owner());
        assert!(entry(Status::Done, true, at, 0).finished_unread());
        assert!(entry(Status::Exited, true, at, 0).finished_unread());
        assert!(!entry(Status::Done, false, at, 0).finished_unread());
        assert!(!entry(Status::Error, true, at, 0).finished_unread());
    }

    #[test]
    fn the_counts_are_amber_for_needs_and_error_and_green_for_unread_done_and_exit() {
        let at = Instant::now();
        let counts = Counts::of([
            entry(Status::NeedsInput, false, at, 0),
            entry(Status::NeedsAuth, true, at, 0),
            entry(Status::Error, true, at, 0),
            entry(Status::Error, false, at, 0),
            entry(Status::Done, true, at, 0),
            entry(Status::Exited, true, at, 0),
            entry(Status::Done, false, at, 0),
            entry(Status::Exited, false, at, 0),
            entry(Status::Working, true, at, 0),
            entry(Status::Idle, false, at, 0),
        ]);
        assert_eq!(counts, Counts { needs: 4, finished: 2 });
        assert_eq!(Counts::of([]), Counts::default());
    }

    #[test]
    fn next_attention_goes_by_group_then_unread_then_age() {
        let at = Instant::now();
        let rows: [(&str, Status, bool, u64); 11] = [
            ("done-read-old", Status::Done, false, 1),
            ("done-unread-new", Status::Done, true, 9),
            ("done-unread-old", Status::Done, true, 2),
            ("exit-unread", Status::Exited, true, 5),
            ("exit-read", Status::Exited, false, 0),
            ("error-new", Status::Error, true, 8),
            ("error-old", Status::Error, false, 3),
            ("needs-new", Status::NeedsInput, false, 7),
            ("needs-old", Status::NeedsPermission, false, 4),
            ("working", Status::Working, true, 0),
            ("idle", Status::Idle, false, 0),
        ];
        let all: Vec<(&str, AttentionEntry)> =
            rows.iter().map(|(name, status, unread, secs)| (*name, entry(*status, *unread, at, *secs))).collect();
        let mut walk: Vec<&str> = Vec::new();
        let mut at_focus: Option<&str> = None;
        for _ in 0..9 {
            at_focus = next(&all, at_focus.as_ref());
            walk.push(at_focus.unwrap());
        }
        let want = [
            "needs-old",
            "needs-new",
            "error-old",
            "error-new",
            "done-unread-old",
            "exit-unread",
            "done-unread-new",
            "done-read-old",
            "needs-old",
        ];
        assert_eq!(walk, want, "wraps after the last");
    }

    #[test]
    fn next_attention_starts_at_the_first_when_the_focus_is_not_in_the_order() {
        let at = Instant::now();
        let all = [("a", entry(Status::Done, true, at, 2)), ("b", entry(Status::NeedsInput, false, at, 1)), ("c", entry(Status::Idle, false, at, 0))];
        assert_eq!(next(&all, None), Some("b"));
        assert_eq!(next(&all, Some(&"c")), Some("b"), "a session in no order");
        assert_eq!(next(&all, Some(&"zzz")), Some("b"));
        assert_eq!(next(&all, Some(&"b")), Some("a"));
        assert_eq!(next(&all, Some(&"a")), Some("b"));
    }

    #[test]
    fn next_attention_of_nothing_is_nothing_and_of_one_is_itself() {
        let at = Instant::now();
        assert_eq!(next::<&str>(&[], None), None);
        assert_eq!(next(&[("a", entry(Status::Idle, false, at, 0))], None), None);
        let one = [("a", entry(Status::Error, false, at, 0))];
        assert_eq!(next(&one, None), Some("a"));
        assert_eq!(next(&one, Some(&"a")), Some("a"));
    }
}
