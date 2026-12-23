//! The protocol's scalar and shared types, each validated as it is decoded.

use std::fmt;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

pub use crate::json::Object;

/// A JSON integer 0..=4294967295.
pub type Count = u32;
/// Application data without executable meaning, at most 4096 encoded bytes.
pub type Meta = Object;
/// A revision: an [`Id`] compared only for equality.
pub type Revision = Id;
/// A [`Location`] that names a regular file.
pub type FileRef = Location;

/// The most encoded bytes a [`Meta`] object holds.
pub const META_BYTES: usize = 4096;

/// Decodes a required field whose value may be `null`. Serde treats a
/// missing `Option` field as `None`; naming a deserializer turns that off.
pub fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}

/// Decodes an optional field that, when present, is not `null`.
pub fn optional<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// An opaque identifier: 1..=128 ASCII letters, digits, `_` and `-`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Id(String);

impl Id {
    pub fn new(value: impl Into<String>) -> Result<Self, IdError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= 128
            && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if valid { Ok(Self(value)) } else { Err(IdError(value)) }
    }

    /// An identifier from 16 random bytes, as 22 base64url characters.
    pub fn from_random(bytes: [u8; 16]) -> Self {
        Self(base64url(&bytes))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(d)?).map_err(D::Error::custom)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct IdError(String);

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not an Id: 1 to 128 of A-Z a-z 0-9 _ -", self.0)
    }
}

impl std::error::Error for IdError {}

/// Unpadded base64url (RFC 4648 section 5).
pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            let index = usize::try_from(n >> (18 - 6 * i) & 63).expect("a six-bit value fits usize");
            out.push(char::from(ALPHABET[index]));
        }
    }
    out
}

/// Decodes canonical unpadded base64url; `None` for anything else.
pub fn base64url_decode(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        }))
    };
    if text.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.as_bytes().chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= value(*c)? << (18 - 6 * i);
        }
        for i in 0..chunk.len() - 1 {
            out.push(u8::try_from(n >> (16 - 8 * i) & 0xff).expect("masked to a byte"));
        }
    }
    // Canonical: re-encoding gives the same text, so unused bits are zero.
    (base64url(&out) == text).then_some(out)
}

/// An unsigned 64-bit integer as a canonical decimal string.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct U64(pub u64);

impl Serialize for U64 {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for U64 {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let canonical = text == "0" || (text.starts_with(|c: char| ('1'..='9').contains(&c)));
        match text.parse::<u64>() {
            Ok(n) if canonical && text.bytes().all(|b| b.is_ascii_digit()) => Ok(Self(n)),
            _ => Err(D::Error::custom(format!("{text:?} is not a canonical U64 decimal string"))),
        }
    }
}

impl From<u64> for U64 {
    fn from(n: u64) -> Self {
        Self(n)
    }
}

impl fmt::Display for U64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A SHA-256 digest, as 64 lowercase hex characters.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Digest(pub [u8; 32]);

impl Digest {
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    pub fn hex(&self) -> String {
        self.0.iter().fold(String::with_capacity(64), |mut out, b| {
            out.push(char::from_digit(u32::from(b >> 4), 16).expect("a nibble"));
            out.push(char::from_digit(u32::from(b & 15), 16).expect("a nibble"));
            out
        })
    }

    pub fn parse(text: &str) -> Option<Self> {
        if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return None;
        }
        let mut out = [0u8; 32];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(Self(out))
    }
}

/// SHA-256 over bytes that arrive in pieces.
#[derive(Clone, Default)]
pub struct Hasher(Sha256);

impl Hasher {
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish(self) -> Digest {
        Digest(self.0.finalize().into())
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

impl Serialize for Digest {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom(format!("{text:?} is not 64 lowercase hex characters")))
    }
}

/// A UTC timestamp, `YYYY-MM-DDTHH:mm:ss.SSSZ`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Time(String);

