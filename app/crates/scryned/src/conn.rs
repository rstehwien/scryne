//! What a connection has to send (spec 011 R5.7, R6.4): control frames,
//! then output and checkpoints from its attach streams, written by the
//! connection's own thread so that nothing else ever waits on a client.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Condvar, Mutex, MutexGuard};

use scryne_protocol::{
    ClientInfo, DaemonEvent, Encode, ErrorBody, FrameError, Reply, RequestId, TOO_LARGE, ToClient, Writer,
};
use uuid::Uuid;

use crate::log;

/// The most a connection queues, control frames and output together. Past
/// it, the connection's queued output is dropped, and each of its streams
/// gets a fresh checkpoint once it drains; past it in control frames alone,
/// the connection is closed.
pub const MAX_QUEUED: usize = 4 << 20;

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
    /// The socket the writer thread writes to, shut down to stop a client
    /// too far behind.
    socket: Option<UnixStream>,
}

impl Out {
    /// Drops every stream's queued output; each gets a fresh checkpoint
    /// once the connection drains.
    fn drop_output(&mut self) {
        self.writer.drop_data();
        let streams: Vec<u32> = self.streams.keys().copied().collect();
        self.stale.extend(streams);
    }

    /// Holds the connection to [`MAX_QUEUED`].
    fn cap(&mut self) {
        if self.writer.queued_control() + self.writer.queued_output() <= MAX_QUEUED {
            return;
        }
        self.drop_output();
        if self.writer.queued_control() > MAX_QUEUED {
            log!("closing a connection with {} bytes of control frames unread", self.writer.queued_control());
            self.closed = true;
            self.writer = Writer::new();
            self.stale.clear();
            if let Some(socket) = &self.socket {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
    }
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

    /// Bytes that go before any frame: the preamble.
    pub fn raw(&self, bytes: Vec<u8>) {
        self.out().writer.push_control(bytes);
        self.ready.notify_one();
    }

    /// Queues `message`. A session's `session.changed` replaces the one of
    /// that session still waiting. Fails when it does not fit in a frame.
    pub fn send(&self, message: &ToClient) -> Result<(), FrameError> {
        let frame = message.frame()?;
        let mut out = self.out();
        if !out.closed {
            match message {
                ToClient::Event(DaemonEvent::SessionChanged(changed)) => {
                    out.writer.push_coalesced(changed.session_id, frame);
                }
                _ => out.writer.push_control(frame),
            }
            out.cap();
            self.ready.notify_one();
        }
        Ok(())
    }

    /// The reply to request `id`; one too large for a frame becomes a
    /// `too-large` error.
    pub fn reply(&self, id: RequestId, result: Result<Reply, ErrorBody>) {
        let result = result.map(|reply| reply.to_result());
        if let Err(error) = self.send(&ToClient::Reply { id, result }) {
            let error = ErrorBody::new(TOO_LARGE, error.to_string());
            self.send(&ToClient::Reply { id, result: Err(error) }).expect("an error reply fits in a frame");
        }
    }

    /// `message`, the session's `session.removed`, sent once this
    /// connection's queued output for the session has gone. The session's
    /// streams end here. (Were the session attached twice on this
    /// connection, the message follows the first stream's output.)
    pub fn send_removed(&self, session_id: Uuid, message: &ToClient) -> Result<(), FrameError> {
        let frame = message.frame()?;
        let mut out = self.out();
        if out.closed {
            return Ok(());
        }
        let streams: Vec<u32> =
            out.streams.iter().filter(|(_, session)| **session == session_id).map(|(stream, _)| *stream).collect();
        for stream in &streams {
            out.streams.remove(stream);
            out.stale.remove(stream);
        }
        match streams.first() {
            Some(&stream) => out.writer.push_after_data(stream, frame),
            None => out.writer.push_control(frame),
        }
        out.cap();
        self.ready.notify_one();
        Ok(())
    }

    /// Nothing more is queued; what is queued is still written.
    pub fn close(&self) {
        self.out().closed = true;
        self.ready.notify_one();
    }

    pub fn add_stream(&self, stream: u32, session_id: Uuid) {
        self.out().streams.insert(stream, session_id);
    }

    /// Forgets `stream`, dropping what it has queued.
    pub fn remove_stream(&self, stream: u32) -> Option<Uuid> {
        let mut out = self.out();
        out.stale.remove(&stream);
        out.writer.drop_stream(stream);
        out.streams.remove(&stream)
    }

    pub fn session_of(&self, stream: u32) -> Option<Uuid> {
        self.out().streams.get(&stream).copied()
    }

    pub fn streams(&self) -> Vec<(u32, Uuid)> {
        self.out().streams.iter().map(|(stream, session)| (*stream, *session)).collect()
    }

    /// Output from `offset` on `stream`. Over [`MAX_QUEUED`], every
    /// stream's queued data is dropped and every stream goes stale.
    pub fn output(&self, stream: u32, offset: u64, bytes: &[u8]) {
        let mut out = self.out();
        if out.closed || out.stale.contains(&stream) || !out.streams.contains_key(&stream) {
            return;
        }
        if out.writer.queued_control() + out.writer.queued_output() + bytes.len() > MAX_QUEUED {
            out.drop_output();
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
        let frame = event.frame().expect("a checkpoint event is a few small fields");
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
        self.out().socket = socket.try_clone().ok();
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
        let mut out = self.out();
        out.closed = true;
        out.socket = None;
        drop(out);
        let _ = socket.shutdown(Shutdown::Both);
        result
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::{DaemonEvent, SessionChanged, Source, Status, StatusSnapshot};
    use serde_json::Value;

    use super::*;

    fn conn() -> Conn {
        let client = ClientInfo { name: "test".into(), version: "0".into() };
        Conn::new(1, Peer { client_id: Uuid::nil(), client })
    }

    fn changed(session: u128, title: &str) -> ToClient {
        let status = StatusSnapshot {
            state: Status::Working,
            source: Source::Report,
            msg: None,
            app: None,
            agent: false,
            unread: false,
            title: None,
            age_ms: 0,
        };
        ToClient::Event(DaemonEvent::SessionChanged(SessionChanged {
            session_id: Uuid::from_u128(session),
            status,
            title: Some(title.into()),
            cwd: None,
            controller: None,
            exit: None,
        }))
    }

    /// A reply of about `bytes` bytes.
    fn reply(id: u64, bytes: usize) -> ToClient {
        ToClient::Reply { id, result: Ok(Value::String("x".repeat(bytes))) }
    }

    #[test]
    fn a_sessions_waiting_change_is_replaced_by_its_next() {
        let conn = conn();
        for n in 0..1000 {
            conn.send(&changed(1, &format!("{n:04}"))).unwrap();
        }
        conn.send(&changed(2, "0000")).unwrap();
        let one = changed(1, "0999").frame().unwrap().len();
        assert_eq!(conn.out().writer.queued_control(), 2 * one);
        assert_eq!(conn.out().writer.next_frame(), Some(changed(1, "0999").frame().unwrap()));
    }

    #[test]
    fn waiting_control_counts_toward_the_output_cap() {
        let conn = conn();
        let session = Uuid::from_u128(1);
        conn.add_stream(5, session);
        for id in 0..3 {
            conn.send(&reply(id, 900 * 1024)).unwrap();
        }
        conn.output(5, 0, &vec![b'x'; 2 << 20]);
        let out = conn.out();
        assert_eq!(out.writer.queued_output(), 0, "over the cap, the output is dropped");
        assert!(out.stale.contains(&5));
        assert!(!out.closed);
    }

    #[test]
    fn control_past_the_cap_closes_the_connection() {
        let conn = conn();
        for id in 0..5 {
            let _ = conn.send(&reply(id, 1000 * 1024));
        }
        let out = conn.out();
        assert!(out.closed);
        assert!(out.writer.is_empty(), "nothing more is written to a client this far behind");
    }

    #[test]
    fn a_message_too_large_for_a_frame_is_not_sent() {
        let conn = conn();
        assert!(conn.send(&reply(1, 2 << 20)).is_err());
        assert!(conn.out().writer.is_empty());
    }
}
