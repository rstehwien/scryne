//! What the workspace shows of scryned (spec 011 R3.5, R7, R9.5): its state
//! and both sides' versions in the status bar's item, with **Stop
//! scryned…** on its menu; the logout warning; and the daemons of other
//! levels that refuse this UI, which can be retired or stopped. Every call
//! to a daemon runs off the UI thread.

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant},
    h_flex,
    menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
    notification::Notification,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Context, Global, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, px,
};
use scryne_protocol::{PROTOCOL, SessionSummary};
use scryne_transport::session_line;

use super::Workspace;
use crate::sessions::{
    daemon::{self, Daemon, LinkState, Refusal, StopPlan},
    terminal::{self, daemon_state},
};

/// What the app has shown of scryned this launch: the probe of other
/// levels and the logout warning run once, for the first window, and a
/// daemon retired from here is not offered again.
#[derive(Default)]
struct Launch {
    probed: bool,
    retired: HashSet<PathBuf>,
}

impl Global for Launch {}

/// The status bar's scryned item: a dot (connected or not), whose tooltip
/// names this Scryne's version and the daemon's, and whose menu has **Stop
/// scryned…** (R7.3).
pub(super) fn indicator(workspace: WeakEntity<Workspace>, cx: &App) -> impl IntoElement {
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
        .context_menu(move |menu: PopupMenu, _, _| {
            let workspace = workspace.clone();
            menu.item(PopupMenuItem::new("Stop scryned…").on_click(move |_, window, cx| {
                let socket = terminal::daemon(cx).socket().to_path_buf();
                _ = workspace.update(cx, |workspace, cx| workspace.ask_stop_scryned(socket, window, cx));
            }))
        })
}

/// Both sides' versions (R3.5), and the connection's state.
pub fn tooltip_text(state: &LinkState) -> String {
    let ui = format!("Scryne {} speaks scryned protocol {PROTOCOL}", env!("CARGO_PKG_VERSION"));
    let menu = "Right-click for Stop scryned…";
    match state {
        LinkState::Connected(welcome) => {
            let daemon = &welcome.daemon;
            format!(
                "{ui}\n{} runs scryned {} (protocol {}); agreed protocol {}\n{menu}",
                welcome.workspace.host, daemon.version, daemon.protocol, welcome.protocol
            )
        }
        LinkState::Disconnected(reason) => format!("{ui}\nDisconnected: reconnecting ({reason})\n{menu}"),
    }
}

impl Workspace {
    /// At launch, once for the app: the logout warning (R7.1), and each
    /// daemon of another level that refuses this UI (R9.5).
    pub fn probe_scryned_once(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let launch = cx.default_global::<Launch>();
        if std::mem::replace(&mut launch.probed, true) {
            return;
        }
        let warning = cx.background_spawn(async { daemon::logout_warning() });
        cx.spawn_in(window, async move |this, cx| {
            if let Some(warning) = warning.await {
                _ = this.update_in(cx, |this, window, cx| this.show_logout_warning(warning, window, cx));
            }
        })
        .detach();
        self.probe_refusals(window, cx);
    }

    /// Shows R7.1's logout warning, until dismissed.
    pub fn show_logout_warning(&mut self, warning: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notification(Notification::warning(format!("Logging out: {warning}.")).autohide(false), cx);
    }