impl Time {
    pub fn parse(text: &str) -> Option<Self> {
        let b = text.as_bytes();
        let digits = |range: std::ops::Range<usize>| b[range].iter().all(u8::is_ascii_digit);
        let shape = b.len() == 24
            && digits(0..4)
            && b[4] == b'-'
            && digits(5..7)
            && b[7] == b'-'
            && digits(8..10)
            && b[10] == b'T'
            && digits(11..13)
            && b[13] == b':'
            && digits(14..16)
            && b[16] == b':'
            && digits(17..19)
            && b[19] == b'.'
            && digits(20..23)
            && b[23] == b'Z';
        let field = |range: std::ops::Range<usize>| text[range].parse::<u64>().ok();
        let within = |range, limit| field(range).is_some_and(|value| value < limit);
        let real = shape
            && days_in_month(field(0..4)?, field(5..7)?)
                .is_some_and(|days| (1..=days).contains(&field(8..10).unwrap_or(0)))
            && within(11..13, 24)
            && within(14..16, 60)
            && within(17..19, 60);
        real.then(|| Self(text.to_string()))
    }

    /// The time `millis` milliseconds after 1970-01-01T00:00:00Z.
    pub fn from_unix_millis(millis: u64) -> Self {
        let (secs, ms) = (millis / 1000, millis % 1000);
        let (days, rem) = (secs / 86_400, secs % 86_400);
        let (year, month, day) = civil(days);
        Self(format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z", rem / 3600, rem % 3600 / 60, rem % 60))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Milliseconds since 1970-01-01T00:00:00Z; times before it are 0.
    pub fn unix_millis(&self) -> u64 {
        let field = |range: std::ops::Range<usize>| self.0[range].parse::<u64>().expect("checked digits");
        let (year, month, day) = (field(0..4), field(5..7), field(8..10));
        let days = days_from_civil(year, month, day);
        let seconds = days * 86_400 + field(11..13) * 3600 + field(14..16) * 60 + field(17..19);
        seconds * 1000 + field(20..23)
    }
}

/// The days of a proleptic Gregorian month, or `None` for no month.
fn days_in_month(year: u64, month: u64) -> Option<u64> {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        2 => Some(if leap { 29 } else { 28 }),
        4 | 6 | 9 | 11 => Some(30),
        1..=12 => Some(31),
        _ => None,
    }
}

/// Days from 1970-01-01 to a proleptic Gregorian date, 0 before it (Howard
/// Hinnant's `days_from_civil`).
fn days_from_civil(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year.saturating_sub(1) } else { year };
    let era = year / 400;
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).saturating_sub(719_468)
}

/// The proleptic Gregorian date `days` after 1970-01-01 (Howard Hinnant's
/// `civil_from_days`, for days since the epoch).
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

impl fmt::Debug for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom(format!("{text:?} is not YYYY-MM-DDTHH:mm:ss.SSSZ")))
    }
}

/// An application protocol version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
}

/// The one version this reference defines.
pub const VERSION: Version = Version { major: 0, minor: 4 };

impl Version {
    /// Whether a daemon at `self` and a client at `other` can talk: only
    /// when both major and minor match exactly.
    pub fn compatible(self, other: Self) -> bool {
        self == other
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// A terminal size in cells: each positive, at most 2000 columns and 1000
/// rows, at most 200000 cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Size {
    pub cols: Count,
    pub rows: Count,
}

impl Size {
    pub fn new(cols: Count, rows: Count) -> Option<Self> {
        let valid =
            (1..=2000).contains(&cols) && (1..=1000).contains(&rows) && u64::from(cols) * u64::from(rows) <= 200_000;
        valid.then_some(Self { cols, rows })
    }
}

impl<'de> Deserialize<'de> for Size {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            cols: Count,
            rows: Count,
        }
        let raw = Raw::deserialize(d)?;
        Self::new(raw.cols, raw.rows)
            .ok_or_else(|| D::Error::custom(format!("{}x{} is not a valid terminal size", raw.cols, raw.rows)))
    }
}

/// One native path component.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Name {
    pub encoding: NameEncoding,
    pub value: String,
}

/// How a [`Name`]'s value encodes the native component: literal UTF-8, or
/// base64url of raw Unix bytes or Windows UTF-16LE code units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NameEncoding {
    #[serde(rename = "utf8")]
    Utf8,
    #[serde(rename = "unix-bytes")]
    UnixBytes,
    #[serde(rename = "windows-utf16le")]
    WindowsUtf16le,
}

