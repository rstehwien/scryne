//! Key dispatch and the overlays that own the keys while open.
//!
//! Keys reach, in order: the progressive menu while it is open; Ctrl+K; an
//! open overlay; Ctrl+C or Ctrl+Shift+C in a terminal view with a
//! selection, which copies it; a focused running terminal, which takes
//! every other key, Ctrl+C, Ctrl+Q and Ctrl+] included, but for its history
//! view's keys and Shift moving a selection's end; Ctrl+Q; a focused
//! document's find bar, but for Ctrl keys; the registry's direct bindings;
//! then the focused panel's own keys (arrows and Enter in Projects,
//! Attention and a Find in files tab, whose Escape cancels its search).

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use scryne_protocol::types::{Id, Location};

use super::{App, Effect, Point, nav_item};
use crate::tui::attention;
use crate::tui::commands::{Cmd, Item, Target};
use crate::tui::document::DocKey;
use crate::tui::editing::{Ask, Comment};
use crate::tui::glyphs::GlyphSet;
use crate::tui::host::Action;
use crate::tui::layout::{Definition, Role};
use crate::tui::link::Command;
use crate::tui::menus::{ContextMenu, Entry, Menu, Outcome};
use crate::tui::model::field;
use crate::tui::navigator::{FilterPart, Group, Key};
use crate::tui::palette::Picker;
use crate::tui::panels::Resource;
use crate::tui::scripted::Script;
use crate::tui::terminal::{self, Attach, Move};

/// Why Copy has nothing to copy from a terminal view.
pub(in crate::tui) const NOTHING_SELECTED: &str =
    "select text in the terminal first: drag across it, or Shift with the arrows in its history view";

/// A dialog over the panels; it owns the keys while open.
#[derive(Clone, Debug)]
pub enum Overlay {
    About,
    /// The glyph check, `first` on first start, with the highlighted set,
    /// and with inline images on, the image check's answer: `shows` (the
    /// default) or Does not show (spec 022, Terminal checks 5).
    GlyphCheck {
        choice: usize,
        first: bool,
        shows: bool,
    },
    /// A picker and the target it was opened on.
    Picker(Box<Picker<Pick>>, Target),
    Context(ContextMenu),
    /// Keyboard shortcuts, scrolled to `top`.
    Help {
        top: usize,
    },
    /// Resizing the focused group's boundaries; Escape restores `before`.
    Resize {
        before: Box<Definition>,
    },
    /// Text to copy by hand, selected, when no clipboard took it.
    Copy {
        text: String,
        reason: String,
    },
    /// An action that asks first, such as opening a program: Enter
    /// carries out `effect`.
    Confirm {
        message: String,
        effect: Box<Effect>,
    },
    /// Review changes: base, draft and server texts, scrolled to `top`
    /// and, together, `left` cells sideways.
    Review {
        key: DocKey,
        top: usize,
        left: usize,
    },
    /// The comment surface, typing into the document.
    Comment(Box<Comment>),
    /// A question, such as closing an unsaved draft.
    Ask(Box<Ask>),
    /// A scripted scenario's dialog.
    Scripted(Box<Script>),
    /// New file here's name prompt.
    Prompt(Box<crate::tui::newfile::Prompt>),
    /// A file command's dialog: New folder, Rename, Move to…, Copy to…,
    /// Duplicate or Move to Trash, and its conflict or confirmation.
    Entry(Box<crate::tui::entries::Dialog>),
    /// File operations in progress, the selected one first to cancel.
    Progress {
        selected: usize,
    },
    /// Add workspace…: the route, what it needs and the name.
    Workspace(Box<crate::tui::workspaces::Dialog>),
    /// Rename workspace…'s name prompt.
    RenameWorkspace(Box<crate::tui::workspaces::Renaming>),
    /// New project…, Add folder… or Rename project….
    Project(Box<crate::tui::projects::Dialog>),
    /// Rename agent or shell…'s name prompt.
    RenameSession(Box<crate::tui::sessions::Renaming>),
    /// Find in files: the query, its toggles, globs and scope.
    FindInFiles(Box<crate::tui::infiles::Dialog>),
    /// Save as…: the location browser and its name step, or a name in use.
    SaveAs(Box<crate::tui::saveas::Dialog>),
}

