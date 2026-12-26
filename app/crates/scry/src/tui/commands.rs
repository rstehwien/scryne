//! The command registry: one table of stable IDs, labels, aliases,
//! categories, progressive keys, direct bindings and the targets each
//! command needs. The palette, the Ctrl+K menus, context menus and shortcut
//! help are all generated from it; [`super::app::App::run`] carries a
//! command out against a captured [`Target`].
//!
//! Commands that later prototype phases implement are listed already,
//! unavailable with the reason, so they can be found.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use scryne_protocol::types::Id;

use super::host::Platform;

/// The progressive menu's categories, in their stable order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Files,
    Edit,
    Search,
    Projects,
    Agents,
    Git,
    Views,
    Attention,
    Help,
}

impl Category {
    pub const ALL: [Self; 9] = [
        Self::Files,
        Self::Edit,
        Self::Search,
        Self::Projects,
        Self::Agents,
        Self::Git,
        Self::Views,
        Self::Attention,
        Self::Help,
    ];

    pub fn key(self) -> char {
        match self {
            Self::Files => 'f',
            Self::Edit => 'e',
            Self::Search => 's',
            Self::Projects => 'p',
            Self::Agents => 'a',
            Self::Git => 'g',
            Self::Views => 'w',
            Self::Attention => 'i',
            Self::Help => '?',
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Edit => "Edit",
            Self::Search => "Search",
            Self::Projects => "Projects and workspaces",
            Self::Agents => "Agents and shells",
            Self::Git => "Git and review",
            Self::Views => "Views and layout",
            Self::Attention => "Attention",
            Self::Help => "Help",
        }
    }

    pub fn by_key(key: char) -> Option<Self> {
        Self::ALL.into_iter().find(|category| category.key() == key)
    }

    /// Its position in [`Self::ALL`].
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|category| *category == self).unwrap_or(0)
    }
}

/// Every command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cmd {
    FindFile,
    ShowAllFiles,
    ShowHiddenFiles,
    NewFileHere,
    NewFolder,
    Rename,
    MoveTo,
    CopyTo,
    Duplicate,
    MoveToTrash,
    FileOperations,
    Open,
    OpenToSide,
    Save,
    SaveAs,
    NewScratch,
    DiscardScratch,
    CopyPath,
    CopyRelativePath,
    OpenDefaultApp,
    ShowInFileManager,
    RevealInFiles,
    KeepOpen,
    RefreshNow,
    ReviewChanges,
    ExportDraft,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    CopyAsText,
    Paste,
    ToggleCheckbox,
    AddComment,
    Reply,
    ShowEdit,
    ShowSource,
    ShowPreview,
    FindInDocument,
    ReplaceInDocument,
    FindInFiles,
    GoToLine,
    SetLanguage,
    ToggleFocusMode,
    ActivateProject,
    NewProject,
    AddFolder,
    RenameProject,
    RemoveProject,
    RemoveFromProject,
    GoToWorkspace,
    AddWorkspace,
    ConnectThisMachine,
    RenameWorkspace,
    RemoveWorkspace,
    ForgetWorkspace,
    Reconnect,
    ReconnectAll,
    WorkspaceSettings,
    NewAgentHere,
    NewShellHere,
    TakeControl,
    FitTerminal,
    ScrollHistory,
    RenameSession,
    MoveSession,
    EndSession,
    ResumeSession,
    ResumeLost,
    RemoveSession,
    CopySettingsEntry,
    DetectProfiles,
    ShowChanges,
    ShowDiff,
    ChooseDiffTarget,
    SwitchLayout,
    SplitRight,
    SplitDown,
    MovePanel,
    CloseView,
    CloseOthers,
    NextTab,
    PreviousTab,
    FocusPicker,
    PreviousView,
    NextGroup,
    PreviousGroup,
    ResizeSplit,
    OpenPanel,
    UseGroup,
    AcrossProjects,
    HideArea,
    ShowAreas,
    ResetPlacement,
    Join,
    Maximize,
    ResetLayout,
    LayoutMenu,
    ToggleGraphics,
    ToggleWrap,
    Theme,
    NextInput,
    GoToAttention,
    DismissAttention,
    Palette,
    ContextActions,
    ShortcutHelp,
    About,
    GlyphCheck,
    Scripted,
}

/// What a command acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    Workspace,
    /// A project; with none resolved, a project picker opens.
    Project,
    /// An agent or shell.
    Session,
    /// An agent or shell, a changed file or an open file.
    Openable,
    /// A file or folder: a changed file, a project root or an open file.
    Path,
    /// Where a new agent or shell starts: a file or folder, or a project.
    Place,
    /// A folder to create a file in: a folder or root, a file's folder, or
    /// a project's first root.
    Folder,
    /// A file or folder under a root, not the root itself, in a connected
    /// workspace: what Rename, Move to…, Copy to…, Duplicate and Move to
    /// Trash change.
    Entry,
    /// A session whose terminal this client shows.
    Terminal,
    /// A tab.
    Tab,
    /// A tab of a resource, not the Projects or Attention panel.
    ResourceTab,
    /// A document open in this client.
    Document,
    /// A document open in this client, or a terminal this client shows:
    /// the text Copy copies from.
    Text,
    /// A folder of a project: its project folder row, or the one folder
    /// of a project selected.
    ProjectFolder,
    /// A scratch: its row in a project's Scratch group, or its tab.
    Scratch,
    /// A launch profile: a row of New agent here's or New shell here's
    /// list.
    Profile,
    /// Not in this prototype phase, with the reason.
    Later(&'static str),
}

/// A direct key binding.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
    pub label: &'static str,
}

impl Binding {
    const fn ctrl(c: char, label: &'static str) -> Self {
        Self { code: KeyCode::Char(c), modifiers: KeyModifiers::CONTROL, label }
    }

    const fn key(code: KeyCode, modifiers: KeyModifiers, label: &'static str) -> Self {
        Self { code, modifiers, label }
    }

    /// The key matches, ignoring the case of a letter, which terminals
    /// report differently with Shift.
    pub fn matches(&self, key: &KeyEvent) -> bool {
        let mods = key.modifiers & (KeyModifiers::CONTROL | KeyModifiers::SHIFT | KeyModifiers::ALT);
        let code = match key.code {
            KeyCode::Char(c) => KeyCode::Char(c.to_ascii_lowercase()),
            code => code,
        };
        code == self.code && mods == self.modifiers
    }
}

/// A command's registry entry.
#[derive(Clone, Copy, Debug)]
pub struct Meta {
    /// Stable ID, as recent commands are saved under.
    pub id: &'static str,
    pub label: &'static str,
    pub category: Category,
    /// The key after the category in the Ctrl+K menu.
    pub key: char,
    pub aliases: &'static str,
    pub bindings: &'static [Binding],
    pub needs: Needs,
    pub about: &'static str,
}

/// IDs no longer used, and the command that took each one's place.
const RETIRED: [(&str, &str); 1] = [("view.close-tab", "view.close")];

impl Cmd {
    pub const ALL: [Self; 111] = [
        Self::FindFile,
        Self::ShowAllFiles,
        Self::ShowHiddenFiles,
        Self::NewFileHere,
        Self::NewFolder,
        Self::Rename,
        Self::MoveTo,
        Self::CopyTo,
        Self::Duplicate,
        Self::MoveToTrash,
        Self::FileOperations,
        Self::Open,
        Self::OpenToSide,
        Self::Save,
        Self::SaveAs,
        Self::NewScratch,
        Self::DiscardScratch,
        Self::CopyPath,
        Self::CopyRelativePath,
        Self::OpenDefaultApp,
        Self::ShowInFileManager,
        Self::RevealInFiles,
        Self::KeepOpen,
        Self::RefreshNow,
        Self::ReviewChanges,
        Self::ExportDraft,
        Self::Quit,
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::CopyAsText,
        Self::Paste,
        Self::ToggleCheckbox,
        Self::AddComment,
        Self::Reply,
        Self::ShowEdit,
        Self::ShowSource,
        Self::ShowPreview,
        Self::FindInDocument,
        Self::ReplaceInDocument,
        Self::FindInFiles,
        Self::GoToLine,
        Self::SetLanguage,
        Self::ToggleFocusMode,
        Self::ActivateProject,
        Self::NewProject,
        Self::AddFolder,
        Self::RenameProject,
        Self::RemoveProject,
        Self::RemoveFromProject,
        Self::GoToWorkspace,
        Self::AddWorkspace,
        Self::ConnectThisMachine,
        Self::RenameWorkspace,
        Self::RemoveWorkspace,
        Self::ForgetWorkspace,
        Self::Reconnect,
        Self::ReconnectAll,
        Self::WorkspaceSettings,
        Self::NewAgentHere,
        Self::NewShellHere,
        Self::TakeControl,
        Self::FitTerminal,
        Self::ScrollHistory,
        Self::RenameSession,
        Self::MoveSession,
        Self::EndSession,
        Self::ResumeSession,
        Self::ResumeLost,
        Self::RemoveSession,
        Self::CopySettingsEntry,
        Self::DetectProfiles,
        Self::ShowChanges,
        Self::ShowDiff,
        Self::ChooseDiffTarget,
        Self::SwitchLayout,
        Self::SplitRight,
        Self::SplitDown,
        Self::MovePanel,
        Self::CloseView,
        Self::CloseOthers,
        Self::NextTab,
        Self::PreviousTab,
        Self::FocusPicker,
        Self::PreviousView,
        Self::NextGroup,
        Self::PreviousGroup,
        Self::ResizeSplit,
        Self::OpenPanel,
        Self::UseGroup,
        Self::AcrossProjects,
        Self::HideArea,
        Self::ShowAreas,
        Self::ResetPlacement,
        Self::Join,
        Self::Maximize,
        Self::ResetLayout,
        Self::LayoutMenu,
        Self::ToggleGraphics,
        Self::ToggleWrap,
        Self::Theme,
        Self::NextInput,
        Self::GoToAttention,
        Self::DismissAttention,
        Self::Palette,
        Self::ContextActions,
        Self::ShortcutHelp,
        Self::About,
        Self::GlyphCheck,
        Self::Scripted,
    ];