impl Name {
    pub fn utf8(value: impl Into<String>) -> Self {
        Self { encoding: NameEncoding::Utf8, value: value.into() }
    }
}

/// A daemon filesystem coordinate: a registered root and the native
/// components under it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Location {
    pub workspace_id: Id,
    pub root_id: Id,
    pub segments: Vec<Name>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileKind {
    Text,
    Binary,
    Image,
    Html,
    Media,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EncodingHint {
    Utf8,
    Utf8Bom,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEndings {
    Lf,
    Crlf,
    Mixed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Consistency {
    Checked,
    Snapshot,
}

/// One observation of a regular file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileVersion {
    pub file: FileRef,
    pub revision: Revision,
    pub length: U64,
    pub sha256: Digest,
    #[serde(deserialize_with = "nullable")]
    pub modified_at: Option<Time>,
    pub media_type: String,
    pub kind: FileKind,
    pub encoding_hint: EncodingHint,
    #[serde(deserialize_with = "nullable")]
    pub line_endings: Option<LineEndings>,
    #[serde(deserialize_with = "nullable")]
    pub native_id: Option<String>,
    pub consistency: Consistency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    Linux,
    Macos,
    Windows,
}

/// One row of shared state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub kind: String,
    pub id: Id,
    pub revision: Revision,
    pub value: Object,
}

/// A page of a paginated query.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    #[serde(deserialize_with = "nullable")]
    pub next_cursor: Option<Id>,
    pub snapshot_id: Id,
    /// How many items the whole list holds, where the method says it does
    /// (`file.list`, `host.listFolders`). Additive in 0.2.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub total: Option<Count>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OperationState {
    Accepted,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Unknown,
}

impl OperationState {
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Accepted | Self::Running)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Disposition {
    None,
    Committed,
    Partial,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: Count,
    #[serde(deserialize_with = "nullable")]
    pub total: Option<Count>,
    pub message: String,
}

/// A mutation's durable record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub operation_id: Id,
    pub method: String,
    pub state: OperationState,
    pub disposition: Disposition,
    pub accepted_at: Time,
    #[serde(deserialize_with = "nullable")]
    pub retain_until: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub progress: Option<Progress>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub output: Option<StreamDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub error: Option<crate::rpc::RpcError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Download,
    Upload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StreamKind {
    File,
    Upload,
    Checkpoint,
    Terminal,
    Input,
    Job,
}

/// A binary stream on the connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamDescriptor {
    pub stream: Count,
    pub direction: Direction,
    pub kind: StreamKind,
    #[serde(deserialize_with = "nullable")]
    pub length: Option<U64>,
    #[serde(deserialize_with = "nullable")]
    pub sha256: Option<Digest>,
    pub owner: Id,
}

/// Who may type into a terminal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    pub generation: U64,
    #[serde(deserialize_with = "nullable")]
    pub holder: Option<Id>,
    pub lease_remaining_ms: Count,
}

