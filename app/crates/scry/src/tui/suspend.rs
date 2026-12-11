//! Handing the terminal to another program while `scry tui` runs, as an
//! SSH login does when `ssh` must ask (spec 018, Management 1).
//!
//! The input thread reads through a [`Gate`]: it waits for input a short
//! while at a time and, between waits, parks while the gate is closed, so
//! while another program has the terminal nothing of `scry tui` reads it.
//! [`leave`] closes the gate and gives the terminal back its ordinary
//! modes; [`enter`] takes them again and opens the gate. The caller
//! redraws the whole screen after.

use std::io::Write;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crossterm::cursor::Show;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyCode, KeyModifiers,
};
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use tokio::sync::mpsc::UnboundedSender;

use super::KeyboardFlags;

/// The longest the input thread waits for input before it looks at the
/// gate again, and so the longest [`Gate::close`] waits for it.
pub const POLL: Duration = Duration::from_millis(50);

/// Whether the input thread may read, and where it is.
#[derive(Default)]
pub struct Gate {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    closed: bool,
    /// The input thread is waiting at the gate, reading nothing.
    parked: bool,
    /// The input thread has ended.
    ended: bool,
}

impl Gate {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Closes the gate and returns once the input thread waits at it, or
    /// has ended: from then on it reads nothing until [`Gate::open`].
    pub fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        // The thread looks at the gate at least every `POLL`; the bound
        // only guards against a read that never returns.
        let (state, _) = self
            .changed
            .wait_timeout_while(state, POLL * 40, |state| !state.parked && !state.ended)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(state);
    }

    pub fn open(&self) {
        self.lock().closed = false;
        self.changed.notify_all();
    }

    /// The input thread's turn at the gate: waits while it is closed.
    fn pass(&self) {
        let mut state = self.lock();
        while state.closed {
            state.parked = true;
            self.changed.notify_all();
            state = self.changed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state.parked = false;
    }

    fn end(&self) {
        self.lock().ended = true;
        self.changed.notify_all();
    }
}

