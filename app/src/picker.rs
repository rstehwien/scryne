//! Searchable panel picker (Ctrl/Cmd+K; Ctrl+Shift+K in a terminal): every panel in the workspace, with
//! where it lives and whether it needs attention, then the workspace commands,
//! filtered by space-separated terms ("readme repo-033"). Enter shows and
//! focuses the panel, wherever it is hidden, or runs the command.
//!
//! Built on the Kit `Command` palette inside a `Dialog`, with the palette's own
//! filter turned off: it matches one substring against the label, and the
//! picker needs multi-term matching across label, detail, and area.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, WindowExt as _,
    command::{Command, CommandItem, CommandState},
    dock::DockPlacement,
    h_flex,
    kbd::Kbd,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::{
    attention::{Attention, AttentionKind},
    panels::PanelKind,
    sessions::TerminalSession,
    workspace::{PanelEntity, PanelInfo, Workspace, area_name},
};

pub fn init(_cx: &mut App) {}

/// What choosing an entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerTarget {
    /// Show and focus the panel with this key.
    Panel(SharedString),
    /// Open a file that no panel shows yet.
    OpenPath(PathBuf),
    /// Show a session whose panel was closed: a running one, or one that
    /// exited afterwards and needs attention.
    Reattach(u64),
    /// Run a workspace command.
    Command(PickerCommand),
    /// Close this workspace folder.
    CloseFolder(PathBuf),
    /// Open this recently closed folder again.
    ReopenFolder(PathBuf),
}

/// A workspace command the picker lists after the panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerCommand {
    OpenFolder,
    ReloadSettings,
    ResetLayout,
}

impl PickerCommand {
    pub const ALL: [Self; 3] = [Self::OpenFolder, Self::ReloadSettings, Self::ResetLayout];
}

/// One row of the picker.
#[derive(Clone, Debug)]
pub struct PickerEntry {
    pub target: PickerTarget,
    /// `None` for a command.
    pub kind: Option<PanelKind>,
    pub label: SharedString,
    pub detail: SharedString,
    pub area: SharedString,
    pub attention: Option<AttentionKind>,
    /// Not on screen: a background tab, or in a collapsed dock.
    pub hidden: bool,
}

pub struct Picker {
    workspace: WeakEntity<Workspace>,
    state: Entity<CommandState>,
    /// The open folders, for relative paths.
    folders: Vec<PathBuf>,
    /// Everything the picker can show, snapshotted when it opens.
    all: Vec<PickerEntry>,
    open_paths: Vec<PathBuf>,
    query: String,
    entries: Vec<PickerEntry>,
    /// Escape closes the picker even with a query typed: the palette would
    /// otherwise spend the first Escape clearing the query.
    escape: Option<Subscription>,
}

