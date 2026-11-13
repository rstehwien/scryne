//! Layout persistence: the versioned file format, the panel factories that
//! rebuild panels from it, and the stand-in for a panel that cannot be.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, bail};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName,
    dock::{
        BasePanel, BasePanelView, DockAreaState, DockLayout, Panel, PanelBuildContext, PanelEvent,
        PanelInfo as DockPanelInfo, PanelState, panel_handle, register_panel,
    },
    v_flex,
};
use gpui_kit::{
    App, AppContext, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Styled, Window,
};
use serde::{Deserialize, Serialize};

use super::{focus::FocusState, projects::Projects, window_state::SavedWindow};
use crate::{
    panels::{
        ASSET_PANEL, AssetPanel, BROWSER_PANEL, BrowserPanel, EXPLORER_PANEL, FILE_PANEL, FilePanel, IMAGE_PANEL,
        INBOX_PANEL, ImagePanel, InboxPanel, ProjectsPanel, TERMINAL_PANEL, TerminalPanel,
        route::{self, AssetReason, Intent, Surface},
    },
    sessions::{Sessions, ShellSpec},
};

/// Bumped whenever the default layout or the file format changes shape; a
/// saved layout with another version is ignored in favor of the default.
pub const LAYOUT_VERSION: usize = 2;

/// `$SCRYNE_LAYOUT`, else `layout.json` in the state directory.
pub fn default_layout_path() -> PathBuf {
    crate::paths::layout_file()
}

/// What is written to disk: the Kit dock state, the window and the file's
/// version. The folders are in `workspace.json`, so the layout belongs to no
/// folder.
#[derive(Serialize, Deserialize)]
struct LayoutFile {
    version: usize,
    dock: DockAreaState,
    /// Read before the window opens (see [`super::window_state::read`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window: Option<SavedWindow>,
    #[serde(default, skip_serializing_if = "FocusState::is_default")]
    focus: FocusState,
}

pub(super) fn to_json(dock: &DockAreaState, window: Option<SavedWindow>, focus: FocusState) -> String {
    let file = LayoutFile { version: LAYOUT_VERSION, dock: dock.clone(), window, focus };
    serde_json::to_string_pretty(&file).unwrap_or_else(|err| {
        eprintln!("scryne: cannot serialize the layout: {err}");
        String::new()
    })
}

pub(super) fn from_json(json: &str) -> anyhow::Result<(DockAreaState, FocusState)> {
    let file: LayoutFile = serde_json::from_str(json).context("parse layout")?;
    if file.version != LAYOUT_VERSION {
        bail!("layout version {} is not {LAYOUT_VERSION}", file.version);
    }
    if file.dock.version != Some(LAYOUT_VERSION) {
        bail!("dock state version {:?} is not {LAYOUT_VERSION}", file.dock.version);
    }
    Ok((file.dock, file.focus))
}

/// A tab group holding `panels`, in order.
pub(super) fn tabs(panels: impl IntoIterator<Item = Arc<dyn BasePanelView>>, cx: &App) -> DockLayout {
    panels.into_iter().fold(DockLayout::tabs(), |tabs, panel| tabs.panel_view(panel, cx))
}

/// Where a session starts when nothing says otherwise: the first project
/// folder that still exists, else the home directory.
pub fn start_dir(cx: &App) -> PathBuf {
    Projects::paths(cx).into_iter().find(|folder| folder.is_dir()).unwrap_or_else(crate::paths::home)
}

/// Where a terminal saved in `cwd` restores: there, or the start
/// directory when `cwd` no longer exists (a removed worktree; the PTY would
/// ignore the failed chdir and start wherever Scryne was launched).
pub(super) fn restored_cwd(cwd: &str, cx: &App) -> Option<String> {
    if Path::new(cwd).is_dir() {
        return Some(cwd.to_string());
    }
    start_dir(cx).to_str().map(str::to_string)
}

fn panel_json(context: &PanelBuildContext) -> serde_json::Value {
    match context.info() {
        DockPanelInfo::Panel(value) => value.clone(),
        _ => serde_json::Value::Null,
    }
}