impl Overlay {
    pub fn name(&self) -> &'static str {
        match self {
            Self::About => "About",
            Self::GlyphCheck { .. } => "Glyph check",
            Self::Picker(..) => "Picker",
            Self::Context(_) => "Context actions",
            Self::Help { .. } => "Keyboard shortcuts",
            Self::Resize { .. } => "Resize split",
            Self::Copy { .. } => "Copy",
            Self::Confirm { .. } => "Confirm",
            Self::Review { .. } => "Review changes",
            Self::Comment(comment) if comment.reply => "Reply",
            Self::Comment(_) => "Add comment here",
            Self::Ask(_) => "Question",
            Self::Scripted(_) => "Scripted scenario",
            Self::Prompt(_) => "New file here",
            Self::Entry(dialog) => dialog.title(),
            Self::Progress { .. } => "File operations",
            Self::Workspace(_) => "Add workspace",
            Self::RenameWorkspace(_) => "Rename workspace",
            Self::Project(dialog) => dialog.title(),
            Self::RenameSession(_) => "Rename agent or shell",
            Self::FindInFiles(_) => "Find in files",
            Self::SaveAs(dialog) => dialog.title(),
        }
    }
}

/// What a picker's choice does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Command(Cmd),
    Focus(Point),
    Layout(String),
    MoveTo {
        tab: u64,
        group: String,
    },
    SplitInto {
        tab: u64,
        group: String,
        right: bool,
    },
    UseGroup {
        group: String,
        role: Role,
    },
    HideArea(String),
    Reveal(u64),
    Open(Item),
    Project(String, Id),
    Workspace(String),
    /// Context actions for an item, such as a folder in the file finder.
    Context(Item),
    Copy {
        text: String,
        what: String,
    },
    /// Start a session with a profile.
    Create(Box<Creation>),
    /// Walk through a scripted scenario.
    Scripted(crate::tui::scripted::Scenario),
    /// Draw with a theme, and keep it.
    Theme(String),
    /// Compare a document against another Git target.
    DiffTarget {
        workspace: String,
        path: String,
        target: crate::tui::document::DiffTarget,
    },
    /// Move an agent or shell to another project of its workspace.
    MoveSession {
        workspace: String,
        session: Id,
        project: Id,
    },
    /// Go to a line, and a column, of a document, counted from 1.
    GoToLine {
        workspace: String,
        path: String,
        line: usize,
        column: Option<usize>,
    },
    /// Highlight a file as a syntax, or by its name with none.
    Language {
        workspace: String,
        path: String,
        syntax: Option<String>,
    },
}

/// A session to start: where, with which profile, and how it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creation {
    pub workspace: String,
    pub profile: scryne_protocol::types::Id,
    pub label: String,
    pub project: Option<Id>,
    pub cwd: Location,
    pub folder: String,
    pub role: Role,
}

impl App {
    fn remember_recent(&mut self, cmd: Cmd) {
        self.recent.retain(|recent| *recent != cmd);
        self.recent.insert(0, cmd);
        self.recent.truncate(8);
    }

    /// Runs a command if its target still checks out; otherwise says why,
    /// never falling back to another target.
    pub fn invoke(&mut self, cmd: Cmd, target: Target) -> Vec<Effect> {
        if let Err(reason) = self.check(cmd, &target) {
            self.notice = Some(format!("{}: {reason}", cmd.meta().label));
            return Vec::new();
        }
        if !matches!(cmd, Cmd::Palette | Cmd::ContextActions) {
            self.remember_recent(cmd);
            self.dirty = true;
        }
        self.run(cmd, target)
    }

    /// Handles a key; what needs I/O comes back as effects.
    pub fn key(&mut self, key: KeyEvent) -> Vec<Effect> {
        if key.kind == KeyEventKind::Release {
            return Vec::new();
        }
        let before = self.notice.clone();
        let mut effects = self.key_inner(key);
        self.settle_list_notice();
        // The next startup notice, unless the key said something of its own.
        if self.notice.is_none() || self.notice == before {
            self.next_startup();
        }
        self.preview_theme();
        if self.take_dirty() {
            effects.push(Effect::Persist);
        }
        effects
    }

