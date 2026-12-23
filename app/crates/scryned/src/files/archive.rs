//! `file.archive` (protocol 0.4): the entries of a zip or tar archive,
//! plain or compressed with gzip, xz or zstd. The format comes from the
//! file's name, else from its first bytes. A zip's listing is its central
//! directory; a tar's is read as a stream, each entry's data skipped and
//! nothing extracted. A listing stops at [`ENTRIES`] entries or
//! [`DECOMPRESSED`] bytes, and the last few listings are kept by revision, so paging one reads the archive once.

use std::cell::Cell;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

use scryne_protocol::methods::{ArchiveEntry, EntryKind};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{FileVersion, Name, NameEncoding, Revision, Time, U64, base64url};
use serde_json::json;

use super::observe::{changed, version};
use super::{Files, Place, fs_error};
use crate::platform::{self, Stamp};

/// The most entries a listing holds; past it the listing is `truncated`.
pub const ENTRIES: usize = 100_000;

/// The largest window, in bytes, a compressed stream may need: xz's
/// dictionary or zstd's window. Archives made with ordinary settings need
/// at most 64 MiB.
const WINDOW: u64 = 128 * 1024 * 1024;

/// The most bytes a compressed stream is decompressed to for its listing;
/// past them the listing is `truncated`. A tar holds its entries' headers
/// between their data, so reaching an entry decompresses all before it.
const DECOMPRESSED: u64 = 4 * 1024 * 1024 * 1024;

/// Listings kept for paging.
const KEPT: usize = 4;

/// The year 10000 in seconds since 1970: later times are not written as
/// a protocol `Time`.
const LAST_SECOND: u64 = 253_402_300_800;

/// An archive's entries in archive order.
#[derive(Debug, Default)]
pub struct Listing {
    pub entries: Vec<ArchiveEntry>,
    /// The archive holds more than [`ENTRIES`] entries, or decompresses to
    /// more than [`DECOMPRESSED`] bytes.
    pub truncated: bool,
}

/// The listings of the last few archive revisions listed.
#[derive(Default)]
pub struct Listings(Mutex<VecDeque<(Revision, Arc<Listing>)>>);

impl Listings {
    fn get(&self, revision: &Revision) -> Option<Arc<Listing>> {
        let kept = self.0.lock().expect("listings lock");
        kept.iter().find(|(kept, _)| kept == revision).map(|(_, listing)| Arc::clone(listing))
    }

    fn keep(&self, revision: Revision, listing: Arc<Listing>) {
        let mut kept = self.0.lock().expect("listings lock");
        kept.retain(|(kept, _)| *kept != revision);
        if kept.len() >= KEPT {
            kept.pop_front();
        }
        kept.push_back((revision, listing));
    }
}

/// An archive format `file.archive` lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    Tar,
    TarGz,
    TarXz,
    TarZst,
}

impl Format {
    /// The format a file's name gives, ignoring case.
    pub fn by_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        [
            (".zip", Self::Zip),
            (".tar", Self::Tar),
            (".tar.gz", Self::TarGz),
            (".tgz", Self::TarGz),
            (".tar.xz", Self::TarXz),
            (".tar.zst", Self::TarZst),
        ]
        .into_iter()
        .find_map(|(suffix, format)| name.ends_with(suffix).then_some(format))
    }

    /// The format a file's first bytes give: a zip's local or end
    /// header, a compressed stream (taken to hold a tar), or a tar header's
    /// `ustar` magic.
    pub fn by_magic(head: &[u8]) -> Option<Self> {
        let starts = |magic: &[u8]| head.starts_with(magic);
        if starts(b"PK\x03\x04") || starts(b"PK\x05\x06") {
            Some(Self::Zip)
        } else if starts(&[0x1f, 0x8b]) {
            Some(Self::TarGz)
        } else if starts(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
            Some(Self::TarXz)
        } else if starts(&[0x28, 0xb5, 0x2f, 0xfd]) {
            Some(Self::TarZst)
        } else if head.get(257..262) == Some(b"ustar") {
            Some(Self::Tar)
        } else {
            None
        }
    }
}

fn unsupported(message: impl Into<String>) -> RpcError {
    RpcError::app(ErrorKind::Unsupported, message)
}

fn corrupt(error: &dyn std::fmt::Display) -> RpcError {
    RpcError::app(ErrorKind::Io, format!("The archive cannot be read: {error}"))
        .with_details(json!({"reason": "corrupt"}))
}

fn too_large() -> RpcError {
    unsupported("The archive needs more memory to decompress than the daemon allows")
}

fn unstable() -> RpcError {
    RpcError::app(ErrorKind::Unstable, "The archive changed while it was listed")
}