impl Picker {
    pub fn new(workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            workspace,
            state: cx.new(|cx| CommandState::new(window, cx)),
            folders: Vec::new(),
            all: Vec::new(),
            open_paths: Vec::new(),
            query: String::new(),
            entries: Vec::new(),
            escape: None,
        }
    }

    /// The rows matching the current query, best first.
    pub fn entries(&self) -> &[PickerEntry] {
        &self.entries
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn is_open(&self) -> bool {
        self.escape.is_some()
    }

    /// Type `query` into the open picker.
    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state
            .update(cx, |state, cx| state.set_query(query.to_string(), window, cx));
        self.on_query(query, cx);
    }

    /// Choose the entry at `ix` of [`Self::entries`], as Enter would.
    pub fn confirm(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get(ix).cloned() else {
            return;
        };
        self.close(window, cx);
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        workspace.update(cx, |workspace, cx| match entry.target {
            PickerTarget::Panel(key) => {
                workspace.focus_key(&key, window, cx);
            }
            PickerTarget::OpenPath(path) => {
                workspace.open_file(path, window, cx);
            }
            PickerTarget::Reattach(id) => {
                workspace.reattach_session(id, window, cx);
            }
            PickerTarget::Command(PickerCommand::ReloadSettings) => {
                workspace.reload_settings(window, cx);
            }
            PickerTarget::Command(PickerCommand::ResetLayout) => {
                workspace.reset_layout(window, cx);
            }
            PickerTarget::Command(PickerCommand::OpenFolder) => {
                workspace.open_folder_dialog(window, cx);
            }
            PickerTarget::CloseFolder(path) => {
                workspace.close_folder(&path, window, cx);
            }
            PickerTarget::ReopenFolder(path) => {
                workspace.reopen_folder(path, window, cx);
            }
        });
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.escape.take().is_some() && window.has_active_dialog(cx) {
            window.close_dialog(cx);
        }
    }

    /// Show the picker over `panels`, plus `detached` sessions that no panel
    /// shows, then the commands: one to close each of `folders`, and one to
    /// reopen each of `recent`. Called by the workspace.
    pub fn open(
        &mut self,
        panels: Vec<PanelInfo>,
        detached: Vec<Entity<TerminalSession>>,
        folders: Vec<PathBuf>,
        recent: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_paths = panels
            .iter()
            .filter_map(|info| match &info.entity {
                PanelEntity::File(panel) => Some(panel.read(cx).path().clone()),
                _ => None,
            })
            .collect();
        self.all = panels.iter().map(|info| panel_entry(info, &folders)).collect();
        let attention = Attention::global(cx);
        self.all.extend(detached.iter().map(|session| {
            let session = session.read(cx);
            let state = if session.is_alive() { "running" } else { "exited" };
            PickerEntry {
                target: PickerTarget::Reattach(session.id),
                kind: Some(PanelKind::Terminal),
                label: if session.spec.title.is_empty() { session.title() } else { session.spec.title.clone() },
                detail: match session.pid() {
                    Some(pid) => format!("{state}, no panel · pid {pid}").into(),
                    None => format!("{state}, no panel").into(),
                },
                area: "Detached".into(),
                attention: attention.read(cx).get(&session.key()).map(|entry| entry.kind),
                hidden: true,
            }
        }));
        self.all.extend(PickerCommand::ALL.map(command_entry));
        self.all.extend(folders.iter().map(|folder| folder_entry(PickerTarget::CloseFolder(folder.clone()))));
        self.all.extend(recent.iter().map(|folder| folder_entry(PickerTarget::ReopenFolder(folder.clone()))));
        self.folders = folders;
        self.set_query("", window, cx);

        let picker = cx.entity();
        let weak = cx.weak_entity();
        self.escape = Some(cx.intercept_keystrokes(move |event, window, cx| {
            let key = &event.keystroke;
            if key.key == "escape" && !key.modifiers.modified() {
                cx.stop_propagation();
                _ = weak.update(cx, |picker, cx| picker.close(window, cx));
            }
        }));

        let state = self.state.clone();
        let focus_on_mount = Rc::new(Cell::new(true));
        let on_close = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let picker = picker.clone();
            let state = state.clone();
            let focus_on_mount = focus_on_mount.clone();
            let on_close = on_close.clone();
            dialog
                .close_button(false)
                .p_0()
                .w(px(640.))
                .margin_top(px(88.))
                .on_close(move |_, _, cx| {
                    _ = on_close.update(cx, |picker, _| picker.escape = None);
                })
                .content(move |content, window, cx| {
                    if focus_on_mount.replace(false) {
                        let state = state.clone();
                        window.defer(cx, move |window, cx| state.read(cx).focus_handle(cx).focus(window, cx));
                    }
                    content.child(picker.clone())
                })
        });
        cx.notify();
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = query.to_string();
        self.entries = rank(&self.all, query).into_iter().map(|ix| self.all[ix].clone()).collect();
        if let Some(open) = self.path_entry(query.trim()) {
            self.entries.insert(0, open);
        }
        cx.notify();
    }

    /// "Open <path>" when the query names a file in a folder (the first
    /// folder that has it) or an absolute file that no panel shows.
    fn path_entry(&self, query: &str) -> Option<PickerEntry> {
        if query.is_empty() || query.contains(char::is_whitespace) {
            return None;
        }
        let query = Path::new(query);
        let candidates: Vec<PathBuf> = match query.is_absolute() {
            true => vec![query.to_path_buf()],
            false => self.folders.iter().map(|folder| folder.join(query)).collect(),
        };
        let path = candidates.into_iter().find_map(|path| path.canonicalize().ok().filter(|path| path.is_file()))?;
        if self.open_paths.contains(&path) {
            return None;
        }
        let shown = crate::workspace::folders::display_path(&path, &self.folders);
        Some(PickerEntry {
            target: PickerTarget::OpenPath(path),
            kind: Some(PanelKind::File),
            label: format!("Open {shown}").into(),
            detail: "file not open yet".into(),
            area: area_name(DockPlacement::Center).into(),
            attention: None,
            hidden: true,
        })
    }

    fn item(entry: &PickerEntry) -> CommandItem {
        let entry = entry.clone();
        CommandItem::new()
            .label(entry.label.clone())
            .keywords([entry.detail.clone()])
            .child(move |_, cx| entry_row(&entry, cx))
    }
}

fn panel_entry(info: &PanelInfo, folders: &[PathBuf]) -> PickerEntry {
    let detail = crate::workspace::relative_to_folders(&info.detail, folders);
    PickerEntry {
        target: PickerTarget::Panel(info.key.clone()),
        kind: Some(info.kind),
        label: info.label.clone(),
        detail,
        area: area_name(info.placement).into(),
        attention: info.attention.as_ref().map(|entry| entry.kind),
        hidden: !info.visible,
    }
}

