//! A workspace's own commands: Rename, Remove, showing a removed one again,
//! Forget and revoke…, and Edit workspace settings….
//!
//! Edit workspace settings… opens the workspace daemon's settings file as a
//! Source document with the draft protection of any file: it is read
//! through `daemon.settingsFile`, read again when the daemon says its
//! settings changed, and saved through `daemon.saveSettings` against the
//! revision the draft started from. The file stays outside every root.
//! Open configuration opens only this client's own files.
//!
//! Removing hides a workspace: its worker stops and the navigator draws it
//! no more, while its daemon, projects and sessions, its connection profile
//! and its token all stay; `tui-state.toml` lists it as hidden. Add
//! workspace… or Connect to this machine for the same route shows it again
//! with its stored token, without a login. Forget and revoke… revokes the
//! connection's own token on the daemon (`credential.revoke`), when
//! connected, then deletes the profile and token on this machine.
//!
//! A workspace keeps its place in the model's list, which its worker's
//! index names, whatever becomes of it: hidden, it stays there; forgotten,
//! it stays nameless and hidden, so no name finds it. The I/O (the
//! profile, its token and the worker) is the event loop's, through
//! [`Effect`]s.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::super::app::{App, Effect, Hit, Overlay};
use super::super::commands::Cmd;
use super::super::editing::{Answer, Ask, choice_dialog};
use super::super::link::Command;
use super::super::model::Workspace;
use super::super::navigator::Key;
use super::super::style::Role;
use crate::profiles::{Route, valid_name};

/// Whether two connection profile routes reach the same daemon, as Add
/// workspace… matches a removed workspace: this machine; an SSH
/// destination; a container by engine and name; a WSS URL, ignoring the
/// case and a trailing `/`.
pub fn same_route(a: &Route, b: &Route) -> bool {
    match (a, b) {
        (Route::Local, Route::Local) => true,
        (Route::Ssh { destination: a, .. }, Route::Ssh { destination: b, .. }) => a.trim() == b.trim(),
        (
            Route::Container { engine: a_engine, container: a, .. },
            Route::Container { engine: b_engine, container: b, .. },
        ) => a_engine == b_engine && a.trim() == b.trim(),
        (Route::Wss { url: a }, Route::Wss { url: b }) => {
            let url = |url: &str| url.trim().trim_end_matches('/').to_ascii_lowercase();
            url(a) == url(b)
        }
        _ => false,
    }
}

/// Rename workspace…'s prompt: the workspace and the name typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renaming {
    pub workspace: String,
    pub name: String,
    /// Why the name was refused.
    pub reason: Option<String>,
}

impl Renaming {
    pub fn paste(&mut self, text: &str) {
        self.name.extend(text.chars().filter(|c| !c.is_control()));
        self.reason = None;
    }
}

impl App {
    /// A shown workspace's index by name.
    fn shown_index(&self, name: &str) -> Option<usize> {
        self.workspaces().iter().position(|workspace| workspace.name == name && !workspace.hidden)
    }

    /// The removed workspace whose profile reaches the daemon `route` does.
    pub(super) fn hidden_reached_by(&self, route: &Route) -> Option<usize> {
        self.workspaces().iter().position(|workspace| {
            workspace.hidden
                && !workspace.name.is_empty()
                && workspace.address.as_ref().is_some_and(|address| same_route(address, route))
        })
    }

    /// The names of a workspace's documents with a draft or a save not
    /// settled, which removing or forgetting it would lose.
    fn drafts_of(&self, name: &str) -> Vec<String> {
        self.unsettled()
            .into_iter()
            .filter(|(workspace, _)| workspace == name)
            .map(|(_, path)| super::super::editing::name_of(&path).to_string())
            .collect()
    }

    /// Whether a document is a scratch whose tab was closed.
    fn hidden_scratch(&self, workspace: &str, path: &str) -> bool {
        let resource =
            super::super::panels::Resource::File { workspace: workspace.to_string(), path: path.to_string() };
        super::super::document::is_scratch(path) && self.panels().find(&resource).is_none()
    }

    /// Edit workspace settings…: the workspace daemon's settings file in
    /// a Source tab, read once the workspace is connected.
    pub(in crate::tui) fn edit_settings(&mut self, workspace: &str) {
        let resource = super::super::panels::Resource::File {
            workspace: workspace.to_string(),
            path: super::super::document::SETTINGS.to_string(),
        };
        self.open_resource(resource, super::super::layout::Role::Document, None, None);
        if !self.workspace(workspace).is_some_and(Workspace::live) {
            self.notify(format!("{workspace} is not connected; its settings file is read once it is"));
        }
    }

