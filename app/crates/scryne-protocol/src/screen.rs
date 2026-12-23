//! `screen-v1`: a terminal checkpoint (`Screen`) and the output records
//! (`Update`) that follow it. Fields serialize in the documented order, so
//! a daemon's checkpoint bytes are reproducible.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::types::{Count, Size, U64, optional};

/// A palette index or an `#rrggbb` colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Index(u8),
    Rgb(u8, u8, u8),
}

impl Color {
    fn hex(r: u8, g: u8, b: u8) -> String {
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    fn parse_hex(text: &str) -> Option<(u8, u8, u8)> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return None;
        }
        let channel = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
        Some((channel(0)?, channel(2)?, channel(4)?))
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::Index(i) => s.serialize_u8(i),
            Self::Rgb(r, g, b) => s.serialize_str(&Self::hex(r, g, b)),
        }
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Index(u8),
            Hex(String),
        }
        match Raw::deserialize(d)? {
            Raw::Index(i) => Ok(Self::Index(i)),
            Raw::Hex(text) => Self::parse_hex(&text)
                .map(|(r, g, b)| Self::Rgb(r, g, b))
                .ok_or_else(|| D::Error::custom(format!("{text:?} is not #rrggbb"))),
        }
    }
}

/// An `#rrggbb` colour that cannot be a palette index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&Color::hex(self.0, self.1, self.2))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Color::parse_hex(&text)
            .map(|(r, g, b)| Self(r, g, b))
            .ok_or_else(|| D::Error::custom(format!("{text:?} is not #rrggbb")))
    }
}

/// Cell attribute bits.
pub mod flags {
    pub const BOLD: u32 = 1;
    pub const DIM: u32 = 2;
    pub const ITALIC: u32 = 4;
    pub const UNDERLINE: u32 = 8;
    pub const DOUBLE_UNDERLINE: u32 = 16;
    pub const BLINK: u32 = 32;
    pub const INVERSE: u32 = 64;
    pub const HIDDEN: u32 = 128;
    pub const STRIKE: u32 = 256;
}

/// `n` consecutive cells sharing every attribute.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub n: Count,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub text: Option<String>,
    /// Two for wide cells; absent means one.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub width: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub fg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub flags: Option<Count>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub link: Option<String>,
}

impl Run {
    /// The columns the run covers.
    pub fn columns(&self) -> u64 {
        u64::from(self.n) * u64::from(self.width.unwrap_or(1))
    }
}

/// One row of cells.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowData {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wrapped: bool,
    pub runs: Vec<Run>,
}

impl RowData {
    /// A row of `cols` blank cells.
    pub fn blank(cols: Count) -> Self {
        Self { wrapped: false, runs: vec![Run { n: cols, ..Run::default() }] }
    }