fn command_entry(command: PickerCommand) -> PickerEntry {
    let (label, detail) = match command {
        PickerCommand::OpenFolder => ("Open folder…", "add folders to the workspace"),
        PickerCommand::ReloadSettings => ("Reload settings", "read settings.jsonc again"),
        PickerCommand::ResetLayout => ("Reset layout", "discard the saved layout"),
    };
    PickerEntry {
        target: PickerTarget::Command(command),
        kind: None,
        label: label.into(),
        detail: detail.into(),
        area: "Command".into(),
        attention: None,
        hidden: false,
    }
}

/// "Close folder <name>" for an open folder, or the name of a recent one.
fn folder_entry(target: PickerTarget) -> PickerEntry {
    let (path, area) = match &target {
        PickerTarget::CloseFolder(path) => (path, "Folder"),
        PickerTarget::ReopenFolder(path) => (path, "Recent"),
        _ => unreachable!("not a folder target"),
    };
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let label = match &target {
        PickerTarget::CloseFolder(_) => format!("Close folder {name}"),
        _ => name,
    };
    PickerEntry {
        label: label.into(),
        detail: path.display().to_string().into(),
        target,
        kind: None,
        area: area.into(),
        attention: None,
        hidden: false,
    }
}

/// The indexes of the entries matching `query`, best first. Ties keep the
/// order of `all` (the layout's, then the commands), with attention on top.
fn rank(all: &[PickerEntry], query: &str) -> Vec<usize> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut scored: Vec<(i32, usize)> = all
        .iter()
        .enumerate()
        .filter_map(|(ix, entry)| score(entry, &terms).map(|score| (score, ix)))
        .collect();
    scored.sort_by_key(|(score, ix)| (-score, all[*ix].attention.is_none(), *ix));
    scored.into_iter().map(|(_, ix)| ix).collect()
}

/// Every term must match somewhere. Matches in the label count most, then
/// the detail, then the area and kind; a term that is no substring may still
/// match as a subsequence of the label or detail, weakly.
fn score(entry: &PickerEntry, terms: &[String]) -> Option<i32> {
    let label = entry.label.to_lowercase();
    let detail = entry.detail.to_lowercase();
    let area = format!("{} {}", entry.area, kind_name(entry.kind)).to_lowercase();
    let mut total = 0;
    for term in terms {
        total += if label.starts_with(term.as_str()) {
            120
        } else if label.contains(term.as_str()) {
            100
        } else if detail.contains(term.as_str()) {
            60
        } else if area.contains(term.as_str()) {
            30
        } else if is_subsequence(term, &label) {
            20
        } else if is_subsequence(term, &detail) {
            10
        } else {
            return None;
        };
    }
    Some(total)
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    needle.chars().all(|c| chars.any(|h| h == c))
}

fn kind_name(kind: Option<PanelKind>) -> &'static str {
    match kind {
        Some(PanelKind::Terminal) => "terminal",
        Some(PanelKind::File) => "file",
        Some(PanelKind::Explorer) => "explorer",
        Some(PanelKind::Inbox) => "inbox",
        None => "command",
    }
}

fn entry_row(entry: &PickerEntry, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let icon = match (&entry.target, entry.kind) {
        (PickerTarget::OpenPath(_), _) => IconName::Plus,
        (PickerTarget::Command(PickerCommand::OpenFolder) | PickerTarget::ReopenFolder(_), _) => IconName::FolderOpen,
        (PickerTarget::CloseFolder(_), _) => IconName::Folder,
        (PickerTarget::Command(PickerCommand::ReloadSettings), _) => IconName::Settings,
        (PickerTarget::Command(PickerCommand::ResetLayout), _) => IconName::LayoutDashboard,
        (_, Some(PanelKind::Terminal)) if entry.label.as_ref() == "agent" => IconName::Bot,
        (_, Some(PanelKind::Terminal)) => IconName::SquareTerminal,
        (_, Some(PanelKind::File)) => IconName::FileText,
        (_, Some(PanelKind::Explorer) | None) => IconName::FolderOpen,
        (_, Some(PanelKind::Inbox)) => IconName::Bell,
    };
    let attention = entry.attention.map(|kind| match kind {
        AttentionKind::NeedsInput => "needs input",
        AttentionKind::Bell => "bell",
        AttentionKind::Exited => "exited",
    });

    h_flex()
        .w_full()
        .gap_2p5()
        .py_0p5()
        .child(
            Icon::new(icon)
                .size_4()
                .text_color(if attention.is_some() { theme.warning } else { theme.muted_foreground }),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().flex_none().text_sm().text_color(theme.foreground).child(entry.label.clone()))
                .child(
                    div()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(entry.detail.clone()),
                ),
        )
        .when_some(attention, |this, label| {
            this.child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .px_1p5()
                    .h(px(18.))
                    .rounded(theme.radius)
                    .bg(theme.warning.opacity(0.16))
                    .text_color(theme.warning)
                    .text_xs()
                    .child(div().size(px(6.)).rounded_full().bg(theme.warning))
                    .child(label),
            )
        })
        .when(entry.hidden, |this| {
            this.child(Icon::new(IconName::EyeOff).size_3p5().text_color(theme.muted_foreground.opacity(0.7)))
        })
        .child(
            div()
                .flex_none()
                .px_1p5()
                .h(px(18.))
                .flex()
                .items_center()
                .rounded(theme.radius)
                .bg(theme.muted)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(entry.area.clone()),
        )
        .into_any_element()
}