/// An entry's path as names: `/`-separated, empty and `.` parts dropped;
/// a part that is not UTF-8 is its raw bytes.
fn segments(path: &[u8]) -> Vec<Name> {
    path.split(|&byte| byte == b'/')
        .filter(|part| !part.is_empty() && *part != b".")
        .map(|part| match std::str::from_utf8(part) {
            Ok(text) => Name::utf8(text),
            Err(_) => Name { encoding: NameEncoding::UnixBytes, value: base64url(part) },
        })
        .collect()
}

/// Seconds since 1970 as a protocol time, when it is one.
fn time(seconds: u64) -> Option<Time> {
    (seconds < LAST_SECOND).then(|| Time::from_unix_millis(seconds * 1000))
}

/// Days from 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`), for years from 1970.
fn days(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = of_era * 365 + of_era / 4 - of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// A zip entry's time, which records no zone, read as UTC.
fn zip_time(at: zip::DateTime) -> Option<Time> {
    let (month, day) = (u64::from(at.month()), u64::from(at.day()));
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || at.year() < 1980 {
        return None;
    }
    let date = days(u64::from(at.year()), month, day);
    time(date * 86_400 + u64::from(at.hour()) * 3600 + u64::from(at.minute()) * 60 + u64::from(at.second()))
}

/// Up to `bound` entries of the zip in `file`, from its central directory.
fn zip_listing<R: Read + Seek>(file: R, bound: usize) -> Result<Listing, RpcError> {
    let archive = zip::ZipArchive::new(file).map_err(|error| match error {
        zip::result::ZipError::Io(error) => fs_error(&error, "Reading the archive"),
        other => corrupt(&other),
    })?;
    let mut listing = Listing { truncated: archive.len() > bound, ..Listing::default() };
    for index in 0..archive.len().min(bound) {
        let entry = archive.by_index_data(index).map_err(|error| corrupt(&error))?;
        let path = match entry.name() {
            Ok(name) => segments(name.as_bytes()),
            Err(_) => segments(entry.name_raw()),
        };
        if path.is_empty() {
            continue;
        }
        let kind = if entry.is_dir() {
            EntryKind::Directory
        } else if entry.is_symlink() {
            EntryKind::Symlink
        } else {
            EntryKind::File
        };
        let length = if kind == EntryKind::File { entry.size() } else { 0 };
        let modified_at = entry.last_modified().and_then(zip_time);
        listing.entries.push(ArchiveEntry { segments: path, kind, length: U64(length), modified_at });
    }
    Ok(listing)
}

/// A decompressed stream that fails once `left` bytes were read from it.
struct Budget<'a, R> {
    stream: R,
    left: &'a Cell<u64>,
}

impl<R: Read> Read for Budget<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.left.get();
        if left == 0 {
            return Err(io::Error::other("the archive decompresses to more than is read"));
        }
        let room = usize::try_from(left).unwrap_or(usize::MAX).min(buffer.len());
        let read = self.stream.read(&mut buffer[..room])?;
        self.left.set(left - u64::try_from(read).expect("usize fits u64"));
        Ok(read)
    }
}

/// [`tar_listing`] of a compressed tar, `truncated` after `most`
/// decompressed bytes.
fn compressed_listing<R: Read>(stream: R, bound: usize, guessed: bool, most: u64) -> Result<Listing, RpcError> {
    let left = Cell::new(most);
    let mut archive = tar::Archive::new(Budget { stream, left: &left });
    tar_listing(archive.entries(), bound, guessed, &|| left.get() == 0)
}

/// Up to `bound` entries of a tar's `entries`, fewer when an entry does not
/// read because the stream is `spent`. A first header that does
/// not read means the stream holds no tar: `unsupported` when only its
/// first bytes said it would, else `corrupt`.
fn tar_listing<R: Read>(
    entries: io::Result<tar::Entries<'_, R>>,
    bound: usize,
    guessed: bool,
    spent: &dyn Fn() -> bool,
) -> Result<Listing, RpcError> {
    let mut listing = Listing::default();
    let entries = entries.map_err(|error| fs_error(&error, "Reading the archive"))?;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) if spent() => {
                listing.truncated = true;
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::OutOfMemory => return Err(too_large()),
            Err(_) if guessed && listing.entries.is_empty() => return Err(unsupported("Not an archive")),
            Err(error) => return Err(corrupt(&error)),
        };
        let header = entry.header();
        let kind = match header.entry_type() {
            tar::EntryType::Regular | tar::EntryType::Continuous | tar::EntryType::GNUSparse => EntryKind::File,
            tar::EntryType::Directory => EntryKind::Directory,
            tar::EntryType::Symlink => EntryKind::Symlink,
            // Extension headers describe the entry after them.
            tar::EntryType::XGlobalHeader
            | tar::EntryType::XHeader
            | tar::EntryType::GNULongName
            | tar::EntryType::GNULongLink => continue,
            _ => EntryKind::Other,
        };
        let path = segments(&entry.path_bytes());
        if path.is_empty() {
            continue;
        }
        if listing.entries.len() == bound {
            listing.truncated = true;
            break;
        }
        let length = if kind == EntryKind::File { entry.size() } else { 0 };
        let modified_at = header.mtime().ok().and_then(time);
        listing.entries.push(ArchiveEntry { segments: path, kind, length: U64(length), modified_at });
    }
    Ok(listing)
}

