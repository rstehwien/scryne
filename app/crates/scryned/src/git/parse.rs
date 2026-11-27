//! Git's machine formats: `status --porcelain=v2 --branch -z`, the log
//! records this daemon asks for, and `worktree list --porcelain -z`. Every
//! parser takes NUL-terminated fields as they arrive, so output is never
//! held whole and a bound can stop the command early.

use std::ffi::OsString;
use std::ops::ControlFlow;

use scryne_protocol::methods::ChangeStatus;

/// The longest field kept: a path or a log record. A longer one fails the
/// run rather than being cut.
pub const FIELD_BYTES: usize = 65_536;

/// Splits a byte stream into NUL-terminated fields.
#[derive(Default)]
pub struct Fields {
    partial: Vec<u8>,
}

impl Fields {
    /// Feeds a chunk; `field` sees each complete field. Breaks when `field`
    /// does, or with `Err` for a field longer than [`FIELD_BYTES`].
    pub fn feed(
        &mut self,
        chunk: &[u8],
        field: &mut impl FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, String> {
        let mut rest = chunk;
        while let Some(end) = rest.iter().position(|&b| b == 0) {
            let flow = if self.partial.is_empty() {
                field(&rest[..end])
            } else {
                self.partial.extend_from_slice(&rest[..end]);
                let whole = std::mem::take(&mut self.partial);
                field(&whole)
            };
            if flow.is_break() {
                return Ok(flow);
            }
            rest = &rest[end + 1..];
        }
        self.partial.extend_from_slice(rest);
        if self.partial.len() > FIELD_BYTES {
            return Err(format!("Git printed a field longer than {FIELD_BYTES} bytes"));
        }
        Ok(ControlFlow::Continue(()))
    }

    /// The last field, when the output did not end with a NUL: `log -z`
    /// separates records rather than ending them.
    pub fn finish(&mut self, field: &mut impl FnMut(&[u8]) -> ControlFlow<()>) {
        if !self.partial.is_empty() {
            let whole = std::mem::take(&mut self.partial);
            let _ = field(&whole);
        }
    }
}

/// One changed path from `status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Relative to the work tree's top, `/`-separated.
    pub path: Vec<u8>,
    pub from: Option<Vec<u8>>,
    pub status: ChangeStatus,
    pub staged: bool,
    pub unstaged: bool,
}

/// What `status --porcelain=v2 --branch` reported, up to its bound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub oid: Option<String>,
    /// The branch, or `None` when HEAD is detached.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub changes: Vec<Change>,
    /// More entries followed than the bound kept.
    pub truncated: bool,
}

impl Status {
    pub fn staged(&self) -> usize {
        self.changes.iter().filter(|c| c.staged && c.status != ChangeStatus::Conflict).count()
    }

    pub fn unstaged(&self) -> usize {
        self.changes.iter().filter(|c| c.unstaged && c.status != ChangeStatus::Conflict).count()
    }

    pub fn untracked(&self) -> usize {
        self.changes.iter().filter(|c| c.status == ChangeStatus::Untracked).count()
    }

    pub fn conflicts(&self) -> usize {
        self.changes.iter().filter(|c| c.status == ChangeStatus::Conflict).count()
    }
}

/// The meaning of one side of an `XY` code.
fn side(code: u8) -> Option<ChangeStatus> {
    match code {
        b'.' => None,
        b'A' => Some(ChangeStatus::Added),
        b'D' => Some(ChangeStatus::Deleted),
        b'R' | b'C' => Some(ChangeStatus::Renamed),
        _ => Some(ChangeStatus::Modified),
    }
}

/// Parses `status --porcelain=v2 --branch -z`, keeping at most `max`
/// entries.
pub struct StatusParser {
    max: usize,
    status: Status,
    /// A rename whose original path is the next field.
    renamed: Option<Change>,
}

impl StatusParser {
    pub fn new(max: usize) -> Self {
        Self { max, status: Status::default(), renamed: None }
    }

    pub fn finish(self) -> Status {
        self.status
    }

    fn push(&mut self, change: Change) -> ControlFlow<()> {
        if self.status.changes.len() >= self.max {
            self.status.truncated = true;
            return ControlFlow::Break(());
        }
        self.status.changes.push(change);
        ControlFlow::Continue(())
    }