    /// Try the other levels' sockets in the background, and show each
    /// refusal from a daemon not retired from here (R9.5).
    pub fn probe_refusals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let probe = cx.background_spawn(async { Daemon::refusals() });
        cx.spawn_in(window, async move |this, cx| {
            let mut refusals = probe.await;
            _ = this.update_in(cx, |this, window, cx| {
                let retired = &cx.default_global::<Launch>().retired;
                refusals.retain(|refusal| !retired.contains(&refusal.socket));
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
    /// and exits once its last one ends.
    pub fn retire_refused(&mut self, socket: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let retire = cx.background_spawn({
            let socket = socket.clone();
            async move { daemon::retire(&socket) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let retired = retire.await;
            _ = this.update_in(cx, |this, window, cx| match retired {
                Ok(_) => {
                    this.refusals.retain(|refusal| refusal.socket != socket);
                    cx.default_global::<Launch>().retired.insert(socket);
                    cx.notify();
                }
                Err(err) => window.push_notification(format!("Could not retire scryned: {err}"), cx),
            });
        })
        .detach();
    }

    /// **Stop scryned…** (R7.3) for the daemon on `socket`, this UI's own or
    /// one of another level: asks it which sessions stopping it ends, then
    /// shows them before ending them.
    pub fn ask_stop_scryned(&mut self, socket: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let plan = cx.background_spawn(async move { daemon::stop_plan(&socket) });
        cx.spawn_in(window, async move |this, cx| {
            let plan = plan.await;
            _ = this.update_in(cx, |this, window, cx| match plan {
                Ok(plan) => this.confirm_stop(plan, window, cx),
                Err(err) => window.push_notification(format!("Could not reach scryned: {err}"), cx),
            });
        })
        .detach();
    }

    /// The Stop scryned… prompt that is open, with what it lists.
    pub fn stop_prompt(&self) -> Option<&StopPlan> {
        self.stop_prompt.as_ref()
    }

    /// Once confirmed: stops the daemon `plan` names, ending only the
    /// sessions it lists.
    pub fn stop_scryned(&mut self, plan: StopPlan, window: &mut Window, cx: &mut Context<Self>) {
        let socket = plan.socket.clone();
        let stop = cx.background_spawn(async move { daemon::stop(&plan) });
        cx.spawn_in(window, async move |this, cx| {
            let stopped = stop.await;
            _ = this.update_in(cx, |this, window, cx| match stopped {
                Ok(()) => {
                    this.refusals.retain(|refusal| refusal.socket != socket);
                    cx.notify();
                }
                Err(err) => window.push_notification(format!("Could not stop scryned: {err}"), cx),
            });
        })
        .detach();
    }

    /// R7.3: the sessions stopping ends, before ending them.
    fn confirm_stop(&mut self, plan: StopPlan, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_prompt = Some(plan.clone());
        let workspace = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let muted = cx.theme().muted_foreground;
            let host = &plan.host;
            let title = match plan.sessions.len() {
                0 => format!("Stop scryned on {host}?"),
                1 => format!("Stop scryned on {host} and end 1 session?"),
                n => format!("Stop scryned on {host} and end {n} sessions?"),
            };
            let body = v_flex().gap_1().children(
                session_lines(&plan.sessions).into_iter().map(|line| div().text_xs().text_color(muted).child(line)),
            );
            let (stop, closed) = (workspace.clone(), workspace.clone());
            let plan = plan.clone();
            alert
                .title(title)
                .description(body)
                .show_cancel(true)
                .ok_text("Stop scryned")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    _ = stop.update(cx, |workspace, cx| workspace.stop_scryned(plan.clone(), window, cx));
                    true
                })
                .on_close(move |_, _, cx| {
                    _ = closed.update(cx, |workspace, _| workspace.stop_prompt = None);
                })
        });
    }
}

/// Each session, as `scry` lists them.
fn session_lines(sessions: &[SessionSummary]) -> Vec<String> {
    sessions.iter().map(|s| session_line(s.session_id, s.pid, &s.argv, &s.meta)).collect()
}

/// The refusal in R3.5's words, with **Retire old scryned** and **Stop
/// scryned…**.
fn show_refusal(refusal: &Refusal, workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let refusal = refusal.clone();
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let muted = cx.theme().muted_foreground;
        let retire = (workspace.clone(), refusal.socket.clone());
        let stop = (workspace.clone(), refusal.socket.clone());
        let body = v_flex()
            .gap_2()
            .child(div().text_sm().child(refusal.message.clone()))
            .children(
                session_lines(&refusal.refuse.sessions)
                    .into_iter()
                    .map(|line| div().text_xs().text_color(muted).child(line)),
            )
            .child(h_flex().child(Button::new("stop-scryned").label("Stop scryned…").small().outline().on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    let socket = stop.1.clone();
                    _ = stop.0.update(cx, |workspace, cx| workspace.ask_stop_scryned(socket, window, cx));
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
                let socket = retire.1.clone();
                _ = retire.0.update(cx, |workspace, cx| workspace.retire_refused(socket, window, cx));
                true
            })
    });
}