    pub fn meta(self) -> Meta {
        use Category::{Agents, Attention, Edit, Files, Git, Help, Projects, Search, Views};
        let m = |id, label, category, key, needs, about| Meta {
            id,
            label,
            category,
            key,
            aliases: "",
            bindings: &[],
            needs,
            about,
        };
        match self {
            Self::FindFile => Meta {
                aliases: "open file go to file finder",
                ..m(
                    "file.find",
                    "Find file",
                    Files,
                    'o',
                    Needs::Nothing,
                    "Every file under the active project's roots, by name, and its changes; also Ctrl+P, Backspace",
                )
            },
            Self::ShowAllFiles => Meta {
                aliases: "filter all clear unfiltered every file tree",
                ..m(
                    "file.show-all",
                    "Show all files",
                    Files,
                    'u',
                    Needs::Project,
                    "The project's Files filter: All, clearing Changed and the name filter",
                )
            },
            Self::ShowHiddenFiles => Meta {
                aliases: "dot files hidden filter toggle invisible",
                ..m(
                    "file.show-hidden",
                    "Show hidden files",
                    Files,
                    'i',
                    Needs::Project,
                    "Turns the project's hidden entries on or off in Files; on by default",
                )
            },
            Self::NewFileHere => Meta {
                aliases: "create add draft spec document touch",
                ..m(
                    "file.new-here",
                    "New file here",
                    Files,
                    'h',
                    Needs::Folder,
                    "Name it, type, then Save creates it only if absent",
                )
            },
            Self::NewFolder => Meta {
                aliases: "mkdir create directory add folder",
                ..m(
                    "file.new-folder",
                    "New folder",
                    Files,
                    'w',
                    Needs::Folder,
                    "Name it; it is made in the target's folder, with any missing folders in the name",
                )
            },
            Self::Rename => Meta {
                aliases: "rename name mv",
                ..m(
                    "file.rename",
                    "Rename",
                    Files,
                    'e',
                    Needs::Entry,
                    "A new name for the file or folder, in its folder",
                )
            },
            Self::MoveTo => Meta {
                aliases: "move mv relocate",
                ..m(
                    "file.move-to",
                    "Move to…",
                    Files,
                    'x',
                    Needs::Entry,
                    "Choose a workspace, project and folder; open documents follow",
                )
            },
            Self::CopyTo => Meta {
                aliases: "copy cp",
                ..m(
                    "file.copy-to",
                    "Copy to…",
                    Files,
                    'y',
                    Needs::Entry,
                    "Choose a workspace, project and folder for a copy",
                )
            },
            Self::Duplicate => Meta {
                aliases: "copy clone cp",
                ..m("file.duplicate", "Duplicate", Files, 'd', Needs::Entry, "A copy beside it, with a name you choose")
            },
            Self::MoveToTrash => Meta {
                aliases: "delete remove rm trash",
                ..m(
                    "file.trash",
                    "Move to Trash",
                    Files,
                    't',
                    Needs::Entry,
                    "Asks first; Trash keeps it. Without a Trash, Delete permanently asks again",
                )
            },
            Self::FileOperations => Meta {
                aliases: "progress jobs cancel copying moving",
                ..m(
                    "file.operations",
                    "File operations in progress",
                    Files,
                    'j',
                    Needs::Nothing,
                    "Progress of running copies and moves, and Cancel",
                )
            },
            Self::Open => m("file.open", "Open", Files, 'r', Needs::Openable, "Open or reveal the target's panel"),
            Self::OpenToSide => Meta {
                aliases: "beside split right",
                ..m(
                    "file.open-to-side",
                    "Open to the side",
                    Files,
                    'b',
                    Needs::Openable,
                    "In the group right of where it opens, or a new group split off there",
                )
            },
            Self::Save => Meta {
                bindings: const { &[Binding::ctrl('s', "Ctrl+S")] },
                ..m(
                    "file.save",
                    "Save",
                    Files,
                    's',
                    Needs::Document,
                    "Write the draft, checked against the revision it started from",
                )
            },
            Self::SaveAs => Meta {
                aliases: "save as copy write new file location elsewhere",
                ..m(
                    "file.save-as",
                    "Save as…",
                    Files,
                    'S',
                    Needs::Document,
                    "Choose a workspace, project, folder and name; created only if absent, the original kept",
                )
            },
            Self::NewScratch => Meta {
                bindings: const { &[Binding::ctrl('n', "Ctrl+N")] },
                aliases: "untitled note draft empty document",
                ..m(
                    "file.new-scratch",
                    "New scratch",
                    Files,
                    'n',
                    Needs::Project,
                    "A document with no file, in the active project; kept, closed or not, until discarded",
                )
            },
            Self::DiscardScratch => Meta {
                aliases: "delete remove scratch",
                ..m(
                    "file.discard-scratch",
                    "Discard scratch…",
                    Files,
                    'z',
                    Needs::Scratch,
                    "Delete a scratch for good, after one question",
                )
            },
            Self::CopyPath => Meta {
                aliases: "clipboard",
                ..m("file.copy-path", "Copy path", Files, 'c', Needs::Path, "The host's absolute path")
            },
            Self::CopyRelativePath => Meta {
                aliases: "clipboard",
                ..m(
                    "file.copy-relative-path",
                    "Copy relative path",
                    Files,
                    'l',
                    Needs::Path,
                    "Relative to the project root",
                )
            },
            Self::OpenDefaultApp => Meta {
                aliases: "launch external",
                ..m(
                    "file.open-default-app",
                    "Open in default app",
                    Files,
                    'a',
                    Needs::Path,
                    "Its host's default application",
                )
            },
            Self::ShowInFileManager => Meta {
                aliases: "reveal show in finder show in explorer show in file manager folder",
                ..m(
                    "file.show-in-file-manager",
                    Platform::THIS.reveal_label(),
                    Files,
                    'm',
                    Needs::Path,
                    "Its host's file manager, with the item selected",
                )
            },
            Self::RevealInFiles => Meta {
                aliases: "locate show in projects navigator tree select",
                ..m(
                    "file.reveal",
                    "Reveal in Files",
                    Files,
                    'g',
                    Needs::Path,
                    "Selects it in its project's Files, the folders above it expanded",
                )
            },
            Self::KeepOpen => Meta {
                aliases: "pin temporary tab",
                ..m("file.keep-open", "Keep open", Files, 'k', Needs::Tab, "A Temporary tab stays when you browse on")
            },
            Self::RefreshNow => Meta {
                aliases: "reload newer version",
                ..m(
                    "file.refresh",
                    "Refresh now",
                    Files,
                    'f',
                    Needs::Document,
                    "Read the file again now, past the refresh timings",
                )
            },
            Self::ReviewChanges => Meta {
                aliases: "conflict server changed compare base draft",
                ..m(
                    "file.review",
                    "Review changes",
                    Files,
                    'v',
                    Needs::Document,
                    "Base, draft and server texts: keep the draft, take the server text or copy the draft",
                )
            },
            Self::ExportDraft => Meta {
                aliases: "recovery impaired copy draft clipboard backup",
                ..m(
                    "file.export-draft",
                    "Export draft",
                    Files,
                    'p',
                    Needs::Document,
                    "Copy the draft's text out, as when recovery cannot keep it",
                )
            },
            Self::Quit => Meta {
                aliases: "exit close scry",
                bindings: const { &[Binding::ctrl('q', "Ctrl+Q")] },
                ..m("app.quit", "Quit", Files, 'q', Needs::Nothing, "Leave the TUI; agents and shells keep running")
            },
            Self::Undo => Meta {
                bindings: const { &[Binding::ctrl('z', "Ctrl+Z")] },
                ..m("edit.undo", "Undo", Edit, 'u', Needs::Document, "Undo the last edit, in Source or Edit")
            },
            Self::Redo => Meta {
                bindings: const {
                    &[
                        Binding::ctrl('y', "Ctrl+Y"),
                        Binding::key(
                            KeyCode::Char('z'),
                            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
                            "Ctrl+Shift+Z",
                        ),
                    ]
                },
                ..m("edit.redo", "Redo", Edit, 'r', Needs::Document, "Redo the undone edit")
            },
            Self::Cut => Meta {
                aliases: "clipboard selection",
                bindings: const { &[Binding::ctrl('x', "Ctrl+X")] },
                ..m(
                    "edit.cut",
                    "Cut",
                    Edit,
                    't',
                    Needs::Document,
                    "The selection to the clipboard, taken out of the text in one undo step",
                )
            },
            Self::Copy => Meta {
                aliases: "clipboard selection yank",
                bindings: const { &[Binding::ctrl('c', "Ctrl+C")] },
                ..m(
                    "edit.copy",
                    "Copy",
                    Edit,
                    'y',
                    Needs::Text,
                    "The selection to this machine's clipboard, or through the terminal (OSC 52)",
                )
            },
            Self::CopyAsText => Meta {
                aliases: "clipboard selection plain rendered without markdown",
                ..m(
                    "edit.copy-text",
                    "Copy as text",
                    Edit,
                    'm',
                    Needs::Document,
                    "What Edit shows for the selection, without the Markdown",
                )
            },
            Self::Paste => Meta {
                aliases: "clipboard insert",
                bindings: const { &[Binding::ctrl('v', "Ctrl+V")] },
                ..m(
                    "edit.paste",
                    "Paste",
                    Edit,
                    'v',
                    Needs::Document,
                    "This machine's clipboard at the cursor, in place of a selection; without one, the terminal's own paste",
                )
            },
            Self::ToggleCheckbox => Meta {
                aliases: "task check tick",
                ..m(
                    "edit.toggle-checkbox",
                    "Toggle checkbox",
                    Edit,
                    'x',
                    Needs::Document,
                    "The task at the cursor in Edit",
                )
            },
            Self::AddComment => Meta {
                aliases: "note question decision blockquote",
                ..m(
                    "edit.add-comment",
                    "Add comment here",
                    Edit,
                    'c',
                    Needs::Document,
                    "A quoted comment below the block at Edit's cursor",
                )
            },
            Self::Reply => Meta {
                aliases: "answer respond",
                ..m(
                    "edit.reply",
                    "Reply to comment",
                    Edit,
                    'a',
                    Needs::Document,
                    "A reply inside the quoted comment at Edit's cursor",
                )
            },
            Self::ShowEdit => Meta {
                aliases: "preview rendered formatted markdown write",
                ..m(
                    "doc.edit",
                    "Edit",
                    Edit,
                    'e',
                    Needs::Document,
                    "A Markdown file formatted, the line at the cursor as written",
                )
            },
            Self::ShowSource => Meta {
                aliases: "text raw markdown open source here",
                ..m("doc.source", "Source", Edit, 's', Needs::Document, "The text as written, at what was at the top")
            },
            Self::ShowPreview => Meta {
                aliases: "rendered images data",
                ..m("doc.preview", "Preview", Edit, 'p', Needs::Document, "An image, data file or archive as it shows")
            },
            Self::FindInDocument => Meta {
                aliases: "search look for match",
                bindings: const { &[Binding::ctrl('f', "Ctrl+F")] },
                ..m(
                    "search.in-document",
                    "Find in document",
                    Search,
                    'f',
                    Needs::Document,
                    "The find bar on the document, from the selection; Enter and Shift+Enter move between matches",
                )
            },
            Self::ReplaceInDocument => Meta {
                aliases: "substitute find and replace all",
                bindings: const { &[Binding::ctrl('h', "Ctrl+H")] },
                ..m(
                    "search.replace-in-document",
                    "Replace in document",
                    Search,
                    'r',
                    Needs::Document,
                    "The find bar with a replacement: Replace, or Replace all as one undo step; Source only",
                )
            },
            Self::FindInFiles => Meta {
                aliases: "search text grep everywhere project workspace all files",
                ..m(
                    "search.in-files",
                    "Find in files",
                    Search,
                    'p',
                    Needs::Nothing,
                    "Text in the active project's folders, or every folder of its workspace; hits fill its Find in \
                     files tab as they arrive, and from there it refines the search",
                )
            },
            Self::GoToLine => Meta {
                aliases: "goto jump line number column position",
                ..m(
                    "search.go-to-line",
                    "Go to line…",
                    Search,
                    'l',
                    Needs::Document,
                    "The palette at :, then a line, or line:column; also its position on the presentation row",
                )
            },
            Self::SetLanguage => Meta {
                aliases: "syntax highlighting language mode file type",
                ..m(
                    "edit.set-language",
                    "Set language…",
                    Edit,
                    'l',
                    Needs::Document,
                    "Highlight this file as a syntax Scry knows, kept for it; Auto detect goes by its name",
                )
            },
            Self::ToggleFocusMode => Meta {
                aliases: "filter projects",
                ..m(
                    "project.focus-mode",
                    "Toggle Focus mode",
                    Projects,
                    'f',
                    Needs::Nothing,
                    "Show only the active project's work",
                )
            },
            Self::ActivateProject => Meta {
                aliases: "switch project",
                ..m(
                    "project.activate",
                    "Activate project",
                    Projects,
                    'a',
                    Needs::Project,
                    "Expand it and show its tabs",
                )
            },
            Self::NewProject => Meta {
                aliases: "create add project folder root",
                ..m(
                    "project.new",
                    "New project…",
                    Projects,
                    'p',
                    Needs::Nothing,
                    "A name and a first folder on the workspace's host, ~ for its home; every client sees it",
                )
            },
            Self::AddFolder => Meta {
                aliases: "add folder root directory project",
                ..m(
                    "project.add-folder",
                    "Add folder…",
                    Projects,
                    'd',
                    Needs::Project,
                    "Another folder on the workspace's host in the project's Files, ~ for its home",
                )
            },
            Self::RenameProject => Meta {
                aliases: "rename project name",
                ..m(
                    "project.rename",
                    "Rename project…",
                    Projects,
                    'e',
                    Needs::Project,
                    "Its name, for every client of the workspace",
                )
            },
            Self::RemoveProject => Meta {
                aliases: "remove delete project",
                ..m(
                    "project.remove",
                    "Remove project…",
                    Projects,
                    'o',
                    Needs::Project,
                    "For every client; deletes no files; its agents and shells keep running or end",
                )
            },
            Self::RemoveFromProject => Meta {
                aliases: "remove folder root project",
                ..m(
                    "project.remove-folder",
                    "Remove from project",
                    Projects,
                    'u',
                    Needs::ProjectFolder,
                    "The folder leaves the project's Files; no file is deleted and it stays registered",
                )
            },
            Self::GoToWorkspace => {
                m("workspace.go-to", "Go to workspace", Projects, 'w', Needs::Nothing, "Select a workspace in Projects")
            }
            Self::AddWorkspace => Meta {
                aliases: "login connect daemon ssh container podman docker wss remote",
                ..m(
                    "workspace.add",
                    "Add workspace…",
                    Projects,
                    'n',
                    Needs::Nothing,
                    "Log in to a daemon here, in a container or on a host",
                )
            },
            Self::ConnectThisMachine => Meta {
                aliases: "login local daemon",
                ..m(
                    "workspace.connect-local",
                    "Connect to this machine",
                    Projects,
                    'l',
                    Needs::Nothing,
                    "This machine's daemon, started if needed; asks nothing",
                )
            },
            Self::RenameWorkspace => Meta {
                aliases: "rename workspace connection profile name",
                ..m(
                    "workspace.rename",
                    "Rename workspace…",
                    Projects,
                    'm',
                    Needs::Workspace,
                    "Its connection profile's name, on this machine only",
                )
            },
            Self::RemoveWorkspace => Meta {
                aliases: "remove hide workspace",
                ..m(
                    "workspace.remove",
                    "Remove workspace…",
                    Projects,
                    'x',
                    Needs::Workspace,
                    "Hide it here; its daemon, agents, shells, profile and token stay",
                )
            },
            Self::ForgetWorkspace => Meta {
                aliases: "forget revoke token credential delete profile logout workspace",
                ..m(
                    "workspace.forget",
                    "Forget and revoke…",
                    Projects,
                    'v',
                    Needs::Workspace,
                    "Revoke its token on the daemon, then delete its profile and token here",
                )
            },
            Self::WorkspaceSettings => Meta {
                aliases: "daemon settings file profiles agent configure",
                ..m(
                    "workspace.settings",
                    "Edit workspace settings…",
                    Projects,
                    's',
                    Needs::Workspace,
                    "Open the daemon's settings file: launch profiles, agents, environment",
                )
            },
            Self::Reconnect => Meta {
                aliases: "connect retry",
                ..m(
                    "workspace.reconnect",
                    "Reconnect workspace",
                    Projects,
                    'r',
                    Needs::Workspace,
                    "Retry its connection now",
                )
            },
            Self::ReconnectAll => m(
                "workspace.reconnect-all",
                "Reconnect all workspaces",
                Projects,
                'c',
                Needs::Nothing,
                "Retry every connection now",
            ),
            Self::NewAgentHere => Meta {
                aliases: "launch start session",
                ..m(
                    "session.new-agent",
                    "New agent here",
                    Agents,
                    'n',
                    Needs::Place,
                    "Start an agent profile in the item's folder and project",
                )
            },
            Self::NewShellHere => Meta {
                aliases: "launch start terminal session",
                ..m(
                    "session.new-shell",
                    "New shell here",
                    Agents,
                    't',
                    Needs::Place,
                    "Start a shell profile in the item's folder and project",
                )
            },
            Self::TakeControl => Meta {
                aliases: "control lease input",
                ..m(
                    "session.take-control",
                    "Take control",
                    Agents,
                    'c',
                    Needs::Terminal,
                    "Type and resize here; another client becomes view only",
                )
            },
            Self::FitTerminal => Meta {
                aliases: "resize terminal size",
                ..m(
                    "session.fit",
                    "Fit terminal to panel",
                    Agents,
                    'f',
                    Needs::Terminal,
                    "Resize the terminal to this view; never takes another client's control",
                )
            },
            Self::ScrollHistory => Meta {
                aliases: "scrollback history scroll back output",
                ..m(
                    "session.scroll-history",
                    "Scroll history",
                    Agents,
                    'h',
                    Needs::Terminal,
                    "PgUp/PgDn, arrows, Ctrl+Home/End scroll its output; Esc or typing goes live",
                )
            },
            Self::RenameSession => Meta {
                aliases: "rename name label title agent shell terminal session",
                ..m(
                    "session.rename",
                    "Rename agent or shell…",
                    Agents,
                    'r',
                    Needs::Session,
                    "The name its rows and tabs show, for every client; empty restores the automatic name",
                )
            },
            Self::MoveSession => Meta {
                aliases: "move project agent shell terminal session no project",
                ..m(
                    "session.move",
                    "Move to project…",
                    Agents,
                    'm',
                    Needs::Session,
                    "Another project of its workspace, for every client; it keeps running",
                )
            },
            Self::EndSession => Meta {
                aliases: "end kill stop terminate quit agent shell terminal session",
                ..m(
                    "session.end",
                    "End agent or shell…",
                    Agents,
                    'e',
                    Needs::Session,
                    "Asks, then ends its process; its last screen stays until removed",
                )
            },
            Self::ResumeSession => Meta {
                aliases: "resume restart continue relaunch conversation agent shell terminal session",
                ..m(
                    "session.resume",
                    "Resume agent or shell",
                    Agents,
                    'u',
                    Needs::Session,
                    "Starts an exited or lost one again by its profile's resume rule, continuing an agent's conversation",
                )
            },
            Self::ResumeLost => Meta {
                aliases: "resume all every restore restart continue crash reboot agents shells terminals sessions",
                ..m(
                    "session.resume-lost",
                    "Resume all lost agents and shells",
                    Agents,
                    'l',
                    Needs::Nothing,
                    "Starts again every one that ended with its daemon or machine, in every connected workspace",
                )
            },
            Self::RemoveSession => Meta {
                aliases: "remove clear delete forget agent shell terminal session exited",
                ..m(
                    "session.remove",
                    "Remove agent or shell",
                    Agents,
                    'x',
                    Needs::Session,
                    "Clears an exited or lost one and its kept screen",
                )
            },
            Self::CopySettingsEntry => Meta {
                aliases: "clipboard launch profile toml settings detected agent shell",
                ..m(
                    "profile.copy-settings-entry",
                    "Copy settings entry",
                    Agents,
                    'y',
                    Needs::Profile,
                    "The profile's whole entry for the daemon's settings file",
                )
            },
            Self::DetectProfiles => Meta {
                aliases: "detect find scan look installed new agent shell launch profiles path",
                ..m(
                    "profile.detect",
                    "Detect profiles",
                    Agents,
                    'd',
                    Needs::Workspace,
                    "Find agents and shells installed since the daemon started",
                )
            },
            Self::ShowChanges => Meta {
                aliases: "git status diff review",
                ..m(
                    "git.changes",
                    "Show changes",
                    Git,
                    'c',
                    Needs::Project,
                    "A file's Git diff, or the project's changed files in Projects",
                )
            },
            Self::ShowDiff => Meta {
                aliases: "compare changes patch",
                ..m("doc.diff", "Diff", Git, 'd', Needs::Document, "The file's Git diff; read only")
            },
            Self::ChooseDiffTarget => Meta {
                aliases: "compare against staged head index",
                ..m(
                    "doc.diff-target",
                    "Diff against…",
                    Git,
                    't',
                    Needs::Document,
                    "HEAD, staged changes or unstaged changes",
                )
            },
            Self::SwitchLayout => Meta {
                aliases: "layout preset arrangement",
                ..m(
                    "view.switch-layout",
                    "Switch layout…",
                    Views,
                    'l',
                    Needs::Nothing,
                    "Route every panel by the chosen layout",
                )
            },
            Self::SplitRight => {
                m("view.split-right", "Split right", Views, 'r', Needs::Tab, "A new group to the right, with this tab")
            }
            Self::SplitDown => {
                m("view.split-down", "Split down", Views, 'd', Needs::Tab, "A new group below, with this tab")
            }
            Self::MovePanel => Meta {
                aliases: "drag tab move to group",
                ..m("view.move", "Move panel to group", Views, 'm', Needs::Tab, "Remembered for this resource")
            },
            Self::CloseView => Meta {
                aliases: "close tab close view",
                bindings: const { &[Binding::ctrl('w', "Ctrl+W")] },
                ..m("view.close", "Close", Views, 'c', Needs::Tab, "The tab; agents and shells keep running")
            },
            Self::CloseOthers => Meta {
                aliases: "close other tabs",
                ..m(
                    "view.close-others",
                    "Close others",
                    Views,
                    'k',
                    Needs::Tab,
                    "The group's other tabs; a draft asks first, agents and shells keep running",
                )
            },
            Self::NextTab => m("view.next-tab", "Next tab", Views, ']', Needs::Nothing, "In the focused group"),
            Self::PreviousTab => {
                m("view.previous-tab", "Previous tab", Views, '[', Needs::Nothing, "In the focused group")
            }
            Self::FocusPicker => Meta {
                aliases: "go to group view",
                ..m("view.focus-picker", "Focus view", Views, 'f', Needs::Nothing, "Choose a group or view by name")
            },
            Self::PreviousView => {
                m("view.previous", "Previous view", Views, 'b', Needs::Nothing, "Back to the view focused before")
            }
            Self::NextGroup => Meta {
                bindings: const { &[Binding::key(KeyCode::F(6), KeyModifiers::NONE, "F6")] },
                ..m("view.next-group", "Next group", Views, 'n', Needs::Nothing, "Also Ctrl+K Tab")
            },
            Self::PreviousGroup => Meta {
                bindings: const { &[Binding::key(KeyCode::F(6), KeyModifiers::SHIFT, "Shift+F6")] },
                ..m("view.previous-group", "Previous group", Views, 'p', Needs::Nothing, "Also Ctrl+K Shift+Tab")
            },
            Self::ResizeSplit => Meta {
                aliases: "resize divider grow shrink",
                ..m("view.resize", "Resize split", Views, 's', Needs::Nothing, "Move the focused group's boundaries")
            },
            Self::OpenPanel => Meta {
                aliases: "switch tab open panel picker",
                ..m(
                    "view.open-panel",
                    "Go to tab",
                    Views,
                    'o',
                    Needs::Nothing,
                    "Every open tab, with its group and project",
                )
            },
            Self::UseGroup => m(
                "view.use-group",
                "Use this group for new…",
                Views,
                'u',
                Needs::Nothing,
                "Where new panels of a type open",
            ),
            Self::AcrossProjects => Meta {
                aliases: "pin",
                ..m(
                    "view.across-projects",
                    "Show across projects",
                    Views,
                    'g',
                    Needs::ResourceTab,
                    "Exempt from Focus mode",
                )
            },
            Self::HideArea => Meta {
                aliases: "hide collapse",
                ..m(
                    "view.hide-area",
                    "Close area",
                    Views,
                    'h',
                    Needs::Nothing,
                    "Hide an area in the active project until something opens there or Show hidden areas",
                )
            },
            Self::ShowAreas => Meta {
                aliases: "expand restore",
                ..m("view.show-areas", "Show hidden areas", Views, 'e', Needs::Nothing, "Every area you hid")
            },
            Self::ResetPlacement => m(
                "view.reset-placement",
                "Reset placement",
                Views,
                'z',
                Needs::ResourceTab,
                "Back to the layout's default group",
            ),
            Self::Join => Meta {
                aliases: "merge combine group unsplit",
                ..m(
                    "view.join",
                    "Join",
                    Views,
                    'j',
                    Needs::Nothing,
                    "The focused group's tabs go to the group beside it, after its own",
                )
            },
            Self::Maximize => Meta {
                aliases: "zoom fill restore full",
                ..m(
                    "view.maximize",
                    "Maximize",
                    Views,
                    'a',
                    Needs::Nothing,
                    "The focused group fills all but the navigator; again, or focusing another group, restores",
                )
            },
            Self::ResetLayout => Meta {
                aliases: "restore default arrangement",
                ..m(
                    "view.reset-layout",
                    "Reset layout",
                    Views,
                    'v',
                    Needs::Nothing,
                    "The current layout as configured, with the active project's closed areas shown",
                )
            },
            Self::LayoutMenu => Meta {
                aliases: "arrangement split join maximize",
                ..m(
                    "view.layout",
                    "Layout…",
                    Views,
                    'y',
                    Needs::Nothing,
                    "The Layout button's menu: switch, split, join, maximize or reset",
                )
            },
            Self::ToggleGraphics => Meta {
                aliases: "images diagrams pictures inline",
                ..m(
                    "view.graphics",
                    "Toggle inline graphics",
                    Views,
                    'i',
                    Needs::Nothing,
                    "Images and diagrams as pictures, or their text",
                )
            },
            Self::ToggleWrap => Meta {
                aliases: "soft wrap long lines source",
                ..m(
                    "view.word-wrap",
                    "Toggle word wrap",
                    Views,
                    'w',
                    Needs::Document,
                    "Wrap this document's long lines in Source, or scroll them sideways",
                )
            },
            Self::Theme => Meta {
                aliases: "colours colors colour scheme dark light high contrast appearance",
                ..m("view.theme", "Theme…", Views, 't', Needs::Nothing, "Preview each theme; Enter keeps one")
            },
            Self::NextInput => {
                m("attention.next-input", "Next item needing input", Attention, 'n', Needs::Nothing, "Open it")
            }
            Self::GoToAttention => {
                m("attention.go-to", "Go to attention", Attention, 'a', Needs::Nothing, "Focus the attention panel")
            }
            Self::DismissAttention => Meta {
                aliases: "clear resolve mark done",
                ..m(
                    "attention.dismiss",
                    "Dismiss attention",
                    Attention,
                    'd',
                    Needs::Session,
                    "Back to idle: a completion, an error or a request you handled",
                )
            },
            Self::Palette => Meta {
                aliases: "commands search",
                bindings: const {
                    &[
                        Binding::key(KeyCode::F(1), KeyModifiers::NONE, "F1"),
                        Binding::ctrl('p', "Ctrl+P"),
                        Binding::key(
                            KeyCode::Char('p'),
                            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
                            "Ctrl+Shift+P",
                        ),
                    ]
                },
                ..m(
                    "help.palette",
                    "Command palette",
                    Help,
                    'p',
                    Needs::Nothing,
                    "Also Ctrl+K /; Backspace past its > finds files",
                )
            },
            Self::ContextActions => Meta {
                bindings: const { &[Binding::key(KeyCode::F(10), KeyModifiers::SHIFT, "Shift+F10")] },
                ..m("help.context", "Context actions", Help, 'c', Needs::Nothing, "Also Ctrl+K . and right-click")
            },
            Self::ShortcutHelp => Meta {
                aliases: "keys keybindings help",
                ..m("help.shortcuts", "Keyboard shortcuts", Help, 'k', Needs::Nothing, "Every command and its keys")
            },
            Self::About => m("help.about", "About", Help, 'a', Needs::Nothing, "Versions of Scry and each daemon"),
            Self::GlyphCheck => m("help.glyphs", "Glyph check", Help, 'g', Needs::Nothing, "Choose the glyph set"),
            Self::Scripted => Meta {
                aliases: "demo save as scratch trash collision restore defaults reset backup",
                ..m(
                    "help.scripted",
                    "Scripted scenarios",
                    Help,
                    's',
                    Needs::Nothing,
                    "Labeled dialogs for what Scry does not do yet; nothing is written",
                )
            },
        }
    }