/// The input thread: while the gate is open, `next` waits up to [`POLL`]
/// for an event, which goes to `keys`. Ends when reading fails or nobody
/// listens. `next` is crossterm's poll and read ([`terminal_event`]) but
/// in tests.
pub fn read_input(
    gate: &Gate,
    keys: &UnboundedSender<Event>,
    mut next: impl FnMut(Duration) -> std::io::Result<Option<Event>>,
) {
    loop {
        gate.pass();
        match next(POLL) {
            Ok(Some(event)) => {
                if keys.send(event).is_err() {
                    break;
                }
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    gate.end();
}

/// The terminal's next event, if one arrives within `wait`, its Shift
/// restored ([`shift_restored`]).
pub fn terminal_event(wait: Duration) -> std::io::Result<Option<Event>> {
    if crossterm::event::poll(wait)? {
        crossterm::event::read().map(|event| Some(shift_restored(event)))
    } else {
        Ok(None)
    }
}

/// A key reported with its shifted key (`REPORT_ALTERNATE_KEYS`) reaches
/// crossterm as that key without Shift: Ctrl+Shift+Z as Ctrl with `Z`.
/// An upper-case letter gets its Shift back, as crossterm gives it to one
/// typed without the protocol, so Ctrl+Shift+Z stays apart from Ctrl+Z.
/// Shifted punctuation stays as reported: Alt+Shift+/ is Alt with `?`.
pub fn shift_restored(event: Event) -> Event {
    match event {
        Event::Key(mut key) => {
            if let KeyCode::Char(c) = key.code
                && c.is_uppercase()
            {
                key.modifiers |= KeyModifiers::SHIFT;
            }
            Event::Key(key)
        }
        other => other,
    }
}

/// What [`leave`] undid, for [`enter`] to do again.
pub struct Left {
    keyboard: bool,
    mouse: bool,
}

/// Stops reading input, then leaves the alternate screen, raw mode, mouse
/// capture, bracketed paste and the keyboard flags, and shows the cursor:
/// the terminal as a shell leaves it for a program.
pub fn leave(gate: &Gate, keyboard: &KeyboardFlags, mouse: bool, out: &mut impl Write) -> Left {
    gate.close();
    if mouse {
        let _ = crossterm::execute!(out, DisableMouseCapture);
    }
    let _ = crossterm::execute!(out, DisableBracketedPaste);
    let popped = keyboard.pop(out);
    let _ = crossterm::execute!(out, LeaveAlternateScreen, Show);
    let _ = disable_raw_mode();
    Left { keyboard: popped, mouse }
}

/// Takes the terminal back as [`leave`] found it and reads input again.
/// The caller clears and redraws the screen.
pub fn enter(gate: &Gate, keyboard: &KeyboardFlags, left: &Left, out: &mut impl Write) {
    let _ = enable_raw_mode();
    let _ = crossterm::execute!(out, EnterAlternateScreen);
    if left.keyboard {
        keyboard.push(out);
    }
    let _ = crossterm::execute!(out, EnableBracketedPaste);
    if left.mouse {
        let _ = crossterm::execute!(out, EnableMouseCapture);
    }
    gate.open();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    use crossterm::event::{KeyCode, KeyEvent};
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    fn key() -> Event {
        Event::Key(KeyEvent::from(KeyCode::Char('x')))
    }

    /// With `REPORT_ALTERNATE_KEYS`, crossterm reads `CSI 122:90;6u` as
    /// Ctrl with `Z` and no Shift; it gets Shift back, so Ctrl+Shift+Z
    /// still redoes. `CSI 47:63;4u` is Alt with `?`, left as it is.
    #[test]
    fn an_upper_case_letter_reported_with_its_shifted_key_keeps_shift() {
        use crossterm::event::KeyModifiers as M;
        let restored = |code, modifiers| match shift_restored(Event::Key(KeyEvent::new(code, modifiers))) {
            Event::Key(key) => (key.code, key.modifiers),
            other => panic!("not a key: {other:?}"),
        };
        assert_eq!(restored(KeyCode::Char('Z'), M::CONTROL), (KeyCode::Char('Z'), M::CONTROL | M::SHIFT));
        assert_eq!(restored(KeyCode::Char('A'), M::ALT), (KeyCode::Char('A'), M::ALT | M::SHIFT));
        assert_eq!(restored(KeyCode::Char('Z'), M::CONTROL | M::SHIFT), (KeyCode::Char('Z'), M::CONTROL | M::SHIFT));
        assert_eq!(restored(KeyCode::Char('?'), M::ALT), (KeyCode::Char('?'), M::ALT), "punctuation stays shifted");
        assert_eq!(restored(KeyCode::Char('z'), M::CONTROL), (KeyCode::Char('z'), M::CONTROL));
        assert_eq!(shift_restored(Event::FocusGained), Event::FocusGained);
    }

    /// While the gate is closed the input thread asks for nothing; opened,
    /// it reads again; it ends when nobody listens, and a gate whose
    /// thread has ended closes at once.
    #[test]
    fn a_closed_gate_reads_nothing_until_it_opens() {
        let gate = Arc::new(Gate::default());
        let asked = Arc::new(AtomicUsize::new(0));
        let (keys, mut events) = unbounded_channel();
        let thread = {
            let (gate, asked) = (gate.clone(), asked.clone());
            std::thread::spawn(move || {
                read_input(&gate, &keys, |wait| {
                    asked.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(wait / 10);
                    Ok(Some(key()))
                });
            })
        };
        let started = Instant::now();
        while asked.load(Ordering::SeqCst) < 3 {
            assert!(started.elapsed() < Duration::from_secs(10), "the thread reads");
            std::thread::yield_now();
        }
        gate.close();
        let before = asked.load(Ordering::SeqCst);
        std::thread::sleep(POLL * 4);
        assert_eq!(asked.load(Ordering::SeqCst), before, "nothing read while closed");
        gate.open();
        while asked.load(Ordering::SeqCst) == before {
            assert!(started.elapsed() < Duration::from_secs(10), "the thread reads again");
            std::thread::yield_now();
        }
        assert!(events.try_recv().is_ok());
        drop(events);
        thread.join().unwrap();
        let closing = Instant::now();
        gate.close();
        assert!(closing.elapsed() < POLL * 10, "an ended thread is not waited for");
    }

    /// A failed read ends the thread.
    #[test]
    fn a_failed_read_ends_the_input_thread() {
        let gate = Gate::default();
        let (keys, _events) = unbounded_channel();
        read_input(&gate, &keys, |_| Err(std::io::Error::other("gone")));
        assert!(gate.lock().ended);
    }
}
