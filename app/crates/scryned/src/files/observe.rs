//! Fresh observations: open the location, stamp it, read and hash exactly
//! the bytes there, stamp it again, at most twice; and the reads of a range
//! bound to a minted revision, which check metadata instead of hashing.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{
    Consistency, Digest, EncodingHint, FileKind, FileVersion, Hasher, LineEndings, Location, Revision, Time, U64,
};
use serde_json::json;

use super::{Confine, Files, Key, Minted, Place, fs_error, limit};
use crate::platform::{self, Stamp};

/// How much of a file its kind, encoding and line endings come from.
const SNIFF: usize = 8192;
const CHUNK: usize = 65_536;

/// Hints from the first 8 KiB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sniff {
    pub kind: FileKind,
    pub encoding: EncodingHint,
    pub line_endings: Option<LineEndings>,
    pub media_type: String,
}

/// One complete, stable observation of a regular file.
#[derive(Clone, Debug)]
pub struct Observed {
    /// The file the location reaches, every link followed.
    pub target: PathBuf,
    pub key: Key,
    pub stamp: Stamp,
    /// The native identity of the location's own entry.
    pub entry: String,
    pub digest: Digest,
    pub sniff: Sniff,
    /// The bytes of the requested range.
    pub range: Vec<u8>,
}

fn media_type(name: &str, kind: FileKind) -> (&'static str, Option<FileKind>) {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "md" | "markdown" => ("text/markdown", None),
        "txt" | "log" => ("text/plain", None),
        "json" => ("application/json", None),
        "toml" => ("application/toml", None),
        "yaml" | "yml" => ("application/yaml", None),
        "rs" => ("text/x-rust", None),
        "js" | "mjs" => ("text/javascript", None),
        "ts" => ("text/x-typescript", None),
        "css" => ("text/css", None),
        "svg" => ("image/svg+xml", Some(FileKind::Image)),
        "html" | "htm" => ("text/html", Some(FileKind::Html)),
        "png" => ("image/png", Some(FileKind::Image)),
        "jpg" | "jpeg" => ("image/jpeg", Some(FileKind::Image)),
        "gif" => ("image/gif", Some(FileKind::Image)),
        "webp" => ("image/webp", Some(FileKind::Image)),
        "mp4" => ("video/mp4", Some(FileKind::Media)),
        "webm" => ("video/webm", Some(FileKind::Media)),
        "mp3" => ("audio/mpeg", Some(FileKind::Media)),
        "wav" => ("audio/wav", Some(FileKind::Media)),
        "pdf" => ("application/pdf", Some(FileKind::Other)),
        _ if kind == FileKind::Text => ("text/plain", None),
        _ => ("application/octet-stream", None),
    }
}

/// Kind, encoding and line endings of a file's first bytes, which may end
/// inside a character.
pub fn sniff(name: &str, head: &[u8], complete: bool) -> Sniff {
    let bom = head.starts_with(&[0xef, 0xbb, 0xbf]);
    let utf8 = match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(error) => !complete && error.error_len().is_none() && head.len() - error.valid_up_to() < 4,
    };
    let text = utf8 && !head.contains(&0);
    let (media, named) = media_type(name, if text { FileKind::Text } else { FileKind::Binary });
    let kind = named.unwrap_or(if text { FileKind::Text } else { FileKind::Binary });
    let encoding = match (bom, utf8) {
        (true, true) => EncodingHint::Utf8Bom,
        (false, true) => EncodingHint::Utf8,
        _ => EncodingHint::Unknown,
    };
    let line_endings = text.then(|| {
        let crlf = head.windows(2).filter(|pair| pair == b"\r\n").count();
        let lf = head.split(|&byte| byte == b'\n').count() - 1;
        match (crlf, lf - crlf) {
            (0, 0) => None,
            (_, 0) => Some(LineEndings::Crlf),
            (0, _) => Some(LineEndings::Lf),
            _ => Some(LineEndings::Mixed),
        }
    });
    Sniff { kind, encoding, line_endings: line_endings.flatten(), media_type: media.into() }
}

fn modified_at(stamp: &Stamp) -> Option<Time> {
    let millis = u64::try_from(stamp.modified.div_euclid(1_000_000)).ok()?;
    Some(Time::from_unix_millis(millis))
}

/// The `FileVersion` of a location observed at `revision`.
pub fn version(
    location: &Location,
    revision: &Revision,
    stamp: &Stamp,
    entry: &str,
    digest: Digest,
    sniff: &Sniff,
) -> FileVersion {
    FileVersion {
        file: location.clone(),
        revision: revision.clone(),
        length: U64(stamp.length),
        sha256: digest,
        modified_at: modified_at(stamp),
        media_type: sniff.media_type.clone(),
        kind: sniff.kind,
        encoding_hint: sniff.encoding,
        line_endings: sniff.line_endings,
        native_id: Some(entry.to_string()),
        consistency: Consistency::Checked,
    }
}

