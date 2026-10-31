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
use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::{
    panels::{EXPLORER_PANEL, ExplorerPanel, FILE_PANEL, FilePanel, TERMINAL_PANEL, TerminalPanel},
    sessions::{Sessions, ShellSpec},
};

/// Bumped whenever the default layout or the file format changes shape; a
/// saved layout with another version is ignored in favor of the default.
pub const LAYOUT_VERSION: usize = 1;

/// `$SCRYNE_LAYOUT`, else `layout.json` in the state directory.
pub fn default_layout_path() -> PathBuf {
    crate::paths::layout_file()
}

/// What is written to disk: the Kit dock state plus what it does not carry.
#[derive(Serialize, Deserialize)]
struct LayoutFile {
    version: usize,
    /// The workspace root the layout was saved for. A layout for another
    /// root would restore another project's explorer and files.
    root: PathBuf,
    dock: DockAreaState,
}

pub(super) fn to_json(root: &Path, dock: &DockAreaState) -> String {
    let file = LayoutFile { version: LAYOUT_VERSION, root: root.to_path_buf(), dock: dock.clone() };
    serde_json::to_string_pretty(&file).unwrap_or_else(|err| {
        eprintln!("scryne: cannot serialize the layout: {err}");
        String::new()
    })
}

pub(super) fn from_json(json: &str, root: &Path) -> anyhow::Result<DockAreaState> {
    let file: LayoutFile = serde_json::from_str(json).context("parse layout")?;
    if file.version != LAYOUT_VERSION {
        bail!("layout version {} is not {LAYOUT_VERSION}", file.version);
    }
    if file.root != root {
        bail!("layout is for {}, not {}", file.root.display(), root.display());
    }
    if file.dock.version != Some(LAYOUT_VERSION) {
        bail!("dock state version {:?} is not {LAYOUT_VERSION}", file.dock.version);
    }
    Ok(file.dock)
}

/// A tab group holding `panels`, in order.
pub(super) fn tabs(panels: impl IntoIterator<Item = Arc<dyn BasePanelView>>, cx: &App) -> DockLayout {
    panels
        .into_iter()
        .fold(DockLayout::tabs(), |tabs, panel| tabs.panel_view(panel, cx))
}

/// The root of the workspace being built or restored, for panel factories
/// (which the registry calls without any workspace at hand).
struct WorkspaceRoot(PathBuf);
impl Global for WorkspaceRoot {}

pub(super) fn set_workspace_root(root: &Path, cx: &mut App) {
    cx.set_global(WorkspaceRoot(root.to_path_buf()));
    // File panels show paths relative to it (`repo-033/README.md`).
    // `crate::init` sets up documents before any workspace exists.
    let documents = crate::documents::Documents::global(cx);
    documents.update(cx, |documents, _| documents.set_workspace_root(Some(root.to_path_buf())));
}

/// The current workspace root, if a workspace has been created.
pub fn workspace_root(cx: &App) -> Option<&Path> {
    cx.try_global::<WorkspaceRoot>().map(|root| root.0.as_path())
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
        // A saved directory that no longer exists (a removed worktree): the
        // PTY ignores a failed chdir, so the shell would start wherever
        // Scryne was launched and the bad path would be saved again. Start
        // in the workspace root instead.
        let cwd_gone = info.get("cwd").and_then(|v| v.as_str()).is_some_and(|cwd| !Path::new(cwd).is_dir());
        if cwd_gone && let Some(object) = info.as_object_mut() {
            match workspace_root(cx).and_then(Path::to_str) {
                Some(root) => object.insert("cwd".into(), root.into()),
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
            title: Some(saved.title.clone()).filter(|title| !title.is_empty()).unwrap_or_else(|| "shell".into()),
            cwd: saved
                .cwd
                .clone()
                .filter(|cwd| cwd.is_dir())
                .or_else(|| workspace_root(cx).map(Path::to_path_buf)),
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
        match FilePanel::restore(&info, window, cx) {
            Some(panel) => panel_handle(panel),
            None => {
                let path = info.get("path").and_then(|p| p.as_str()).unwrap_or("?");
                unavailable(context.state(), format!("{path} could not be opened."), cx)
            }
        }
    });
    register_panel(cx, EXPLORER_PANEL, |context, window, cx| {
        let info = panel_json(&context);
        match ExplorerPanel::restore(&info, window, cx) {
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

    use super::{LAYOUT_VERSION, from_json, to_json};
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
        let spec = launch::spec_for("a", &settings.profiles["a"], "/w/repo".into());
        let root = Path::new("/w");

        let json = to_json(root, &dock_with(&spec));
        let restored = saved_spec(&from_json(&json, root).unwrap());

        assert_eq!(restored.session_id, spec.session_id);
        assert!(restored.agent_session.is_some());
        assert_eq!(restored.agent_session, spec.agent_session);
        assert_eq!(restored.profile, spec.profile);
        assert_eq!(restored.cwd, spec.cwd);
        assert_eq!(restored.watch, spec.watch);
        // The typed command is not replayed by a restore.
        assert_eq!(restored.command, None);
    }
}