    pub fn field(&mut self, field: &[u8]) -> ControlFlow<()> {
        if let Some(mut change) = self.renamed.take() {
            change.from = Some(field.to_vec());
            return self.push(change);
        }
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        if let Some(header) = field.strip_prefix(b"# ") {
            let (key, value) = header.split_at(header.iter().position(|&b| b == b' ').unwrap_or(header.len()));
            let value = value.strip_prefix(b" ").unwrap_or(value);
            match key {
                b"branch.oid" if value != b"(initial)" => self.status.oid = Some(text(value)),
                b"branch.head" if value != b"(detached)" => self.status.branch = Some(text(value)),
                b"branch.upstream" => self.status.upstream = Some(text(value)),
                b"branch.ab" => {
                    let mut counts = value.split(|&b| b == b' ').map(|n| text(n.get(1..).unwrap_or_default()));
                    self.status.ahead = counts.next().and_then(|n| n.parse().ok());
                    self.status.behind = counts.next().and_then(|n| n.parse().ok());
                }
                _ => {}
            }
            return ControlFlow::Continue(());
        }
        // `<kind> <fields...> <path>`: the path is everything after the
        // fixed number of space-separated fields, and may contain spaces.
        let after = |count: usize| {
            let mut rest = field;
            for _ in 0..count {
                let at = rest.iter().position(|&b| b == b' ')?;
                rest = &rest[at + 1..];
            }
            Some(rest.to_vec())
        };
        let xy = field.get(2..4).unwrap_or(b"..");
        let (x, y) = (side(xy[0]), side(xy[1]));
        let ordinary = |path: Vec<u8>| Change {
            path,
            from: None,
            status: x.or(y).unwrap_or(ChangeStatus::Modified),
            staged: x.is_some(),
            unstaged: y.is_some(),
        };
        match field.first() {
            Some(b'1') => match after(8) {
                Some(path) => self.push(ordinary(path)),
                None => ControlFlow::Continue(()),
            },
            Some(b'2') => {
                if let Some(path) = after(9) {
                    self.renamed = Some(Change { status: ChangeStatus::Renamed, ..ordinary(path) });
                }
                ControlFlow::Continue(())
            }
            Some(b'u') => match after(10) {
                Some(path) => self.push(Change {
                    path,
                    from: None,
                    status: ChangeStatus::Conflict,
                    staged: false,
                    unstaged: true,
                }),
                None => ControlFlow::Continue(()),
            },
            Some(b'?') => {
                let path = field.get(2..).unwrap_or_default();
                let path = path.strip_suffix(b"/").unwrap_or(path).to_vec();
                self.push(Change { path, from: None, status: ChangeStatus::Untracked, staged: false, unstaged: false })
            }
            _ => ControlFlow::Continue(()),
        }
    }
}

/// The log format this daemon asks for: one NUL-terminated record per
/// commit, fields separated by 0x1f, the subject last.
pub const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an <%ae>%x1f%at%x1f%s";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub oid: String,
    pub parents: Vec<String>,
    pub author: String,
    pub seconds: i64,
    pub subject: String,
}

/// One record of [`LOG_FORMAT`]. A leading newline is the separator `-z`
/// leaves between records.
pub fn log_entry(record: &[u8]) -> Option<LogEntry> {
    let record = record.strip_prefix(b"\n").unwrap_or(record);
    let text = String::from_utf8_lossy(record);
    let mut fields = text.splitn(5, '\x1f');
    let oid = fields.next()?.to_string();
    let parents = fields.next()?.split_whitespace().map(str::to_string).collect();
    let author = fields.next()?.to_string();
    let seconds = fields.next()?.parse().ok()?;
    let subject = fields.next()?.to_string();
    (!oid.is_empty()).then_some(LogEntry { oid, parents, author, seconds, subject })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: Vec<u8>,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
}

/// Parses `worktree list --porcelain -z`: attribute fields, each worktree
/// ended by an empty field.
#[derive(Default)]
pub struct WorktreeParser {
    current: Option<WorktreeEntry>,
    pub worktrees: Vec<WorktreeEntry>,
}

impl WorktreeParser {
    pub fn field(&mut self, field: &[u8]) {
        if field.is_empty() {
            self.worktrees.extend(self.current.take());
            return;
        }
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        if let Some(path) = field.strip_prefix(b"worktree ") {
            self.worktrees.extend(self.current.take());
            self.current = Some(WorktreeEntry { path: path.to_vec(), ..WorktreeEntry::default() });
            return;
        }
        let Some(current) = self.current.as_mut() else { return };
        if let Some(head) = field.strip_prefix(b"HEAD ") {
            current.head = Some(text(head));
        } else if let Some(branch) = field.strip_prefix(b"branch ") {
            let branch = text(branch);
            current.branch = Some(branch.strip_prefix("refs/heads/").map_or(branch.clone(), str::to_string));
        } else if field == b"bare" {
            current.bare = true;
        }
    }

    pub fn finish(mut self) -> Vec<WorktreeEntry> {
        self.worktrees.extend(self.current.take());
        self.worktrees
    }
}

