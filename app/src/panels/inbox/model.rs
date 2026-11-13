//! What the Inbox shows (spec 010 R1, R2): which sessions have a row, the
//! order of rows and project headers, and the order kept while the pointer
//! is over the Inbox. A pure model: the panel gives it each session's
//! status and reads the tree back.

use std::{collections::HashSet, time::Instant};

use crate::sessions::status::Status;

/// The two groups of rows (R1.1), the more urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    NeedsYou,
    Done,
}

/// The group of a session with this status and unread mark, if it has a row.
pub fn group(status: Status, unread: bool) -> Option<Group> {
    match status {
        Status::NeedsPermission | Status::NeedsInput | Status::NeedsAuth | Status::Error => Some(Group::NeedsYou),
        Status::Done => Some(Group::Done),
        Status::Exited if unread => Some(Group::Done),
        _ => None,
    }
}

/// A session, as the Inbox reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub session: u64,
    pub project: u64,
    pub status: Status,
    pub unread: bool,
    pub agent: bool,
    /// When the status was entered.
    pub since: Instant,
}

/// A session with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub entry: Entry,
    pub group: Group,
}

impl Row {
    /// Where it sorts in its project (R2.3): agents first, then other
    /// sessions; in each, Needs you before Done.
    fn section(&self) -> (bool, Group) {
        (!self.entry.agent, self.group)
    }

    /// Needs you first, then the longest waiting.
    fn urgency(&self) -> (Group, Instant) {
        (self.group, self.entry.since)
    }
}

/// The amber and green counts (R2.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub needs: usize,
    pub done: usize,
}

impl Counts {
    fn of<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Self {
        rows.into_iter().fold(Self::default(), |counts, row| match row.group {
            Group::NeedsYou => Self { needs: counts.needs + 1, ..counts },
            Group::Done => Self { done: counts.done + 1, ..counts },
        })
    }
}

/// A project with at least one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub project: u64,
    pub rows: Vec<Row>,
}

impl Header {
    pub fn counts(&self) -> Counts {
        Counts::of(&self.rows)
    }

    /// The row that sorts the header (R2.4) and whose badge a collapsed
    /// header shows (R2.6).
    pub fn most_urgent(&self) -> Option<&Row> {
        self.rows.iter().min_by_key(|row| row.urgency())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub headers: Vec<Header>,
}

impl Tree {
    /// The rows of `entries`, in R2.3 and R2.4's order. Ties keep the order
    /// the entries come in.
    pub fn build(entries: impl IntoIterator<Item = Entry>) -> Self {
        let mut headers: Vec<Header> = Vec::new();
        for entry in entries {
            let Some(group) = group(entry.status, entry.unread) else { continue };
            let row = Row { entry, group };
            match headers.iter_mut().find(|header| header.project == entry.project) {
                Some(header) => header.rows.push(row),
                None => headers.push(Header { project: entry.project, rows: vec![row] }),
            }
        }
        for header in &mut headers {
            header.rows.sort_by_key(|row| (row.section(), row.entry.since));
        }
        headers.sort_by_key(|header| header.most_urgent().map(Row::urgency));
        Self { headers }
    }

    /// With rows from one project only, its header is hidden (R2.2).
    pub fn shows_headers(&self) -> bool {
        self.headers.len() > 1
    }

    pub fn counts(&self) -> Counts {
        Counts::of(self.headers.iter().flat_map(|header| &header.rows))
    }

    pub fn row_count(&self) -> usize {
        self.headers.iter().map(|header| header.rows.len()).sum()
    }

    /// How many lines the Inbox draws (R5.2): the rows, and the headers when
    /// they show, less the rows under `collapsed` ones.
    pub fn lines(&self, collapsed: &HashSet<u64>) -> usize {
        let headers = self.shows_headers();
        self.headers
            .iter()
            .map(|header| match headers {
                true if collapsed.contains(&header.project) => 1,
                true => 1 + header.rows.len(),
                false => header.rows.len(),
            })
            .sum()
    }