/// Lists the archive in `file`, named `name`, up to `bound` entries:
/// `unsupported` when neither its name nor its first bytes give a format.
pub fn list<R: Read + Seek>(name: &str, file: R, bound: usize) -> Result<Listing, RpcError> {
    list_within(name, file, bound, DECOMPRESSED)
}

/// [`list`], decompressing at most `most` bytes.
fn list_within<R: Read + Seek>(name: &str, mut file: R, bound: usize, most: u64) -> Result<Listing, RpcError> {
    let read = |error: io::Error| fs_error(&error, "Reading the archive");
    let mut head = Vec::with_capacity(512);
    (&mut file).take(512).read_to_end(&mut head).map_err(read)?;
    file.seek(SeekFrom::Start(0)).map_err(read)?;
    let (format, guessed) = match Format::by_name(name) {
        Some(format) => (format, false),
        None => (Format::by_magic(&head).ok_or_else(|| unsupported("Not an archive of a known format"))?, true),
    };
    match format {
        Format::Zip => zip_listing(file, bound),
        Format::Tar => tar_listing(tar::Archive::new(file).entries_with_seek(), bound, guessed, &|| false),
        Format::TarGz => {
            compressed_listing(flate2::read::MultiGzDecoder::new(io::BufReader::new(file)), bound, guessed, most)
        }
        Format::TarXz => {
            let limit = u32::try_from(WINDOW / 1024).expect("the window bound fits u32 KiB");
            let decoder = lzma_rust2::XzReader::new_mem_limit(io::BufReader::new(file), true, limit);
            compressed_listing(decoder, bound, guessed, most)
        }
        Format::TarZst => {
            let decoder =
                ruzstd::decoding::StreamingDecoder::new_with_max_window_size(io::BufReader::new(file), WINDOW)
                    .map_err(|error| match error {
                        ruzstd::decoding::errors::FrameDecoderError::WindowSizeTooBig { .. } => too_large(),
                        _ if guessed => unsupported("Not an archive"),
                        other => corrupt(&other),
                    })?;
            compressed_listing(decoder, bound, guessed, most)
        }
    }
}

impl Files {
    /// `file.archive`: the archive's version, checked against `expected`,
    /// and its listing up to [`ENTRIES`] entries.
    pub fn archive(&self, place: &Place, expected: Option<&Revision>) -> Result<(FileVersion, Arc<Listing>), RpcError> {
        let (version, stamp) = self.current(place, expected)?;
        if let Some(listing) = self.archives.get(&version.revision) {
            return Ok((version, listing));
        }
        let (target, mut file) = self.opened(place, None)?;
        let same = |file: &File| platform::stamp(file).is_ok_and(|now| now == stamp);
        if !same(&file) {
            return Err(unstable());
        }
        self.disk.reading(&target);
        let name = place.entry.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let listing = list(name, &mut file, ENTRIES)?;
        if !same(&file) || self.disk.resolve(&place.entry).ok().as_deref() != Some(target.as_path()) {
            return Err(unstable());
        }
        let listing = Arc::new(listing);
        self.archives.keep(version.revision.clone(), Arc::clone(&listing));
        Ok((version, listing))
    }

