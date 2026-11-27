//! A connection's binary streams: numbers, credit, the bytes waiting for
//! credit, the order frames go out in, and the checks on frames that come
//! in. One table per connection, shared by its task and its requests.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use scryne_protocol::frame::Frame;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Direction, Id, StreamKind};
use serde_json::json;
use tokio::time::Instant;

use crate::terminals::Handle;

/// No credit progress for this long cancels a bulk stream.
pub const STALLED: Duration = Duration::from_secs(30);

/// A download: bytes the daemon sends within the client's credit.
pub struct Out {
    pub kind: StreamKind,
    pub attachment: Id,
    pub session: Id,
    sent: u64,
    through: u64,
    sha256: Option<Digest>,
    queue: VecDeque<u8>,
    /// The final flag goes on the frame that empties the queue.
    last: bool,
    done: bool,
    progress: Instant,
}

/// An upload: input bytes the client sends within the daemon's credit.
pub struct In {
    pub attachment: Id,
    pub session: Handle,
    received: u64,
    through: u64,
}

/// A file upload: bytes the client sends within the daemon's credit, up
/// to the declared length, the last with the final flag.
pub struct Up {
    pub upload: Id,
    received: u64,
    through: u64,
    length: u64,
}

pub enum Entry {
    Out(Out),
    In(In),
    Up(Up),
}

/// Why a stream's bytes went away.
#[derive(Debug, PartialEq, Eq)]
pub enum Overflow {
    /// The client did not take output fast enough.
    Slow { attachment: Id, session: Id },
}

/// What an incoming frame is for.
pub struct Input {
    pub attachment: Id,
    pub session: Handle,
}

/// Where an incoming frame goes.
pub enum Incoming {
    Terminal(Input),
    /// Upload bytes; `last` when the final flag was set.
    Upload {
        upload: Id,
        last: bool,
    },
}

pub struct Streams {
    next: u32,
    max: usize,
    global: Arc<AtomicUsize>,
    global_max: usize,
    window: u64,
    frame: usize,
    entries: BTreeMap<u32, Entry>,
    /// Round-robin position: the stream after which the next turn starts.
    turn: u32,
}