    /// Why a workspace command cannot run on `name` now.
    pub(in crate::tui) fn check_workspace(&self, cmd: Cmd, name: &str) -> Result<(), String> {
        match cmd {
            Cmd::RenameWorkspace => {
                // A hidden scratch is in no tab to close: it follows the name.
                let open = self
                    .docs()
                    .keys()
                    .filter(|(workspace, path)| workspace == name && !self.hidden_scratch(workspace, path))
                    .count();
                if open > 0 {
                    return Err(format!(
                        "close {name}'s {open} open document{} first: open documents and their drafts are kept \
                         under the workspace's name",
                        if open == 1 { "" } else { "s" }
                    ));
                }
            }
            Cmd::RemoveWorkspace | Cmd::ForgetWorkspace => {
                let drafts = self.drafts_of(name);
                if !drafts.is_empty() {
                    return Err(format!("save or discard {name}'s drafts first: {}", drafts.join(", ")));
                }
            }
            Cmd::DetectProfiles if !self.workspace(name).is_some_and(Workspace::live) => {
                return Err(format!("{name} is not connected"));
            }
            _ => {}
        }
        Ok(())
    }

    /// Rename workspace…, Remove workspace… or Forget and revoke… on a
    /// checked workspace.
    pub(in crate::tui) fn workspace_command(&mut self, cmd: Cmd, name: &str) -> Vec<Effect> {
        match cmd {
            Cmd::RenameWorkspace => {
                let renaming = Renaming { workspace: name.to_string(), name: name.to_string(), reason: None };
                self.open_overlay(Overlay::RenameWorkspace(Box::new(renaming)));
            }
            Cmd::RemoveWorkspace => self.ask_remove(name),
            Cmd::ForgetWorkspace => self.ask_forget(name),
            _ => {}
        }
        Vec::new()
    }

