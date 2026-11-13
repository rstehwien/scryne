//! A project header's indicator (spec 010 R6): the most important of its
//! sessions' badges and its folders' Git dots, and the counts its tooltip
//! words.

use std::{cmp::Reverse, collections::BTreeSet, path::PathBuf};

use super::git::{Dot, Status as File};
use crate::panels::inbox::model::{Group, group};
use crate::sessions::status::Status;
use crate::workspace::badges::{Badge, badge};

/// What a project header shows at its right edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indicator {
    Badge(Badge),
    Dot(Dot),
}

impl Indicator {
    /// Its rank in R6.2, 1 the strongest; `None` for a read exit, which
    /// shows nothing (R6.3).
    fn rank(self) -> Option<u8> {
        Some(match self {
            Self::Badge(Badge::NeedsPermission | Badge::NeedsInput | Badge::NeedsAuth) => 1,
            Self::Badge(Badge::ErrorUnread) => 2,
            Self::Dot(Dot::File(File::Conflict) | Dot::Operation) => 3,
            Self::Badge(Badge::DoneUnread) => 4,
            Self::Badge(Badge::Unread) => 5,
            Self::Badge(Badge::ErrorRead) => 6,
            Self::Dot(_) => 7,
            Self::Badge(Badge::DoneRead) => 8,
            Self::Badge(Badge::Working) => 9,
            Self::Badge(Badge::Exited) => return None,
        })
    }
}

/// The most important of `indicators` (R6.2): Git dots of one rank by spec
/// 004's order, else the first. `None` when none shows.
pub fn strongest(indicators: impl IntoIterator<Item = Indicator>) -> Option<Indicator> {
    let dot = |indicator| match indicator {
        Indicator::Dot(dot) => Some(dot),
        Indicator::Badge(_) => None,
    };
    indicators
        .into_iter()
        .filter_map(|indicator| Some((indicator.rank()?, Reverse(dot(indicator)), indicator)))
        .min_by_key(|(rank, dot, _)| (*rank, *dot))
        .map(|(_, _, indicator)| indicator)
}

/// A project's indicator and its tooltip's counts: from its sessions'
/// statuses and unread marks, and the dots of its items' changed
/// repositories ([`super::git::GitState::item_dots`]), a repository two
/// items share counted once.
pub fn of_project(
    sessions: impl IntoIterator<Item = (Status, bool)>,
    repos: &[(PathBuf, Vec<Dot>)],
) -> (Option<Indicator>, Counts) {
    let sessions: Vec<(Status, bool)> = sessions.into_iter().collect();
    let badges = sessions.iter().filter_map(|&(status, unread)| badge(status, unread)).map(Indicator::Badge);
    let dots = repos.iter().flat_map(|(_, dots)| dots.iter().copied().map(Indicator::Dot));
    let changed: BTreeSet<&PathBuf> = repos.iter().map(|(repo, _)| repo).collect();
    (strongest(badges.chain(dots)), Counts::of(sessions, changed.len()))
}

/// The indicator's tooltip: the counts in words, else (an unread shell
/// with nothing counted) what the badge says.
pub fn tooltip(indicator: Indicator, counts: &Counts) -> String {
    let words = counts.words();
    match indicator {
        Indicator::Badge(badge) if words.is_empty() => badge.label().to_string(),
        _ => words,
    }
}

/// What the indicator's tooltip counts (R6.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Sessions in the Inbox's Needs you group.
    pub need_you: usize,
    /// Sessions in the Inbox's Done group.
    pub done: usize,
    pub working: usize,
    /// Repositories with a Git dot.
    pub repositories: usize,
}

impl Counts {
    /// The counts of sessions with these statuses and unread marks, and of
    /// `repositories` changed.
    pub fn of(sessions: impl IntoIterator<Item = (Status, bool)>, repositories: usize) -> Self {
        sessions.into_iter().fold(Self { repositories, ..Self::default() }, |counts, (status, unread)| {
            match group(status, unread) {
                Some(Group::NeedsYou) => Self { need_you: counts.need_you + 1, ..counts },
                Some(Group::Done) => Self { done: counts.done + 1, ..counts },
                None if status == Status::Working => Self { working: counts.working + 1, ..counts },
                None => counts,
            }
        })
    }

    /// "2 need you, 1 done, 3 working, 2 repositories changed", zeros left out.
    pub fn words(&self) -> String {
        let plural = |count: usize, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
        [
            (self.need_you, plural(self.need_you, "needs you", "need you")),
            (self.done, format!("{} done", self.done)),
            (self.working, format!("{} working", self.working)),
            (self.repositories, plural(self.repositories, "repository changed", "repositories changed")),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, words)| words)
        .collect::<Vec<_>>()
        .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// One or more indicators of each rank of R6.2, strongest first.
    fn ranks() -> Vec<Vec<Indicator>> {
        use Indicator::{Badge as B, Dot as D};
        vec![
            vec![B(Badge::NeedsPermission), B(Badge::NeedsInput), B(Badge::NeedsAuth)],
            vec![B(Badge::ErrorUnread)],
            vec![D(Dot::File(File::Conflict)), D(Dot::Operation)],
            vec![B(Badge::DoneUnread)],
            vec![B(Badge::Unread)],
            vec![B(Badge::ErrorRead)],
            [
                Dot::Ahead,
                Dot::File(File::Untracked),
                Dot::File(File::Added),
                Dot::File(File::Renamed),
                Dot::File(File::Modified),
                Dot::File(File::Deleted),
            ]
            .map(D)
            .to_vec(),
            vec![B(Badge::DoneRead)],
            vec![B(Badge::Working)],
        ]
    }