    fn key_inner(&mut self, key: KeyEvent) -> Vec<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('q') && self.keys_to_terminal().is_none() {
            return self.quit();
        }
        if let Some(mut menu) = self.menu {
            return self.menu_key(&mut menu, key);
        }
        if ctrl && key.code == KeyCode::Char('k') {
            if !matches!(self.overlay, Some(Overlay::GlyphCheck { first: true, .. })) {
                self.dismiss_overlay();
            }
            self.menu = Some(Menu::Pending { since: self.now });
            return Vec::new();
        }
        if let Some(overlay) = self.overlay.take() {
            return self.overlay_key(overlay, key);
        }
        if let Some(Resource::Session { workspace, session }) = self.focused_resource().cloned()
            && let Some(effects) = self.terminal_copy_key(&workspace, &session, &key)
        {
            return effects;
        }
        if let Some((index, workspace, session)) = self.keys_to_terminal() {
            return self.terminal_key(index, &workspace, &session, key);
        }
        // A session not running here keeps its history keys.
        if let Some(Resource::Session { workspace, session }) = self.focused_resource().cloned()
            && self.history_key(&workspace, &session, &key)
        {
            return Vec::new();
        }
        // A focused document's find bar, while typing goes to it.
        if let Some(Resource::File { workspace, path }) = self.focused_resource().cloned()
            && let Some(effects) = self.find_key(&(workspace, path), &key)
        {
            return effects;
        }
        if let Some(cmd) = Cmd::bound_to(&key) {
            let target = self.capture();
            return self.invoke(cmd, target);
        }
        if ctrl && matches!(key.code, KeyCode::Char(']' | '5')) {
            // Ctrl+] detaches only standalone `scry attach`; here it is a
            // running terminal's input, and nothing else's.
            return Vec::new();
        }
        if self.focused_resource() == Some(&Resource::Projects)
            && let Some(Key::Filter(workspace, project)) = self.nav.selected.clone()
            && let Some(effects) = self.filter_key(&workspace, &project, key)
        {
            return effects;
        }
        if let Some(Resource::Results { workspace, project }) = self.focused_resource().cloned()
            && let Some(effects) = self.results_key(&workspace, &project, &key)
        {
            return effects;
        }
        if key.code == KeyCode::Esc {
            self.notice = None;
            return Vec::new();
        }
        match self.focused_resource().cloned() {
            Some(Resource::Projects) => return self.navigator_key(key.code),
            Some(Resource::Attention) => self.attention_key(key.code),
            Some(Resource::File { workspace, path }) => return self.document_key(&(workspace, path), key),
            Some(Resource::Session { .. }) if key.code == KeyCode::Enter && key.modifiers.is_empty() => {
                if let Some(effects) = self.gone_view_command(Cmd::ResumeSession) {
                    return effects;
                }
                self.notice = Some("It is not running here, so keys are not sent to it".into());
            }
            Some(Resource::Session { .. }) if key.modifiers.difference(KeyModifiers::SHIFT).is_empty() => {
                self.notice = Some("It is not running here, so keys are not sent to it".into());
            }
            _ => {}
        }
        Vec::new()
    }

    /// The focused view's running terminal, which takes the keys: the
    /// workspace's index and name and the session. None while a menu or an
    /// overlay owns the keys.
    pub fn keys_to_terminal(&self) -> Option<(usize, String, String)> {
        if self.overlay.is_some() || self.menu.is_some() {
            return None;
        }
        let Some(Resource::Session { workspace, session }) = self.focused_resource() else { return None };
        let index = self.workspaces.iter().position(|space| space.name == *workspace)?;
        let space = &self.workspaces[index];
        let row = space.row("session", &Id::new(session).ok()?)?;
        let term = self.terms.get(&(workspace.clone(), session.clone()))?;
        let attached = matches!(term.attach, Attach::Requested | Attach::Ready);
        (space.live() && attached && field(row, "state") == Some("running"))
            .then(|| (index, workspace.clone(), session.clone()))
    }

    /// A terminal view's history and selection keys; true when the key was
    /// one. On the live screen, Shift+PageUp enters the history view a
    /// page up and Shift+PageDown scrolls back down; Shift with the arrows,
    /// Home and End moves an existing selection's end. In the history
    /// view, the arrows, Home, End, the paging keys and Ctrl+Home/End
    /// move its cursor, with Shift extending a selection; Escape clears a
    /// selection, then returns to the live screen; any other key returns
    /// to it too, and is not used here, so it goes on to the program.
    fn history_key(&mut self, workspace: &str, session: &str, key: &KeyEvent) -> bool {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.to_string() };
        let view = self.terminal_view(&resource).map_or((80, 10), |rect| (rect.width, rect.height));
        let height = view.1;
        let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) else { return false };
        let page = height.saturating_sub(1).max(1);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let motion = match key.code {
            KeyCode::Left => Some(Move::Left),
            KeyCode::Right => Some(Move::Right),
            KeyCode::Up => Some(Move::Up(1)),
            KeyCode::Down => Some(Move::Down(1)),
            KeyCode::PageUp => Some(Move::Up(u64::from(page))),
            KeyCode::PageDown => Some(Move::Down(u64::from(page))),
            KeyCode::Home if ctrl => Some(Move::First),
            KeyCode::End if ctrl => Some(Move::Last),
            KeyCode::Home => Some(Move::Home),
            KeyCode::End => Some(Move::End),
            _ => None,
        };
        if !term.history {
            return match (key.code, motion) {
                (KeyCode::PageUp, _) if shift => {
                    term.scroll(-i64::from(page), height);
                    term.open_history(height);
                    true
                }
                (KeyCode::PageDown, _) if shift => {
                    term.scroll(i64::from(page), height);
                    true
                }
                (
                    KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down | KeyCode::Home | KeyCode::End,
                    Some(motion),
                ) if shift && !ctrl => term.extend(motion),
                _ => false,
            };
        }
        match motion {
            Some(motion) => {
                // A page key scrolls a page too, the cursor riding along.
                match key.code {
                    KeyCode::PageUp => term.scroll(-i64::from(page), height),
                    KeyCode::PageDown => term.scroll(i64::from(page), height),
                    _ => {}
                }
                term.move_caret(motion, shift, view);
            }
            None if key.code == KeyCode::Esc => {
                if term.selected().is_none() {
                    term.follow();
                }
                term.selection = None;
            }
            None => {
                term.follow();
                return false;
            }
        }
        true
    }

    /// The Scroll history command: the session's view goes into its
    /// history view, where it stands, and takes focus.
    pub fn enter_history(&mut self, workspace: &str, session: &str) {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.to_string() };
        if let Some(tab) = self.panels.find(&resource) {
            let group = self.panels.tab(tab).map(|tab| tab.group.clone()).unwrap_or_default();
            self.set_focus(Point { group, tab: Some(tab) });
        }
        let height = self.terminal_view(&resource).map_or(10, |rect| rect.height);
        if let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) {
            term.open_history(height);
        }
    }

    /// Ctrl+C or Ctrl+Shift+C in a terminal view: with a selection, it
    /// copies and clears it; Ctrl+Shift+C without one says so. None when
    /// the key goes on: Ctrl+C with nothing selected is the program's.
    fn terminal_copy_key(&mut self, workspace: &str, session: &str, key: &KeyEvent) -> Option<Vec<Effect>> {
        let copy = matches!(key.code, KeyCode::Char('c' | 'C'))
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key.modifiers.contains(KeyModifiers::ALT);
        if !copy {
            return None;
        }
        let selected = self.terms.get(&(workspace.to_string(), session.to_string()))?.selected().is_some();
        if selected {
            return Some(self.copy_terminal(workspace, session));
        }
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            self.notice = Some(format!("{}: {NOTHING_SELECTED}", Cmd::Copy.meta().label));
            return Some(Vec::new());
        }
        None
    }

    /// Copies a terminal's selection through the host and clears it.
    pub(in crate::tui) fn copy_terminal(&mut self, workspace: &str, session: &str) -> Vec<Effect> {
        let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) else { return Vec::new() };
        match term.selected_text() {
            Ok(Some(text)) => {
                term.selection = None;
                vec![Effect::Host(Action::Copy { text, what: "the selection".into() })]
            }
            Ok(None) => {
                self.notice = Some(format!("Copy: {NOTHING_SELECTED}"));
                Vec::new()
            }
            Err(reason) => {
                self.notice = Some(format!("Copy: {reason}"));
                Vec::new()
            }
        }
    }

    /// A key for a running terminal: history scrolling, or the program's input.
    fn terminal_key(&mut self, index: usize, workspace: &str, session: &str, key: KeyEvent) -> Vec<Effect> {
        if self.history_key(workspace, session, &key) {
            return Vec::new();
        }
        let modes = self
            .terms
            .get(&(workspace.to_string(), session.to_string()))
            .and_then(|term| term.replica.as_ref())
            .map_or_else(terminal::default_modes, |replica| replica.screen.modes.clone());
        match terminal::encode_key(&key, &modes) {
            Some(bytes) => self.send_input(index, workspace, session, bytes),
            None => Vec::new(),
        }
    }

    /// Input for a session's program. It sends no resize: a refused one
    /// is never retried.
    pub fn send_input(&mut self, index: usize, workspace: &str, session: &str, bytes: Vec<u8>) -> Vec<Effect> {
        let Ok(id) = Id::new(session) else { return Vec::new() };
        let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) else { return Vec::new() };
        term.follow();
        // A key sent to the program ends the selection.
        term.selection = None;
        vec![Effect::Link(index, Command::Input { session: id, bytes })]
    }

    /// Pasted text: the focused terminal's, as one paste; a picker's query.
    pub fn paste(&mut self, text: &str) -> Vec<Effect> {
        let effects = self.paste_inner(text);
        self.preview_theme();
        effects
    }

    fn paste_inner(&mut self, text: &str) -> Vec<Effect> {
        if let Some(Overlay::Picker(picker, _)) = &mut self.overlay {
            for c in text.chars().filter(|c| !c.is_control()) {
                picker.push(c);
            }
            self.switch_palette();
            self.find_typed();
            return Vec::new();
        }
        if let Some(Overlay::Prompt(prompt)) = &mut self.overlay {
            prompt.name.extend(text.chars().filter(|c| !c.is_control()));
            prompt.reason = None;
            return Vec::new();
        }
        if let Some(Overlay::Entry(dialog)) = &mut self.overlay {
            dialog.paste(text);
            return Vec::new();
        }
        if let Some(Overlay::SaveAs(dialog)) = &mut self.overlay {
            dialog.paste(text);
            return Vec::new();
        }
        if let Some(Overlay::Workspace(dialog)) = &mut self.overlay {
            dialog.paste(text);
            return Vec::new();
        }
        if let Some(Overlay::RenameWorkspace(renaming)) = &mut self.overlay {
            renaming.paste(text);
            return Vec::new();
        }
        if let Some(Overlay::Project(dialog)) = &mut self.overlay {
            dialog.paste(text);
            return Vec::new();
        }
        if let Some(Overlay::RenameSession(renaming)) = &mut self.overlay {
            renaming.paste(text);
            return Vec::new();
        }
        if let Some(Overlay::FindInFiles(dialog)) = &mut self.overlay {
            dialog.paste(text);
            return Vec::new();
        }
        if self.paste_document(text) {
            return Vec::new();
        }
        let Some((index, workspace, session)) = self.keys_to_terminal() else {
            self.notice = Some("Nothing focused takes a paste".into());
            return Vec::new();
        };
        let modes = self
            .terms
            .get(&(workspace.clone(), session.clone()))
            .and_then(|term| term.replica.as_ref())
            .map_or_else(terminal::default_modes, |replica| replica.screen.modes.clone());
        self.send_input(index, &workspace, &session, terminal::encode_paste(text, &modes))
    }

    fn dismiss_overlay(&mut self) {
        if let Some(Overlay::Resize { .. }) = self.overlay {
            self.dirty = true;
        }
        self.overlay = None;
    }

    pub(super) fn menu_key(&mut self, menu: &mut Menu, key: KeyEvent) -> Vec<Effect> {
        let outcome = menu.key(key);
        self.menu = Some(*menu);
        match outcome {
            Outcome::Stay => {}
            Outcome::Close => self.menu = None,
            Outcome::Invalid(feedback) => self.notify_in_list(feedback),
            Outcome::Cancelled(feedback) => {
                self.menu = None;
                self.notice = Some(feedback);
            }
            Outcome::Run(cmd) => {
                let target = self.capture();
                if let Err(reason) = self.check(cmd, &target) {
                    // Stays in the menu, with the reason.
                    self.notify_in_list(format!("{}: {reason}", cmd.meta().label));
                    return Vec::new();
                }
                self.menu = None;
                return self.invoke(cmd, target);
            }
            Outcome::Focus(direction) => {
                self.menu = None;
                self.focus_toward(direction);
            }
            Outcome::Cycle(forward) => {
                self.menu = None;
                self.cycle_group(forward);
            }
            Outcome::Search(category) => {
                self.menu = None;
                let target = self.capture();
                self.open_palette(target, category);
            }
            Outcome::Context => {
                self.menu = None;
                let target = self.capture();
                self.open_context(target, None);
            }
            Outcome::PassThrough => {
                self.menu = None;
                if let Some((index, workspace, session)) = self.keys_to_terminal() {
                    return self.send_input(index, &workspace, &session, vec![terminal::CTRL_K]);
                }
                self.notice =
                    Some("Ctrl+K Ctrl+K sends a literal Ctrl+K to a focused running terminal; none has focus".into());
            }
        }
        Vec::new()
    }

    /// The image check's Does not show: inline images go off now and in
    /// `tui.toml`, until About's Turn on or the setting brings them back.
    fn turn_images_off(&mut self) -> Vec<Effect> {
        if self.documents().settings().graphics {
            self.documents_mut().toggle_graphics();
        }
        self.notify("Inline images off: About's Turn on brings them back");
        vec![Effect::SaveInlineGraphics(false)]
    }

    /// About's Turn on: inline images go on now and in `tui.toml`; the next
    /// start detects the terminal's graphics again.
    fn turn_images_on(&mut self) -> Vec<Effect> {
        if !self.documents().settings().graphics {
            self.documents_mut().toggle_graphics();
        }
        self.notify("Inline images on; the next start detects the terminal's graphics again");
        vec![Effect::SaveInlineGraphics(true)]
    }

    pub(super) fn overlay_key(&mut self, overlay: Overlay, key: KeyEvent) -> Vec<Effect> {
        match overlay {
            Overlay::About => {
                if key.code == KeyCode::Char('t') && !self.documents().settings().graphics {
                    return self.turn_images_on();
                }
                if !matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
                    self.overlay = Some(Overlay::About);
                }
                Vec::new()
            }
            Overlay::Help { top } => {
                let top = match key.code {
                    KeyCode::Esc | KeyCode::Enter => return Vec::new(),
                    KeyCode::Up => top.saturating_sub(1),
                    KeyCode::Down => top + 1,
                    KeyCode::PageUp => top.saturating_sub(10),
                    KeyCode::PageDown => top + 10,
                    KeyCode::Home => 0,
                    _ => top,
                };
                self.overlay = Some(Overlay::Help { top });
                Vec::new()
            }
            Overlay::GlyphCheck { choice, first, shows } => {
                let last = GlyphSet::ALL.len() - 1;
                // The image question is asked only where Preview draws pictures.
                let asked = self.pictures_drawn();
                let (choice, shows) = match key.code {
                    KeyCode::Up => (choice.saturating_sub(1), shows),
                    KeyCode::Down => ((choice + 1).min(last), shows),
                    KeyCode::Char(c @ '1'..='3') => {
                        (usize::from(u8::try_from(c).expect("an ASCII digit") - b'1'), shows)
                    }
                    KeyCode::Left if asked => (choice, true),
                    KeyCode::Right if asked => (choice, false),
                    KeyCode::Enter => {
                        let set = GlyphSet::ALL[choice];
                        self.set_glyphs(set);
                        let mut effects = vec![Effect::SaveGlyphs(set)];
                        if asked && !shows {
                            effects.extend(self.turn_images_off());
                            if first {
                                self.startup.answer.clone_from(&self.notice);
                            }
                        }
                        return effects;
                    }
                    KeyCode::Esc => {
                        // Answering the first check, even by keeping the default, records it.
                        return if first { vec![Effect::SaveGlyphs(self.glyphs.set())] } else { Vec::new() };
                    }
                    _ => (choice, shows),
                };
                self.overlay = Some(Overlay::GlyphCheck { choice, first, shows });
                Vec::new()
            }
            Overlay::Resize { before } => {
                match key.code {
                    KeyCode::Esc => {
                        self.live.def = *before;
                        self.rearrange();
                        return Vec::new();
                    }
                    KeyCode::Enter => {
                        self.dirty = true;
                        // A deliberate resize: terminals fit their new views.
                        self.fit_after_draw();
                        return Vec::new();
                    }
                    KeyCode::Left => self.nudge(true, -2),
                    KeyCode::Right => self.nudge(true, 2),
                    KeyCode::Up => self.nudge(false, -1),
                    KeyCode::Down => self.nudge(false, 1),
                    _ => {}
                }
                // Saved when the resize ends.
                self.dirty = false;
                self.overlay = Some(Overlay::Resize { before });
                Vec::new()
            }
            Overlay::Context(mut menu) => {
                let mut refused = None;
                match key.code {
                    KeyCode::Esc => return Vec::new(),
                    KeyCode::Up => menu.step(-1),
                    KeyCode::Down => menu.step(1),
                    KeyCode::Enter => match menu.current() {
                        Some(Entry::Command(cmd)) => {
                            if let Err(reason) = self.check(cmd, &menu.target) {
                                refused = Some(format!("{}: {reason}", cmd.meta().label));
                            } else {
                                return self.invoke(cmd, menu.target);
                            }
                        }
                        Some(Entry::More) if let Some(kind) = menu.kind => {
                            self.open_more(menu.target, kind);
                            return Vec::new();
                        }
                        _ => {}
                    },
                    _ => {}
                }
                self.overlay = Some(Overlay::Context(menu));
                // The menu stays open, the reason about its selected row.
                if let Some(refused) = refused {
                    self.notify_in_list(refused);
                }
                Vec::new()
            }
            Overlay::Copy { text, reason } => {
                if !matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
                    self.overlay = Some(Overlay::Copy { text, reason });
                }
                Vec::new()
            }
            Overlay::Review { key: doc, top, left } => self.review_key(doc, (top, left), key.code),
            Overlay::Comment(comment) => self.comment_key(*comment, key),
            Overlay::Ask(ask) => self.ask_key(*ask, key.code),
            Overlay::Scripted(script) => self.scripted_key(*script, key.code),
            Overlay::Prompt(prompt) => self.prompt_key(*prompt, key),
            Overlay::Entry(dialog) => self.entry_key(*dialog, key),
            Overlay::Workspace(dialog) => self.workspace_key(*dialog, key),
            Overlay::RenameWorkspace(renaming) => self.rename_key(*renaming, key),
            Overlay::Project(dialog) => self.project_key(*dialog, key),
            Overlay::RenameSession(renaming) => self.rename_session_key(*renaming, key),
            Overlay::FindInFiles(dialog) => self.find_in_files_key(*dialog, key),
            Overlay::SaveAs(dialog) => self.save_as_key(*dialog, key),
            Overlay::Progress { selected } => self.progress_key(selected, key.code),
            Overlay::Confirm { message, effect } => match key.code {
                KeyCode::Enter | KeyCode::Char('y') => vec![*effect],
                KeyCode::Esc | KeyCode::Char('n') => Vec::new(),
                _ => {
                    self.overlay = Some(Overlay::Confirm { message, effect });
                    Vec::new()
                }
            },
            Overlay::Picker(mut picker, target) => {
                // Context actions for a row that starts a profile.
                if Cmd::bound_to(&key) == Some(Cmd::ContextActions) {
                    self.overlay = Some(Overlay::Picker(picker, target));
                    self.picker_profile_menu(None, None);
                    return Vec::new();
                }
                match key.code {
                    KeyCode::Esc => return Vec::new(),
                    KeyCode::Up => picker.step(-1),
                    KeyCode::Down => picker.step(1),
                    KeyCode::PageUp => picker.step(-10),
                    KeyCode::PageDown => picker.step(10),
                    KeyCode::Backspace => picker.backspace(),
                    KeyCode::Enter => return self.choose(*picker, target),
                    KeyCode::Char(c) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                        picker.push(c);
                    }
                    _ => {}
                }
                self.overlay = Some(Overlay::Picker(picker, target));
                self.switch_palette();
                self.find_typed();
                Vec::new()
            }
        }
    }

    /// Carries out the picker's current choice; an unavailable one keeps
    /// the picker open with its reason.
    pub(super) fn choose(&mut self, picker: Picker<Pick>, target: Target) -> Vec<Effect> {
        let Some(choice) = picker.current() else {
            self.overlay = Some(Overlay::Picker(Box::new(picker), target));
            return Vec::new();
        };
        if let Some(reason) = &choice.disabled {
            let notice = format!("{}: {reason}", choice.label);
            // Open again first, so the notice is about its selected row.
            self.overlay = Some(Overlay::Picker(Box::new(picker), target));
            self.notify_in_list(notice);
            return Vec::new();
        }
        let pick = choice.value.clone();
        self.pick(pick, target)
    }

    fn navigator_key(&mut self, code: KeyCode) -> Vec<Effect> {
        let entries = self.nav.entries(&self.workspaces, self.look(), self.width);
        let mut effects = Vec::new();
        match code {
            KeyCode::Up => self.nav.step(&entries, -1),
            KeyCode::Down => self.nav.step(&entries, 1),
            KeyCode::PageUp => self.nav.step(&entries, -10),
            KeyCode::PageDown => self.nav.step(&entries, 10),
            KeyCode::Home => self.nav.step(&entries, isize::MIN),
            KeyCode::End => self.nav.step(&entries, isize::MAX),
            KeyCode::Right => {
                self.nav.expand();
                self.folder_opened();
            }
            KeyCode::Left => self.nav.collapse(),
            KeyCode::Enter => effects = self.navigator_enter(),
            _ => return effects,
        }
        if matches!(code, KeyCode::Right | KeyCode::Left | KeyCode::Enter) {
            self.dirty = true;
        }
        effects
    }

    /// A key while a project's filter bar is selected: typing goes into
    /// its name field, Backspace takes a character back, Esc clears the
    /// field, and Enter switches between All and Changed (All clearing the
    /// field). None for any other key, which moves as on any row.
    fn filter_key(&mut self, workspace: &str, project: &Id, key: KeyEvent) -> Option<Vec<Effect>> {
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let filter = self.nav.files_filter(workspace, project);
        match key.code {
            KeyCode::Char(c) if plain => self.nav.change_filter(workspace, project, |filter| filter.text.push(c)),
            KeyCode::Backspace => self.nav.change_filter(workspace, project, |filter| {
                filter.text.pop();
            }),
            KeyCode::Esc if !filter.text.is_empty() => {
                self.nav.change_filter(workspace, project, |filter| filter.text.clear());
            }
            KeyCode::Enter => {
                let part = if filter.narrowed() { FilterPart::All } else { FilterPart::Changed };
                self.nav.choose_filter(workspace, project, part);
            }
            _ => return None,
        }
        self.dirty = true;
        Some(Vec::new())
    }

    /// Enter on a navigator row: open a session, file or scratch, run a group
    /// label's `+`, otherwise toggle or activate.
    pub(super) fn navigator_enter(&mut self) -> Vec<Effect> {
        let item = self.nav.selected.as_ref().map_or(Item::None, nav_item);
        match &self.nav.selected {
            Some(key @ Key::File(workspace, _, root, segments)) => {
                // A deleted file opens as its last committed text, in Diff.
                let deleted = self
                    .workspace(workspace)
                    .and_then(|space| Some(space.changes_under(space.row("root", root)?)))
                    .is_some_and(|changes| changes.get(segments).is_some_and(|status| status == "deleted"));
                let key = key.clone();
                self.open_item(&item);
                if deleted
                    && let Some((resource, ..)) = self.openable(&nav_item(&key))
                    && let Some(tab) = self.panels.find(&resource)
                {
                    self.present(tab, crate::tui::document::Presentation::Diff);
                }
            }
            Some(Key::Session(..) | Key::Scratch(..)) => {
                self.open_item(&item);
            }
            Some(key @ Key::Group(..)) => return self.nav_plus(&key.clone()),
            Some(Key::Offer(cmd) | Key::Action(.., cmd)) => {
                let cmd = *cmd;
                return self.invoke(cmd, Target { item, tab: None, group: Some(self.focus.clone()) });
            }
            Some(Key::Listing(..)) => {}
            _ => {
                self.nav.enter();
                self.folder_opened();
            }
        }
        Vec::new()
    }

    /// A group label's `+`: New agent here, New shell here or New file
    /// here in its project. `No project`'s labels have none.
    pub(super) fn nav_plus(&mut self, key: &Key) -> Vec<Effect> {
        let Some((workspace, project, group)) = key.plus() else { return Vec::new() };
        let item = Item::Project(workspace.to_string(), project.clone());
        self.invoke(group.command(), Target { item, tab: None, group: Some(self.focus.clone()) })
    }

    /// The selected root, folder or project was just expanded, or not:
    /// expanded, it is listed again, so expanding shows what is there now.
    /// A project of one folder shows that folder's entries.
    pub(super) fn folder_opened(&mut self) {
        if let Some(Key::Project(workspace, project) | Key::Group(workspace, Some(project), Group::Files)) =
            &self.nav.selected
            && self.nav.files_visible(workspace, project)
        {
            let roots = self.workspace(workspace).map(|space| space.roots_of(project)).unwrap_or_default();
            if let [root] = roots.as_slice() {
                let (workspace, root) = (workspace.clone(), root.id.clone());
                self.relist(&workspace, &root, &[]);
            }
            return;
        }
        let Some((workspace, project, root, segments)) = self.nav.selected.as_ref().and_then(Key::folder) else {
            return;
        };
        if self.nav.folder_expanded(workspace, project, root, segments) {
            let (workspace, root, segments) = (workspace.to_string(), root.clone(), segments.to_vec());
            self.relist(&workspace, &root, &segments);
        }
    }

    fn attention_key(&mut self, code: KeyCode) {
        let items = attention::items(&self.workspaces);
        match code {
            KeyCode::Up => self.panel.step(&items, -1),
            KeyCode::Down => self.panel.step(&items, 1),
            KeyCode::Enter => {
                if let Some(item) = self.panel.current(&items).cloned() {
                    self.open_attention(&item);
                }
            }
            _ => {}
        }
    }
}