pub(super) fn register_panels(cx: &mut App) {
    register_panel(cx, TERMINAL_PANEL, |context, window, cx| {
        let mut info = panel_json(&context);
        // A saved directory that no longer exists starts in the first
        // project folder, so the bad path is not saved again.
        let saved = info.get("cwd").and_then(|v| v.as_str()).map(str::to_string);
        if let Some(saved) = saved
            && let Some(object) = info.as_object_mut()
        {
            match restored_cwd(&saved, cx) {
                Some(dir) => object.insert("cwd".into(), dir.into()),
                None => object.remove("cwd"),
            };
        }
        if let Some(panel) = TerminalPanel::restore(&info, window, cx) {
            return panel_handle(panel);
        }
        // The saved panel has no session number, or its program would not
        // start. Start the login shell in its place, keeping the session id,
        // title and directory. It no longer runs the profile, so it does not
        // claim it (or its agent conversation).
        let saved = ShellSpec::from_layout(&info);
        let spec = ShellSpec {
            title: saved.title.clone(),
            cwd: saved.cwd.clone().filter(|cwd| cwd.is_dir()).or_else(|| Some(start_dir(cx))),
            program: None,
            args: Vec::new(),
            profile: None,
            agent_session: None,
            ..saved
        };
        match Sessions::spawn(spec, cx) {
            Ok(session) => panel_handle(TerminalPanel::new(session, window, cx)),
            Err(err) => unavailable(context.state(), format!("Could not restart the shell: {err}"), cx),
        }
    });
    register_panel(cx, FILE_PANEL, |context, window, cx| {
        let info = panel_json(&context);
        if let Some(panel) = FilePanel::restore(&info, window, cx) {
            panel_handle(panel)
        } else {
            let path = info.get("path").and_then(|p| p.as_str()).unwrap_or("?");
            unavailable(context.state(), format!("{path} could not be opened."), cx)
        }
    });
    register_panel(cx, IMAGE_PANEL, |context, window, cx| {
        let info = panel_json(&context);
        if let Some(panel) = ImagePanel::restore(&info, window, cx) {
            panel_handle(panel)
        } else {
            let path = info.get("path").and_then(|p| p.as_str()).unwrap_or("?");
            unavailable(context.state(), format!("{path} could not be opened."), cx)
        }
    });
    // Routed again: a file that has become readable text or an image
    // since comes back in its own panel.
    register_panel(cx, ASSET_PANEL, |context, window, cx| {
        let info = panel_json(&context);
        let path = info.get("path").and_then(|p| p.as_str()).map(PathBuf::from);
        let diff = info.get("diff").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let intent = if diff { Intent::Diff } else { Intent::Open };
        let restored = match path.as_deref().map(|path| route::route(path, intent)) {
            Some(Surface::Asset(reason)) => AssetPanel::restore(&info, reason, cx).map(panel_handle),
            // A media tab stays one; Play shows it in the Browser Preview.
            Some(Surface::Player(media)) => AssetPanel::restore(&info, AssetReason::Media(media), cx).map(panel_handle),
            Some(Surface::Image) => ImagePanel::restore(&info, window, cx).map(panel_handle),
            Some(_) => {
                let mut info = info.clone();
                if diff {
                    info["mode"] = "diff".into();
                }
                FilePanel::restore(&info, window, cx).map(panel_handle)
            }
            None => None,
        };
        restored.unwrap_or_else(|| {
            let path = info.get("path").and_then(|p| p.as_str()).unwrap_or("?");
            unavailable(context.state(), format!("{path} could not be opened."), cx)
        })
    });
    // The same address and project; the page loads again once drawn.
    register_panel(cx, BROWSER_PANEL, |context, window, cx| {
        panel_handle(BrowserPanel::restore(&panel_json(&context), window, cx))
    });
    register_panel(cx, INBOX_PANEL, |context, window, cx| {
        match InboxPanel::restore(&panel_json(&context), window, cx) {
            Some(panel) => panel_handle(panel),
            None => unavailable(context.state(), "The Inbox could not be restored.".into(), cx),
        }
    });
    register_panel(cx, EXPLORER_PANEL, |context, window, cx| {
        let info = panel_json(&context);
        match ProjectsPanel::restore(&info, window, cx) {
            Some(panel) => panel_handle(panel),
            None => unavailable(context.state(), "The explorer could not be restored.".into(), cx),
        }
    });
}