/// A path Git printed, as a native name sequence: `/`-separated bytes on
/// Unix, UTF-8 on Windows.
pub fn components(path: &[u8]) -> Vec<OsString> {
    path.split(|&b| b == b'/').filter(|part| !part.is_empty()).map(native).collect()
}

/// Git's bytes for a whole native path, such as a worktree's.
pub fn native(bytes: &[u8]) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(bytes).to_os_string()
    }
    #[cfg(not(unix))]
    {
        OsString::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(text: &[u8], chunk: usize, parser: &mut StatusParser) {
        let mut splitter = Fields::default();
        for piece in text.chunks(chunk) {
            if splitter.feed(piece, &mut |field| parser.field(field)).unwrap().is_break() {
                return;
            }
        }
    }

    const STATUS: &[u8] = b"# branch.oid 1234\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 M. N... 100644 100644 100644 aaa bbb staged only\0\
1 .M N... 100644 100644 100644 aaa bbb dir/work tree\0\
1 AM N... 000000 100644 100644 000 bbb new\0\
1 .D N... 100644 100644 000000 aaa aaa gone\0\
2 R. N... 100644 100644 100644 aaa aaa R100 after\0before\0\
u UU N... 100644 100644 100644 100644 aaa bbb ccc both\0\
? loose file\0? untracked dir/\0";

    #[test]
    fn status_in_any_chunking_gives_branch_changes_and_counts() {
        for chunk in [1, 7, STATUS.len()] {
            let mut parser = StatusParser::new(100);
            fields(STATUS, chunk, &mut parser);
            let status = parser.finish();
            assert_eq!(status.oid.as_deref(), Some("1234"));
            assert_eq!(status.branch.as_deref(), Some("main"));
            assert_eq!(status.upstream.as_deref(), Some("origin/main"));
            assert_eq!((status.ahead, status.behind), (Some(2), Some(1)));
            let paths: Vec<&[u8]> = status.changes.iter().map(|c| c.path.as_slice()).collect();
            assert_eq!(
                paths,
                [
                    &b"staged only"[..],
                    b"dir/work tree",
                    b"new",
                    b"gone",
                    b"after",
                    b"both",
                    b"loose file",
                    b"untracked dir"
                ]
            );
            let renamed = &status.changes[4];
            assert_eq!((renamed.status, renamed.from.as_deref()), (ChangeStatus::Renamed, Some(&b"before"[..])));
            assert_eq!(status.changes[2].status, ChangeStatus::Added);
            assert_eq!(status.changes[3].status, ChangeStatus::Deleted);
            assert_eq!(status.changes[5].status, ChangeStatus::Conflict);
            assert_eq!((status.staged(), status.unstaged(), status.untracked(), status.conflicts()), (3, 3, 2, 1));
            assert!(!status.truncated);
        }
    }

    #[test]
    fn status_stops_at_its_bound_and_a_detached_head_has_no_branch() {
        let mut parser = StatusParser::new(3);
        fields(b"# branch.oid (initial)\0# branch.head (detached)\0? a\0? b\0? c\0? d\0", 64, &mut parser);
        let status = parser.finish();
        assert_eq!((status.oid, status.branch), (None, None));
        assert_eq!(status.changes.len(), 3);
        assert!(status.truncated);
    }

    #[test]
    fn a_field_longer_than_the_bound_fails() {
        let mut splitter = Fields::default();
        let long = vec![b'x'; FIELD_BYTES + 1];
        assert!(splitter.feed(&long, &mut |_| ControlFlow::Continue(())).is_err());
    }

    #[test]
    fn log_records_and_worktrees() {
        let entry = log_entry(b"\nabc\x1fp1 p2\x1fAda <ada@example.com>\x1f1700000000\x1fFix: a\x1fb").unwrap();
        assert_eq!(entry.parents, ["p1", "p2"]);
        assert_eq!((entry.seconds, entry.subject.as_str()), (1_700_000_000, "Fix: a\x1fb"));
        assert_eq!(log_entry(b"abc\x1f\x1fA\x1f1\x1fs").unwrap().parents, Vec::<String>::new());
        assert!(log_entry(b"").is_none());

        let mut parser = WorktreeParser::default();
        for field in [&b"worktree /r"[..], b"HEAD 111", b"branch refs/heads/main", b"", b"worktree /w", b"HEAD 222"] {
            parser.field(field);
        }
        parser.field(b"detached");
        parser.field(b"");
        parser.field(b"worktree /bare.git");
        parser.field(b"bare");
        let worktrees = parser.finish();
        assert_eq!(worktrees.len(), 3);
        assert_eq!(worktrees[0].branch.as_deref(), Some("main"));
        assert_eq!((worktrees[1].head.as_deref(), worktrees[1].branch.as_deref()), (Some("222"), None));
        assert!(worktrees[2].bare);
    }
}