    pub(in crate::tui) fn rename_key(&mut self, mut renaming: Renaming, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Esc => return Vec::new(),
            KeyCode::Enter => return self.submit_rename(renaming),
            KeyCode::Backspace => {
                renaming.name.pop();
                renaming.reason = None;
            }
            KeyCode::Char(c) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                renaming.paste(&c.to_string());
            }
            _ => {}
        }
        self.open_overlay(Overlay::RenameWorkspace(Box::new(renaming)));
        Vec::new()
    }

    fn submit_rename(&mut self, mut renaming: Renaming) -> Vec<Effect> {
        let to = renaming.name.trim().to_string();
        let from = renaming.workspace.clone();
        let refused = if to == from {
            return Vec::new();
        } else if !valid_name(&to) {
            Some(format!("{to:?} is not a name: 1 to 64 letters, digits, `.`, `_` or `-`"))
        } else if self.workspace(&to).is_some() {
            Some(format!("a workspace named {to} is here already, or was removed from the navigator"))
        } else {
            None
        };
        if let Some(reason) = refused {
            renaming.reason = Some(reason);
            self.open_overlay(Overlay::RenameWorkspace(Box::new(renaming)));
            return Vec::new();
        }
        let Some(index) = self.shown_index(&from) else {
            self.notify(format!("Rename workspace…: {from} is gone"));
            return Vec::new();
        };
        vec![Effect::RenameWorkspace { index, from, to }]
    }

    /// The workspace's profile and token were renamed on this machine: the
    /// model follows, and the client state is written with the new name.
    pub fn workspace_renamed(&mut self, from: &str, to: &str) {
        if let Some(workspace) = self.workspace_mut(from) {
            to.clone_into(&mut workspace.name);
        }
        self.nav_mut().rename_workspace(from, to);
        self.panels_mut().rename_workspace(from, to);
        self.rename_keys(from, to);
        // Hidden scratches, the only documents a rename leaves open, go
        // with it; their records follow at the next checkpoint.
        let scratches: Vec<_> = self
            .docs()
            .keys()
            .filter(|(workspace, path)| workspace == from && super::super::document::is_scratch(path))
            .cloned()
            .collect();
        for key in scratches {
            if let Some(doc) = self.documents_mut().remove(&key) {
                self.documents_mut().insert((to.to_string(), key.1), doc);
            }
        }
        self.mark_dirty();
        self.notify(format!("Renamed workspace {from} to {to}"));
    }

    /// Renaming the profile or its token failed; nothing was renamed.
    pub fn rename_failed(&mut self, from: &str, reason: &str) {
        self.notify(format!("{from} was not renamed: {reason}"));
    }

    fn ask_remove(&mut self, name: &str) {
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: format!("Remove workspace {name}?"),
            lines: vec![
                format!("{name} leaves this navigator, and its views here close."),
                "Its daemon, projects, agents and shells are untouched and keep running; its connection profile \
                 and token stay on this machine."
                    .into(),
                "Add workspace… with the same route shows it again without a login. Forget and revoke… deletes \
                 the profile and token."
                    .into(),
            ],
            choices: vec![
                ('r', "Remove".into(), Answer::RemoveWorkspace(name.to_string())),
                ('c', "Cancel".into(), Answer::Cancel),
            ],
        })));
    }

    /// Closes a workspace's views and forgets what the model kept of it,
    /// leaving it in its place, hidden: rows, listings and expansion go.
    fn leave(&mut self, index: usize, name: &str) {
        let tabs: Vec<u64> =
            self.panels().tabs.iter().filter(|tab| tab.view.workspace() == Some(name)).map(|tab| tab.id).collect();
        for tab in tabs {
            self.close_tab(tab);
        }
        self.forget_creating(name);
        self.nav_mut().forget_workspace(name);
        if let Some(workspace) = self.workspace_at_mut(index) {
            *workspace = workspace.reset();
            workspace.hidden = true;
        }
    }

    /// Remove: the workspace leaves the navigator and its worker stops.
    pub(in crate::tui) fn remove_workspace(&mut self, name: &str) -> Vec<Effect> {
        if let Err(reason) = self.check_workspace(Cmd::RemoveWorkspace, name) {
            self.notify(format!("{name} was not removed: {reason}"));
            return Vec::new();
        }
        let Some(index) = self.shown_index(name) else {
            self.notify(format!("Remove workspace…: {name} is gone"));
            return Vec::new();
        };
        self.leave(index, name);
        self.notify(format!(
            "Removed {name} from the navigator; its daemon and sessions run on, and Add workspace… with its route \
             shows it again"
        ));
        self.mark_dirty();
        vec![Effect::HideWorkspace(index)]
    }

    /// A removed workspace shown again, with its stored token: it connects
    /// as at a start, selected, through a worker of the next generation, so
    /// nothing the old worker still says applies.
    pub(super) fn show_workspace(&mut self, index: usize) -> Vec<Effect> {
        let Some(workspace) = self.workspace_at_mut(index) else { return Vec::new() };
        *workspace = workspace.reset();
        workspace.hidden = false;
        workspace.generation += 1;
        let name = workspace.name.clone();
        self.nav_mut().collapsed_workspaces.remove(&name);
        self.select_row(Key::Workspace(name.clone()));
        self.notify(format!("{name} is shown again with its stored token; no login was needed"));
        self.mark_dirty();
        vec![Effect::ShowWorkspace(index)]
    }

    fn ask_forget(&mut self, name: &str) {
        let workspace = self.workspace(name);
        let credential = workspace.and_then(|workspace| workspace.daemon.as_ref()).map(|daemon| &daemon.credential_id);
        let live = credential.filter(|_| workspace.is_some_and(Workspace::live));
        let (lines, choice) = if let Some(credential) = live {
            (
                vec![
                    format!(
                        "Revokes this connection's token ({}) on {name}'s daemon, then deletes {name}'s connection \
                         profile and token on this machine.",
                        credential.as_str()
                    ),
                    "Its daemon, projects, agents and shells are untouched. Adding it again needs a new login.".into(),
                ],
                ('f', "Forget and revoke".to_string(), Answer::Forget { workspace: name.to_string(), revoke: true }),
            )
        } else {
            let revoke = match credential {
                Some(credential) => format!("`scryned token revoke {}`", credential.as_str()),
                None => "`scryned token list`, then `scryned token revoke`".into(),
            };
            (
                vec![
                    format!("{name} is not connected, so its token cannot be revoked from here."),
                    format!(
                        "Its connection profile and token are deleted on this machine, but the token stays \
                         valid until it is revoked on the daemon's host: {revoke}."
                    ),
                    "Its daemon, projects, agents and shells are untouched. Adding it again needs a new login.".into(),
                ],
                ('f', "Forget".to_string(), Answer::Forget { workspace: name.to_string(), revoke: false }),
            )
        };
        let (key, label, answer) = choice;
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: format!("Forget and revoke {name}?"),
            lines,
            choices: vec![(key, label, answer), ('c', "Cancel".into(), Answer::Cancel)],
        })));
    }

    /// Forget and revoke…, confirmed: connected, the worker revokes the
    /// connection's token and the rest follows its news ([`Self::revoked`]);
    /// otherwise the profile and token are deleted here at once.
    pub(in crate::tui) fn forget(&mut self, name: &str, revoke: bool) -> Vec<Effect> {
        if let Err(reason) = self.check_workspace(Cmd::ForgetWorkspace, name) {
            self.notify(format!("{name} was not forgotten: {reason}"));
            return Vec::new();
        }
        let Some(index) = self.shown_index(name) else {
            self.notify(format!("Forget and revoke…: {name} is gone"));
            return Vec::new();
        };
        if !revoke {
            self.notify(format!(
                "Forgot {name}: its connection profile and token are deleted here; the token stays valid until \
                 revoked on the daemon's host"
            ));
            return self.forget_now(index);
        }
        let workspace = &self.workspaces()[index];
        let credential = workspace.daemon.as_ref().map(|daemon| daemon.credential_id.clone());
        if let Some(credential) = credential.filter(|_| workspace.live()) {
            self.notify(format!("Revoking {name}'s token…"));
            return vec![Effect::Link(index, Command::Revoke(credential))];
        }
        self.notify(format!(
            "{name} is no longer connected, so nothing was revoked or deleted; Forget and revoke… again says what \
             is left"
        ));
        Vec::new()
    }

    /// Deletes a workspace here: it leaves the navigator, nameless.
    fn forget_now(&mut self, index: usize) -> Vec<Effect> {
        let Some(name) = self.workspaces().get(index).map(|workspace| workspace.name.clone()) else {
            return Vec::new();
        };
        self.leave(index, &name);
        if let Some(workspace) = self.workspace_at_mut(index) {
            workspace.name.clear();
        }
        self.mark_dirty();
        vec![Effect::ForgetWorkspace { index, name }]
    }

    /// How the worker's revoking ended: revoked, the profile and token are
    /// deleted here; otherwise nothing is.
    pub(in crate::tui) fn revoked(&mut self, index: usize, outcome: Result<(), String>) {
        let name = self.workspaces().get(index).map(|workspace| workspace.name.clone()).unwrap_or_default();
        match outcome {
            Ok(()) => {
                // Not a key or a click: the next reconcile carries it out
                // and writes the client state.
                for effect in self.forget_now(index) {
                    self.queue(effect);
                }
                self.queue(Effect::Persist);
                self.notify(format!(
                    "Revoked {name}'s token on its daemon; its connection profile and token are deleted here"
                ));
            }
            Err(why) => {
                self.notify(format!("{name}'s token was not revoked ({why}); nothing was deleted"));
            }
        }
    }

    /// Deleting a forgotten workspace's profile or token here failed.
    pub fn forget_failed(&mut self, name: &str, reason: &str) {
        self.notify(format!("{name}'s connection profile or token was not deleted: {reason}"));
    }

    pub(in crate::tui) fn draw_rename(&mut self, renaming: &Renaming, area: Rect, buf: &mut Buffer) {
        let styles = self.styles();
        let dim = styles.of(Role::TextMuted);
        let mut lines = vec![
            Line::from(format!("Workspace {}", renaming.workspace)),
            Line::styled(format!("Name: {}▏", renaming.name), styles.of(Role::Input)),
        ];
        if let Some(reason) = &renaming.reason {
            lines.push(Line::from(format!("Not renamed: {reason}")));
        }
        lines.push(Line::styled(
            "Its connection profile's name on this machine; `scry --connection` takes it. The daemon and other \
             clients are unchanged.",
            dim,
        ));
        let choices = [('\n', "Rename".to_string()), ('\u{1b}', "Cancel".to_string())];
        let pointer = self.overlay_pointer();
        let (rect, buttons) = choice_dialog(
            area,
            buf,
            "Rename workspace",
            lines,
            &choices,
            (self.styles(), self.glyphs().set()),
            pointer,
        );
        self.record([(rect, Hit::Overlay)]);
        self.record_buttons(buttons);
    }
}

#[cfg(test)]
mod tests;