/// How a terminal's process ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exit {
    #[serde(deserialize_with = "nullable")]
    pub code: Option<i64>,
    #[serde(deserialize_with = "nullable")]
    pub signal: Option<String>,
    pub ended_at: Time,
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de<T: for<'de> Deserialize<'de>>(json: &str) -> Result<T, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn ids_are_bounded_ascii() {
        assert!(de::<Id>(r#""r1""#).is_ok());
        assert!(de::<Id>(r#""a_b-C9""#).is_ok());
        assert!(de::<Id>(r#""""#).is_err());
        assert!(de::<Id>(r#""a b""#).is_err());
        assert!(de::<Id>(&format!("\"{}\"", "x".repeat(129))).is_err());
        assert!(de::<Id>("7").is_err());
        assert_eq!(Id::from_random([0xff; 16]).as_str().len(), 22);
    }

    #[test]
    fn u64_is_a_canonical_decimal_string() {
        assert_eq!(de::<U64>(r#""18446744073709551615""#).unwrap(), U64(u64::MAX));
        assert_eq!(de::<U64>(r#""0""#).unwrap(), U64(0));
        for bad in [r#""18446744073709551616""#, r#""01""#, r#""+1""#, r#""-0""#, r#""""#, "7", r#""1e3""#] {
            assert!(de::<U64>(bad).is_err(), "{bad}");
        }
        assert_eq!(serde_json::to_string(&U64(40)).unwrap(), r#""40""#);
    }

    #[test]
    fn counts_reject_fractions_exponents_and_overflow() {
        assert!(de::<Count>("4294967295").is_ok());
        for bad in ["4294967296", "1.0", "1e3", "-1", r#""3""#] {
            assert!(de::<Count>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn digests_are_lowercase_hex_sha256() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(Digest::of(b"abc").hex(), abc);
        assert!(de::<Digest>(&format!("\"{abc}\"")).is_ok());
        assert!(de::<Digest>(&format!("\"{}\"", abc.to_uppercase())).is_err());
        assert!(de::<Digest>(r#""abc""#).is_err());
        let mut hasher = Hasher::default();
        hasher.update(b"a");
        hasher.update(b"bc");
        assert_eq!(hasher.finish().hex(), abc);
    }

    #[test]
    fn times_have_one_shape() {
        assert!(de::<Time>(r#""2026-11-22T10:00:00.000Z""#).is_ok());
        assert!(de::<Time>(r#""2026-11-22T10:00:00Z""#).is_err());
        assert_eq!(Time::from_unix_millis(0).as_str(), "1970-01-01T00:00:00.000Z");
        assert_eq!(Time::from_unix_millis(1_795_341_600_100).as_str(), "2026-11-22T10:00:00.100Z");
        for millis in [0, 951_782_400_000, 1_795_341_600_100, 4_102_444_799_999] {
            assert_eq!(Time::from_unix_millis(millis).unix_millis(), millis);
        }
    }

    #[test]
    fn a_time_names_a_real_day_and_time_of_day() {
        for good in ["2024-02-29T23:59:59.999Z", "2000-02-29T00:00:00.000Z", "2026-12-31T00:00:00.000Z"] {
            assert!(Time::parse(good).is_some(), "{good}");
        }
        for bad in [
            "2026-03-00T00:00:00.000Z",
            "2026-00-10T00:00:00.000Z",
            "2026-13-10T00:00:00.000Z",
            "2026-04-31T00:00:00.000Z",
            "2026-02-29T00:00:00.000Z",
            "2100-02-29T00:00:00.000Z",
            "2026-03-10T24:00:00.000Z",
            "2026-03-10T00:60:00.000Z",
            "2026-03-10T00:00:60.000Z",
        ] {
            assert!(Time::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn sizes_are_bounded() {
        assert!(de::<Size>(r#"{"cols":80,"rows":24}"#).is_ok());
        assert!(de::<Size>(r#"{"cols":2000,"rows":100}"#).is_ok());
        for bad in [r#"{"cols":0,"rows":24}"#, r#"{"cols":2001,"rows":1}"#, r#"{"cols":1000,"rows":201}"#] {
            assert!(de::<Size>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn versions_are_compatible_only_when_exactly_equal() {
        let v = |major, minor| Version { major, minor };
        assert!(v(0, 3).compatible(v(0, 3)));
        assert!(!v(0, 3).compatible(v(0, 2)));
        assert!(!v(1, 2).compatible(v(1, 0)), "minors must match after major zero too");
        assert!(!v(1, 0).compatible(v(2, 0)));
        assert_eq!(v(0, 3).to_string(), "0.3");
    }

    #[test]
    fn nullable_fields_are_required_and_optional_ones_reject_null() {
        assert!(de::<Control>(r#"{"generation":"1","leaseRemainingMs":0}"#).is_err(), "holder missing");
        assert!(de::<Control>(r#"{"generation":"1","holder":null,"leaseRemainingMs":0}"#).is_ok());
        let op = r#"{"operationId":"o","method":"m","state":"running","disposition":"none","acceptedAt":"2026-11-22T10:00:00.000Z","retainUntil":null,"progress":null}"#;
        assert!(de::<Operation>(op).is_err(), "optional progress cannot be null");
    }

    #[test]
    fn base64url_round_trips_canonically() {
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", &[0xff, 0xfe]] {
            assert_eq!(base64url_decode(&base64url(bytes)).as_deref(), Some(bytes));
        }
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url_decode("Zh"), None, "unused bits set");
        assert_eq!(base64url_decode("Zm9v="), None, "padding");
    }
}