    #[test]
    fn each_rank_beats_the_next_in_either_order() {
        let ranks = ranks();
        for pair in ranks.windows(2) {
            for &stronger in &pair[0] {
                for &weaker in &pair[1] {
                    assert_eq!(strongest([stronger, weaker]), Some(stronger), "{stronger:?} over {weaker:?}");
                    assert_eq!(strongest([weaker, stronger]), Some(stronger), "{stronger:?} over {weaker:?}");
                }
            }
        }
    }

    #[test]
    fn the_strongest_of_many_wins() {
        let all: Vec<Indicator> = ranks().into_iter().rev().flatten().collect();
        assert!(matches!(
            strongest(all),
            Some(Indicator::Badge(Badge::NeedsPermission | Badge::NeedsInput | Badge::NeedsAuth))
        ));
    }

    #[test]
    fn git_dots_of_one_rank_follow_spec_004s_order() {
        let modified = Indicator::Dot(Dot::File(File::Modified));
        let deleted = Indicator::Dot(Dot::File(File::Deleted));
        let ahead = Indicator::Dot(Dot::Ahead);
        assert_eq!(strongest([ahead, deleted, modified]), Some(deleted));
        let conflict = Indicator::Dot(Dot::File(File::Conflict));
        let operation = Indicator::Dot(Dot::Operation);
        assert_eq!(strongest([conflict, operation]), Some(operation));
    }

    #[test]
    fn a_blocked_agent_beats_a_changed_folder() {
        let blocked = Indicator::Badge(Badge::NeedsInput);
        assert_eq!(
            strongest([Indicator::Dot(Dot::File(File::Conflict)), Indicator::Dot(Dot::Operation), blocked]),
            Some(blocked)
        );
    }

    #[test]
    fn a_read_exit_and_nothing_show_no_indicator() {
        assert_eq!(strongest([]), None);
        assert_eq!(strongest([Indicator::Badge(Badge::Exited)]), None);
        let working = Indicator::Badge(Badge::Working);
        assert_eq!(strongest([Indicator::Badge(Badge::Exited), working]), Some(working));
    }

    #[test]
    fn counts_follow_the_inbox_groups_and_working() {
        let counts = Counts::of(
            [
                (Status::NeedsPermission, false),
                (Status::Error, false),
                (Status::Done, false),
                (Status::Done, true),
                (Status::Exited, true),
                (Status::Exited, false),
                (Status::Working, false),
                (Status::Working, true),
                (Status::Idle, true),
            ],
            3,
        );
        assert_eq!(counts, Counts { need_you: 2, done: 3, working: 2, repositories: 3 });
    }

    #[test]
    fn a_project_weighs_its_sessions_and_its_repositories_each_once() {
        let repo = |path: &str, dots: &[Dot]| (PathBuf::from(path), dots.to_vec());
        let conflict = Dot::File(File::Conflict);
        let repos = [
            repo("/p/a", &[Dot::File(File::Modified)]),
            repo("/p/b", &[conflict, Dot::Operation]),
            repo("/p/a", &[Dot::Ahead]),
        ];
        let sessions = [(Status::Working, false), (Status::Done, true)];
        let (indicator, counts) = of_project(sessions, &repos);
        assert_eq!(indicator, Some(Indicator::Dot(Dot::Operation)));
        assert_eq!(counts, Counts { need_you: 0, done: 1, working: 1, repositories: 2 });
        // A blocked agent beats the changed folders.
        let blocked = [(Status::NeedsPermission, false), (Status::Done, true)];
        assert_eq!(of_project(blocked, &repos).0, Some(Indicator::Badge(Badge::NeedsPermission)));
        // Only Git: the strongest dot; only a read exit: nothing.
        assert_eq!(
            of_project([], &repos[..1]),
            (Some(Indicator::Dot(Dot::File(File::Modified))), Counts { repositories: 1, ..Counts::default() })
        );
        assert_eq!(of_project([(Status::Exited, false), (Status::Idle, false)], &[]), (None, Counts::default()));
    }

    #[test]
    fn the_tooltip_falls_back_to_the_badge_with_nothing_counted() {
        let unread = Indicator::Badge(Badge::Unread);
        assert_eq!(tooltip(unread, &Counts::default()), "Unread");
        let counts = Counts { working: 1, ..Counts::default() };
        assert_eq!(tooltip(unread, &counts), "1 working");
        let dot = Indicator::Dot(Dot::File(File::Modified));
        assert_eq!(tooltip(dot, &Counts { repositories: 1, ..Counts::default() }), "1 repository changed");
    }

    #[test]
    fn the_tooltip_words_the_counts_and_leaves_out_zeros() {
        let counts = Counts { need_you: 2, done: 1, working: 3, repositories: 2 };
        assert_eq!(counts.words(), "2 need you, 1 done, 3 working, 2 repositories changed");
        let one = Counts { need_you: 1, done: 0, working: 0, repositories: 1 };
        assert_eq!(one.words(), "1 needs you, 1 repository changed");
        assert_eq!(Counts { working: 1, ..Counts::default() }.words(), "1 working");
        assert_eq!(Counts::default().words(), "");
    }
}