    /// The command with a stable ID, or with an ID it replaced, as recent
    /// commands saved before the change name it.
    pub fn by_id(id: &str) -> Option<Self> {
        let id = RETIRED.iter().find(|(old, _)| *old == id).map_or(id, |(_, now)| now);
        Self::ALL.into_iter().find(|cmd| cmd.meta().id == id)
    }

    /// The command a direct binding runs.
    pub fn bound_to(key: &KeyEvent) -> Option<Self> {
        Self::ALL.into_iter().find(|cmd| cmd.meta().bindings.iter().any(|binding| binding.matches(key)))
    }

    /// The category's commands in menu order.
    pub fn in_category(category: Category) -> Vec<Self> {
        Self::ALL.into_iter().filter(|cmd| cmd.meta().category == category).collect()
    }

    /// Its keys: the Ctrl+K sequence, then any direct binding.
    pub fn keys(self) -> String {
        let meta = self.meta();
        let mut keys = format!("Ctrl+K {} {}", meta.category.key(), meta.key);
        for binding in meta.bindings {
            keys.push_str(" · ");
            keys.push_str(binding.label);
        }
        keys
    }
}

/// The resource a command acts on, by stable identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    None,
    Workspace(String),
    Project(String, Id),
    Session {
        workspace: String,
        project: Option<Id>,
        session: Id,
    },
    Change {
        workspace: String,
        project: Id,
        repository: Id,
        path: String,
    },
    Root {
        workspace: String,
        project: Id,
        root: Id,
    },
    /// A file or folder under a root, by the names below it.
    Entry {
        workspace: String,
        project: Id,
        root: Id,
        segments: Vec<String>,
        folder: bool,
    },
    File {
        workspace: String,
        path: String,
    },
    /// A project's Files filter bar.
    Files {
        workspace: String,
        project: Id,
    },
    /// A launch profile of a workspace, as New agent here and New shell
    /// here list it.
    Profile {
        workspace: String,
        profile: Id,
    },
}