    pub fn columns(&self) -> u64 {
        self.runs.iter().map(Run::columns).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scrollback {
    pub base: U64,
    pub total: Count,
    pub rows: Vec<RowData>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenName {
    Primary,
    Alternate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub row: Count,
    pub col: Count,
    pub visible: bool,
    pub shape: CursorShape,
    pub blink: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mouse {
    Off,
    X10,
    Button,
    Drag,
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseEncoding {
    Legacy,
    Utf8,
    Sgr,
    Urxvt,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Modes {
    pub application_cursor: bool,
    pub application_keypad: bool,
    pub bracketed_paste: bool,
    pub focus_events: bool,
    pub mouse: Mouse,
    pub mouse_encoding: MouseEncoding,
}

/// The `screen-v1` checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Screen {
    pub format: Format,
    pub size: Size,
    pub primary: Vec<RowData>,
    pub alternate: Vec<RowData>,
    pub scrollback: Scrollback,
    pub active: ScreenName,
    pub cursor: Cursor,
    pub title: String,
    pub modes: Modes,
    pub palette: Vec<Rgb>,
    pub default_foreground: Rgb,
    pub default_background: Rgb,
}

/// The literal `screen-v1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Format {
    #[default]
    #[serde(rename = "screen-v1")]
    ScreenV1,
}

impl Screen {
    /// Checks the shape rules a decoded checkpoint must meet: row counts,
    /// row widths, cursor bounds, palette size and scrollback indexing.
    pub fn validate(&self) -> Result<(), String> {
        let (cols, rows) = (u64::from(self.size.cols), self.size.rows);
        for (name, screen) in [("primary", &self.primary), ("alternate", &self.alternate)] {
            if u32::try_from(screen.len()).ok() != Some(rows) {
                return Err(format!("{name} has {} rows, not {rows}", screen.len()));
            }
        }
        let all = self.primary.iter().chain(&self.alternate).chain(&self.scrollback.rows);
        for (i, row) in all.enumerate() {
            validate_row(row, cols).map_err(|error| format!("row {i}: {error}"))?;
        }
        if self.cursor.row >= rows || u64::from(self.cursor.col) >= cols {
            return Err("cursor is outside the screen".into());
        }
        if self.palette.len() != 256 {
            return Err(format!("palette has {} colours, not 256", self.palette.len()));
        }
        if u32::try_from(self.scrollback.rows.len()).map_or(true, |n| n > self.scrollback.total) {
            return Err("scrollback holds more rows than its total".into());
        }
        if self.scrollback.base.0.checked_add(u64::from(self.scrollback.total)).is_none() {
            return Err("scrollback ends past the last row number".into());
        }
        if self.title.len() > 4096 {
            return Err("title exceeds 4096 bytes".into());
        }
        Ok(())
    }
}

/// Checks one row: its runs cover exactly `cols` columns, and each run's
/// text and width follow the run rules.
pub fn validate_row(row: &RowData, cols: u64) -> Result<(), String> {
    let mut at = 0u64;
    for run in &row.runs {
        if run.n == 0 {
            return Err("a run covers no cells".into());
        }
        match run.width {
            None | Some(2) => {}
            Some(w) => return Err(format!("width {w} is not 2")),
        }
        if let Some(text) = &run.text {
            let scalars = text.chars().count();
            if run.n > 1 && u32::try_from(scalars).ok() != Some(run.n) {
                return Err(format!("{scalars} scalars for {} cells", run.n));
            }
            if run.n == 1 && text.len() > 256 {
                return Err("a cell holds more than 256 bytes".into());
            }
        }
        if run.link.as_ref().is_some_and(|link| link.len() > 2048) {
            return Err("a link exceeds 2048 bytes".into());
        }
        at += run.columns();
        if run.width == Some(2) && at > cols {
            return Err("a wide cell starts in the last column".into());
        }
    }
    if at == cols { Ok(()) } else { Err(format!("runs cover {at} columns, not {cols}")) }
}

/// Fields of a `state` change: any subset, each replacing the whole field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StateChange {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Cursor>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub modes: Option<Modes>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub active: Option<ScreenName>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub palette: Option<Vec<Rgb>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub default_foreground: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub default_background: Option<Rgb>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Change {
    Row { screen: ScreenName, index: Count, row: RowData },
    Scrollback { drop: Count, append: Vec<RowData> },
    State(StateChange),
    Bell,
}

/// One output record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    pub sequence: U64,
    pub changes: Vec<Change>,
}

/// Splits an output stream into length-prefixed records. Bytes arrive in
/// any frame boundaries; records come out whole.
#[derive(Debug, Default)]
pub struct RecordReader {
    buffer: Vec<u8>,
    max: usize,
}

impl RecordReader {
    /// A reader that refuses records longer than `max` bytes
    /// (`terminalUpdateBytes`).
    pub fn new(max: usize) -> Self {
        Self { buffer: Vec::new(), max }
    }

    /// Adds `bytes` and returns every record now complete.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
        self.buffer.extend_from_slice(bytes);
        let mut records = Vec::new();
        while let Some(header) = self.buffer.get(..4) {
            let length =
                usize::try_from(u32::from_be_bytes(header.try_into().expect("four bytes"))).expect("a u32 fits usize");
            if length > self.max {
                return Err(format!("{length}-byte record exceeds terminalUpdateBytes"));
            }
            if self.buffer.len() < 4 + length {
                break;
            }
            records.push(self.buffer[4..4 + length].to_vec());
            self.buffer.drain(..4 + length);
        }
        Ok(records)
    }

    /// Bytes held toward an incomplete record.
    pub fn pending(&self) -> usize {
        self.buffer.len()
    }
}

/// One output record as stream bytes: four big-endian length bytes, then
/// the JSON.
pub fn encode_record(update: &Update) -> Vec<u8> {
    let body = serde_json::to_vec(update).expect("updates serialize");
    let length = u32::try_from(body.len()).expect("a record is checked against terminalUpdateBytes before encoding");
    let mut out = length.to_be_bytes().to_vec();
    out.extend_from_slice(&body);
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn rows_must_cover_their_width() {
        let row = |runs: serde_json::Value| serde_json::from_value::<RowData>(json!({"runs": runs})).unwrap();
        assert!(validate_row(&row(json!([{"n": 3}])), 3).is_ok());
        assert!(validate_row(&row(json!([{"n": 2, "text": "ab"}, {"n": 1, "text": "日", "width": 2}])), 4).is_ok());
        assert!(validate_row(&row(json!([{"n": 2}])), 3).is_err());
        assert!(validate_row(&row(json!([{"n": 2, "text": "abc"}])), 2).is_err());
        assert!(
            validate_row(&row(json!([{"n": 2}, {"n": 1, "text": "日", "width": 2}])), 3).is_err(),
            "wide at the end"
        );
        assert!(validate_row(&row(json!([{"n": 1, "width": 3}])), 3).is_err());
    }

    #[test]
    fn changes_are_tagged_by_type() {
        let update: Update =
            serde_json::from_str(r#"{"sequence":"41","changes":[{"type":"state","title":"shell"},{"type":"bell"}]}"#)
                .unwrap();
        assert_eq!(
            update.changes[0],
            Change::State(StateChange { title: Some("shell".into()), ..StateChange::default() })
        );
        assert_eq!(update.changes[1], Change::Bell);
        assert!(serde_json::from_str::<Change>(r#"{"type":"sixel"}"#).is_err(), "unknown change kinds fail");
    }

    #[test]
    fn records_reassemble_across_frames() {
        let update = Update { sequence: U64(41), changes: vec![Change::Bell] };
        let bytes = [encode_record(&update), encode_record(&update)].concat();
        let mut reader = RecordReader::new(1024);
        let mut got = Vec::new();
        for chunk in bytes.chunks(3) {
            got.extend(reader.push(chunk).unwrap());
        }
        assert_eq!(got.len(), 2);
        assert_eq!(serde_json::from_slice::<Update>(&got[1]).unwrap(), update);
        assert_eq!(reader.pending(), 0);
        assert!(RecordReader::new(4).push(&encode_record(&update)).is_err());
    }

    #[test]
    fn colours_are_indices_or_hex() {
        assert_eq!(serde_json::from_str::<Color>("7").unwrap(), Color::Index(7));
        assert_eq!(serde_json::from_str::<Color>(r##""#0a0b0c""##).unwrap(), Color::Rgb(10, 11, 12));
        assert!(serde_json::from_str::<Color>("256").is_err());
        assert!(serde_json::from_str::<Color>(r##""#0A0B0C""##).is_err());
    }
}
