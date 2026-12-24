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
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::memory::{Charge, Kind, Memory};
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
    /// When the client last gave credit, or used up what it had given.
    progress: Instant,
    /// The queued bytes, charged to daemon memory.
    charge: Charge,
    /// A checkpoint's `checkpointBytesGlobal` charge, held until the
    /// stream closes.
    held: Option<Charge>,
    /// The response that introduces the stream has been queued: nothing is
    /// sent on it before.
    announced: bool,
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

/// Why bytes were not queued.
#[derive(Debug, PartialEq, Eq)]
pub enum Overflow {
    /// The client did not take output fast enough, or its connection's
    /// queue or daemon memory has no room for it: the viewer is shed.
    Slow { attachment: Id, session: Id },
    /// No room for a producer's bytes now; nothing was queued.
    Full,
}

/// The memory a connection's queued bytes may take: its queue, shared by
/// events and stream bytes, of which bulk stream bytes may not use the
/// control reserve; and the daemon's memory account.
pub struct Budget {
    pub memory: Arc<Memory>,
    pub queue: usize,
    pub reserve: usize,
    /// Event bytes queued on the connection.
    pub events: Arc<AtomicUsize>,
    /// Stream bytes queued on the connection.
    pub bulk: Arc<AtomicUsize>,
}