impl Item {
    pub fn workspace(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Workspace(workspace)
            | Self::Project(workspace, _)
            | Self::Session { workspace, .. }
            | Self::Change { workspace, .. }
            | Self::Root { workspace, .. }
            | Self::Entry { workspace, .. }
            | Self::File { workspace, .. }
            | Self::Files { workspace, .. }
            | Self::Profile { workspace, .. } => Some(workspace),
        }
    }

    /// The project the item belongs to, when it says.
    pub fn project(&self) -> Option<(&str, &Id)> {
        match self {
            Self::Project(workspace, project)
            | Self::Change { workspace, project, .. }
            | Self::Root { workspace, project, .. }
            | Self::Entry { workspace, project, .. }
            | Self::Files { workspace, project }
            | Self::Session { workspace, project: Some(project), .. } => Some((workspace, project)),
            _ => None,
        }
    }
}

/// What a command was opened on: captured when a palette, menu or context
/// menu opens, and revalidated when the command runs. Background updates
/// never change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub item: Item,
    /// The tab the command came from or the item is shown in.
    pub tab: Option<u64>,
    /// The group the command came from.
    pub group: Option<String>,
}

impl Target {
    pub fn none() -> Self {
        Self { item: Item::None, tab: None, group: None }
    }
}

/// The Layout button's menu, in its order (spec 019, Layout 1).
pub const LAYOUT: [Cmd; 6] =
    [Cmd::SwitchLayout, Cmd::SplitRight, Cmd::SplitDown, Cmd::Join, Cmd::Maximize, Cmd::ResetLayout];

