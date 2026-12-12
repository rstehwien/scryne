//! A terminal's screen as its daemon keeps it: rows of runs with their
//! colours and attributes, also read as text by cell. Coordinates are
//! 0-based cells, column first.

use scryne_protocol::screen::{Color, RowData, Run, Screen, ScreenName};

/// One screen, as the daemon's checkpoint and updates left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    /// The whole state: both screens, cursor, modes, palette and default
    /// colours.
    pub screen: Screen,
}

/// Each column's text: a wide cell's text in its first column and nothing
/// in its second; a blank cell is a space.
pub fn cells(row: &RowData) -> Vec<String> {
    let mut cells = Vec::new();
    for run in &row.runs {
        for text in texts(run) {
            cells.push(text);
            if run.width == Some(2) {
                cells.push(String::new());
            }
        }
    }
    cells
}

/// Each of a run's cells' text, however wide the cells: a blank cell is a
/// space.
pub fn texts(run: &Run) -> Vec<String> {
    match &run.text {
        None => (0..run.n).map(|_| " ".to_string()).collect(),
        // One cell may hold a cluster of scalars.
        Some(text) if run.n == 1 => vec![text.clone()],
        Some(text) => text.chars().map(|c| c.to_string()).collect(),
    }
}

/// A row's text, and where each column starts in it.
fn located(row: &RowData) -> (String, Vec<usize>) {
    let mut text = String::new();
    let mut starts = Vec::new();
    for cell in cells(row) {
        starts.push(text.len());
        text.push_str(&cell);
    }
    (text, starts)
}

impl Shot {
    /// The rows of the screen being shown.
    pub fn rows(&self) -> &[RowData] {
        match self.screen.active {
            ScreenName::Primary => &self.screen.primary,
            ScreenName::Alternate => &self.screen.alternate,
        }
    }

    /// `(cols, rows)`.
    pub fn size(&self) -> (u16, u16) {
        let narrow = |n: u32| u16::try_from(n).expect("a terminal's size fits u16");
        (narrow(self.screen.size.cols), narrow(self.screen.size.rows))
    }

    /// Row `row`'s text, without trailing blanks.
    pub fn line(&self, row: u16) -> String {
        self.rows().get(usize::from(row)).map(|row| located(row).0.trim_end().to_string()).unwrap_or_default()
    }

    pub fn lines(&self) -> Vec<String> {
        self.rows().iter().map(|row| located(row).0.trim_end().to_string()).collect()
    }

    /// Every row's text, one per line.
    pub fn text(&self) -> String {
        self.lines().join("\n")
    }

    /// The text of row `row` from column `col` on; nothing from the second
    /// column of a wide cell, where no text starts.
    pub fn text_from(&self, col: u16, row: u16) -> String {
        let Some(row) = self.rows().get(usize::from(row)) else { return String::new() };
        let (text, starts) = located(row);
        let col = usize::from(col);
        let Some(&start) = starts.get(col) else { return String::new() };
        // A wide cell's second column holds no text.
        let end = starts.get(col + 1).copied().unwrap_or(text.len());
        if end == start { String::new() } else { text[start..].to_string() }
    }

    /// Whether `text` starts at column `col` of row `row`.
    pub fn has_at(&self, col: u16, row: u16, text: &str) -> bool {
        self.text_from(col, row).starts_with(text)
    }

    /// The first cell, `(col, row)`, where `text` starts.
    pub fn find(&self, needle: &str) -> Option<(u16, u16)> {
        self.rows().iter().enumerate().find_map(|(index, row)| {
            let (text, starts) = located(row);
            let at = text.find(needle)?;
            let col = starts.partition_point(|&start| start <= at) - 1;
            let narrow = |n: usize| u16::try_from(n).expect("a terminal's size fits u16");
            Some((narrow(col), narrow(index)))
        })
    }

