//! What the workspace shows of scryned (spec 011 R3.5, R7.3, R9.5): its
//! state and both sides' versions in the status bar's tooltip, and the
//! daemons of other levels that refuse this UI, which can be retired or
//! stopped.

use std::path::Path;

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant},
    h_flex,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, px,
};
use scryne_protocol::PROTOCOL;
use scryne_transport::session_line;

use super::Workspace;
use crate::sessions::{
    daemon::{self, Daemon, LinkState, Refusal},
    terminal::daemon_state,
};

/// The status bar's scryned item: a dot (connected or not), whose tooltip
/// names this Scryne's version and the daemon's.
pub(super) fn indicator(cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let state = daemon_state(cx).read(cx).state.clone();
    let color = match state {
        LinkState::Connected(_) => theme.green,
        LinkState::Disconnected(_) => theme.warning,
    };
    let tooltip: SharedString = tooltip_text(&state).into();
    h_flex()
        .id("scryned")
        .gap_1p5()
        .items_center()
        .mr_2()
        .child(div().size(px(6.)).rounded_full().bg(color))
        .child("scryned")
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
}

/// Both sides' versions (R3.5), and the connection's state.
pub fn tooltip_text(state: &LinkState) -> String {
    let ui = format!("Scryne {} speaks scryned protocol {PROTOCOL}", env!("CARGO_PKG_VERSION"));
    match state {
        LinkState::Connected(welcome) => {
            let daemon = &welcome.daemon;
            format!(
                "{ui}\n{} runs scryned {} (protocol {}); agreed protocol {}",
                welcome.workspace.host, daemon.version, daemon.protocol, welcome.protocol
            )
        }
        LinkState::Disconnected(reason) => format!("{ui}\nDisconnected: reconnecting ({reason})"),
    }
}

impl Workspace {
    /// Try the other levels' sockets in the background, and show each
    /// refusal (R9.5).
    pub fn probe_refusals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let probe = cx.background_spawn(async { Daemon::refusals() });
        cx.spawn_in(window, async move |this, cx| {
            let refusals = probe.await;
            if refusals.is_empty() {
                return;
            }
            _ = this.update_in(cx, |this, window, cx| {
                for refusal in &refusals {
                    show_refusal(refusal, cx.entity().downgrade(), window, cx);
                }
                this.refusals = refusals;
                cx.notify();
            });
        })
        .detach();
    }

    /// The daemons of other levels that refused this UI at launch and have
    /// not been retired or stopped from it.
    pub fn refusals(&self) -> &[Refusal] {
        &self.refusals
    }

    /// **Retire old scryned**: the daemon on `socket` takes no new sessions
    /// and exits once its last one ends. Returns the sessions it keeps.
    pub fn retire_refused(&mut self, socket: &Path, cx: &mut Context<Self>) -> Result<u32, String> {
        let kept = daemon::retire(socket)?;
        self.refusals.retain(|refusal| refusal.socket != socket);
        cx.notify();
        Ok(kept)
    }

    /// **Stop scryned…**, once confirmed: ends the sessions of the daemon
    /// on `socket`, which then exits.
    pub fn stop_refused(&mut self, socket: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let refusal = self.refusals.iter().find(|refusal| refusal.socket == socket).ok_or("no such refusal")?;
        daemon::stop_other(socket, &refusal.refuse.sessions)?;
        self.refusals.retain(|refusal| refusal.socket != socket);
        cx.notify();
        Ok(())
    }
}

/// Each of the refused daemon's sessions, as `scry` lists them.
fn session_lines(refusal: &Refusal) -> Vec<String> {
    refusal.refuse.sessions.iter().map(|s| session_line(s.session_id, s.pid, &s.argv, &s.meta)).collect()
}

/// The refusal in R3.5's words, with **Retire old scryned** and **Stop
/// scryned…**.
fn show_refusal(refusal: &Refusal, workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let refusal = refusal.clone();
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let muted = cx.theme().muted_foreground;
        let socket = refusal.socket.clone();
        let retire = workspace.clone();
        let stop = (workspace.clone(), refusal.clone());
        let body = v_flex()
            .gap_2()
            .child(div().text_sm().child(refusal.message.clone()))
            .children(session_lines(&refusal).into_iter().map(|line| div().text_xs().text_color(muted).child(line)))
            .child(h_flex().child(Button::new("stop-scryned").label("Stop scryned…").small().outline().on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    confirm_stop(&stop.1, stop.0.clone(), window, cx);
                },
            )));
        alert
            .title("Another scryned is running")
            .description(body)
            .show_cancel(true)
            .cancel_text("Not now")
            .ok_text("Retire old scryned")
            .ok_variant(ButtonVariant::Primary)
            .on_ok(move |_, window, cx| {
                let result = retire.update(cx, |workspace, cx| workspace.retire_refused(&socket, cx));
                if let Ok(Err(err)) = result {
                    window.push_notification(format!("Could not retire scryned: {err}"), cx);
                }
                true
            })
    });
}

/// R7.3: the sessions stopping ends, before ending them.
fn confirm_stop(refusal: &Refusal, workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let refusal = refusal.clone();
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let muted = cx.theme().muted_foreground;
        let socket = refusal.socket.clone();
        let workspace = workspace.clone();
        let host = &refusal.refuse.workspace.host;
        let title = match refusal.refuse.sessions.len() {
            0 => format!("Stop scryned on {host}?"),
            1 => format!("Stop scryned on {host} and end 1 session?"),
            n => format!("Stop scryned on {host} and end {n} sessions?"),
        };
        let body = v_flex()
            .gap_1()
            .children(session_lines(&refusal).into_iter().map(|line| div().text_xs().text_color(muted).child(line)));
        alert
            .title(title)
            .description(body)
            .show_cancel(true)
            .ok_text("Stop scryned")
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, window, cx| {
                let result = workspace.update(cx, |workspace, cx| workspace.stop_refused(&socket, cx));
                if let Ok(Err(err)) = result {
                    window.push_notification(format!("Could not stop scryned: {err}"), cx);
                }
                true
            })
    });
}
