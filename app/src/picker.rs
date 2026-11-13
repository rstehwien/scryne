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
    sync::Arc,
};

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, IndexPath, WindowExt as _,
    command::{Command, CommandItem, CommandState},
    dock::DockPlacement,
    h_flex,
    kbd::Kbd,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, Focusable, Hsla, IntoElement, Keystroke, ParentElement, Render,
    SharedString, Styled, Subscription, WeakEntity, Window, div, px,
};

use indexmap::IndexMap;

use crate::{
    attention::AttentionEntry,
    config::{Profile, ProfileKind},
    panels::{PanelKind, browser::policy},
    sessions::{TerminalSession, identity, status::Status},
    workspace::{PanelInfo, Workspace, area_name, projects::ProjectId},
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
    /// Open a web address in the Browser Preview (spec 009 R3.2).
    OpenUrl(String),
    /// New session: start this profile. An agent in a project of one
    /// folder starts there (spec 009 R5.2); else the directory step.
    Profile(String),
    /// New session: the directory step with this profile, whatever the
    /// project holds.
    ChooseDirectory(String),
    /// New session: open `settings.jsonc`.
    EditProfiles,
    /// New session: start the chosen profile in this directory.
    StartIn(PathBuf),
}

/// Where New session's session goes, decided as the picker opens, before
/// it takes the focus (spec R4.1, spec 009 R5.2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionTarget {
    /// The project it joins (`None`: a new one).
    pub project: Option<ProjectId>,
    /// That project's name, shown in the prompt.
    pub name: Option<SharedString>,
    /// The directory step's default.
    pub dir: PathBuf,
    /// The project's only item, a folder: where an agent starts unasked.
    pub folder: Option<PathBuf>,
}

/// What the picker is choosing.
#[derive(Clone, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Panels,
    /// New session's first step.
    Profiles,
    /// New session's second step, for this profile.
    Directory(String),
}

/// A workspace command the picker lists after the panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerCommand {
    NewProject,
    /// Add folders to the project a new session would join (spec R4.1).
    AddFolder,
    /// Show the Browser Preview, opening an empty one (spec 009 R3.1).
    Browser,
    ReloadSettings,
    ResetLayout,
    /// `inbox.minimize` (spec 010 R5.3).
    MinimizeInbox,
}