/// What a context menu was opened on: the targets of spec 019's Context
/// menus table, and a project's Files filter bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Folder,
    ProjectFolder,
    Project,
    Workspace,
    /// An agent or shell: its row, its Attention item or its terminal.
    Session,
    /// A tab in a group's strip.
    Tab,
    /// A document's text, by how it is shown.
    Source,
    Edit,
    Preview,
    Diff,
    /// A group with nothing in it, or a panel's area off its rows.
    Empty,
    /// A project's Files filter bar.
    Filter,
    /// A row of a Find in files tab.
    Result,
    /// A scratch's row in a project's Scratch group.
    Scratch,
    /// A launch profile's row in New agent here or New shell here.
    Profile,
}

impl Kind {
    pub const ALL: [Self; 16] = [
        Self::File,
        Self::Folder,
        Self::ProjectFolder,
        Self::Project,
        Self::Workspace,
        Self::Session,
        Self::Tab,
        Self::Source,
        Self::Edit,
        Self::Preview,
        Self::Diff,
        Self::Empty,
        Self::Filter,
        Self::Result,
        Self::Scratch,
        Self::Profile,
    ];

    /// The kind of an item, as a row or view shows it; an open file's text
    /// is its Source until the view says how it is shown.
    pub fn of(item: &Item) -> Self {
        match item {
            Item::None => Self::Empty,
            Item::Workspace(_) => Self::Workspace,
            Item::Project(..) => Self::Project,
            Item::Files { .. } => Self::Filter,
            Item::Session { .. } => Self::Session,
            Item::Root { .. } => Self::ProjectFolder,
            Item::Entry { folder: true, .. } => Self::Folder,
            Item::Change { .. } | Item::Entry { folder: false, .. } => Self::File,
            Item::File { .. } => Self::Source,
            Item::Profile { .. } => Self::Profile,
        }
    }