    /// The file's current version and stamp: a revision this incarnation
    /// minted is checked by metadata, as `file.read` checks it; any other
    /// observation hashes the file, and conflicts unless it is `expected`.
    pub(crate) fn current(&self, place: &Place, expected: Option<&Revision>) -> Result<(FileVersion, Stamp), RpcError> {
        if let Some(revision) = expected
            && let Some(minted) = self.minted(revision)
        {
            let (target, file) = self.opened(place, None)?;
            let stamp = platform::stamp(&file).map_err(|error| fs_error(&error, "The file"))?;
            let entry = platform::entry_id(&place.entry).ok();
            if self.key(&target)? != minted.key || stamp != minted.stamp || entry.as_deref() != Some(&minted.entry) {
                return Err(self.conflict_now(place));
            }
            let version =
                version(&place.location, revision, &minted.stamp, &minted.entry, minted.digest, &minted.sniff);
            return Ok((version, stamp));
        }
        let observed = self.observe(place, None, None, None)?;
        let revision = self.mint(&observed);
        if expected.is_some_and(|expected| *expected != revision) {
            return Err(changed(Some(&revision)));
        }
        let version =
            version(&place.location, &revision, &observed.stamp, &observed.entry, observed.digest, &observed.sniff);
        Ok((version, observed.stamp))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_decides_before_the_first_bytes() {
        assert_eq!(Format::by_name("a.ZIP"), Some(Format::Zip));
        assert_eq!(Format::by_name("a.tar"), Some(Format::Tar));
        assert_eq!(Format::by_name("a.tar.gz"), Some(Format::TarGz));
        assert_eq!(Format::by_name("a.tgz"), Some(Format::TarGz));
        assert_eq!(Format::by_name("a.tar.xz"), Some(Format::TarXz));
        assert_eq!(Format::by_name("a.tar.zst"), Some(Format::TarZst));
        assert_eq!(Format::by_name("a.gz"), None);
        assert_eq!(Format::by_magic(b"PK\x03\x04rest"), Some(Format::Zip));
        assert_eq!(Format::by_magic(b"PK\x05\x06"), Some(Format::Zip), "an empty zip");
        assert_eq!(Format::by_magic(&[0x1f, 0x8b, 8]), Some(Format::TarGz));
        assert_eq!(Format::by_magic(b"\xfd7zXZ\0"), Some(Format::TarXz));
        assert_eq!(Format::by_magic(&[0x28, 0xb5, 0x2f, 0xfd]), Some(Format::TarZst));
        let mut tar = vec![0; 512];
        tar[257..262].copy_from_slice(b"ustar");
        assert_eq!(Format::by_magic(&tar), Some(Format::Tar));
        assert_eq!(Format::by_magic(b"plain text"), None);
    }

    #[test]
    fn paths_become_names_and_times_stay_in_range() {
        let names = segments(b"./docs//a\xffb/c.md");
        assert_eq!(names[0], Name::utf8("docs"));
        assert_eq!(names[1].encoding, NameEncoding::UnixBytes);
        assert_eq!(names[2], Name::utf8("c.md"));
        assert_eq!(segments(b"./"), Vec::<Name>::new());
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 3, 1), 11_017);
        assert_eq!(days(2026, 12, 19), 20_806);
        assert_eq!(time(0).unwrap().as_str(), "1970-01-01T00:00:00.000Z");
        assert_eq!(time(LAST_SECOND), None);
        let at = zip::DateTime::from_date_and_time(2026, 12, 19, 10, 30, 2).unwrap();
        assert_eq!(zip_time(at).unwrap().as_str(), "2026-12-19T10:30:02.000Z");
    }

    #[test]
    fn a_compressed_tar_stops_after_so_many_decompressed_bytes() {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, size) in [("small", 10), ("huge", 5_000_000), ("after", 10)] {
            let mut header = tar::Header::new_ustar();
            header.set_size(size);
            header.set_cksum();
            builder.append_data(&mut header, name, io::repeat(0).take(size)).unwrap();
        }
        let bytes = builder.into_inner().unwrap().finish().unwrap();
        let stopped = list_within("a.tgz", io::Cursor::new(&bytes), 9, 1_000_000).unwrap();
        let names: Vec<&str> = stopped.entries.iter().map(|entry| entry.segments[0].value.as_str()).collect();
        assert_eq!((names, stopped.truncated), (vec!["small", "huge"], true), "what was read is listed");
        let all = list_within("a.tgz", io::Cursor::new(&bytes), 9, 10_000_000).unwrap();
        assert_eq!((all.entries.len(), all.truncated), (3, false));
    }

    #[test]
    fn a_tar_stops_at_its_bound() {
        let mut builder = tar::Builder::new(Vec::new());
        for n in 0..5 {
            let mut header = tar::Header::new_ustar();
            header.set_size(1);
            header.set_mtime(86_400);
            header.set_cksum();
            builder.append_data(&mut header, format!("f{n}"), &b"x"[..]).unwrap();
        }
        let bytes = builder.into_inner().unwrap();
        let listing = list("a.tar", io::Cursor::new(&bytes), 3).unwrap();
        assert_eq!((listing.entries.len(), listing.truncated), (3, true));
        assert_eq!(listing.entries[2].modified_at.as_ref().unwrap().as_str(), "1970-01-02T00:00:00.000Z");
        let all = list("a.tar", io::Cursor::new(&bytes), 5).unwrap();
        assert_eq!((all.entries.len(), all.truncated), (5, false));
        assert_eq!(list("notes.txt", io::Cursor::new(b"hello"), 5).unwrap_err().kind(), Some(ErrorKind::Unsupported));
    }
}