impl PickerCommand {
    pub const ALL: [Self; 6] = [
        Self::NewProject,
        Self::AddFolder,
        Self::Browser,
        Self::ReloadSettings,
        Self::ResetLayout,
        Self::MinimizeInbox,
    ];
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
    pub attention: Option<AttentionEntry>,
    /// Not on screen: a background tab, or in a collapsed dock.
    pub hidden: bool,
    /// A profile's icon and tint, drawn in place of the kind's icon.
    pub glyph: Option<(Arc<[u8]>, Option<Hsla>)>,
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
    mode: Mode,
    /// The directory step's default, which relative typed paths start from.
    default_dir: Option<PathBuf>,
    /// Where New session's session goes.
    session: SessionTarget,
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
            mode: Mode::Panels,
            default_dir: None,
            session: SessionTarget::default(),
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
        self.state.update(cx, |state, cx| state.set_query(query.to_string(), window, cx));
        self.on_query(query, cx);
    }

    /// Choose the entry at `ix` of [`Self::entries`], as Enter would.
    pub fn confirm(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get(ix).cloned() else {
            return;
        };
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        // A profile leads to the directory step, in the same dialog, unless
        // an agent can start in its project's one folder.
        let profile = match &entry.target {
            PickerTarget::Profile(profile) => match self.quick_folder(profile, &workspace, cx) {
                Some(folder) => Some((profile.clone(), Some(folder))),
                None => Some((profile.clone(), None)),
            },
            PickerTarget::ChooseDirectory(profile) => Some((profile.clone(), None)),
            _ => None,
        };
        let project = self.session.project;
        match profile {
            Some((profile, Some(folder))) => {
                self.mode = Mode::Panels;
                self.close(window, cx);
                workspace.update(cx, |workspace, cx| workspace.start_profile_in(&profile, folder, project, window, cx));
                return;
            }
            Some((profile, None)) => {
                let (default, folders) = {
                    let workspace = workspace.read(cx);
                    let default = Some(self.session.dir.clone()).filter(|dir| dir.is_dir());
                    (default.unwrap_or_else(|| workspace.project_dir(project, cx)), workspace.folders(cx))
                };
                self.choose_directory(profile, default, folders, window, cx);
                return;
            }
            None => {}
        }
        let mode = std::mem::take(&mut self.mode);
        self.close(window, cx);
        workspace.update(cx, |workspace, cx| match entry.target {
            PickerTarget::Panel(key) => {
                workspace.focus_key(&key, window, cx);
            }
            PickerTarget::OpenPath(path) => {
                workspace.open_any_file(path, window, cx);
            }
            PickerTarget::Reattach(id) => {
                workspace.reattach_session(id, window, cx);
            }
            PickerTarget::Command(PickerCommand::NewProject) => {
                workspace.open_new_project(window, cx);
            }
            PickerTarget::Command(PickerCommand::AddFolder) => {
                workspace.add_folder_dialog(window, cx);
            }
            PickerTarget::Command(PickerCommand::ReloadSettings) => {
                workspace.reload_settings(window, cx);
            }
            PickerTarget::Command(PickerCommand::ResetLayout) => {
                workspace.reset_layout(window, cx);
            }
            PickerTarget::Command(PickerCommand::MinimizeInbox) => {
                workspace.minimize_inbox(window, cx);
            }
            PickerTarget::EditProfiles => {
                workspace.edit_profiles(window, cx);
            }
            PickerTarget::StartIn(dir) => {
                if let Mode::Directory(profile) = mode {
                    workspace.start_profile_in(&profile, dir, project, window, cx);
                }
            }
            PickerTarget::Command(PickerCommand::Browser) => {
                workspace.show_browser(window, cx);
            }
            PickerTarget::OpenUrl(url) => {
                if let Err(err) = workspace.open_url(&url, window, cx) {
                    window.push_notification(err, cx);
                }
            }
            PickerTarget::Profile(_) | PickerTarget::ChooseDirectory(_) => {}
        });
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.escape.take().is_some() && window.has_active_dialog(cx) {
            window.close_dialog(cx);
        }
    }

    /// Show the picker over `panels`, plus `detached` sessions that no panel
    /// shows, then the commands. `folders` (every project's items) make
    /// paths relative. Called by the workspace.
    pub fn open(
        &mut self,
        panels: Vec<PanelInfo>,
        detached: Vec<Entity<TerminalSession>>,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_paths = panels.iter().filter_map(|info| info.entity.file_path(cx)).collect();
        self.all = panels.iter().map(|info| panel_entry(info, &folders)).collect();
        self.all.extend(detached.iter().map(|session| {
            let session = session.read(cx);
            let state = if session.is_alive() { "running" } else { "exited" };
            PickerEntry {
                target: PickerTarget::Reattach(session.id),
                kind: Some(PanelKind::Terminal),
                label: session.label(),
                detail: match session.pid() {
                    Some(pid) => format!("{state}, no panel · pid {pid}").into(),
                    None => format!("{state}, no panel").into(),
                },
                area: "Detached".into(),
                attention: session.attention(),
                hidden: true,
                glyph: None,
            }
        }));
        self.all.extend(PickerCommand::ALL.map(command_entry));
        self.folders = folders;
        self.mode = Mode::Panels;
        self.default_dir = None;
        self.show(window, cx);
    }

    /// Show the dialog over the entries in [`Self::all`].
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_query("", window, cx);
        self.highlight_first(window, cx);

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
        // A web address the owner typed comes first, then a file path.
        if let Some(open) =
            self.path_entry(query.trim()).or_else(|| url_entry(query).filter(|_| self.mode == Mode::Panels))
        {
            self.entries.insert(0, open);
        }
        cx.notify();
    }

    /// The project New session names, while it is open.
    pub fn new_session_project(&self) -> Option<&str> {
        self.new_session_step()?;
        self.session.name.as_deref()
    }

    /// Spec 009 R5.2: the folder `profile` starts in without the directory
    /// step: an agent's, when the project still holds just the folder it
    /// held as the picker opened. A folder gone since asks; it never falls
    /// back to home.
    fn quick_folder(&self, profile: &str, workspace: &Entity<Workspace>, cx: &App) -> Option<PathBuf> {
        let folder = self.session.folder.as_ref()?;
        let agent = crate::config::settings(cx).profiles.get(profile).is_some_and(|p| p.kind() == ProfileKind::Agent);
        let now = workspace.read(cx).single_folder(self.session.project, cx);
        (agent && now.as_ref() == Some(folder)).then(|| folder.clone())
    }

    /// Which New session step is showing, if any: `Some(None)` for the
    /// profiles, `Some(Some(profile))` for the directory.
    pub fn new_session_step(&self) -> Option<Option<&str>> {
        match &self.mode {
            Mode::Panels => None,
            Mode::Profiles => Some(None),
            Mode::Directory(profile) => Some(Some(profile)),
        }
    }

    /// "Open <path>" when the query names a file in a folder (the first
    /// folder that has it) or an absolute file that no panel shows. In the
    /// directory step, "Start in <dir>" for an existing directory.
    fn path_entry(&self, query: &str) -> Option<PickerEntry> {
        match self.mode {
            Mode::Panels => {}
            Mode::Profiles => return None,
            // A directory may have spaces in its name.
            Mode::Directory(_) => return self.dir_entry(query).filter(|_| !query.is_empty()),
        }
        if query.is_empty() || query.contains(char::is_whitespace) {
            return None;
        }
        let query = Path::new(query);
        let candidates: Vec<PathBuf> = if query.is_absolute() {
            vec![query.to_path_buf()]
        } else {
            self.folders.iter().map(|folder| folder.join(query)).collect()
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
            glyph: None,
        })
    }

    /// "Start in <dir>" for a typed directory: absolute, under `~`, or
    /// relative to the default directory.
    fn dir_entry(&self, query: &str) -> Option<PickerEntry> {
        let typed = match query.strip_prefix("~/").or((query == "~").then_some("")) {
            Some(rest) => crate::paths::home().join(rest),
            None => match &self.default_dir {
                Some(base) => base.join(query),
                None => PathBuf::from(query),
            },
        };
        let dir = typed.canonicalize().ok().filter(|dir| dir.is_dir())?;
        Some(PickerEntry {
            label: format!("Start in {}", dir.display()).into(),
            detail: "typed directory".into(),
            area: "Directory".into(),
            ..directory_entry(dir, "")
        })
    }

    /// New session, first step: the profiles in file order; with a project
    /// of one folder, a Choose directory row per agent; then Edit
    /// profiles…. Both steps name the project the session joins.
    pub fn open_new_session(
        &mut self,
        profiles: &IndexMap<String, Profile>,
        session: SessionTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mode = Mode::Profiles;
        self.open_paths.clear();
        self.default_dir = None;
        self.all = new_session_entries(profiles, session.folder.as_deref());
        self.session = session;
        self.all.push(PickerEntry {
            target: PickerTarget::EditProfiles,
            kind: None,
            label: "Edit profiles…".into(),
            detail: "open settings.jsonc".into(),
            area: "Command".into(),
            attention: None,
            hidden: false,
            glyph: None,
        });
        self.show(window, cx);
    }

    /// New session, second step: `default` first, then the workspace
    /// folders; a typed directory works too.
    fn choose_directory(
        &mut self,
        profile: String,
        default: PathBuf,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mode = Mode::Directory(profile);
        self.all = vec![directory_entry(default.clone(), "Default")];
        self.all
            .extend(folders.iter().filter(|dir| **dir != default).map(|dir| directory_entry(dir.clone(), "Folder")));
        self.default_dir = Some(default);
        self.folders = folders;
        self.set_query("", window, cx);
        self.highlight_first(window, cx);
    }

    /// Highlight the first row. The palette otherwise keeps the row number
    /// highlighted in the list it showed before, which an unchanged (empty)
    /// query does not reset.
    fn highlight_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.set_selected_index(Some(IndexPath::new(0)), window, cx));
    }

    /// The highlighted row of [`Self::entries`], which Enter chooses.
    pub fn highlighted(&self, cx: &App) -> Option<usize> {
        self.state.read(cx).selected_index().map(|index| index.row)
    }

    fn placeholder(&self) -> SharedString {
        let project = match &self.session.name {
            Some(name) => format!("in {name}"),
            None => "in a new project".to_string(),
        };
        match self.mode {
            Mode::Panels => "Go to a panel, run a command, or type a path to open…".into(),
            Mode::Profiles => format!("New session {project}: choose a profile…").into(),
            Mode::Directory(_) => format!("Start {project} in: choose or type a directory…").into(),
        }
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
        attention: info.attention,
        hidden: !info.visible,
        glyph: None,
    }
}