fn key_hint(keys: &'static str, label: &'static str, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .gap_1()
        .children(
            keys.split(' ')
                .filter_map(|key| Keystroke::parse(key).ok())
                .map(|key| Kbd::new(key).outline()),
        )
        .child(div().text_color(theme.muted_foreground).child(label))
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on_query = cx.weak_entity();
        let on_confirm = cx.weak_entity();
        let count = self.entries.len();
        let total = self.all.len();

        v_flex().w_full().child(
            Command::new(&self.state)
                .bordered(false)
                .filterable(false)
                .rounded(cx.theme().radius_lg)
                .placeholder("Go to a panel, run a command, or type a path to open…")
                .min_h(px(120.))
                .max_h(px(440.))
                .items(self.entries.iter().map(Self::item))
                .empty(|_, _, cx| {
                    v_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .py_6()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(Icon::new(IconName::Search).size_6())
                        .child("Nothing matches")
                })
                .on_query(move |query, _, cx| {
                    _ = on_query.update(cx, |picker, cx| picker.on_query(query, cx));
                })
                .on_confirm(move |index, window, cx| {
                    _ = on_confirm.update(cx, |picker, cx| picker.confirm(index.row, window, cx));
                })
                .footer(move |_, _, cx| {
                    h_flex()
                        .gap_4()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(key_hint("up down", "navigate", cx))
                        .child(key_hint("enter", "choose", cx))
                        .child(key_hint("escape", "close", cx))
                        .child(div().flex_1())
                        .child(format!("{count} of {total}"))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{PickerCommand, PickerEntry, PickerTarget, command_entry, folder_entry, rank};
    use crate::panels::PanelKind;

    fn panel(label: &str) -> PickerEntry {
        PickerEntry {
            target: PickerTarget::Panel(format!("key:{label}").into()),
            kind: Some(PanelKind::Terminal),
            label: label.to_string().into(),
            detail: "~/src".into(),
            area: "Center".into(),
            attention: None,
            hidden: false,
        }
    }

    fn all() -> Vec<PickerEntry> {
        let mut all = vec![panel("agent"), panel("shell"), panel("logs")];
        all.extend(PickerCommand::ALL.map(command_entry));
        all
    }

    fn labels(all: &[PickerEntry], query: &str) -> Vec<String> {
        rank(all, query).into_iter().map(|ix| all[ix].label.to_string()).collect()
    }

    #[test]
    fn commands_follow_the_panels() {
        assert_eq!(labels(&all(), ""), ["agent", "shell", "logs", "Open folder…", "Reload settings", "Reset layout"]);
    }

    #[test]
    fn folders_are_closed_and_reopened_by_name() {
        let mut all = all();
        all.push(folder_entry(PickerTarget::CloseFolder(PathBuf::from("/w/alpha"))));
        all.push(folder_entry(PickerTarget::ReopenFolder(PathBuf::from("/w/beta"))));
        assert_eq!(labels(&all, "close alpha"), ["Close folder alpha"]);
        assert_eq!(labels(&all, "recent beta"), ["beta"]);
        assert_eq!(labels(&all, "open folder")[0], "Open folder…");
    }

    #[test]
    fn commands_are_found_by_name() {
        assert_eq!(labels(&all(), "reload")[0], "Reload settings");
        assert_eq!(labels(&all(), "reset lay")[0], "Reset layout");
        assert_eq!(labels(&all(), "command"), ["Open folder…", "Reload settings", "Reset layout"]);
    }

    #[test]
    fn choosing_a_command_runs_it() {
        let entry = command_entry(PickerCommand::ReloadSettings);
        assert_eq!(entry.target, PickerTarget::Command(PickerCommand::ReloadSettings));
        assert_eq!(entry.kind, None);
    }
}
