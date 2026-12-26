//! What changed between two versions of a text, and where a place in the
//! earlier one is in the later: a layout follows the text typed in, and a
//! cursor the file changed on its host (024 Speed, Changes from outside).

use std::collections::HashMap;
use std::ops::Range;

/// The bytes compared at a time, most of a long text being the same.
const CHUNK: usize = 4096;

/// The one part of a text that is not as it was: its bytes before, and
/// those in their place now. Several edits are one change from the first to
/// the last. Both ends are on character boundaries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub was: Range<usize>,
    pub is: Range<usize>,
}

/// How many bytes two texts both start with.
fn shared_start(a: &[u8], b: &[u8]) -> usize {
    let same: usize = a.chunks(CHUNK).zip(b.chunks(CHUNK)).take_while(|(a, b)| a == b).map(|(a, _)| a.len()).sum();
    same + a[same..].iter().zip(&b[same..]).take_while(|(a, b)| a == b).count()
}

/// How many bytes two texts both end with.
fn shared_end(a: &[u8], b: &[u8]) -> usize {
    let same: usize = a.rchunks(CHUNK).zip(b.rchunks(CHUNK)).take_while(|(a, b)| a == b).map(|(a, _)| a.len()).sum();
    let (a, b) = (&a[..a.len() - same], &b[..b.len() - same]);
    same + a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| a == b).count()
}

impl Change {
    /// What changed; none between equal texts.
    pub fn between(was: &str, is: &str) -> Option<Self> {
        let mut start = shared_start(was.as_bytes(), is.as_bytes());
        if start == was.len() && start == is.len() {
            return None;
        }
        while !(was.is_char_boundary(start) && is.is_char_boundary(start)) {
            start -= 1;
        }
        let mut end = shared_end(&was.as_bytes()[start..], &is.as_bytes()[start..]);
        while !(was.is_char_boundary(was.len() - end) && is.is_char_boundary(is.len() - end)) {
            end -= 1;
        }
        Some(Self { was: start..was.len() - end, is: start..is.len() - end })
    }

    /// Where a place of the earlier text is in the later; none within what
    /// changed.
    pub fn after(&self, offset: usize) -> Option<usize> {
        if offset <= self.was.start {
            return Some(offset);
        }
        Some(offset.checked_sub(self.was.end)? + self.is.end)
    }
}

/// A text's lines, without their breaks, and the byte each starts at.
struct Lines<'a>(Vec<(usize, &'a str)>);

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut start = 0;
        Self(
            text.split('\n')
                .map(|line| {
                    let this = (start, line.strip_suffix('\r').unwrap_or(line));
                    start += line.len() + 1;
                    this
                })
                .collect(),
        )
    }

    fn text(&self, line: usize) -> &'a str {
        self.0[line].1
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    /// How many lines, not blank, are the same going up or down from one
    /// line of each text, up to the first that differs.
    fn alike(&self, other: &Self, (line, theirs): (usize, usize), down: bool) -> usize {
        let next = |line: usize, by: usize| if down { line.checked_add(by) } else { line.checked_sub(by) };
        (1..)
            .map_while(|by| {
                let ours = self.0.get(next(line, by)?)?.1;
                (ours == other.0.get(next(theirs, by)?)?.1).then_some(ours)
            })
            .filter(|line| !line.trim().is_empty())
            .count()
    }
}

/// Where in `is` the text at `offset` of `was` is now. Its line is looked
/// for among those that changed, by the lines around it when several are
/// the same; a line that is gone is the one now in its place.
pub fn follow(was: &str, is: &str, offset: usize) -> usize {
    let offset = offset.min(was.len());
    // The end of a text that goes on now is before what was added.
    if is.starts_with(was) && offset == was.len() {
        return offset;
    }
    let (old, new) = (Lines::new(was), Lines::new(is));
    let shorter = old.len().min(new.len());
    // The same lines at each end keep their place.
    let start = (0..shorter).take_while(|line| old.text(*line) == new.text(*line)).count();
    let end = (1..=shorter - start).take_while(|back| old.text(old.len() - back) == new.text(new.len() - back)).count();
    let line = old.0.partition_point(|(at, _)| *at <= offset) - 1;
    let column = offset - old.0[line].0;
    let at = |line: usize, column: usize| {
        let (start, text) = new.0[line];
        let mut column = column.min(text.len());
        while !text.is_char_boundary(column) {
            column -= 1;
        }
        start + column
    };
    if line < start {
        return at(line, column);
    }
    if line >= old.len() - end {
        return at(line + new.len() - old.len(), column);
    }

    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
    for line in start..new.len() - end {
        places.entry(new.text(line)).or_default().push(line);
    }
    let find = |line: usize| {
        let near = |found: usize| old.alike(&new, (line, found), false) + old.alike(&new, (line, found), true);
        let found = places.get(old.text(line))?.iter().map(|found| (near(*found), *found));
        // A blank line is like any other but for the text around it.
        let found = found.filter(|(near, _)| *near > 0 || !old.text(line).trim().is_empty());
        found.min_by_key(|(near, found)| (usize::MAX - near, found.abs_diff(line))).map(|(_, found)| found)
    };
    if let Some(found) = find(line) {
        return at(found, column);
    }
    // Gone or written anew: as far from the nearest line still there.
    let solid = |line: &usize| !old.text(*line).trim().is_empty();
    let above = (start..line).rev().filter(solid).find_map(|other| Some((line - other, find(other)?)));
    let above = above.or_else(|| Some((line + 1 - start, start.checked_sub(1)?)));
    let below = (line + 1..old.len() - end).filter(solid).find_map(|other| Some((other - line, find(other)?)));
    let below = below.or_else(|| (end > 0).then(|| (old.len() - end - line, new.len() - end)));
    let place = match (above, below) {
        (Some((up, found)), Some((down, _))) if up <= down => found + up,
        (_, Some((down, found))) => found.saturating_sub(down),
        (Some((up, found)), None) => found + up,
        (None, None) => line,
    };
    let place = place.min(new.len() - 1);
    at(place, within(old.text(line), new.text(place), column.min(old.text(line).len())))
}