/// New session's profile rows: each profile in file order, then, when the
/// project is one `folder`, a Choose directory row for each agent (whose
/// own row starts in that folder).
fn new_session_entries(profiles: &IndexMap<String, Profile>, folder: Option<&Path>) -> Vec<PickerEntry> {
    let agent = |profile: &Profile| profile.kind() == ProfileKind::Agent;
    let quick = |profile: &Profile| folder.filter(|_| agent(profile));
    let mut all: Vec<PickerEntry> =
        profiles.iter().map(|(name, profile)| profile_entry(name, profile, quick(profile))).collect();
    if let Some(folder) = folder {
        all.extend(profiles.iter().filter(|(_, profile)| agent(profile)).map(|(name, profile)| PickerEntry {
            target: PickerTarget::ChooseDirectory(name.clone()),
            kind: None,
            label: format!("Choose directory for {}…", profile_label(name, profile)).into(),
            detail: format!("instead of {}", folder.display()).into(),
            area: "Directory".into(),
            attention: None,
            hidden: false,
            glyph: None,
        }));
    }
    all
}

fn profile_label(name: &str, profile: &Profile) -> String {
    profile.label.clone().filter(|label| !label.is_empty()).unwrap_or_else(|| name.to_string())
}

/// A launch profile: its label (else its name), what it runs, its kind; for
/// an agent starting in `folder` unasked, that folder first.
fn profile_entry(name: &str, profile: &Profile, folder: Option<&Path>) -> PickerEntry {
    let runs = profile.command.as_deref().or(profile.program.as_deref()).unwrap_or("shell");
    let label = profile_label(name, profile);
    let detail = if label == name { runs.to_string() } else { format!("{name} · {runs}") };
    let detail = match folder {
        Some(folder) => format!("in {} · {detail}", folder.display()),
        None => detail,
    };
    PickerEntry {
        target: PickerTarget::Profile(name.to_string()),
        kind: Some(PanelKind::Terminal),
        label: label.into(),
        detail: detail.into(),
        area: format!("{:?}", profile.kind()).into(),
        attention: None,
        hidden: false,
        // Read once here: rows are drawn again on every highlight change.
        glyph: Some((identity::profile_icon(profile).svg().into(), profile.color.as_deref().and_then(identity::color))),
    }
}