    /// Its name in More…'s palette scope.
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Folder => "Folder",
            Self::ProjectFolder => "Project folder",
            Self::Project => "Project",
            Self::Workspace => "Workspace",
            Self::Session => "Agent or shell",
            Self::Tab => "Tab",
            Self::Source => "Source text",
            Self::Edit => "Edit text",
            Self::Preview => "Preview text",
            Self::Diff => "Diff text",
            Self::Empty => "Empty panel area",
            Self::Filter => "Files filter",
            Self::Result => "Find in files result",
            Self::Scratch => "Scratch",
            Self::Profile => "Launch profile",
        }
    }
}

/// The most entries a context menu lists before More… (spec 019, Context
/// menus 1).
pub const CONTEXT_MOST: usize = 8;

/// A file or folder's own commands, by its path.
const PATH: [Cmd; 10] = [
    Cmd::Rename,
    Cmd::MoveTo,
    Cmd::CopyTo,
    Cmd::Duplicate,
    Cmd::MoveToTrash,
    Cmd::CopyPath,
    Cmd::CopyRelativePath,
    Cmd::OpenDefaultApp,
    Cmd::ShowInFileManager,
    Cmd::RevealInFiles,
];

/// What starts in a place: a file, a folder, an agent, a shell.
const NEW: [Cmd; 4] = [Cmd::NewFileHere, Cmd::NewFolder, Cmd::NewAgentHere, Cmd::NewShellHere];

/// An agent's or shell's commands.
const SESSION: [Cmd; 10] = [
    Cmd::Open,
    Cmd::TakeControl,
    Cmd::FitTerminal,
    Cmd::ScrollHistory,
    Cmd::DismissAttention,
    Cmd::RenameSession,
    Cmd::MoveSession,
    Cmd::EndSession,
    Cmd::ResumeSession,
    Cmd::RemoveSession,
];

/// A text selection's clipboard commands (020 Clipboard 1).
const CLIPBOARD: [Cmd; 3] = [Cmd::Cut, Cmd::Copy, Cmd::Paste];

/// Edit's clipboard commands.
const EDIT: [Cmd; 4] = [Cmd::Cut, Cmd::Copy, Cmd::CopyAsText, Cmd::Paste];

/// An open document's commands, however it is shown; Edit is a Markdown
/// file's, Preview any other's.
const DOCUMENT: [Cmd; 12] = [
    Cmd::Save,
    Cmd::SaveAs,
    Cmd::Undo,
    Cmd::Redo,
    Cmd::ShowEdit,
    Cmd::ShowSource,
    Cmd::ShowPreview,
    Cmd::ShowDiff,
    Cmd::ChooseDiffTarget,
    Cmd::RefreshNow,
    Cmd::ReviewChanges,
    Cmd::ExportDraft,
];

/// A tab's own commands, the layout's among them (questions 03, 2).
const TAB: [Cmd; 10] = [
    Cmd::CloseView,
    Cmd::CloseOthers,
    Cmd::KeepOpen,
    Cmd::SplitRight,
    Cmd::SplitDown,
    Cmd::MovePanel,
    Cmd::Join,
    Cmd::Maximize,
    Cmd::SwitchLayout,
    Cmd::ResetLayout,
];

/// Every command that applies to a target of `kind` showing `item`, in
/// the order More… lists them. A command left out does not apply there;
/// one listed may still be unable to run now, which
/// [`super::app::App::check`] says.
pub fn context_more(kind: Kind, item: &Item) -> Vec<Cmd> {
    use Cmd::{
        ActivateProject, AddFolder, AddWorkspace, CopyPath, ForgetWorkspace, HideArea, LayoutMenu, NewAgentHere,
        NewFileHere, NewFolder, NewProject, NewShellHere, Open, OpenDefaultApp, OpenToSide, Reconnect, ReconnectAll,
        RemoveFromProject, RemoveProject, RemoveWorkspace, RenameProject, RenameWorkspace, RevealInFiles, ShowAllFiles,
        ShowAreas, ShowChanges, ShowHiddenFiles, ShowInFileManager, UseGroup, WorkspaceSettings,
    };
    let text = [NewFileHere, NewAgentHere, NewShellHere];
    let mut commands = match kind {
        Kind::File => [&[Open, OpenToSide, ShowChanges][..], &NEW, &PATH].concat(),
        Kind::Folder => [&NEW[..], &PATH].concat(),
        Kind::ProjectFolder => {
            [&NEW[..], &[CopyPath, OpenDefaultApp, ShowInFileManager, RevealInFiles, RemoveFromProject]].concat()
        }
        Kind::Project => [
            &[ActivateProject][..],
            &NEW,
            &[NewProject, AddFolder, RenameProject, RemoveProject, ShowChanges, ShowAllFiles, ShowHiddenFiles],
        ]
        .concat(),
        Kind::Workspace => vec![
            AddWorkspace,
            NewProject,
            Reconnect,
            ReconnectAll,
            RenameWorkspace,
            WorkspaceSettings,
            RemoveWorkspace,
            ForgetWorkspace,
        ],
        // An agent or shell starts things where it runs (spec Context menus
        // 2); its terminal's text copies (020 Clipboard 2).
        Kind::Session => [&[Cmd::Copy][..], &SESSION, &text].concat(),
        Kind::Tab => {
            let mut commands = TAB.to_vec();
            if matches!(item, Item::File { .. } | Item::Session { .. }) {
                commands.extend([Cmd::AcrossProjects, Cmd::ResetPlacement]);
            }
            match item {
                // A scratch has no path; it is discarded instead.
                Item::File { path, .. } if super::document::is_scratch(path) => {
                    commands.extend([Cmd::SaveAs, Cmd::DiscardScratch]);
                }
                Item::File { .. } => {
                    commands.push(Cmd::SaveAs);
                    commands.extend(PATH);
                }
                Item::Session { .. } => commands.extend(&SESSION[1..]),
                _ => {}
            }
            commands
        }
        Kind::Source => [&CLIPBOARD[..], &text, &DOCUMENT].concat(),
        Kind::Preview | Kind::Diff => [&[Cmd::Copy][..], &text, &DOCUMENT].concat(),
        Kind::Edit => [&EDIT[..], &[Cmd::ToggleCheckbox, Cmd::AddComment, Cmd::Reply], &text, &DOCUMENT].concat(),
        Kind::Empty => [&text[..], &[NewFolder, LayoutMenu], &TAB[6..], &[HideArea, ShowAreas, UseGroup]].concat(),
        Kind::Filter => vec![ShowAllFiles, ShowChanges, ShowHiddenFiles, NewFileHere, NewFolder],
        Kind::Result => [&[Open, OpenToSide, ShowChanges][..], &PATH].concat(),
        Kind::Scratch => vec![Open, Cmd::DiscardScratch],
        Kind::Profile => vec![Cmd::CopySettingsEntry, WorkspaceSettings],
    };
    if let Item::File { path, .. } = item {
        let markdown = super::document::format_of(path) == super::document::Format::Markdown;
        let other = if markdown { Cmd::ShowPreview } else { Cmd::ShowEdit };
        commands.retain(|cmd| *cmd != other);
    }
    // A daemon's settings file is outside every root: it has no path or
    // folder here, starts nothing, and saves only in place.
    if let Item::File { path, .. } = item
        && super::document::is_settings(path)
    {
        commands.retain(|cmd| !PATH.contains(cmd) && !text.contains(cmd) && !matches!(cmd, Cmd::SaveAs | ShowChanges));
    }
    commands
}

/// Whether a command applies to a target: a context menu and its More…
/// leave out one that does not.
pub fn applies(cmd: Cmd, kind: Kind, item: &Item) -> bool {
    context_more(kind, item).contains(&cmd)
}