fn unavailable(state: &PanelState, reason: String, cx: &mut App) -> Arc<dyn BasePanelView> {
    let state = state.clone();
    panel_handle(cx.new(|cx| UnavailablePanel { state, reason: reason.into(), focus: cx.focus_handle() }))
}

/// Stands in for a saved panel that cannot be rebuilt (a deleted file, a
/// shell that cannot start). It writes the original state back on the next
/// save, so a temporary failure does not erase the panel from the layout.
pub struct UnavailablePanel {
    state: PanelState,
    reason: SharedString,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for UnavailablePanel {}

impl Focusable for UnavailablePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for UnavailablePanel {
    fn panel_name(&self) -> &'static str {
        "scryne.unavailable"
    }

    fn dump(&self, _: &App) -> PanelState {
        self.state.clone()
    }
}

impl Panel for UnavailablePanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Unavailable"
    }
}

impl Render for UnavailablePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .track_focus(&self.focus)
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(IconName::TriangleAlert).size_6())
            .child(self.reason.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::component::dock::{DockAreaState, PanelInfo, PanelState};

    use super::{FocusState, LAYOUT_VERSION, from_json, to_json};
    use crate::{
        config,
        panels::TERMINAL_PANEL,
        sessions::{ShellSpec, launch},
    };

    /// A dock whose only panel is a terminal saved from `spec`.
    fn dock_with(spec: &ShellSpec) -> DockAreaState {
        let mut panel = PanelState::new(TERMINAL_PANEL);
        panel.info = PanelInfo::panel(spec.to_layout());
        DockAreaState { version: Some(LAYOUT_VERSION), center: panel, ..Default::default() }
    }

    fn saved_spec(dock: &DockAreaState) -> ShellSpec {
        match &dock.center.info {
            PanelInfo::Panel(info) => ShellSpec::from_layout(info),
            other => panic!("not a panel: {other:?}"),
        }
    }

    #[test]
    fn session_ids_survive_a_layout_round_trip() {
        let text = r#"{ "profiles": { "a": { "command": "agent --id {agent_session}", "agent": true,
                                             "resume": "agent --resume {agent_session}", "restore": "ask",
                                             "shift_enter": "\n", "watch": [{ "pattern": "y/n" }] } } }"#;
        let settings = config::parse(text, Path::new("settings.jsonc"), &|_| None).unwrap();
        let mut spec = launch::spec_for("a", &settings.profiles["a"], "/w/repo".into());
        spec.project = Some(7);

        let focus = FocusState { on: true, current: Some(7) };
        let json = to_json(&dock_with(&spec), None, focus);
        let (dock, restored_focus) = from_json(&json).unwrap();
        let restored = saved_spec(&dock);

        assert_eq!(restored_focus, focus);
        assert_eq!(restored.session_id, spec.session_id);
        assert!(restored.agent_session.is_some());
        assert_eq!(restored.agent_session, spec.agent_session);
        assert_eq!(restored.profile, spec.profile);
        assert_eq!(restored.cwd, spec.cwd);
        assert_eq!(restored.watch, spec.watch);
        assert_eq!(restored.project, Some(7));
        // The typed command is not replayed by a restore.
        assert_eq!(restored.command, None);
    }

    #[test]
    fn a_layout_of_another_version_is_ignored() {
        let json = to_json(&dock_with(&ShellSpec::default()), None, FocusState::default());
        assert!(from_json(&json).is_ok());
        assert!(!json.contains("\"focus\""), "focus mode is saved only when set");
        assert!(!json.contains("\"root\""));
        let old = json.replacen(&format!("\"version\": {LAYOUT_VERSION}"), "\"version\": 1", 1);
        assert!(from_json(&old).is_err());
    }
}