/// A directory the new session can start in.
fn directory_entry(dir: PathBuf, area: &'static str) -> PickerEntry {
    let name = dir.file_name().map_or_else(|| dir.display().to_string(), |name| name.to_string_lossy().into_owned());
    PickerEntry {
        label: name.into(),
        detail: dir.display().to_string().into(),
        target: PickerTarget::StartIn(dir),
        kind: None,
        area: area.into(),
        attention: None,
        hidden: false,
        glyph: None,
    }
}

/// "Open <url>" for a typed web address (see [`policy::typed_url`]).
fn url_entry(query: &str) -> Option<PickerEntry> {
    let url = policy::typed_url(query)?;
    Some(PickerEntry {
        label: format!("Open {url}").into(),
        target: PickerTarget::OpenUrl(url),
        kind: Some(PanelKind::Browser),
        detail: "in the Browser Preview".into(),
        area: area_name(DockPlacement::Right).into(),
        attention: None,
        hidden: true,
        glyph: None,
    })
}

fn command_entry(command: PickerCommand) -> PickerEntry {
    let (label, detail) = match command {
        PickerCommand::NewProject => ("New project…", "a name, its folders or files, and a first session"),
        PickerCommand::AddFolder => ("Add folder…", "to the project a new session would join"),
        PickerCommand::Browser => ("Browser preview", "a web page or a local development server, in the right dock"),
        PickerCommand::ReloadSettings => ("Reload settings", "read settings.jsonc again"),
        PickerCommand::ResetLayout => ("Reset layout", "discard the saved layout"),
        PickerCommand::MinimizeInbox => ("Minimize Inbox", "to a strip at the top of the Projects panel"),
    };
    PickerEntry {
        target: PickerTarget::Command(command),
        kind: None,
        label: label.into(),
        detail: detail.into(),
        area: "Command".into(),
        attention: None,
        hidden: false,
        glyph: None,
    }
}