impl Budget {
    /// A budget that never refuses, for tests of other parts.
    pub fn unlimited() -> Self {
        Self {
            memory: Memory::unlimited(),
            queue: usize::MAX,
            reserve: 0,
            events: Arc::new(AtomicUsize::new(0)),
            bulk: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Bulk bytes the connection's queue has room for now.
    fn room(&self) -> usize {
        let bulk = self.bulk.load(Ordering::SeqCst);
        let events = self.events.load(Ordering::SeqCst);
        let bulk_room = self.queue.saturating_sub(self.reserve).saturating_sub(bulk);
        bulk_room.min(self.queue.saturating_sub(bulk + events))
    }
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
    budget: Budget,
}

/// The memory a stream kind's bytes are charged as: terminal output for a
/// viewer is running traffic; a producer's bytes are new work.
fn charge_kind(kind: StreamKind) -> Kind {
    if kind == StreamKind::Terminal { Kind::Traffic } else { Kind::Admit }
}

fn u64_of(n: usize) -> u64 {
    u64::try_from(n).expect("usize fits u64")
}

impl Streams {
    pub fn new(max: u32, global: Arc<AtomicUsize>, global_max: u32, window: u32, frame: u32) -> Self {
        Self::with_budget(max, global, global_max, window, frame, Budget::unlimited())
    }

    /// As [`Self::new`], with queued bytes bounded by `budget`.
    pub fn with_budget(
        max: u32,
        global: Arc<AtomicUsize>,
        global_max: u32,
        window: u32,
        frame: u32,
        budget: Budget,
    ) -> Self {
        Self {
            budget,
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

    /// Removes an entry, releasing its stream number and queued bytes.
    fn remove(&mut self, stream: u32) -> Option<Entry> {
        let entry = self.entries.remove(&stream)?;
        self.global.fetch_sub(1, Ordering::SeqCst);
        if let Entry::Out(out) = &entry {
            self.budget.bulk.fetch_sub(out.queue.len(), Ordering::SeqCst);
        }
        Some(entry)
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
            charge: self.budget.memory.empty(),
            held: None,
            announced: false,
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
        self.remove(stream).is_some()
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
        let streams: Vec<u32> = self.entries.keys().copied().collect();
        for stream in streams {
            self.remove(stream);
        }
    }

    /// Queues download bytes within the stream's window, the connection's
    /// queue and daemon memory. Terminal output that does not fit belongs to
    /// a slow client: it is not queued and the caller resets the
    /// attachment. A producer's bytes that do not fit wait (`Full`).
    pub fn push(&mut self, stream: u32, bytes: &[u8], last: bool) -> Result<(), Overflow> {
        let room = self.budget.room();
        let window = usize::try_from(self.window).unwrap_or(usize::MAX);
        let Some(Entry::Out(out)) = self.entries.get_mut(&stream) else { return Ok(()) };
        if out.done || out.last {
            return Ok(());
        }
        let terminal = out.kind == StreamKind::Terminal;
        let fits = (!terminal || out.queue.len() + bytes.len() <= window) && bytes.len() <= room;
        if !fits || !out.charge.grow(u64_of(bytes.len()), charge_kind(out.kind)) {
            if terminal {
                return Err(Overflow::Slow { attachment: out.attachment.clone(), session: out.session.clone() });
            }
            return Err(Overflow::Full);
        }
        out.queue.extend(bytes);
        out.last = last;
        self.budget.bulk.fetch_add(bytes.len(), Ordering::SeqCst);
        Ok(())
    }

    /// Whether the connection's queue has room for `length` more bulk
    /// bytes now; a refusal with `connectionQueueBytes` otherwise.
    pub fn fits(&self, length: usize) -> Result<(), RpcError> {
        if length > self.budget.room() {
            let limit = u32::try_from(self.budget.queue).unwrap_or(u32::MAX);
            return Err(self::limit("connectionQueueBytes", limit));
        }
        Ok(())
    }

    /// Queues the whole of a finite download whose memory the caller
    /// already charged (`charge`, and `held` for a checkpoint's global
    /// account), or refuses it when the connection's queue has no room.
    pub fn push_charged(
        &mut self,
        stream: u32,
        bytes: &[u8],
        charge: Charge,
        held: Option<Charge>,
    ) -> Result<(), RpcError> {
        self.fits(bytes.len())?;
        let Some(Entry::Out(out)) = self.entries.get_mut(&stream) else { return Ok(()) };
        out.charge.absorb(charge);
        out.held = held;
        out.queue.extend(bytes);
        out.last = true;
        self.budget.bulk.fetch_add(bytes.len(), Ordering::SeqCst);
        Ok(())
    }

    /// Bytes a producer may queue on a download now: the window less what
    /// already waits. `None` once the stream is gone: cancelled, stalled,
    /// or its connection closed.
    pub fn room(&self, stream: u32) -> Option<usize> {
        match self.entries.get(&stream) {
            Some(Entry::Out(out)) if !out.last => {
                let window = usize::try_from(self.window).unwrap_or(usize::MAX).saturating_sub(out.queue.len());
                let memory = self.budget.memory.available(charge_kind(out.kind));
                let memory = usize::try_from(memory).unwrap_or(usize::MAX);
                Some(window.min(self.budget.room()).min(memory))
            }
            _ => None,
        }
    }

    /// The responses introducing these streams are queued: their data may
    /// follow.
    pub fn announce(&mut self, streams: &[u32]) {
        for stream in streams {
            if let Some(Entry::Out(out)) = self.entries.get_mut(stream) {
                out.announced = true;
            }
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
        // A client credits only a stream it has been told of.
        out.announced = true;
        if through > out.through {
            out.through = through;
            out.progress = Instant::now();
        }
        Ok(out.through)
    }

    /// `stream.cancel`: no more data goes out on the stream after the reply.
    pub fn cancel(&mut self, stream: u32) -> Option<Entry> {
        self.remove(stream)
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
            out.charge.shrink(u64_of(take));
            self.budget.bulk.fetch_sub(take, Ordering::SeqCst);
            let last = out.last && out.queue.is_empty();
            let frame = Frame { stream, offset: out.sent, last, payload: &payload };
            frames.push(frame.encode());
            out.sent += u64::try_from(take).expect("usize fits u64");
            if out.sent >= out.through {
                // The client's time to give more starts now, however long
                // the stream was quiet before.
                out.progress = Instant::now();
            }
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
        self.announced
            && !self.done
            && ((self.sent < self.through && !self.queue.is_empty()) || (self.last && self.queue.is_empty()))
    }
}

/// The download streams a response introduces: the `stream` of every
/// stream descriptor in it.
pub fn introduced(value: &Value, into: &mut Vec<u32>) {
    match value {
        Value::Object(map) => {
            if map.get("direction").and_then(Value::as_str) == Some("download")
                && let Some(stream) = map.get("stream").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
            {
                into.push(stream);
            }
            map.values().for_each(|value| introduced(value, into));
        }
        Value::Array(items) => items.iter().for_each(|value| introduced(value, into)),
        _ => {}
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
    fn a_response_introduces_the_download_streams_it_describes() {
        let result = json!({"attachmentId": "a", "checkpoint": {"stream": 3, "direction": "download"},
            "input": {"stream": 5, "direction": "upload"}, "operation": {"output": {"stream": 7, "direction": "download"}}});
        let mut streams = Vec::new();
        introduced(&result, &mut streams);
        streams.sort_unstable();
        assert_eq!(streams, [3, 7]);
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
        assert!(table.frames(8).is_empty(), "nothing goes before the response that introduces the streams");
        table.announce(&[1, 2]);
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

    /// A table on a 100-byte queue keeping 30 for control messages, on a
    /// 1,000-byte memory account keeping 100.
    fn budgeted() -> (Streams, Arc<Memory>, Arc<AtomicUsize>) {
        let memory = Memory::new("daemonMemoryBytes", 1000, 100);
        let events = Arc::new(AtomicUsize::new(0));
        let budget = Budget {
            memory: Arc::clone(&memory),
            queue: 100,
            reserve: 30,
            events: Arc::clone(&events),
            bulk: Arc::new(AtomicUsize::new(0)),
        };
        (Streams::with_budget(8, Arc::new(AtomicUsize::new(0)), 8, 1000, 1000, budget), memory, events)
    }

    #[test]
    fn bulk_bytes_count_against_the_connection_queue_and_leave_the_control_reserve() {
        let (mut table, memory, events) = budgeted();
        table.reserve(2, 8, 8).unwrap();
        table.open_out(1, StreamKind::File, (&id("r"), &id("r")), 1000, None);
        table.open_out(2, StreamKind::Terminal, (&id("a"), &id("s")), 1000, None);
        table.announce(&[1, 2]);
        table.push(1, &[1; 60], false).unwrap();
        assert_eq!(memory.used(), 60, "queued bytes are charged to daemon memory");
        assert_eq!(table.push(1, &[1; 11], false), Err(Overflow::Full), "70 of 100 are for bulk; a producer waits");
        assert_eq!(table.push(2, &[1; 11], false), Err(Overflow::Slow { attachment: id("a"), session: id("s") }));
        let refused = table.fits(11).unwrap_err();
        assert_eq!(refused.data.unwrap().details.unwrap()["resource"], "connectionQueueBytes");
        events.store(35, Ordering::SeqCst);
        assert!(table.fits(6).is_err(), "events and bulk share the queue");
        assert!(table.fits(5).is_ok());
        events.store(0, Ordering::SeqCst);
        assert_eq!(table.frames(4).len(), 1);
        assert_eq!(memory.used(), 0, "sent bytes are released");
        table.push(1, &[1; 70], false).unwrap();
        table.close_all();
        assert_eq!((memory.used(), table.budget.bulk.load(Ordering::SeqCst)), (0, 0), "closing releases");
    }

    #[test]
    fn a_checkpoint_holds_its_global_charge_until_it_is_sent() {
        let (mut table, memory, _) = budgeted();
        let checkpoints = Memory::new("checkpointBytesGlobal", 50, 0);
        table.reserve(2, 8, 8).unwrap();
        table.open_out(1, StreamKind::Checkpoint, (&id("a"), &id("s")), 1000, None);
        let charge = memory.admit(40).unwrap();
        let held = checkpoints.admit(40).unwrap();
        table.push_charged(1, &[1; 40], charge, Some(held)).unwrap();
        table.announce(&[1]);
        let second = checkpoints.admit(40).err().unwrap();
        assert_eq!(second.data.unwrap().details.unwrap()["resource"], "checkpointBytesGlobal");
        assert_eq!((memory.used(), checkpoints.used()), (40, 40));
        assert_eq!(table.frames(4).len(), 1);
        table.close(1);
        assert_eq!((memory.used(), checkpoints.used()), (0, 0));
        table.open_out(2, StreamKind::Checkpoint, (&id("b"), &id("s")), 1000, None);
        let refused = table.push_charged(2, &[1; 71], memory.admit(71).unwrap(), None).unwrap_err();
        assert_eq!(refused.data.unwrap().details.unwrap()["resource"], "connectionQueueBytes");
        assert_eq!(memory.used(), 0, "a refused copy releases its charge");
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
        table.announce(&[1]);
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
        table.announce(&[1]);
        assert!(table.finish(1, &digest).is_err(), "not yet sent");
        assert_eq!(table.frames(4).len(), 1);
        assert!(table.finish(1, &Digest::of(b"abd")).is_err(), "wrong digest");
        table.finish(1, &digest).unwrap();
        assert!(table.is_empty());
    }

    #[test]
    fn the_wait_for_credit_starts_when_the_credit_runs_out() {
        let mut table = streams();
        let stream = table.reserve(1, 4, 6).unwrap()[0];
        table.open_out(stream, StreamKind::Terminal, (&id("a"), &id("s")), 0, None);
        table.credit(stream, 4).unwrap();
        // Quiet for a while with credit to spare, then a burst past it.
        let quiet = Instant::now();
        std::thread::sleep(Duration::from_millis(20));
        table.push(stream, b"abcdefg", false).unwrap();
        assert_eq!(table.frames(4).len(), 2, "its four bytes of credit, three to a frame");
        assert_eq!(table.stalled(quiet + STALLED), [], "the client has only now to give credit");
        assert_eq!(table.stalled(Instant::now() + STALLED), [(stream, id("a"), id("s"))]);
    }
}