    /// Every cell where `needle` starts, row by row.
    pub fn find_all(&self, needle: &str) -> Vec<(u16, u16)> {
        let narrow = |n: usize| u16::try_from(n).expect("a terminal's size fits u16");
        self.rows()
            .iter()
            .enumerate()
            .flat_map(|(index, row)| {
                let (text, starts) = located(row);
                text.match_indices(needle)
                    .map(|(at, _)| (narrow(starts.partition_point(|&start| start <= at) - 1), narrow(index)))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Where `needle` starts; panics with the screen when it is not shown.
    pub fn locate(&self, needle: &str) -> (u16, u16) {
        self.find(needle).unwrap_or_else(|| panic!("{needle:?} is not on the screen:\n{}", self.text()))
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.find(needle).is_some()
    }

    /// What a menu or palette row labelled `label` shows after its label,
    /// up to two blanks: its key. Empty when the label is not shown.
    pub fn key_after(&self, label: &str) -> String {
        let Some((col, row)) = self.find(&format!("{label} ")) else { return String::new() };
        let width = u16::try_from(label.chars().count()).expect("a label's width fits u16");
        let rest = self.text_from(col + width, row);
        rest.trim_start().split("  ").next().unwrap_or_default().trim_end().to_string()
    }

    /// The first cell, `(col, row)`, whose foreground or background is an
    /// RGB colour rather than a palette index or the default.
    pub fn rgb(&self) -> Option<(u16, u16)> {
        let narrow = |n: u64| u16::try_from(n).expect("a terminal's size fits u16");
        self.rows().iter().enumerate().find_map(|(index, row)| {
            let mut col = 0;
            for run in &row.runs {
                if [&run.fg, &run.bg].into_iter().flatten().any(|color| matches!(color, Color::Rgb(..))) {
                    return Some((narrow(col), narrow(u64::try_from(index).expect("a row's index fits u64"))));
                }
                col += run.columns();
            }
            None
        })
    }

    /// The run covering cell `col` of row `row`: its colours and flags.
    pub fn run_at(&self, col: u16, row: u16) -> Option<&Run> {
        let mut at = 0;
        for run in &self.rows().get(usize::from(row))?.runs {
            at += run.columns();
            if u64::from(col) < at {
                return Some(run);
            }
        }
        None
    }
}

/// A shot of `rows` on the alternate screen, for unit tests: a black
/// palette, white on black by default, the cursor visible at the top left.
#[cfg(test)]
pub(crate) fn sample(rows: Vec<RowData>) -> Shot {
    use scryne_protocol::screen::{Cursor, CursorShape, Format, Modes, Mouse, MouseEncoding, Rgb, Scrollback};
    use scryne_protocol::types::{Size, U64};

    let cols = u32::try_from(rows[0].columns()).unwrap();
    let count = u32::try_from(rows.len()).unwrap();
    Shot {
        screen: Screen {
            format: Format::ScreenV1,
            size: Size { cols, rows: count },
            primary: (0..count).map(|_| RowData::blank(cols)).collect(),
            alternate: rows,
            scrollback: Scrollback { base: U64(0), total: 0, rows: Vec::new() },
            active: ScreenName::Alternate,
            cursor: Cursor { row: 0, col: 0, visible: true, shape: CursorShape::Block, blink: false },
            title: String::new(),
            modes: Modes {
                application_cursor: false,
                application_keypad: false,
                bracketed_paste: false,
                focus_events: false,
                mouse: Mouse::Off,
                mouse_encoding: MouseEncoding::Legacy,
            },
            palette: vec![Rgb(0, 0, 0); 256],
            default_foreground: Rgb(255, 255, 255),
            default_background: Rgb(0, 0, 0),
        },
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::screen::flags;

    use super::*;

    fn run(n: u32, text: Option<&str>) -> Run {
        Run { n, text: text.map(str::to_string), ..Run::default() }
    }

    #[test]
    fn rows_read_as_text_by_cell_with_wide_cells_taking_two_columns() {
        let bold = Run { n: 2, text: Some("ok".into()), flags: Some(flags::BOLD), ..Run::default() };
        let wide = Run { n: 1, text: Some("界".into()), width: Some(2), ..Run::default() };
        let shot = sample(vec![
            RowData { wrapped: false, runs: vec![run(1, Some("▾")), run(1, None), wide, bold, run(2, None)] },
            RowData { wrapped: false, runs: vec![run(4, Some("ab c")), run(4, None)] },
        ]);
        assert_eq!(shot.size(), (8, 2));
        assert_eq!(shot.lines(), ["▾ 界ok", "ab c"]);
        assert_eq!(shot.find("ok"), Some((4, 0)));
        assert_eq!(shot.find("界"), Some((2, 0)));
        assert_eq!(shot.find("c"), Some((3, 1)));
        assert!(shot.has_at(4, 0, "ok") && !shot.has_at(3, 0, "ok"));
        assert_eq!(shot.run_at(5, 0).and_then(|run| run.flags), Some(flags::BOLD));
        assert_eq!(shot.run_at(3, 0).and_then(|run| run.text.clone()), Some("界".into()));
        assert_eq!(shot.find("zz"), None);
    }

    #[test]
    fn the_first_rgb_cell_is_found_in_either_colour() {
        let indexed = Run { fg: Some(Color::Index(1)), bg: Some(Color::Index(4)), ..run(2, Some("ab")) };
        let shot = sample(vec![RowData { wrapped: false, runs: vec![indexed.clone(), run(2, None)] }]);
        assert_eq!(shot.rgb(), None);
        let rgb_bg = Run { bg: Some(Color::Rgb(26, 27, 38)), ..run(1, None) };
        let rgb_fg = Run { fg: Some(Color::Rgb(192, 202, 245)), ..run(1, Some("x")) };
        let shot = sample(vec![
            RowData { wrapped: false, runs: vec![indexed.clone(), run(2, None)] },
            RowData { wrapped: false, runs: vec![indexed, rgb_bg, rgb_fg] },
        ]);
        assert_eq!(shot.rgb(), Some((2, 1)));
    }
}