/// A context menu's entries for a target, in groups a separator line
/// divides, in the order of spec 019's Context menus table: at most
/// [`CONTEXT_MOST`], then More…. Source text starts with Cut, Copy and
/// Paste (019 questions 03, 3), Edit's with Copy as text among them,
/// Preview and Diff text with Copy (020 Phase 03), an agent or shell with
/// Copy (020 Phase 04); commands that do not apply to the item are left
/// out.
pub fn context(kind: Kind, item: &Item) -> Vec<Vec<Cmd>> {
    use Cmd::{
        ActivateProject, AddComment, AddFolder, AddWorkspace, CloseOthers, CloseView, Copy, CopyPath, DiscardScratch,
        EndSession, ForgetWorkspace, KeepOpen, LayoutMenu, MovePanel, MoveSession, MoveTo, MoveToTrash, NewAgentHere,
        NewFileHere, NewFolder, NewProject, NewShellHere, Open, OpenToSide, Reconnect, RemoveFromProject,
        RemoveProject, RemoveSession, RemoveWorkspace, Rename, RenameProject, RenameSession, RenameWorkspace,
        ResumeSession, RevealInFiles, ScrollHistory, ShowAllFiles, ShowChanges, ShowHiddenFiles, SplitDown, SplitRight,
        ToggleCheckbox, WorkspaceSettings,
    };
    let text = vec![NewFileHere, NewAgentHere, NewShellHere];
    let groups = match kind {
        Kind::File => {
            vec![vec![Open, OpenToSide, NewFileHere, Rename, CopyPath, ShowChanges], vec![MoveTo, MoveToTrash]]
        }
        Kind::Folder => {
            vec![vec![NewFileHere, NewFolder, NewAgentHere, NewShellHere], vec![Rename, CopyPath], vec![MoveToTrash]]
        }
        Kind::ProjectFolder => {
            vec![vec![NewFileHere, NewFolder, NewAgentHere, NewShellHere], vec![CopyPath], vec![RemoveFromProject]]
        }
        Kind::Project => vec![
            vec![NewAgentHere, NewShellHere, NewFileHere],
            vec![NewProject, AddFolder, RenameProject, ActivateProject],
            vec![RemoveProject],
        ],
        Kind::Workspace => vec![
            vec![AddWorkspace, NewProject],
            vec![Reconnect, RenameWorkspace, WorkspaceSettings],
            vec![RemoveWorkspace, ForgetWorkspace],
        ],
        Kind::Session => vec![
            vec![Copy],
            vec![Open, RenameSession, MoveSession, ScrollHistory],
            vec![EndSession, ResumeSession, RemoveSession],
        ],
        Kind::Tab => vec![
            vec![CloseView, CloseOthers, KeepOpen],
            vec![SplitRight, SplitDown, MovePanel],
            vec![CopyPath, RevealInFiles],
            vec![DiscardScratch],
        ],
        Kind::Source => vec![CLIPBOARD.to_vec(), text],
        Kind::Edit => vec![EDIT.to_vec(), vec![ToggleCheckbox, AddComment], vec![NewAgentHere, NewShellHere]],
        Kind::Preview | Kind::Diff => vec![vec![Copy], text],
        Kind::Empty => vec![text, vec![LayoutMenu]],
        Kind::Filter => vec![vec![ShowAllFiles, ShowChanges, ShowHiddenFiles], vec![NewFileHere, NewFolder]],
        Kind::Result => vec![vec![Open, OpenToSide], vec![CopyPath, RevealInFiles]],
        Kind::Scratch => vec![vec![Open], vec![DiscardScratch]],
        Kind::Profile => vec![vec![Cmd::CopySettingsEntry, WorkspaceSettings]],
    };
    let more = context_more(kind, item);
    groups
        .into_iter()
        .map(|group| group.into_iter().filter(|cmd| more.contains(cmd)).collect::<Vec<_>>())
        .filter(|group| !group.is_empty())
        .collect()
}

/// A target's menu entries, as a row or view shows its item.
#[cfg(test)]
pub fn entries(target: &Target) -> Vec<Cmd> {
    context(Kind::of(&target.item), &target.item).concat()
}

