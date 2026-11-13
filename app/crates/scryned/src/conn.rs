//! What a connection has to send (spec 011 R5.7, R6.4): control frames,
//! then output and checkpoints from its attach streams, written by the
//! connection's own thread so that nothing else ever waits on a client.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Condvar, Mutex, MutexGuard};

use scryne_protocol::{ClientInfo, ToClient, Writer};
use uuid::Uuid;

/// The most output a connection queues. Past it, the connection's queued
/// output is dropped, and each of its streams gets a fresh checkpoint once
/// it drains.
pub const MAX_QUEUED_OUTPUT: usize = 4 << 20;

/// Who is on the other end, from its `hello`.
#[derive(Clone, Debug)]
pub struct Peer {
    pub client_id: Uuid,
    pub client: ClientInfo,
}

pub struct Conn {
    pub id: u64,
    pub peer: Peer,
    out: Mutex<Out>,
    ready: Condvar,
}

#[derive(Default)]
struct Out {
    writer: Writer,
    /// This connection's attach streams and their sessions.
    streams: BTreeMap<u32, Uuid>,
    /// Streams whose output was dropped, waiting for a fresh checkpoint.
    stale: BTreeSet<u32>,
    closed: bool,
}

/// What the writer thread does next.
enum Next {
    Write(Vec<u8>),
    /// Send these streams fresh checkpoints.
    Refresh(Vec<(u32, Uuid)>),
    Stop,
}

impl Conn {
    pub fn new(id: u64, peer: Peer) -> Self {
        Self { id, peer, out: Mutex::new(Out::default()), ready: Condvar::new() }
    }

    fn out(&self) -> MutexGuard<'_, Out> {
        self.out.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn raw(&self, bytes: Vec<u8>) {
        self.out().writer.push_raw(bytes);
        self.ready.notify_one();
    }

    pub fn send(&self, message: &ToClient) {
        let frame = message.frame().expect("control messages fit in a frame");
        let mut out = self.out();
        if !out.closed {
            out.writer.push_control(frame);
            self.ready.notify_one();
        }
    }

    /// Nothing more is queued; what is queued is still written.
    pub fn close(&self) {
        self.out().closed = true;
        self.ready.notify_one();
    }

    pub fn add_stream(&self, stream: u32, session_id: Uuid) {
        self.out().streams.insert(stream, session_id);
    }

    /// Forgets `stream`, dropping what it has queued when `drop` is set.
    pub fn remove_stream(&self, stream: u32, drop: bool) -> Option<Uuid> {
        let mut out = self.out();
        out.stale.remove(&stream);
        if drop {
            out.writer.drop_stream(stream);
        }
        out.streams.remove(&stream)
    }

    pub fn session_of(&self, stream: u32) -> Option<Uuid> {
        self.out().streams.get(&stream).copied()
    }

    pub fn streams(&self) -> Vec<(u32, Uuid)> {
        self.out().streams.iter().map(|(stream, session)| (*stream, *session)).collect()
    }

    /// Output from `offset` on `stream`. Over [`MAX_QUEUED_OUTPUT`], every
    /// stream's queued data is dropped and every stream goes stale.
    pub fn output(&self, stream: u32, offset: u64, bytes: &[u8]) {
        let mut out = self.out();
        if out.closed || out.stale.contains(&stream) || !out.streams.contains_key(&stream) {
            return;
        }
        if out.writer.queued_output() + bytes.len() > MAX_QUEUED_OUTPUT {
            out.writer.drop_data();
            let streams: Vec<u32> = out.streams.keys().copied().collect();
            out.stale.extend(streams);
            self.ready.notify_one();
            return;
        }
        out.writer.push_data(stream, Some(offset), bytes.to_vec()).expect("attach streams are not 0");
        self.ready.notify_one();
    }

    /// A checkpoint on `stream`: the `session.checkpoint` event, its bytes,
    /// then the output from its offset that it does not cover. Output still
    /// queued for the stream is dropped first, so none older follows.
    pub fn checkpoint(&self, stream: u32, event: &ToClient, bytes: Vec<u8>, offset: u64, tail: &[u8]) {
        let frame = event.frame().expect("control messages fit in a frame");
        let mut out = self.out();
        if out.closed || !out.streams.contains_key(&stream) {
            return;
        }
        out.stale.remove(&stream);
        out.writer.drop_stream(stream);
        out.writer.push_control(frame);
        out.writer.push_data(stream, None, bytes).expect("attach streams are not 0");
        out.writer.push_data(stream, Some(offset), tail.to_vec()).expect("attach streams are not 0");
        self.ready.notify_one();
    }

    fn next(&self) -> Next {
        let mut out = self.out();
        loop {
            if let Some(frame) = out.writer.next_frame() {
                return Next::Write(frame);
            }
            if out.closed {
                return Next::Stop;
            }
            if !out.stale.is_empty() {
                let stale = out.stale.iter().filter_map(|stream| Some((*stream, *out.streams.get(stream)?))).collect();
                // A stream that went away meanwhile needs nothing.
                let Out { stale: waiting, streams, .. } = &mut *out;
                waiting.retain(|stream| streams.contains_key(stream));
                return Next::Refresh(stale);
            }
            out = self.ready.wait(out).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Writes what is queued until the connection closes or a write fails.
    /// `refresh` sends a stream a fresh checkpoint.
    pub fn write_loop(&self, mut socket: UnixStream, refresh: impl Fn(u32, Uuid)) -> io::Result<()> {
        let result = loop {
            match self.next() {
                Next::Write(frame) => {
                    if let Err(error) = socket.write_all(&frame) {
                        break Err(error);
                    }
                }
                Next::Refresh(stale) => {
                    for (stream, session) in stale {
                        refresh(stream, session);
                    }
                }
                Next::Stop => break Ok(()),
            }
        };
        self.out().closed = true;
        let _ = socket.shutdown(std::net::Shutdown::Both);
        result
    }
}