fn not_regular() -> RpcError {
    RpcError::app(ErrorKind::Io, "Not a regular file").with_details(json!({"reason": "notRegular"}))
}

fn unstable() -> RpcError {
    RpcError::app(ErrorKind::Unstable, "The file changed while it was observed")
}

pub fn changed(revision: Option<&Revision>) -> RpcError {
    let error = RpcError::app(ErrorKind::Conflict, "File changed");
    match revision {
        Some(revision) => error.with_details(json!({"revision": revision})),
        None => error,
    }
}

fn denied() -> RpcError {
    RpcError::app(ErrorKind::PermissionDenied, "The file is outside the read scope")
}

/// Fails unless the opened file is inside `confine`.
fn confined(file: &File, confine: Option<&Confine>) -> Result<(), RpcError> {
    let Some(confine) = confine else { return Ok(()) };
    let at = platform::handle_path(file).map_err(|error| fs_error(&error, "Naming the opened file"))?;
    if confine.allows(&at) { Ok(()) } else { Err(denied()) }
}

/// Bytes to read in one observation of the file.
pub struct Range {
    pub offset: u64,
    pub length: usize,
}

impl Files {
    pub(crate) fn opened(&self, place: &Place, confine: Option<&Confine>) -> Result<(PathBuf, File), RpcError> {
        let target = self.disk.resolve(&place.entry).map_err(|error| fs_error(&error, "The file"))?;
        let file = self.disk.open(&target).map_err(|error| {
            // Windows refuses to open a directory as a file at all.
            if std::fs::metadata(&target).is_ok_and(|metadata| !metadata.is_file()) {
                not_regular()
            } else {
                fs_error(&error, "The file")
            }
        })?;
        if !file.metadata().map_err(|error| fs_error(&error, "The file"))?.is_file() {
            return Err(not_regular());
        }
        confined(&file, confine)?;
        Ok((target, file))
    }