/// Where in a line written anew the text at a column is: in the part at
/// either end that is the same, else in the nearest word like its own.
fn within(was: &str, is: &str, column: usize) -> usize {
    let Some(change) = Change::between(was, is) else { return column };
    if column < change.was.start {
        return column;
    }
    if column >= change.was.end {
        return column + change.is.end - change.was.end;
    }
    let apart = |c: char| !c.is_alphanumeric();
    let start = was[..column].rfind(apart).map_or(0, |at| was.len() - was[at..].trim_start_matches(apart).len());
    let start = start.min(column);
    let word = was[start..].split(apart).next().unwrap_or_default();
    let found = is.match_indices(word).map(|(at, _)| at).filter(|_| !word.is_empty());
    found.min_by_key(|at| at.abs_diff(start)).map_or(column, |at| at + column - start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_the_bytes_that_differ_on_character_boundaries() {
        let between = |was: &str, is: &str| Change::between(was, is).map(|change| (change.was, change.is));
        assert_eq!(between("same", "same"), None);
        assert_eq!(between("one two", "one or two"), Some((4..4, 4..7)));
        assert_eq!(between("aaa", "aaaa"), Some((3..3, 3..4)));
        assert_eq!(between("one two", "two"), Some((0..4, 0..0)));
        assert_eq!(between("", "x"), Some((0..0, 0..1)));
        // Characters that share a byte at either end change whole.
        assert_eq!(between("a\u{8a9e}b", "a\u{8a9f}b"), Some((1..4, 1..4)));
        assert_eq!(between("a\u{e9}b", "a\u{129}b"), Some((1..3, 1..3)));
        // Either side of a chunk's edge.
        for at in [CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK] {
            let was = "x".repeat(at) + "a" + &"y".repeat(2 * CHUNK + 1);
            let is = was.replace('a', "bc");
            assert_eq!(between(&was, &is), Some((at..at + 1, at..at + 2)), "{at}");
        }
    }

    /// Follows the place marked `^` in `was`, and marks it in `is`.
    fn followed(was: &str, is: &str) -> String {
        let at = was.find('^').expect("a place marked");
        let to = follow(&was.replace('^', ""), is, at);
        format!("{}^{}", &is[..to], &is[to..])
    }

    #[test]
    fn a_place_follows_its_text_through_changes_around_it() {
        for (was, is) in [
            // Lines added or taken out above, below, and both.
            ("a\nb ^c\nd", "x\ny\na\nb ^c\nd"),
            ("a\nb ^c\nd", "b ^c\nd"),
            ("a\nb ^c\nd", "new\na\nb ^c\nd\nmore"),
            ("a\n\nb ^c\n\nd\n", "a, changed\n\nmore\n\nb ^c\n\nd, too\n"),
            // A line like it added before it.
            ("- one\n^- two\n- six\n", "- one\n- too\n^- two\n- six\n"),
            // Moved, with other lines changed.
            ("a\nthe ^text\nb\nc\n", "x\nb\nc\ny\nthe ^text\n"),
            // Of several the same, the one with the same lines around it.
            ("A\nsame\nB\n^same\nC\n", "0\nA!\nsame\nB\nmore\nB\n^same\nC\n1\n"),
            ("one\n\ntwo\n^\nthree\n", "One\n\nzero\n\ntwo\n^\nthree\nfour\n"),
            // Its own line changed, before and after it, and beside others.
            ("a\nsome ^text here\n", "a\nsome more ^text here\n"),
            ("a\nsome ^text here\n", "a\nsome ^text\n"),
            ("a\nb\nsome ^text here\nd\n", "A\nb\nsome more ^text here!\nD\n"),
            // Line ends of the other kind.
            ("a\nb ^c\nd", "a\r\nb ^c\r\nd"),
            // At the end, before what is added there.
            ("a\n^", "a\n^more\n"),
            ("^", "^all new\n"),
            // The line is gone: the one now in its place.
            ("a\nb\n^gone\nc\nd\n", "a\nb\n^c\nd\n"),
            ("a\nb ^c\n", "^"),
        ] {
            assert_eq!(followed(was, &is.replace('^', "")), is, "from {was:?}");
        }
    }

    #[test]
    fn a_place_is_always_on_a_character_of_the_new_text() {
        let texts =
            ["", "\n", "a\u{8a9e}b\n\u{8a9e}\u{8a9e}\n\nx", "\u{8a9e}\nb\n", "a\r\n\r\n\u{e9}b", "x\n\nx\n\nx\n"];
        for was in texts {
            for is in texts {
                for offset in (0..=was.len()).filter(|at| was.is_char_boundary(*at)) {
                    let to = follow(was, is, offset);
                    assert!(is.is_char_boundary(to), "{was:?} to {is:?} at {offset}: {to}");
                    assert!(was != is || to == offset || was[..offset].ends_with('\r'), "{was:?} at {offset}: {to}");
                }
            }
        }
    }
}
