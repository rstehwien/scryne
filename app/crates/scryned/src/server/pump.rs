//! Feeding a download whose bytes are produced over time: a job's output
//! or a spooled patch. The producer queues no more than the stream's window,
//! the connection's queue and daemon memory allow, and waits for the
//! client's credit to drain it, so a slow client holds a bounded buffer and
//! a stalled one loses the stream.

use std::time::Duration;

use super::Command;
use crate::terminals::Conn;

/// How long a producer waits before looking at the stream again, in case
/// a wake-up was missed.
const RECHECK: Duration = Duration::from_secs(1);

/// Queues `bytes` on `stream` as room allows. False when the stream went
/// away first (cancelled, stalled, or its connection closed) or the
/// producer was told to `abandon` while it waited.
pub async fn feed(conn: &Conn, stream: u32, mut bytes: &[u8], abandon: &(dyn Fn() -> bool + Sync)) -> bool {
    while !bytes.is_empty() {
        if abandon() {
            return false;
        }
        let drained = conn.drained.notified();
        tokio::pin!(drained);
        drained.as_mut().enable();
        let room = conn.streams.lock().expect("streams lock").room(stream);
        match room {
            None => return false,
            Some(0) => {
                let _ = tokio::time::timeout(RECHECK, drained).await;
            }
            Some(room) => {
                let take = room.min(bytes.len());
                let pushed = conn.streams.lock().expect("streams lock").push(stream, &bytes[..take], false);
                if pushed.is_ok() {
                    bytes = &bytes[take..];
                    let _ = conn.commands.send(Command::Wake);
                } else {
                    // Room went to someone else first: wait and look again.
                    let _ = tokio::time::timeout(RECHECK, drained).await;
                }
            }
        }
    }
    true
}

/// Ends `stream` with its final frame, which follows the bytes queued
/// before it.
pub fn finish(conn: &Conn, stream: u32) {
    let _ = conn.streams.lock().expect("streams lock").push(stream, &[], true);
    let _ = conn.commands.send(Command::Wake);
}