/// Every command on a target, as More… lists them for its item.
#[cfg(test)]
pub fn more(target: &Target) -> Vec<Cmd> {
    context_more(Kind::of(&target.item), &target.item)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn ids_and_menu_keys_are_unique_and_every_command_is_listed() {
        let ids: BTreeSet<&str> = Cmd::ALL.iter().map(|cmd| cmd.meta().id).collect();
        assert_eq!(ids.len(), Cmd::ALL.len());
        for category in Category::ALL {
            let keys: Vec<char> = Cmd::in_category(category).iter().map(|cmd| cmd.meta().key).collect();
            let unique: BTreeSet<&char> = keys.iter().collect();
            assert_eq!(unique.len(), keys.len(), "{category:?} reuses a key: {keys:?}");
        }
        assert_eq!(Cmd::by_id("view.split-right"), Some(Cmd::SplitRight));
    }

    /// 022 Phase 09: Detect profiles is an Agents command on a workspace,
    /// which the palette and Ctrl+K a d find
    /// (`sessions::tests::detect_profiles_is_in_the_palette_and_the_no_profile_dialog`).
    #[test]
    fn detect_profiles_is_an_agents_command_on_a_workspace() {
        let meta = Cmd::DetectProfiles.meta();
        assert_eq!((meta.id, meta.label, meta.needs), ("profile.detect", "Detect profiles", Needs::Workspace));
        assert!(Cmd::in_category(Category::Agents).contains(&Cmd::DetectProfiles));
        assert_eq!(Cmd::by_id("profile.detect"), Some(Cmd::DetectProfiles));
        assert_eq!(Cmd::DetectProfiles.keys(), "Ctrl+K a d");
    }

    #[test]
    fn the_layout_menu_lists_the_arrangement_commands_and_close_area_keeps_its_id() {
        let labels = LAYOUT.map(|cmd| cmd.meta().label);
        assert_eq!(labels, ["Switch layout…", "Split right", "Split down", "Join", "Maximize", "Reset layout"]);
        assert!(LAYOUT.iter().all(|cmd| cmd.meta().category == Category::Views));
        let ids = [Cmd::Join, Cmd::Maximize, Cmd::ResetLayout, Cmd::LayoutMenu].map(|cmd| cmd.meta().id);
        assert_eq!(ids, ["view.join", "view.maximize", "view.reset-layout", "view.layout"]);
        assert_eq!(Cmd::LayoutMenu.meta().label, "Layout…");
        assert_eq!(Cmd::by_id("view.hide-area").map(|cmd| cmd.meta().label), Some("Close area"));
    }

    #[test]
    fn one_close_command_whose_retired_id_reads_as_it_and_quit_is_under_files() {
        assert_eq!(Cmd::by_id("view.close-tab"), Some(Cmd::CloseView), "a recent Close tab");
        assert_eq!(Cmd::CloseView.meta().label, "Close");
        let closes: Vec<&str> =
            Cmd::ALL.iter().map(|cmd| cmd.meta().label).filter(|label| label.starts_with("Close")).collect();
        assert_eq!(closes, ["Close", "Close others", "Close area"], "one command closes a tab");
        assert_eq!(Cmd::OpenPanel.meta().label, "Go to tab");
        // Quit is Ctrl+K f q in the Files menu; Ctrl+Q is a focused terminal's
        // (app::tests::a_running_terminal_takes_every_key_but_ctrl_k).
        assert!(Cmd::in_category(Category::Files).contains(&Cmd::Quit));
        assert_eq!(Cmd::Quit.keys(), "Ctrl+K f q · Ctrl+Q");
    }

    #[test]
    fn direct_bindings_resolve_without_clashing() {
        let key = |code, modifiers| KeyEvent::new(code, modifiers);
        assert_eq!(Cmd::bound_to(&key(KeyCode::Char('w'), KeyModifiers::CONTROL)), Some(Cmd::CloseView));
        assert_eq!(Cmd::bound_to(&key(KeyCode::Char('p'), KeyModifiers::CONTROL)), Some(Cmd::Palette));
        let palette = key(KeyCode::Char('P'), KeyModifiers::CONTROL | KeyModifiers::SHIFT);
        assert_eq!(Cmd::bound_to(&palette), Some(Cmd::Palette));
        assert_eq!(Cmd::bound_to(&key(KeyCode::F(6), KeyModifiers::SHIFT)), Some(Cmd::PreviousGroup));
        assert_eq!(Cmd::bound_to(&key(KeyCode::Char(']'), KeyModifiers::CONTROL)), None, "Ctrl+] runs nothing");
        assert_eq!(Cmd::bound_to(&key(KeyCode::Char('k'), KeyModifiers::CONTROL)), None, "Ctrl+K is the prefix");
        let mut seen = BTreeSet::new();
        for cmd in Cmd::ALL {
            for binding in cmd.meta().bindings {
                assert!(seen.insert(binding.label), "{} is bound twice", binding.label);
            }
        }
        assert_eq!(Cmd::CloseView.keys(), "Ctrl+K w c · Ctrl+W");
    }

    fn targets() -> Vec<(Kind, Item)> {
        let id = |text: &str| Id::new(text).unwrap();
        let workspace = || "alpha".to_string();
        let entry = |folder| Item::Entry {
            workspace: workspace(),
            project: id("p1"),
            root: id("r1"),
            segments: vec!["notes".into()],
            folder,
        };
        let file = Item::File { workspace: workspace(), path: "/s/notes.md".into() };
        let session = Item::Session { workspace: workspace(), project: None, session: id("s1") };
        let scratch =
            Item::File { workspace: workspace(), path: crate::tui::document::scratch_path("p1", "Scratch-1") };
        vec![
            (Kind::File, entry(false)),
            (
                Kind::File,
                Item::Change { workspace: workspace(), project: id("p1"), repository: id("g1"), path: "a.md".into() },
            ),
            (Kind::Folder, entry(true)),
            (Kind::ProjectFolder, Item::Root { workspace: workspace(), project: id("p1"), root: id("r1") }),
            (Kind::Project, Item::Project(workspace(), id("p1"))),
            (Kind::Workspace, Item::Workspace(workspace())),
            (Kind::Session, session.clone()),
            (Kind::Tab, file.clone()),
            (Kind::Tab, session),
            (Kind::Tab, Item::None),
            (Kind::Source, file.clone()),
            (Kind::Edit, file.clone()),
            (Kind::Preview, Item::File { workspace: workspace(), path: "/s/data.json".into() }),
            (Kind::Diff, file.clone()),
            (Kind::Empty, Item::None),
            (Kind::Filter, Item::Files { workspace: workspace(), project: id("p1") }),
            (Kind::Result, file),
            (Kind::Scratch, scratch.clone()),
            (Kind::Tab, scratch),
            (Kind::Profile, Item::Profile { workspace: workspace(), profile: id("claude") }),
        ]
    }

    /// Spec 019 acceptance 1, as the registry gives it: every target's menu
    /// is at most eight entries in groups, each among its More… list, which
    /// holds only commands on that target.
    #[test]
    fn every_targets_menu_is_at_most_eight_entries_each_among_its_more() {
        for kind in Kind::ALL {
            assert!(targets().iter().any(|(of, _)| *of == kind), "{kind:?} is tested");
        }
        for (kind, item) in targets() {
            let groups = context(kind, &item);
            let entries = groups.concat();
            assert!(!entries.is_empty() && entries.len() <= CONTEXT_MOST, "{kind:?}: {entries:?}");
            assert!(groups.iter().all(|group| !group.is_empty()), "{kind:?}: no empty group");
            let more = context_more(kind, &item);
            assert!(entries.iter().all(|cmd| more.contains(cmd)), "{kind:?}: {entries:?} not all in {more:?}");
            let unique: BTreeSet<&Cmd> = more.iter().collect();
            assert_eq!(unique.len(), more.len(), "{kind:?} lists a command twice: {more:?}");
            for global in [Cmd::Quit, Cmd::Theme, Cmd::Palette, Cmd::About, Cmd::FindFile, Cmd::NextTab] {
                assert!(!more.contains(&global), "{kind:?}'s More… holds {global:?}");
            }
            assert!(more.iter().all(|cmd| applies(*cmd, kind, &item)));
        }
    }

    /// Spec 019 Context menus 1's table, less what waits for 020's
    /// selection (questions 03, 3).
    #[test]
    fn the_menus_follow_the_specs_table() {
        let labels = |kind, item: &Item| -> Vec<Vec<&str>> {
            context(kind, item).iter().map(|group| group.iter().map(|cmd| cmd.meta().label).collect()).collect()
        };
        let file = Item::File { workspace: "alpha".into(), path: "/s/a.md".into() };
        assert_eq!(
            labels(Kind::Tab, &file),
            [
                vec!["Close", "Close others", "Keep open"],
                vec!["Split right", "Split down", "Move panel to group"],
                vec!["Copy path", "Reveal in Files"]
            ]
        );
        let session = Item::Session { workspace: "alpha".into(), project: None, session: Id::new("s1").unwrap() };
        assert_eq!(labels(Kind::Tab, &session).len(), 2, "no path on a session's tab");
        assert_eq!(
            labels(Kind::Session, &session),
            [
                vec!["Copy"],
                vec!["Open", "Rename agent or shell…", "Move to project…", "Scroll history"],
                vec!["End agent or shell…", "Resume agent or shell", "Remove agent or shell"]
            ]
        );
        assert_eq!(
            labels(Kind::Source, &file),
            [vec!["Cut", "Copy", "Paste"], vec!["New file here", "New agent here", "New shell here"]]
        );
        assert_eq!(
            labels(Kind::Edit, &file)[..2],
            [vec!["Cut", "Copy", "Copy as text", "Paste"], vec!["Toggle checkbox", "Add comment here"]]
        );
        // Past the eight a menu holds, in its More…; in a quote it is in
        // place of Add comment here.
        assert!(context_more(Kind::Edit, &file).contains(&Cmd::Reply));
        let data = Item::File { workspace: "alpha".into(), path: "/s/data.json".into() };
        assert_eq!(labels(Kind::Preview, &data)[0], ["Copy"]);
        // A Markdown file has Edit, any other Preview.
        let shows = |item| {
            let more = context_more(Kind::Source, item);
            (more.contains(&Cmd::ShowEdit), more.contains(&Cmd::ShowPreview))
        };
        assert_eq!((shows(&file), shows(&data)), ((true, false), (false, true)));
        assert_eq!(labels(Kind::Diff, &file)[0], ["Copy"]);
        assert_eq!(
            labels(Kind::Empty, &Item::None),
            [vec!["New file here", "New agent here", "New shell here"], vec!["Layout…"]]
        );
        // The tab's More… has the layout commands and its resource's Rename
        // (questions 03, 2; 017 Phase 14's finding).
        let more = context_more(Kind::Tab, &file);
        assert!(LAYOUT.iter().all(|cmd| more.contains(cmd)), "{more:?}");
        assert!(more.contains(&Cmd::Rename) && context_more(Kind::Tab, &session).contains(&Cmd::RenameSession));
        // A session's tab closes; ending it is the session's own command.
        assert!(!context(Kind::Tab, &session).concat().contains(&Cmd::EndSession));
        assert!(!context(Kind::Session, &session).concat().contains(&Cmd::CloseView));
    }

    /// 020 New file and scratches 4: a scratch's row and tab offer Discard
    /// scratch…, and its tab none of a file's path commands.
    #[test]
    fn a_scratchs_row_and_tab_offer_discard_scratch_and_no_path() {
        let labels = |kind, item: &Item| -> Vec<Vec<&str>> {
            context(kind, item).iter().map(|group| group.iter().map(|cmd| cmd.meta().label).collect()).collect()
        };
        let scratch =
            Item::File { workspace: "alpha".into(), path: crate::tui::document::scratch_path("p1", "Scratch-1") };
        assert_eq!(labels(Kind::Scratch, &scratch), [vec!["Open"], vec!["Discard scratch…"]]);
        assert_eq!(
            labels(Kind::Tab, &scratch),
            [
                vec!["Close", "Close others", "Keep open"],
                vec!["Split right", "Split down", "Move panel to group"],
                vec!["Discard scratch…"]
            ]
        );
        let more = context_more(Kind::Tab, &scratch);
        assert!(PATH.iter().all(|cmd| !more.contains(cmd)), "{more:?}");
        let file = Item::File { workspace: "alpha".into(), path: "/s/a.md".into() };
        assert!(!context_more(Kind::Tab, &file).contains(&Cmd::DiscardScratch));
        assert_eq!(Cmd::NewScratch.keys(), "Ctrl+K f n · Ctrl+N");
        assert_eq!(Cmd::DiscardScratch.keys(), "Ctrl+K f z");
    }

    /// 020 New file and scratches 5: Save as… is in the palette and the
    /// More… of a document's text and of its tab, a scratch's too.
    #[test]
    fn save_as_is_in_a_documents_and_its_tabs_more() {
        let file = Item::File { workspace: "alpha".into(), path: "/s/a.md".into() };
        let scratch =
            Item::File { workspace: "alpha".into(), path: crate::tui::document::scratch_path("p1", "Scratch-1") };
        for (kind, item) in [
            (Kind::Source, &file),
            (Kind::Edit, &file),
            (Kind::Diff, &file),
            (Kind::Tab, &file),
            (Kind::Tab, &scratch),
            (Kind::Source, &scratch),
        ] {
            assert!(context_more(kind, item).contains(&Cmd::SaveAs), "{kind:?} {item:?}");
            assert!(!context(kind, item).concat().contains(&Cmd::SaveAs), "More… only: {kind:?}");
        }
        assert_eq!((Cmd::SaveAs.meta().label, Cmd::SaveAs.keys().as_str()), ("Save as…", "Ctrl+K f S"));
        assert_eq!(Cmd::by_id("file.save-as"), Some(Cmd::SaveAs));
    }
}