    /// A complete fresh observation, copying `range` and, into `sink`, the
    /// whole file. Detected change during it is `unstable` after two tries.
    pub fn observe(
        &self,
        place: &Place,
        range: Option<&Range>,
        mut sink: Option<&mut File>,
        confine: Option<&Confine>,
    ) -> Result<Observed, RpcError> {
        let max = u64::from(self.limits.file_observation_bytes);
        let name = place.entry.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_string();
        for _ in 0..2 {
            let (target, mut file) = self.opened(place, confine)?;
            let entry = platform::entry_id(&place.entry).map_err(|error| fs_error(&error, "The file"))?;
            let before = platform::stamp(&file).map_err(|error| fs_error(&error, "The file"))?;
            if before.length > max {
                return Err(limit("fileObservationBytes", self.limits.file_observation_bytes));
            }
            if let Some(sink) = sink.as_deref_mut() {
                sink.set_len(0).and_then(|()| sink.rewind()).map_err(|error| fs_error(&error, "Recovery storage"))?;
            }
            self.disk.reading(&target);
            let mut hasher = Hasher::default();
            let mut head = Vec::new();
            let mut staged = Vec::new();
            let mut total: u64 = 0;
            let mut buffer = vec![0; CHUNK];
            loop {
                let n = match file.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(fs_error(&error, "Reading the file")),
                };
                let bytes = &buffer[..n];
                hasher.update(bytes);
                if head.len() < SNIFF {
                    head.extend_from_slice(&bytes[..n.min(SNIFF - head.len())]);
                }
                if let Some(range) = range {
                    let start = range.offset.max(total);
                    let end = range
                        .offset
                        .saturating_add(u64::try_from(range.length).expect("usize fits u64"))
                        .min(total + u64::try_from(n).expect("usize fits u64"));
                    if start < end {
                        let from = usize::try_from(start - total).expect("within a chunk");
                        let to = usize::try_from(end - total).expect("within a chunk");
                        staged.extend_from_slice(&bytes[from..to]);
                    }
                }
                if let Some(sink) = sink.as_deref_mut() {
                    sink.write_all(bytes).map_err(|error| fs_error(&error, "Recovery storage"))?;
                }
                total += u64::try_from(n).expect("usize fits u64");
                if total > max {
                    return Err(limit("fileObservationBytes", self.limits.file_observation_bytes));
                }
            }
            self.hashed.fetch_add(total, Ordering::SeqCst);
            let after = platform::stamp(&file).map_err(|error| fs_error(&error, "The file"))?;
            let entry_after = platform::entry_id(&place.entry).ok();
            let target_after = self.disk.resolve(&place.entry).ok();
            if before == after
                && total == before.length
                && entry_after.as_ref() == Some(&entry)
                && target_after.as_ref() == Some(&target)
            {
                let key = self.key(&target)?;
                let sniff = sniff(&name, &head, total <= u64::try_from(SNIFF).expect("small"));
                return Ok(Observed {
                    target,
                    key,
                    stamp: after,
                    entry,
                    digest: hasher.finish(),
                    sniff,
                    range: staged,
                });
            }
        }
        Err(unstable())
    }

    /// A conflict naming the file's current revision when it can be seen.
    pub(super) fn conflict_now(&self, place: &Place) -> RpcError {
        match self.observe(place, None, None, None) {
            Ok(observed) => changed(Some(&self.mint(&observed))),
            Err(_) => changed(None),
        }
    }

    /// `file.read`: the range of the file at `expected`, and its version.
    /// A revision this incarnation minted is checked by metadata, so the
    /// file is hashed at most once per read and not at all for later ranges.
    pub fn read_range(
        &self,
        place: &Place,
        expected: &Revision,
        range: &Range,
        confine: Option<&Confine>,
    ) -> Result<(FileVersion, Vec<u8>), RpcError> {
        if let Some(minted) = self.minted(expected) {
            match self.read_minted(place, &minted, range, confine) {
                Ok(Some(bytes)) => {
                    let version =
                        version(&place.location, expected, &minted.stamp, &minted.entry, minted.digest, &minted.sniff);
                    return Ok((version, bytes));
                }
                Ok(None) => return Err(self.conflict_now(place)),
                Err(error) => return Err(error),
            }
        }
        let observed = self.observe(place, Some(range), None, confine)?;
        let revision = self.mint(&observed);
        if &revision != expected {
            return Err(changed(Some(&revision)));
        }
        within_file(range, observed.stamp.length)?;
        let version =
            version(&place.location, &revision, &observed.stamp, &observed.entry, observed.digest, &observed.sniff);
        Ok((version, observed.range))
    }

    /// The range of a file still exactly as `minted` recorded it, or `None`
    /// when its length, times, identity or target differ before or after.
    fn read_minted(
        &self,
        place: &Place,
        minted: &Minted,
        range: &Range,
        confine: Option<&Confine>,
    ) -> Result<Option<Vec<u8>>, RpcError> {
        let (target, mut file) = self.opened(place, confine)?;
        let same = |file: &File| -> Result<bool, RpcError> {
            let stamp = platform::stamp(file).map_err(|error| fs_error(&error, "The file"))?;
            let entry = platform::entry_id(&place.entry).ok();
            Ok(stamp == minted.stamp && entry.as_deref() == Some(minted.entry.as_str()))
        };
        if self.key(&target)? != minted.key || !same(&file)? {
            return Ok(None);
        }
        within_file(range, minted.stamp.length)?;
        let mut bytes = vec![0; range.length];
        file.seek(SeekFrom::Start(range.offset))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(|error| fs_error(&error, "Reading the file"))?;
        if !same(&file)? || self.disk.resolve(&place.entry).ok().as_deref() != Some(target.as_path()) {
            return Ok(None);
        }
        Ok(Some(bytes))
    }
}

fn within_file(range: &Range, length: u64) -> Result<(), RpcError> {
    let end = range.offset.checked_add(u64::try_from(range.length).expect("usize fits u64"));
    if end.is_none_or(|end| end > length) {
        return Err(RpcError::invalid_params(format!("The range ends beyond the file's {length} bytes")));
    }
    Ok(())
}

/// Whether two files hold exactly the same bytes.
pub fn same_bytes(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut left, mut right) = (vec![0; CHUNK], vec![0; CHUNK]);
    loop {
        let n = a.read(&mut left)?;
        if n == 0 {
            return Ok(b.read(&mut right[..1])? == 0);
        }
        b.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_come_from_the_first_bytes() {
        let plain = sniff("notes.md", b"abc", true);
        assert_eq!((plain.kind, plain.encoding, plain.line_endings), (FileKind::Text, EncodingHint::Utf8, None));
        assert_eq!(plain.media_type, "text/markdown");
        let bom = sniff("a.txt", b"\xef\xbb\xbfone\r\ntwo\r\n", true);
        assert_eq!((bom.encoding, bom.line_endings), (EncodingHint::Utf8Bom, Some(LineEndings::Crlf)));
        assert_eq!(sniff("a.txt", b"one\r\ntwo\n", true).line_endings, Some(LineEndings::Mixed));
        assert_eq!(sniff("a.txt", b"one\ntwo", true).line_endings, Some(LineEndings::Lf));
        let latin = sniff("a.txt", b"caf\xe9 au lait", true);
        assert_eq!((latin.kind, latin.encoding), (FileKind::Binary, EncodingHint::Unknown));
        assert_eq!(sniff("a.txt", "caf\u{e9}".as_bytes().split_last().unwrap().1, false).encoding, EncodingHint::Utf8);
        assert_eq!(sniff("v.mp4", b"\0\0\0 ftyp", true).kind, FileKind::Media);
    }
}