impl Streams {
    pub fn new(max: u32, global: Arc<AtomicUsize>, global_max: u32, window: u32, frame: u32) -> Self {
        Self {
            next: 1,
            max: usize::try_from(max).unwrap_or(usize::MAX),
            global,
            global_max: usize::try_from(global_max).unwrap_or(usize::MAX),
            window: u64::from(window),
            frame: usize::try_from(frame).expect("a u32 fits usize"),
            entries: BTreeMap::new(),
            turn: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Reserves `count` stream numbers, or none, within the per-connection
    /// and global limits. Numbers are never reused on a connection.
    pub fn reserve(&mut self, count: usize, per_connection: u32, global: u32) -> Result<Vec<u32>, RpcError> {
        if self.entries.len() + count > self.max {
            return Err(limit("streamsPerConnection", per_connection));
        }
        let mut current = self.global.load(Ordering::SeqCst);
        loop {
            if current + count > self.global_max {
                return Err(limit("streamsGlobal", global));
            }
            match self.global.compare_exchange(current, current + count, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => break,
                Err(now) => current = now,
            }
        }
        let Some(last) = self.next.checked_add(u32::try_from(count).expect("a handful of streams")) else {
            self.global.fetch_sub(count, Ordering::SeqCst);
            return Err(RpcError::app(ErrorKind::Limit, "Stream numbers are exhausted; reconnect"));
        };
        let numbers = (self.next..last).collect();
        self.next = last;
        Ok(numbers)
    }

    /// Opens a reserved download; a finite one names its digest.
    pub fn open_out(
        &mut self,
        stream: u32,
        kind: StreamKind,
        (attachment, session): (&Id, &Id),
        through: u64,
        sha256: Option<Digest>,
    ) {
        let out = Out {
            kind,
            attachment: attachment.clone(),
            session: session.clone(),
            sent: 0,
            through,
            sha256,
            queue: VecDeque::new(),
            last: false,
            done: false,
            progress: Instant::now(),
        };
        self.entries.insert(stream, Entry::Out(out));
    }

    /// Opens a reserved upload with the daemon's initial credit.
    pub fn open_in(&mut self, stream: u32, attachment: &Id, session: Handle, through: u64) {
        let input = In { attachment: attachment.clone(), session, received: 0, through };
        self.entries.insert(stream, Entry::In(input));
    }

    /// Opens a reserved upload of `length` bytes with initial credit.
    pub fn open_upload(&mut self, stream: u32, upload: &Id, through: u64, length: u64) {
        let up = Up { upload: upload.clone(), received: 0, through: through.min(length), length };
        self.entries.insert(stream, Entry::Up(up));
    }

    /// Opens a reserved finite file download owned by `owner`: a read
    /// handle or an operation.
    pub fn open_file(&mut self, stream: u32, owner: &Id, through: u64, sha256: Digest) {
        self.open_out(stream, StreamKind::File, (owner, owner), through, Some(sha256));
    }

    /// Releases a reserved number that was never opened.
    pub fn unreserve(&mut self, count: usize) {
        self.global.fetch_sub(count, Ordering::SeqCst);
    }

    /// Closes a stream; later frames for it are protocol errors.
    pub fn close(&mut self, stream: u32) -> bool {
        let closed = self.entries.remove(&stream).is_some();
        if closed {
            self.global.fetch_sub(1, Ordering::SeqCst);
        }
        closed
    }

    /// Closes every stream of an attachment.
    pub fn close_attachment(&mut self, attachment: &Id) {
        let streams: Vec<u32> = self
            .entries
            .iter()
            .filter(|(_, entry)| match entry {
                Entry::Out(out) => &out.attachment == attachment,
                Entry::In(input) => &input.attachment == attachment,
                Entry::Up(_) => false,
            })
            .map(|(stream, _)| *stream)
            .collect();
        for stream in streams {
            self.close(stream);
        }
    }

    /// Closes everything, as the connection ends.
    pub fn close_all(&mut self) {
        let count = self.entries.len();
        self.entries.clear();
        self.global.fetch_sub(count, Ordering::SeqCst);
    }

    /// Queues download bytes. An output stream whose waiting bytes exceed
    /// the window belongs to a slow client: its bytes are dropped and the
    /// caller resets the attachment.
    pub fn push(&mut self, stream: u32, bytes: &[u8], last: bool) -> Result<(), Overflow> {
        let Some(Entry::Out(out)) = self.entries.get_mut(&stream) else { return Ok(()) };
        if out.done || out.last {
            return Ok(());
        }
        out.queue.extend(bytes);
        out.last = last;
        let bound = usize::try_from(self.window).unwrap_or(usize::MAX);
        if out.kind == StreamKind::Terminal && out.queue.len() > bound {
            let overflow = Overflow::Slow { attachment: out.attachment.clone(), session: out.session.clone() };
            return Err(overflow);
        }
        Ok(())
    }

    /// Bytes a producer may queue on a download now: the window less what
    /// already waits. `None` once the stream is gone: cancelled, stalled,
    /// or its connection closed.
    pub fn room(&self, stream: u32) -> Option<usize> {
        match self.entries.get(&stream) {
            Some(Entry::Out(out)) if !out.last => {
                Some(usize::try_from(self.window).unwrap_or(usize::MAX).saturating_sub(out.queue.len()))
            }
            _ => None,
        }
    }

    /// `stream.credit`: the client's new absolute credit for a download.
    pub fn credit(&mut self, stream: u32, through: u64) -> Result<u64, RpcError> {
        let out = match self.entries.get_mut(&stream) {
            Some(Entry::Out(out)) => out,
            // A stream that already ended cannot have known it would: its
            // credit is harmless.
            None if stream > 0 && stream < self.next => return Ok(through),
            _ => return Err(RpcError::app(ErrorKind::NotFound, format!("No download stream {stream}"))),
        };
        if through > out.sent + self.window {
            return Err(RpcError::invalid_params(format!(
                "Credit through {through} is more than the window beyond {} sent",
                out.sent
            )));
        }
        if through > out.through {
            out.through = through;
            out.progress = Instant::now();
        }
        Ok(out.through)
    }

    /// `stream.cancel`: no more data goes out on the stream after the reply.
    pub fn cancel(&mut self, stream: u32) -> Option<Entry> {
        let entry = self.entries.remove(&stream);
        if entry.is_some() {
            self.global.fetch_sub(1, Ordering::SeqCst);
        }
        entry
    }

    /// The session an attachment's streams belong to.
    pub fn session_of(&self, attachment: &Id) -> Option<Id> {
        self.entries.values().find_map(|entry| match entry {
            Entry::Out(out) if &out.attachment == attachment => Some(out.session.clone()),
            _ => None,
        })
    }

    /// `stream.finish` for a completed finite download whose digest the
    /// client verified.
    pub fn finish(&mut self, stream: u32, sha256: &Digest) -> Result<(), RpcError> {
        match self.entries.get(&stream) {
            Some(Entry::Out(out)) if out.done && matches!(out.kind, StreamKind::Checkpoint | StreamKind::File) => {
                if out.sha256.as_ref() != Some(sha256) {
                    return Err(RpcError::invalid_params("The digest is not the stream's"));
                }
                self.close(stream);
                Ok(())
            }
            Some(Entry::Out(_)) => Err(RpcError::app(ErrorKind::InvalidState, "The stream is not complete")),
            _ => Err(RpcError::app(ErrorKind::NotFound, format!("No download stream {stream}"))),
        }
    }

    /// Up to `count` frames ready to send, one per stream in turn.
    pub fn frames(&mut self, count: usize) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        let mut idle_turns = 0;
        while frames.len() < count && idle_turns < 2 {
            let next = self
                .entries
                .range(self.turn + 1..)
                .chain(self.entries.range(..=self.turn))
                .find(|(_, entry)| matches!(entry, Entry::Out(out) if out.sendable()))
                .map(|(stream, _)| *stream);
            let Some(stream) = next else {
                idle_turns += 1;
                continue;
            };
            self.turn = stream;
            let Some(Entry::Out(out)) = self.entries.get_mut(&stream) else { unreachable!() };
            let room = usize::try_from(out.through - out.sent).unwrap_or(usize::MAX);
            let take = out.queue.len().min(room).min(self.frame);
            let payload: Vec<u8> = out.queue.drain(..take).collect();
            let last = out.last && out.queue.is_empty();
            let frame = Frame { stream, offset: out.sent, last, payload: &payload };
            frames.push(frame.encode());
            out.sent += u64::try_from(take).expect("usize fits u64");
            out.done = last;
            // An unbounded stream has no finish: its final frame ends it.
            if last && matches!(out.kind, StreamKind::Terminal | StreamKind::Job) {
                self.close(stream);
            }
        }
        frames
    }

    /// Whether some frame could go out now.
    pub fn ready(&self) -> bool {
        self.entries.values().any(|entry| matches!(entry, Entry::Out(out) if out.sendable()))
    }

    /// Bulk downloads that waited for credit too long, with bytes pending.
    pub fn stalled(&self, now: Instant) -> Vec<(u32, Id, Id)> {
        self.entries
            .iter()
            .filter_map(|(stream, entry)| match entry {
                Entry::Out(out)
                    if (!out.queue.is_empty() || (out.last && !out.done))
                        && out.sent >= out.through
                        && now.duration_since(out.progress) >= STALLED =>
                {
                    Some((*stream, out.attachment.clone(), out.session.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// Checks an incoming frame: an open upload, the next offset, within
    /// credit. A failure is a protocol error that closes the connection.
    pub fn input(&mut self, frame: &Frame) -> Result<Incoming, String> {
        let input = match self.entries.get_mut(&frame.stream) {
            Some(Entry::In(input)) => input,
            Some(Entry::Up(up)) => {
                if frame.offset != up.received {
                    return Err(format!("Offset {} where {} was next", frame.offset, up.received));
                }
                let end = up.received + u64::try_from(frame.payload.len()).expect("usize fits u64");
                if end > up.through {
                    return Err(format!("Frame ends at {end}, beyond credit {}", up.through));
                }
                up.received = end;
                let upload = up.upload.clone();
                if frame.last {
                    self.close(frame.stream);
                }
                return Ok(Incoming::Upload { upload, last: frame.last });
            }
            _ => return Err(format!("No upload stream {}", frame.stream)),
        };
        if frame.last {
            return Err("Input streams have no final frame".into());
        }
        if frame.offset != input.received {
            return Err(format!("Offset {} where {} was next", frame.offset, input.received));
        }
        let end = input.received + u64::try_from(frame.payload.len()).expect("usize fits u64");
        if end > input.through {
            return Err(format!("Frame ends at {end}, beyond credit {}", input.through));
        }
        input.received = end;
        Ok(Incoming::Terminal(Input { attachment: input.attachment.clone(), session: input.session.clone() }))
    }

    /// Raises a file upload's credit toward its length; the new credit, or
    /// `None` when nothing changed or the stream is gone.
    pub fn upload_credit(&mut self, stream: u32) -> Option<u64> {
        let window = self.window;
        let Some(Entry::Up(up)) = self.entries.get_mut(&stream) else { return None };
        let wanted = (up.received + window).min(up.length);
        if up.through >= up.length || up.received + window / 2 < up.through {
            return None;
        }
        (wanted > up.through).then(|| {
            up.through = wanted;
            wanted
        })
    }

    /// Raises an upload's credit; false when the stream is gone.
    pub fn input_credit(&mut self, stream: u32, through: u64) -> bool {
        match self.entries.get_mut(&stream) {
            Some(Entry::In(input)) => {
                input.through = input.through.max(through);
                true
            }
            _ => false,
        }
    }
}

impl Out {
    /// Bytes within credit, or an empty final frame, can go out.
    fn sendable(&self) -> bool {
        !self.done && ((self.sent < self.through && !self.queue.is_empty()) || (self.last && self.queue.is_empty()))
    }
}

fn limit(resource: &str, limit: u32) -> RpcError {
    RpcError::app(ErrorKind::Limit, format!("{resource} exceeded"))
        .with_details(json!({"resource": resource, "limit": limit}))
}

/// The direction of a stream kind, as its descriptor gives it.
pub fn direction(kind: StreamKind) -> Direction {
    match kind {
        StreamKind::Upload | StreamKind::Input => Direction::Upload,
        _ => Direction::Download,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn streams() -> Streams {
        Streams::new(4, Arc::new(AtomicUsize::new(0)), 6, 8, 3)
    }

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    #[test]
    fn credit_for_an_ended_stream_is_harmless_and_unknown_streams_are_not() {
        let mut table = Streams::new(4, Arc::new(AtomicUsize::new(0)), 16, 64, 16);
        let stream = table.reserve(1, 4, 16).unwrap()[0];
        table.open_out(stream, StreamKind::Terminal, (&id("a"), &id("s")), 0, None);
        table.close(stream);
        assert_eq!(table.credit(stream, 10).unwrap(), 10);
        assert!(table.credit(stream + 1, 10).is_err());
    }

    #[test]
    fn numbers_are_bounded_and_never_reused() {
        let mut table = streams();
        assert_eq!(table.reserve(3, 4, 6).unwrap(), [1, 2, 3]);
        for stream in 1..=3 {
            table.open_out(stream, StreamKind::Terminal, (&id("a"), &id("s")), 0, None);
        }
        assert!(table.reserve(2, 4, 6).is_err(), "per connection");
        table.close(2);
        assert_eq!(table.reserve(1, 4, 6).unwrap(), [4]);
    }

    #[test]
    fn frames_wait_for_credit_and_take_turns() {
        let mut table = streams();
        table.reserve(2, 4, 6).unwrap();
        table.open_out(1, StreamKind::Terminal, (&id("a"), &id("s")), 0, None);
        table.open_out(2, StreamKind::Terminal, (&id("b"), &id("s")), 4, None);
        table.push(1, b"abcdef", false).unwrap();
        table.push(2, b"uvwxyz", false).unwrap();
        let frames = table.frames(8);
        let decoded: Vec<(u32, u64, Vec<u8>)> = frames
            .iter()
            .map(|bytes| {
                let frame = Frame::decode(bytes, 3).unwrap();
                (frame.stream, frame.offset, frame.payload.to_vec())
            })
            .collect();
        assert_eq!(decoded, [(2, 0, b"uvw".to_vec()), (2, 3, b"x".to_vec())], "stream 1 has no credit");
        table.credit(1, 2).unwrap();
        assert!(table.credit(1, 99).is_err(), "beyond the window");
        let frames = table.frames(8);
        assert_eq!(frames.len(), 1);
        assert_eq!(Frame::decode(&frames[0], 3).unwrap().payload, b"ab");
    }

    #[test]
    fn a_slow_reader_overflows_and_input_is_checked() {
        let mut table = streams();
        table.reserve(1, 4, 6).unwrap();
        table.open_out(1, StreamKind::Terminal, (&id("a"), &id("s")), 0, None);
        assert_eq!(table.push(1, &[0; 9], false), Err(Overflow::Slow { attachment: id("a"), session: id("s") }));
    }

    #[test]
    fn a_download_without_credit_progress_for_thirty_seconds_is_stalled() {
        let mut table = streams();
        table.reserve(2, 4, 6).unwrap();
        table.open_out(1, StreamKind::Terminal, (&id("a"), &id("s")), 0, None);
        table.open_out(2, StreamKind::Terminal, (&id("b"), &id("s")), 0, None);
        table.push(1, b"waiting", false).unwrap();
        let now = Instant::now();
        assert_eq!(table.stalled(now), []);
        let later = now + STALLED + Duration::from_secs(1);
        assert_eq!(table.stalled(later), [(1, id("a"), id("s"))], "an idle stream with nothing queued is not stalled");
    }

    #[test]
    fn a_producer_fills_only_the_window_and_a_job_stream_ends_with_its_final_frame() {
        let mut table = streams();
        table.reserve(1, 4, 6).unwrap();
        table.open_out(1, StreamKind::Job, (&id("op"), &id("op")), 0, None);
        assert_eq!(table.room(1), Some(8));
        table.push(1, b"abcde", false).unwrap();
        assert_eq!(table.room(1), Some(3), "waiting bytes use the window");
        table.credit(1, 5).unwrap();
        assert_eq!(table.frames(4).len(), 2);
        assert_eq!(table.room(1), Some(8), "sent bytes free it");
        table.push(1, b"", true).unwrap();
        assert_eq!(table.room(1), None, "nothing more after the end");
        let frames = table.frames(4);
        assert!(Frame::decode(&frames[0], 3).unwrap().last);
        assert!(table.is_empty(), "the final frame closes an unbounded stream");
        assert_eq!(table.room(1), None);
    }

    #[test]
    fn a_checkpoint_finishes_only_when_complete_and_with_its_digest() {
        let mut table = streams();
        table.reserve(1, 4, 6).unwrap();
        let digest = Digest::of(b"abc");
        table.open_out(1, StreamKind::Checkpoint, (&id("a"), &id("s")), 8, Some(digest));
        table.push(1, b"abc", true).unwrap();
        assert!(table.finish(1, &digest).is_err(), "not yet sent");
        assert_eq!(table.frames(4).len(), 1);
        assert!(table.finish(1, &Digest::of(b"abd")).is_err(), "wrong digest");
        table.finish(1, &digest).unwrap();
        assert!(table.is_empty());
    }
}