    /// What shows while the pointer is over the Inbox (R2.5), with `self`
    /// shown and `computed` built from the sessions now. Rows and headers
    /// keep their places with their new contents; a new row goes to the end
    /// of its group in its project, a new header after the others; rows and
    /// headers that left go.
    #[must_use]
    pub fn kept(&self, mut computed: Tree) -> Tree {
        let mut headers = Vec::new();
        for shown in &self.headers {
            let Some(ix) = computed.headers.iter().position(|header| header.project == shown.project) else { continue };
            let header = computed.headers.remove(ix);
            headers.push(Header { project: header.project, rows: kept_rows(&shown.rows, header.rows) });
        }
        headers.append(&mut computed.headers);
        Tree { headers }
    }
}

/// `computed`'s rows, those in `shown` where they were.
fn kept_rows(shown: &[Row], mut computed: Vec<Row>) -> Vec<Row> {
    let mut rows: Vec<Row> = shown
        .iter()
        .filter_map(|old| {
            let ix = computed.iter().position(|row| row.entry.session == old.entry.session)?;
            Some(computed.remove(ix))
        })
        .collect();
    for new in computed {
        let at = rows.iter().rposition(|row| row.section() <= new.section()).map_or(0, |ix| ix + 1);
        rows.insert(at, new);
    }
    rows
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::sessions::{
        osc::{Blocked, Report, ReportState},
        status::{Model, Setup},
    };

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

    fn at(secs: u64) -> Instant {
        thread_local!(static START: Instant = Instant::now());
        START.with(|start| *start + Duration::from_secs(secs))
    }

    /// Session `session` of `project`, in `status` since `secs`.
    fn entry(session: u64, project: u64, status: Status, secs: u64) -> Entry {
        Entry { session, project, status, unread: false, agent: false, since: at(secs) }
    }

    fn agent(entry: Entry) -> Entry {
        Entry { agent: true, ..entry }
    }

    fn sessions(tree: &Tree) -> Vec<Vec<u64>> {
        tree.headers.iter().map(|header| header.rows.iter().map(|row| row.entry.session).collect()).collect()
    }

    fn projects(tree: &Tree) -> Vec<u64> {
        tree.headers.iter().map(|header| header.project).collect()
    }

    #[test]
    fn each_status_and_unread_mark_has_its_group() {
        for status in ALL {
            for unread in [false, true] {
                let want = match status {
                    Status::NeedsPermission | Status::NeedsInput | Status::NeedsAuth | Status::Error => {
                        Some(Group::NeedsYou)
                    }
                    Status::Done => Some(Group::Done),
                    Status::Exited if unread => Some(Group::Done),
                    _ => None,
                };
                assert_eq!(group(status, unread), want, "{status:?} unread={unread}");
            }
        }
    }

    fn rep(state: ReportState) -> Report {
        Report { state, app: None, id: String::new(), msg: None, title: None }
    }

    /// The group of an agent after `steps`.
    fn after(steps: impl FnOnce(&mut Model, Instant)) -> Option<Group> {
        let now = at(0);
        let mut m = Model::new(Setup { agent: true, ..Setup::default() }, now);
        steps(&mut m, now);
        group(m.status(), m.unread())
    }

    const ASK: ReportState = ReportState::Blocked(Blocked::Input);

    #[test]
    fn a_needs_row_leaves_on_another_report_or_a_pattern_giving_way() {
        assert_eq!(after(|m, now| m.report(&rep(ASK), now)), Some(Group::NeedsYou));
        for next in [ReportState::Working, ReportState::Idle] {
            assert_eq!(after(|m, now| [ASK, next].iter().for_each(|s| m.report(&rep(*s), now))), None, "{next:?}");
        }
        let pattern = |m: &mut Model, now: Instant| m.pattern(0, Status::NeedsAuth, now);
        assert_eq!(after(pattern), Some(Group::NeedsYou));
        assert_eq!(
            after(|m, now| {
                pattern(m, now);
                m.typed(true, now);
            }),
            None,
            "Enter"
        );
        assert_eq!(
            after(|m, now| {
                m.report(&rep(ASK), now);
                m.clear(now);
            }),
            None,
            "Clear status"
        );
    }

    #[test]
    fn an_error_row_leaves_on_typing_or_working_but_an_abnormal_exit_stays() {
        let error = |m: &mut Model, now: Instant| m.report(&rep(ReportState::Error), now);
        assert_eq!(after(error), Some(Group::NeedsYou));
        assert_eq!(
            after(|m, now| {
                error(m, now);
                m.typed(false, now);
            }),
            None
        );
        assert_eq!(
            after(|m, now| {
                error(m, now);
                m.report(&rep(ReportState::Working), now);
            }),
            None
        );
        assert_eq!(
            after(|m, now| {
                m.exited(Some(1), None, now);
                m.typed(false, now);
                m.mark_read();
            }),
            Some(Group::NeedsYou),
            "only restart or close end an abnormal exit"
        );
    }

    #[test]
    fn a_done_row_stays_when_read_and_leaves_on_typing_working_blocked_or_dismissal() {
        let done = |m: &mut Model, now: Instant| m.report(&rep(ReportState::Done), now);
        assert_eq!(
            after(|m, now| {
                done(m, now);
                m.mark_read();
            }),
            Some(Group::Done)
        );
        assert_eq!(
            after(|m, now| {
                done(m, now);
                m.typed(false, now);
            }),
            None
        );
        assert_eq!(
            after(|m, now| {
                done(m, now);
                m.report(&rep(ReportState::Working), now);
            }),
            None
        );
        assert_eq!(
            after(|m, now| {
                done(m, now);
                m.report(&rep(ASK), now);
            }),
            Some(Group::NeedsYou),
            "blocked moves it to Needs you"
        );
        assert_eq!(
            after(|m, now| {
                done(m, now);
                m.dismiss(now);
            }),
            None
        );
    }

    #[test]
    fn an_exit_0_row_leaves_when_read_or_dismissed() {
        let exit = |m: &mut Model, now: Instant| m.exited(Some(0), None, now);
        assert_eq!(after(exit), Some(Group::Done));
        assert_eq!(
            after(|m, now| {
                exit(m, now);
                m.mark_read();
            }),
            None
        );
        assert_eq!(
            after(|m, now| {
                exit(m, now);
                m.dismiss(now);
            }),
            None
        );
    }

    #[test]
    fn only_sessions_in_a_group_have_rows_and_rows_are_never_merged() {
        let tree = Tree::build([
            entry(1, 10, Status::NeedsInput, 0),
            entry(2, 10, Status::NeedsInput, 0),
            entry(3, 10, Status::Working, 0),
            entry(4, 10, Status::Idle, 0),
            Entry { unread: true, ..entry(5, 20, Status::Working, 0) },
            entry(6, 20, Status::Exited, 0),
        ]);
        assert_eq!(sessions(&tree), vec![vec![1, 2]], "a project with no rows has no header");
        let found = Tree::build([]).headers;
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn agents_come_first_then_needs_you_before_done_each_oldest_first() {
        let tree = Tree::build([
            entry(1, 10, Status::Done, 1),
            entry(2, 10, Status::Error, 9),
            agent(entry(3, 10, Status::Done, 2)),
            agent(entry(4, 10, Status::NeedsPermission, 8)),
            agent(entry(5, 10, Status::NeedsInput, 3)),
            entry(6, 10, Status::NeedsAuth, 4),
            Entry { unread: true, ..entry(7, 10, Status::Exited, 0) },
        ]);
        assert_eq!(sessions(&tree), vec![vec![5, 4, 3, 6, 2, 7, 1]]);
    }

    #[test]
    fn rows_that_tie_keep_the_order_given() {
        let tree =
            Tree::build([entry(2, 10, Status::Done, 5), entry(1, 10, Status::Done, 5), entry(3, 10, Status::Done, 4)]);
        assert_eq!(sessions(&tree), vec![vec![3, 2, 1]]);
    }

    #[test]
    fn headers_sort_needs_you_first_then_done_each_longest_waiting_first() {
        let tree = Tree::build([
            entry(1, 10, Status::Done, 0),
            entry(2, 20, Status::NeedsInput, 10),
            entry(3, 30, Status::Done, 1),
            entry(4, 30, Status::Error, 5),
            entry(5, 40, Status::Done, 3),
            // Its agent's Done row is older, but the Needs you row sorts it.
            agent(entry(6, 20, Status::Done, 0)),
        ]);
        assert_eq!(projects(&tree), vec![30, 20, 10, 40]);
        assert_eq!(
            tree.headers[1].most_urgent().map(|row| row.entry.session),
            Some(2),
            "Needs you, not the older Done"
        );
    }

    #[test]
    fn headers_that_tie_keep_the_order_their_first_entries_come_in() {
        let tree =
            Tree::build([entry(1, 20, Status::Done, 5), entry(2, 10, Status::Done, 5), entry(3, 20, Status::Done, 6)]);
        assert_eq!(projects(&tree), vec![20, 10]);
    }

    #[test]
    fn counts_per_header_and_in_all() {
        let tree = Tree::build([
            entry(1, 10, Status::NeedsInput, 0),
            entry(2, 10, Status::Error, 0),
            entry(3, 10, Status::Done, 0),
            entry(4, 20, Status::Done, 0),
            Entry { unread: true, ..entry(5, 20, Status::Exited, 0) },
        ]);
        assert_eq!(tree.headers[0].counts(), Counts { needs: 2, done: 1 });
        assert_eq!(tree.headers[1].counts(), Counts { needs: 0, done: 2 });
        assert_eq!(tree.counts(), Counts { needs: 2, done: 3 });
    }

    #[test]
    fn headers_show_only_with_rows_from_more_than_one_project() {
        assert!(!Tree::build([entry(1, 10, Status::Done, 0), entry(2, 10, Status::Error, 0)]).shows_headers());
        assert!(Tree::build([entry(1, 10, Status::Done, 0), entry(2, 20, Status::Error, 0)]).shows_headers());
        assert!(!Tree::default().shows_headers());
    }

    #[test]
    fn the_lines_drawn_are_the_rows_and_the_shown_headers_less_collapsed_rows() {
        let one = Tree::build([entry(1, 10, Status::Done, 0), entry(2, 10, Status::Error, 0)]);
        assert_eq!(one.lines(&HashSet::new()), 2, "a hidden header is no line");
        assert_eq!(one.lines(&HashSet::from([10])), 2, "nor does collapsing it hide its rows");
        let two =
            Tree::build([entry(1, 10, Status::Done, 0), entry(2, 10, Status::Error, 0), entry(3, 20, Status::Done, 0)]);
        assert_eq!(two.lines(&HashSet::new()), 5);
        assert_eq!(two.lines(&HashSet::from([10])), 3, "a collapsed header is one line");
        assert_eq!(two.lines(&HashSet::from([10, 20])), 2);
        assert_eq!(Tree::default().lines(&HashSet::new()), 0);
        assert_eq!((two.row_count(), Tree::default().row_count()), (3, 0));
    }

    #[test]
    fn while_frozen_rows_and_headers_keep_their_places() {
        let shown = Tree::build([
            entry(1, 10, Status::NeedsInput, 0),
            entry(2, 10, Status::Done, 1),
            entry(3, 20, Status::NeedsInput, 5),
            entry(4, 20, Status::Done, 6),
        ]);
        assert_eq!((projects(&shown), sessions(&shown)), (vec![10, 20], vec![vec![1, 2], vec![3, 4]]));
        // Project 10's Needs you row leaves and its Done row turns into a
        // newer Needs you row, so 20 would go first; 4 turns into a Needs
        // you row too. Nothing moves.
        let computed = Tree::build([
            entry(2, 10, Status::Error, 9),
            entry(3, 20, Status::NeedsInput, 5),
            entry(4, 20, Status::NeedsInput, 7),
        ]);
        assert_eq!(projects(&computed), vec![20, 10]);
        let kept = shown.kept(computed.clone());
        assert_eq!((projects(&kept), sessions(&kept)), (vec![10, 20], vec![vec![2], vec![3, 4]]));
        assert_eq!(kept.headers[0].rows[0].group, Group::NeedsYou, "the row shows its new state where it was");
        assert_eq!(kept.headers[1].counts(), Counts { needs: 2, done: 0 });
        // Unfreezing shows the computed order.
        assert_eq!((projects(&computed), sessions(&computed)), (vec![20, 10], vec![vec![3, 4], vec![2]]));
    }

    #[test]
    fn while_frozen_a_new_row_goes_to_the_end_of_its_group_and_a_new_header_last() {
        let shown = Tree::build([
            agent(entry(1, 10, Status::NeedsInput, 5)),
            agent(entry(2, 10, Status::Done, 5)),
            entry(3, 10, Status::NeedsInput, 5),
            entry(4, 10, Status::Done, 5),
        ]);
        let computed = Tree::build([
            agent(entry(1, 10, Status::NeedsInput, 5)),
            agent(entry(2, 10, Status::Done, 5)),
            entry(3, 10, Status::NeedsInput, 5),
            entry(4, 10, Status::Done, 5),
            // Older than every row, so it would sort first in each group.
            agent(entry(5, 10, Status::NeedsPermission, 1)),
            agent(entry(6, 10, Status::Done, 1)),
            entry(7, 10, Status::Error, 1),
            entry(8, 10, Status::Done, 1),
            // A new project that would sort first.
            entry(9, 20, Status::NeedsAuth, 0),
        ]);
        assert_eq!(projects(&computed), vec![20, 10]);
        let kept = shown.kept(computed);
        assert_eq!(projects(&kept), vec![10, 20]);
        assert_eq!(sessions(&kept), vec![vec![1, 5, 2, 6, 3, 7, 4, 8], vec![9]]);
    }

    #[test]
    fn while_frozen_a_new_row_in_an_empty_group_goes_where_its_group_starts() {
        let shown = Tree::build([entry(2, 10, Status::Done, 5)]);
        let computed = Tree::build([
            entry(2, 10, Status::Done, 5),
            agent(entry(1, 10, Status::Done, 9)),
            entry(3, 10, Status::Error, 9),
        ]);
        assert_eq!(sessions(&shown.kept(computed)), vec![vec![1, 3, 2]]);
    }

    #[test]
    fn while_frozen_a_header_whose_rows_all_left_goes() {
        let shown = Tree::build([entry(1, 10, Status::Done, 0), entry(2, 20, Status::Done, 0)]);
        let kept = shown.kept(Tree::build([entry(2, 20, Status::Done, 0)]));
        assert_eq!(projects(&kept), vec![20]);
        assert!(!kept.shows_headers());
        let found = shown.kept(Tree::default()).headers;
        assert!(found.is_empty(), "{found:?}");
    }
}
