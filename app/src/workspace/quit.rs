//! The quit prompt (spec R5.1): unsaved documents, and the agent sessions
//! that quitting stops, each with its icon and label.

use std::sync::Arc;

use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, WindowExt as _, button::ButtonVariant, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Entity, Hsla, ParentElement, SharedString, Styled, WeakEntity, Window, div};

use super::Workspace;
use crate::sessions::{Sessions, TerminalSession, identity, status::Status};

/// Files listed by name; the rest are counted.
const SHOWN: usize = 12;

/// What the open quit prompt lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuitPrompt {
    /// Unsaved documents, as shown.
    pub files: Vec<String>,
    /// Running agent sessions' labels.
    pub agents: Vec<SharedString>,
    /// Each agent's status, in the order of `agents`.
    pub statuses: Vec<Status>,
}

impl QuitPrompt {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.agents.is_empty()
    }
}

/// The running agent sessions (see [`super::is_running_agent`]).
pub fn running_agents(cx: &App) -> Vec<Entity<TerminalSession>> {
    let sessions = Sessions::global(cx).read(cx).all();
    sessions.into_iter().filter(|session| super::is_running_agent(session.read(cx))).collect()
}

/// A session's label as its tab shows it, with the suffix that tells it
/// from others with the same label.
pub fn shown_label(session: &Entity<TerminalSession>, cx: &App) -> SharedString {
    let label = session.read(cx).label();
    match crate::panels::terminal::label_suffix(session, &label, cx) {
        Some(suffix) => format!("{label} {suffix}").into(),
        None => label,
    }
}

/// One agent row: icon, tint and label.
#[derive(Clone)]
struct AgentRow {
    icon: Arc<[u8]>,
    tint: Option<Hsla>,
    label: SharedString,
    status: Status,
}

/// Open the prompt. Quit runs `quit`; closing it in any way (Cancel,
/// Escape) clears the workspace's open prompt.
pub(super) fn open(
    prompt: &QuitPrompt,
    agents: &[Entity<TerminalSession>],
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) {
    let rows: Arc<[AgentRow]> = agents
        .iter()
        .map(|entity| {
            let session = entity.read(cx);
            AgentRow {
                icon: session.icon_source().svg().into(),
                tint: identity::tint(&session.spec),
                label: shown_label(entity, cx),
                status: session.status().status(),
            }
        })
        .collect();
    let mut files: Vec<String> = prompt.files.iter().take(SHOWN).cloned().collect();
    if prompt.files.len() > SHOWN {
        files.push(format!("and {} more", prompt.files.len() - SHOWN));
    }
    let dirty = prompt.files.len();
    let title = match dirty {
        0 => "Quit Scryne?".to_string(),
        1 => "Quit and discard unsaved changes to 1 file?".to_string(),
        n => format!("Quit and discard unsaved changes to {n} files?"),
    };
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let muted = cx.theme().muted_foreground;
        let quit = workspace.clone();
        let closed = workspace.clone();
        let body = v_flex()
            .gap_2()
            .when(!files.is_empty(), |this| {
                this.child(v_flex().children(files.iter().map(|file| div().text_sm().child(file.clone()))))
            })
            .when(!rows.is_empty(), |this| {
                this.child(div().text_sm().text_color(muted).child(match rows.len() {
                    1 => "This agent stops. Scryne restores it when it starts again.",
                    _ => "These agents stop. Scryne restores them when it starts again.",
                }))
                .child(v_flex().gap_1().children(rows.iter().map(|row| {
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .text_sm()
                        .child(
                            Icon::default()
                                .data(&row.icon)
                                .xsmall()
                                .when_some(row.tint, |icon, tint| icon.text_color(tint)),
                        )
                        .child(row.label.clone())
                        .child(div().text_color(muted).child(row.status.label()))
                })))
            });
        alert
            .title(title.clone())
            .description(body)
            .show_cancel(true)
            .ok_text(if dirty > 0 { "Discard and Quit" } else { "Quit" })
            .ok_variant(if dirty > 0 { ButtonVariant::Danger } else { ButtonVariant::Primary })
            .on_ok(move |_, _, cx| {
                _ = quit.update(cx, |workspace, cx| workspace.quit_now(cx));
                true
            })
            .on_close(move |_, _, cx| {
                _ = closed.update(cx, |workspace, _| workspace.quit_prompt = None);
            })
    });
}