/// The indexes of the entries matching `query`, best first. Ties keep the
/// order of `all` (the layout's, then the commands), with attention on top.
fn rank(all: &[PickerEntry], query: &str) -> Vec<usize> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut scored: Vec<(i32, usize)> =
        all.iter().enumerate().filter_map(|(ix, entry)| score(entry, &terms).map(|score| (score, ix))).collect();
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
        Some(PanelKind::Browser) => "browser",
        None => "command",
    }
}

fn entry_row(entry: &PickerEntry, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let icon = match (&entry.target, entry.kind) {
        (PickerTarget::OpenPath(_), _) => IconName::Plus,
        (PickerTarget::Command(PickerCommand::NewProject), _) => IconName::Plus,
        (PickerTarget::Command(PickerCommand::AddFolder), _) => IconName::FolderOpen,
        (PickerTarget::Command(PickerCommand::ReloadSettings), _) => IconName::Settings,
        (PickerTarget::Command(PickerCommand::ResetLayout), _) => IconName::LayoutDashboard,
        (PickerTarget::Command(PickerCommand::MinimizeInbox), _) => IconName::Minus,
        (PickerTarget::Command(PickerCommand::Browser) | PickerTarget::OpenUrl(_), _) => IconName::Globe,
        (PickerTarget::EditProfiles, _) => IconName::Settings,
        (PickerTarget::StartIn(_) | PickerTarget::ChooseDirectory(_), _) => IconName::Folder,
        (_, Some(PanelKind::Terminal)) if entry.label.as_ref() == "agent" => IconName::Bot,
        (_, Some(PanelKind::Terminal)) => IconName::SquareTerminal,
        (_, Some(PanelKind::File)) => IconName::FileText,
        (_, Some(PanelKind::Explorer) | None) => IconName::FolderOpen,
        (_, Some(PanelKind::Inbox)) => IconName::Bell,
        (_, Some(PanelKind::Browser)) => IconName::Globe,
    };
    let attention = entry.attention.map(|attention| match attention.status {
        status if status.is_needs() => status.label(),
        status @ (Status::Error | Status::Done | Status::Exited) => status.label(),
        _ => "unread",
    });

    let muted = if attention.is_some() { theme.warning } else { theme.muted_foreground };
    let icon = match &entry.glyph {
        Some((svg, tint)) => Icon::default().data(svg).text_color(tint.unwrap_or(muted)),
        None => Icon::new(icon).text_color(muted),
    };
    h_flex()
        .w_full()
        .gap_2p5()
        .py_0p5()
        .child(icon.size_4())
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().flex_none().text_sm().text_color(theme.foreground).child(entry.label.clone()))
                .child(
                    div().min_w_0().text_xs().text_color(theme.muted_foreground).truncate().child(entry.detail.clone()),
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
        .children(keys.split(' ').filter_map(|key| Keystroke::parse(key).ok()).map(|key| Kbd::new(key).outline()))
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
                .placeholder(self.placeholder())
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
    use super::{PickerCommand, PickerEntry, PickerTarget, command_entry, new_session_entries, rank, url_entry};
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
            glyph: None,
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
        assert_eq!(
            labels(&all(), ""),
            [
                "agent",
                "shell",
                "logs",
                "New project…",
                "Add folder…",
                "Browser preview",
                "Reload settings",
                "Reset layout",
                "Minimize Inbox"
            ]
        );
    }

    #[test]
    fn commands_are_found_by_name() {
        assert_eq!(labels(&all(), "reload")[0], "Reload settings");
        assert_eq!(labels(&all(), "reset lay")[0], "Reset layout");
        assert_eq!(labels(&all(), "new proj")[0], "New project…");
        assert_eq!(labels(&all(), "add fold")[0], "Add folder…");
        assert_eq!(labels(&all(), "browser")[0], "Browser preview");
        assert_eq!(labels(&all(), "minimize inbox")[0], "Minimize Inbox");
        assert_eq!(
            labels(&all(), "command"),
            ["New project…", "Add folder…", "Browser preview", "Reload settings", "Reset layout", "Minimize Inbox"]
        );
    }

    #[test]
    fn a_typed_web_address_opens_in_the_browser() {
        let entry = url_entry("localhost:5173").expect("a local server address");
        assert_eq!(entry.target, PickerTarget::OpenUrl("http://localhost:5173/".into()));
        assert_eq!(entry.kind, Some(crate::panels::PanelKind::Browser));
        assert_eq!(entry.label.as_ref(), "Open http://localhost:5173/");
        assert_eq!(
            url_entry(" https://example.com/docs ").map(|e| e.target),
            Some(PickerTarget::OpenUrl("https://example.com/docs".into()))
        );
        for query in ["readme", "src/main.rs", "index.html", "agent shell", ""] {
            assert!(url_entry(query).is_none(), "{query:?}");
        }
    }

    #[test]
    fn choosing_a_command_runs_it() {
        let entry = command_entry(PickerCommand::ReloadSettings);
        assert_eq!(entry.target, PickerTarget::Command(PickerCommand::ReloadSettings));
        assert_eq!(entry.kind, None);
    }

    #[test]
    fn a_project_of_one_folder_offers_choose_directory_for_each_agent() {
        use crate::config::Profile;
        let mut profiles = indexmap::IndexMap::new();
        profiles.insert("shell".to_string(), Profile::default());
        let agent =
            Profile { agent: true, command: Some("claude".into()), label: Some("Claude".into()), ..Default::default() };
        profiles.insert("claude".to_string(), agent);
        let folder = std::path::Path::new("/w/app");

        let rows = new_session_entries(&profiles, Some(folder));
        let targets: Vec<_> = rows.iter().map(|row| row.target.clone()).collect();
        assert_eq!(
            targets,
            [
                PickerTarget::Profile("shell".into()),
                PickerTarget::Profile("claude".into()),
                PickerTarget::ChooseDirectory("claude".into())
            ]
        );
        assert_eq!(rows[1].detail.as_ref(), "in /w/app · claude · claude", "the agent says where it starts");
        assert_eq!(rows[0].detail.as_ref(), "shell", "a shell still asks");
        assert_eq!(rows[2].label.as_ref(), "Choose directory for Claude…");
        // The agent's own row ranks first for its name.
        assert_eq!(rank(&rows, "claude")[0], 1);

        let rows = new_session_entries(&profiles, None);
        assert_eq!(rows.len(), 2, "no Choose directory rows: every profile asks");
        assert_eq!(rows[1].detail.as_ref(), "claude · claude");
    }
}
