//! Find in files (020 Find in files 1–4): a dialog asks for the query, its
//! `Aa` (case) and `.*` (regular expression) toggles, include and exclude
//! globs, and a scope, the active project's folders or every root of its
//! workspace. The search is a [job](super::jobs) on the daemon
//! (`search.text`); its hits fill the project's Find in files tab as they
//! arrive, a header row per file and a `line: text` row per hit with the
//! match on `search.match`, under a line that says how far it has come:
//! running, then a total, Cancelled, or the result limit and the count.
//!
//! Each project has one Find in files tab (questions 04, 3): a new search
//! there replaces its results, cancelling one still running, and Find in
//! files from the tab opens the dialog with the same query, toggles and
//! globs, to refine them. A workspace-wide search uses the tab of the
//! project it started from. Enter or a click on a hit opens its file at
//! the hit's line and column, keeping the tab; Escape there cancels a
//! search still running. A result's context menu has Reveal in Files.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use regex::{Regex, RegexBuilder};
use scryne_protocol::methods::TextHit;
use scryne_protocol::types::Id;

use super::app::{App, Effect, Hit, Overlay, Scrolls};
use super::browse::host_path;
use super::chrome;
use super::commands::{Item, Target};
use super::docview::text;
use super::editing::{choice_dialog, shown_as};
use super::glyphs::{GlyphSet, width};
use super::jobs::{self, Job, News, Searched, Work};
use super::layout::Role as Routing;
use super::menus;
use super::model::field;
use super::panels::{ProjectRef, Resource};
use super::render::Cancel;
use super::scrollbar::{self, Bar, Extent};
use super::style::{Role, Styles};

/// The most hits a search asks for; the daemon's own limit may be lower.
pub const LIMIT: u32 = 1000;
/// The most bytes a query is, as `search.text` takes it.
const QUERY_BYTES: usize = 1024;
/// The most bytes a compiled pattern takes, as `search.text` allows.
const SIZE_LIMIT: usize = 1 << 20;

/// A text field of the dialog, which typing goes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Query,
    Include,
    Exclude,
}

impl Field {
    const ALL: [Self; 3] = [Self::Query, Self::Include, Self::Exclude];

    fn label(self) -> &'static str {
        match self {
            Self::Query => "Find",
            Self::Include => "Include",
            Self::Exclude => "Exclude",
        }
    }
}

/// What Find in files looks for, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    /// `Aa`: case-sensitive.
    pub case: bool,
    /// `.*`: a regular expression.
    pub regex: bool,
    /// Globs a file's path must match, separated by commas.
    pub include: String,
    /// Globs that leave a file out, separated by commas.
    pub exclude: String,
    /// Every root of the workspace, not only the project's folders.
    pub workspace: bool,
}

impl Query {
    fn text_mut(&mut self, field: Field) -> &mut String {
        match field {
            Field::Query => &mut self.text,
            Field::Include => &mut self.include,
            Field::Exclude => &mut self.exclude,
        }
    }

    fn text_of(&self, field: Field) -> &str {
        match field {
            Field::Query => &self.text,
            Field::Include => &self.include,
            Field::Exclude => &self.exclude,
        }
    }

    /// The pattern, as `search.text` builds it: the query escaped unless
    /// `.*` is on, case-insensitive unless `Aa` is on.
    pub fn pattern(&self) -> Result<Regex, String> {
        if self.text.is_empty() {
            return Err("type what to find".into());
        }
        if self.text.len() > QUERY_BYTES {
            return Err(format!("a query is at most {QUERY_BYTES} bytes"));
        }
        let source = if self.regex { self.text.clone() } else { regex::escape(&self.text) };
        RegexBuilder::new(&source)
            .case_insensitive(!self.case)
            .size_limit(SIZE_LIMIT)
            .build()
            .map_err(|error| error.to_string().lines().last().unwrap_or_default().trim_start_matches("error: ").into())
    }

    /// The search the daemon is asked for.
    fn search(&self, project: &Id, max: u32) -> jobs::Search {
        jobs::Search {
            project: (!self.workspace).then(|| project.clone()),
            query: self.text.clone(),
            regex: self.regex,
            case_sensitive: self.case,
            include: globs(&self.include),
            exclude: globs(&self.exclude),
            max,
        }
    }
}

/// Globs as typed, separated by commas, each trimmed.
pub fn globs(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|glob| !glob.is_empty()).map(str::to_string).collect()
}

/// The Find in files dialog: the project it searches from, the query, and
/// the field typing goes into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub workspace: String,
    pub project: Id,
    pub query: Query,
    pub field: Field,
    /// Why the last Enter did not search.
    pub reason: Option<String>,
}

impl Dialog {
    /// Pasted text goes into the focused field, on one line.
    pub fn paste(&mut self, text: &str) {
        let field = self.field;
        self.query.text_mut(field).extend(text.chars().filter(|c| !c.is_control()));
        self.reason = None;
    }

    fn step(&mut self, step: isize) {
        let at = Field::ALL.iter().position(|field| *field == self.field).unwrap_or(0);
        self.field = Field::ALL[(at + Field::ALL.len()).saturating_add_signed(step) % Field::ALL.len()];
    }
}

/// The dialog's rows the mouse picks, after its first line: the three
/// fields, then the two toggles and the scope.
const ROWS: usize = 6;

/// One hit, as `search.text` reported it: its line, its match's byte
/// column, both counted from 1, and the line's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub line: usize,
    pub column: usize,
    pub text: String,
}

/// A file's hits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matches {
    /// Its path on the workspace's host.
    pub path: String,
    /// Its path below its root, as the header shows it.
    pub shown: String,
    /// Its root's folder name.
    pub root: String,
    pub hits: Vec<Found>,
}

/// Where a search stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    /// Asked to stop; its end is not reported yet.
    Cancelling,
    Ended(Searched),
}

/// A row of the results tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A file's header, by its index.
    File(usize),
    /// A hit: its file's index and its own.
    Hit(usize, usize),
}

/// A project's last search and its results.
#[derive(Clone, Debug)]
pub struct Results {
    pub query: Query,
    /// What it searched, for its lines: the project's name, or the
    /// workspace's every folder.
    pub scope: String,
    cancel: Cancel,
    pub files: Vec<Matches>,
    pub count: usize,
    pub status: Status,
    /// The selected row.
    pub selected: usize,
    /// The first row shown, and the rows shown, at the last draw.
    top: usize,
    height: usize,
}

impl Results {
    fn new(query: Query, scope: String, cancel: Cancel) -> Self {
        Self {
            query,
            scope,
            cancel,
            files: Vec::new(),
            count: 0,
            status: Status::Running,
            selected: 0,
            top: 0,
            height: 10,
        }
    }

    /// Its rows, top to bottom: each file's header, then its hits.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::with_capacity(self.files.len() + self.count);
        for (file, matches) in self.files.iter().enumerate() {
            rows.push(Row::File(file));
            rows.extend((0..matches.hits.len()).map(|hit| Row::Hit(file, hit)));
        }
        rows
    }

    /// The file and hit a row is: a header is its file's first hit.
    pub fn at(&self, row: usize) -> Option<(&Matches, &Found)> {
        let (file, hit) = match *self.rows().get(row)? {
            Row::File(file) => (file, 0),
            Row::Hit(file, hit) => (file, hit),
        };
        let matches = self.files.get(file)?;
        Some((matches, matches.hits.get(hit)?))
    }

    fn add(&mut self, path: String, shown: String, root: String, found: Found) {
        // Hits come file by file; a file seen before is looked up.
        let index = if let Some(index) = self.files.iter().rposition(|matches| matches.path == path) {
            index
        } else {
            self.files.push(Matches { path, shown, root, hits: Vec::new() });
            self.files.len() - 1
        };
        self.files[index].hits.push(found);
        self.count += 1;
    }

    pub fn running(&self) -> bool {
        matches!(self.status, Status::Running | Status::Cancelling)
    }

    /// Its count of results and files, in words.
    fn tally(&self) -> String {
        let results = if self.count == 1 { "1 result".to_string() } else { format!("{} results", self.count) };
        match self.files.len() {
            1 => format!("{results} in 1 file"),
            files => format!("{results} in {files} files"),
        }
    }

    /// The line over its rows: how far it has come, or how it ended.
    pub fn said(&self) -> String {
        let query = &self.query.text;
        match &self.status {
            Status::Running => format!("Searching {} for “{query}”… {} · Esc cancels", self.scope, self.tally()),
            Status::Cancelling => format!("Cancelling… {}", self.tally()),
            Status::Ended(Searched::Complete) if self.count == 0 => {
                format!("No results for “{query}” in {}", self.scope)
            }
            Status::Ended(Searched::Complete) => format!("{} for “{query}” in {}", self.tally(), self.scope),
            Status::Ended(Searched::Limit) => {
                format!("Stopped at the result limit: {}; refine the search to see the rest", self.tally())
            }
            Status::Ended(Searched::Cancelled) => format!("Cancelled after {}", self.tally()),
            Status::Ended(Searched::Failed(reason)) => format!("Failed after {}: {reason}", self.tally()),
        }
    }
}

/// Every project's results, and the searches running.
#[derive(Debug, Default)]
pub struct Searches {
    /// By workspace name and project ID.
    results: BTreeMap<(String, String), Results>,
    /// Running searches' jobs, and whose results each fills.
    jobs: BTreeMap<u64, (String, String)>,
    /// Each project's last query, for the dialog to start from.
    last: BTreeMap<(String, String), Query>,
}

impl Searches {
    /// Whether a job is a search kept here.
    pub fn running(&self, job: u64) -> bool {
        self.jobs.contains_key(&job)
    }

    pub fn get(&self, workspace: &str, project: &str) -> Option<&Results> {
        self.results.get(&(workspace.to_string(), project.to_string()))
    }

    fn get_mut(&mut self, workspace: &str, project: &str) -> Option<&mut Results> {
        self.results.get_mut(&(workspace.to_string(), project.to_string()))
    }

    /// Forgets a project's results, cancelling its search.
    pub fn forget(&mut self, workspace: &str, project: &str) {
        let key = (workspace.to_string(), project.to_string());
        if let Some(results) = self.results.remove(&key) {
            results.cancel.cancel();
        }
        self.jobs.retain(|_, of| *of != key);
    }
}

/// The key of a results resource.
fn results_of(resource: &Resource) -> Option<(&str, &str)> {
    match resource {
        Resource::Results { workspace, project } => Some((workspace, project)),
        _ => None,
    }
}

impl App {
    /// The project Find in files searches from: the results tab it came
    /// from, a project's row or entry selected in the navigator, else the
    /// active project.
    pub(super) fn search_project(&self, target: &Target) -> Result<(String, Id, bool), String> {
        let tab = target.tab.and_then(|tab| self.panels().tab(tab));
        if let Some((workspace, project)) = tab.and_then(|tab| results_of(&tab.view)) {
            let project = Id::new(project).map_err(|_| "that project is gone".to_string())?;
            return Ok((workspace.to_string(), project, true));
        }
        if let Some((workspace, project)) = target.item.project() {
            return Ok((workspace.to_string(), project.clone(), false));
        }
        match &self.nav().active {
            Some((workspace, project)) => Ok((workspace.clone(), project.clone(), false)),
            None => Err("activate a project first: Find in files searches the active project's folders".into()),
        }
    }

    /// Find in files: the dialog, with the project's last query; from
    /// elsewhere than its results, the focused document's selection on one
    /// line is the text to find.
    pub(super) fn open_find_in_files(&mut self, target: &Target) {
        let Ok((workspace, project, refining)) = self.search_project(target) else { return };
        let key = (workspace.clone(), project.as_str().to_string());
        let mut query = self.searches().last.get(&key).cloned().unwrap_or_default();
        if !refining && let Some(selected) = self.selected_line() {
            query.text = selected;
        }
        let dialog = Dialog { workspace, project, query, field: Field::Query, reason: None };
        self.open_overlay(Overlay::FindInFiles(Box::new(dialog)));
    }

    /// The focused document's selection, when it is on one line.
    fn selected_line(&self) -> Option<String> {
        let Some(Resource::File { workspace, path }) = self.focused_resource() else { return None };
        let doc = self.documents().get(&(workspace.clone(), path.clone()))?;
        let shown =
            shown_as(self.presentation_of(&Resource::File { workspace: workspace.clone(), path: path.clone() }), path);
        let buffer = text::current(doc, shown)?;
        let range = buffer.selection()?;
        let selected = buffer.text().get(range)?;
        (!selected.is_empty() && !selected.contains(['\n', '\r'])).then(|| selected.to_string())
    }

    pub(in crate::tui) fn find_in_files_key(&mut self, mut dialog: Dialog, key: KeyEvent) -> Vec<Effect> {
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let typing = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Esc => return Vec::new(),
            KeyCode::Enter => return self.start_search(dialog),
            KeyCode::Tab | KeyCode::Down => dialog.step(1),
            KeyCode::BackTab | KeyCode::Up => dialog.step(-1),
            KeyCode::Backspace => {
                let field = dialog.field;
                dialog.query.text_mut(field).pop();
                dialog.reason = None;
            }
            KeyCode::Char(c) if alt => match c.to_ascii_lowercase() {
                'c' => dialog.query.case = !dialog.query.case,
                'r' => dialog.query.regex = !dialog.query.regex,
                'w' => dialog.query.workspace = !dialog.query.workspace,
                _ => {}
            },
            KeyCode::Char(c) if typing => dialog.paste(&c.to_string()),
            _ => {}
        }
        self.open_overlay(Overlay::FindInFiles(Box::new(dialog)));
        Vec::new()
    }

    /// A click on a dialog row: a field takes the keys; a toggle or the
    /// scope switches.
    pub(in crate::tui) fn find_in_files_click(&mut self, mut dialog: Dialog, row: usize) -> Vec<Effect> {
        match row {
            0..=2 => dialog.field = Field::ALL[row],
            3 => dialog.query.case = !dialog.query.case,
            4 => dialog.query.regex = !dialog.query.regex,
            5 => dialog.query.workspace = !dialog.query.workspace,
            _ => {}
        }
        self.open_overlay(Overlay::FindInFiles(Box::new(dialog)));
        Vec::new()
    }

    /// Enter: the search starts, replacing the project's results and
    /// cancelling one still running, and its tab shows; or the dialog
    /// stays, saying why not.
    fn start_search(&mut self, mut dialog: Dialog) -> Vec<Effect> {
        let checked = dialog.query.pattern().and_then(|_| {
            let index = self
                .workspaces()
                .iter()
                .position(|space| space.name == dialog.workspace)
                .ok_or_else(|| format!("{} is gone", dialog.workspace))?;
            let space = &self.workspaces()[index];
            if !space.live() {
                return Err(format!("{} is not connected", dialog.workspace));
            }
            if space.row("project", &dialog.project).is_none() {
                return Err("the project is gone".into());
            }
            Ok(index)
        });
        let index = match checked {
            Ok(index) => index,
            Err(reason) => {
                dialog.reason = Some(reason);
                self.open_overlay(Overlay::FindInFiles(Box::new(dialog)));
                return Vec::new();
            }
        };
        let Dialog { workspace, project, query, .. } = dialog;
        let key = (workspace.clone(), project.as_str().to_string());
        let scope = if query.workspace {
            format!("every folder of {workspace}")
        } else {
            self.project_label(&workspace, &project)
        };
        let search = query.search(&project, LIMIT);
        let searches = self.searches_mut();
        searches.forget(&key.0, &key.1);
        searches.last.insert(key.clone(), query.clone());
        let cancel = Cancel::default();
        searches.results.insert(key.clone(), Results::new(query, scope, cancel.clone()));
        let id = self.new_request();
        self.searches_mut().jobs.insert(id, key.clone());
        let home = ProjectRef { workspace: key.0.clone(), project: key.1.clone() };
        self.open_resource(Resource::Results { workspace: key.0, project: key.1 }, Routing::Document, Some(home), None);
        self.mark_dirty();
        vec![Effect::File(Box::new(Job { id, cancel, work: Work::Search { workspace: index, search } }))]
    }

    /// News of a search: its hits, added to its results, or its end.
    pub(super) fn search_news(&mut self, id: u64, news: News) {
        let Some((workspace, project)) = self.searches().jobs.get(&id).cloned() else { return };
        match news {
            News::Hits(hits) => {
                let placed: Vec<_> = hits.into_iter().map(|hit| self.hit_place(&workspace, hit)).collect();
                if let Some(results) = self.searches_mut().get_mut(&workspace, &project) {
                    for (path, shown, root, found) in placed {
                        results.add(path, shown, root, found);
                    }
                }
            }
            News::Searched(end) => {
                self.searches_mut().jobs.remove(&id);
                if let Some(results) = self.searches_mut().get_mut(&workspace, &project) {
                    results.status = Status::Ended(end);
                    let said = results.said();
                    self.notify(format!("Find in files: {said}"));
                }
            }
            News::Progress(_) | News::Notice(_) | News::Ended(_) => {}
        }
    }

    /// A hit's path on the host, its path below its root, its root's
    /// folder name, and its line.
    fn hit_place(&self, workspace: &str, hit: TextHit) -> (String, String, String, Found) {
        let segments: Vec<String> = hit.file.segments.iter().map(|name| name.value.clone()).collect();
        let root = self.workspace(workspace).and_then(|space| space.row("root", &hit.file.root_id));
        let path = root.and_then(|root| host_path(root, &segments)).unwrap_or_else(|| crate::files::display(&hit.file));
        let folder = root
            .and_then(|root| field(root, "displayPath"))
            .map(|path| path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path).to_string())
            .unwrap_or_default();
        let line = usize::try_from(hit.line).unwrap_or(usize::MAX);
        let column = usize::try_from(hit.column).unwrap_or(1);
        (path, segments.join("/"), folder, Found { line, column, text: hit.text })
    }

    /// The results tab's keys: the arrows, paging keys, Home and End
    /// move the selection; Enter opens it; Escape cancels a search still
    /// running. None for a key it does not use.
    pub(in crate::tui) fn results_key(
        &mut self,
        workspace: &str,
        project: &str,
        key: &KeyEvent,
    ) -> Option<Vec<Effect>> {
        let results = self.searches_mut().get_mut(workspace, project)?;
        let last = results.rows().len().saturating_sub(1);
        let page = results.height.saturating_sub(1).max(1);
        let selected = results.selected;
        results.selected = match key.code {
            KeyCode::Up => selected.saturating_sub(1),
            KeyCode::Down => (selected + 1).min(last),
            KeyCode::PageUp => selected.saturating_sub(page),
            KeyCode::PageDown => (selected + page).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::Enter => return Some(self.open_result(workspace, project, selected)),
            KeyCode::Esc if results.running() => {
                results.cancel.cancel();
                results.status = Status::Cancelling;
                self.notify("Find in files: cancelling…");
                return Some(Vec::new());
            }
            _ => return None,
        };
        Some(Vec::new())
    }

    /// Selects a row of a project's results.
    pub(in crate::tui) fn select_result(&mut self, workspace: &str, project: &str, row: usize) {
        if let Some(results) = self.searches_mut().get_mut(workspace, project) {
            results.selected = row.min(results.rows().len().saturating_sub(1));
        }
    }

    /// The wheel over the results: the selection moves.
    pub(in crate::tui) fn step_results(&mut self, workspace: &str, project: &str, delta: isize) {
        if let Some(results) = self.searches_mut().get_mut(workspace, project) {
            let last = results.rows().len().saturating_sub(1);
            results.selected = results.selected.saturating_add_signed(delta).min(last);
        }
    }

    /// Scrolls the results so that row `offset` is at the top; the
    /// selection stays among the rows shown.
    pub(in crate::tui) fn scroll_results(&mut self, tab: u64, offset: usize, height: usize) {
        let Some((workspace, project)) =
            self.panels().tab(tab).and_then(|tab| results_of(&tab.view)).map(|(w, p)| (w.to_string(), p.to_string()))
        else {
            return;
        };
        if let Some(results) = self.searches_mut().get_mut(&workspace, &project) {
            let rows = results.rows().len();
            results.top = offset.min(rows.saturating_sub(height));
            let bottom = (results.top + height).min(rows).saturating_sub(1);
            results.selected = results.selected.clamp(results.top, bottom.max(results.top));
        }
    }

    /// Opens a row's hit: its file, at the hit's line and column, the
    /// results tab kept.
    pub(in crate::tui) fn open_result(&mut self, workspace: &str, project: &str, row: usize) -> Vec<Effect> {
        let Some((path, line, column)) = self
            .searches()
            .get(workspace, project)
            .and_then(|results| results.at(row))
            .map(|(matches, found)| (matches.path.clone(), found.line, found.column))
        else {
            return Vec::new();
        };
        let item = Item::File { workspace: workspace.to_string(), path: path.clone() };
        let home = self
            .place(&item)
            .and_then(|place| place.project)
            .map_or_else(|| project.to_string(), |project| project.as_str().to_string());
        let resource = Resource::File { workspace: workspace.to_string(), path: path.clone() };
        self.open_document(resource, Some(ProjectRef { workspace: workspace.to_string(), project: home }));
        self.go_to_hit(&(workspace.to_string(), path), line, column);
        Vec::new()
    }

    /// The item a results tab's selected row is: its file.
    pub(in crate::tui) fn result_item(&self, workspace: &str, project: &str, row: usize) -> Item {
        self.searches().get(workspace, project).and_then(|results| results.at(row)).map_or(
            Item::None,
            |(matches, _)| Item::File { workspace: workspace.to_string(), path: matches.path.clone() },
        )
    }

    /// The results a target came from, and its selected row: a command
    /// from a results tab.
    pub(in crate::tui) fn results_target(&self, target: &Target) -> Option<(String, String, usize)> {
        let tab = self.panels().tab(target.tab?)?;
        let (workspace, project) = results_of(&tab.view)?;
        let selected = self.searches().get(workspace, project)?.selected;
        Some((workspace.to_string(), project.to_string(), selected))
    }

    /// Draws a project's results: the status line, then its rows, the
    /// selected one marked, with a bar when they do not fit.
    pub(in crate::tui) fn draw_results(
        &mut self,
        (group, tab): (&str, u64),
        (workspace, project): (&str, &str),
        inner: Rect,
        focused: bool,
        buf: &mut Buffer,
    ) {
        let styles = self.styles().clone();
        let set = self.glyphs().set();
        let (dim, title) = (styles.of(Role::TextMuted), styles.of(Role::Title));
        let Some(results) = self.searches().get(workspace, project).cloned() else {
            let note =
                "No search yet. Find in files (Ctrl+K s p) searches this project's folders; its results show here.";
            ratatui::widgets::Widget::render(
                ratatui::widgets::Paragraph::new(Line::styled(note, dim)).wrap(ratatui::widgets::Wrap { trim: false }),
                inner,
                buf,
            );
            return;
        };
        if inner.height == 0 {
            return;
        }
        let said = chrome::fit_end_text(&results.said(), usize::from(inner.width.saturating_sub(1)), set);
        let status = if results.running() { styles.of(Role::TextAccent) } else { dim };
        buf.set_string(inner.x + 1, inner.y, said, status);
        let list = Rect { y: inner.y + 1, height: inner.height - 1, ..inner };
        let rows = results.rows();
        let height = usize::from(list.height);
        let area = if rows.len() > height { scrollbar::beside(list).0 } else { list };
        let room = usize::from(area.width.saturating_sub(1));
        let pattern = results.query.pattern().ok();
        let mut top = results.top;
        if results.selected < top {
            top = results.selected;
        } else if height > 0 && results.selected >= top + height {
            top = results.selected + 1 - height;
        }
        top = top.min(rows.len().saturating_sub(height));
        let hover = self.hover_point().filter(|&(x, y)| list.contains((x, y).into())).map(|(_, y)| y);
        let mut hits = Vec::new();
        for (shown, (index, row)) in rows.iter().enumerate().skip(top).take(height).enumerate() {
            let y = area.y + u16::try_from(shown).unwrap_or(u16::MAX);
            let line = match *row {
                Row::File(file) => {
                    let matches = &results.files[file];
                    let count = matches.hits.len().to_string();
                    let room = room.saturating_sub(width(&count) + 2);
                    let mut line = file_head(&matches.shown, &matches.root, room, (title, dim), set);
                    let pad = room.saturating_sub(line.width() + width(&count) + 1).max(1);
                    line.spans.push(Span::raw(" ".repeat(pad)));
                    line.spans.push(Span::styled(count, dim));
                    line
                }
                Row::Hit(file, hit) => hit_line(&results.files[file].hits[hit], pattern.as_ref(), room, (&styles, set)),
            };
            let chosen = index == results.selected;
            buf.set_string(area.x, y, if chosen { "›" } else { " " }, styles.of(Role::TextAccent));
            buf.set_line(area.x + 1, y, &line, area.width.saturating_sub(1));
            let rect = Rect { x: area.x + 1, y, width: area.width.saturating_sub(1), height: 1 };
            if chosen {
                buf.set_style(rect, styles.of(Role::SurfaceSelected));
            } else if hover == Some(y) {
                menus::mark_row(buf, rect, false, true, &styles);
            }
            let whole = Rect { x: inner.x, y, width: area.width, height: 1 };
            hits.push((whole, Hit::Result { group: group.to_string(), tab, row: index }));
        }
        self.record(hits);
        if let Some(results) = self.searches_mut().get_mut(workspace, project) {
            results.top = top;
            results.height = height;
        }
        if let Some(bar) = Bar::vertical(list, Extent::new(rows.len(), height, top)) {
            self.draw_bar(buf, bar, Scrolls::Results(tab), (focused, Role::Surface));
        }
    }

    pub(in crate::tui) fn draw_find_in_files(&mut self, dialog: &Dialog, area: Rect, buf: &mut Buffer) {
        let styles = self.styles();
        let (dim, input, accent) = (styles.of(Role::TextMuted), styles.of(Role::Input), styles.of(Role::TextAccent));
        let project = self.project_label(&dialog.workspace, &dialog.project);
        let label_width = Field::ALL.iter().map(|field| width(field.label())).max().unwrap_or(0);
        let mut lines = vec![Line::from(if dialog.query.workspace {
            format!("Every folder of workspace {}, from project {project}", dialog.workspace)
        } else {
            format!("Project {project}'s folders, in workspace {}", dialog.workspace)
        })];
        for field in Field::ALL {
            let focused = dialog.field == field;
            let lead = format!("{} {:<label_width$}  ", if focused { '›' } else { ' ' }, field.label());
            let text = dialog.query.text_of(field);
            let caret = if focused { "▏" } else { "" };
            let mut spans = vec![
                Span::styled(lead, if focused { accent } else { dim }),
                Span::styled(format!("{text}{caret}"), input),
            ];
            if text.is_empty() && field != Field::Query {
                spans.push(Span::styled(" globs, separated by commas, such as *.md, docs/**", dim));
            }
            lines.push(Line::from(spans));
        }
        let mark = |on: bool| if on { "[x]" } else { "[ ]" };
        let pad = " ".repeat(label_width + 4);
        lines.push(Line::from(vec![
            Span::raw(format!("{pad}{} ", mark(dialog.query.case))),
            Span::styled("Aa", accent),
            Span::raw(" Match case"),
            Span::styled("  Alt+C", dim),
        ]));
        lines.push(Line::from(vec![
            Span::raw(format!("{pad}{} ", mark(dialog.query.regex))),
            Span::styled(".*", accent),
            Span::raw(" Regular expression"),
            Span::styled("  Alt+R", dim),
        ]));
        let scope = format!("  {:<label_width$}  ", "Scope");
        lines.push(Line::from(vec![
            Span::styled(scope, dim),
            Span::raw(format!(
                "{} Project {project}  {} Workspace {}",
                mark(!dialog.query.workspace),
                mark(dialog.query.workspace),
                dialog.workspace
            )),
            Span::styled("  Alt+W", dim),
        ]));
        lines.push(Line::styled("Tab or ↑↓ change fields · Enter searches; results fill the Find in files tab", dim));
        if let Some(reason) = &dialog.reason {
            lines.push(Line::from(format!("Not searched: {reason}")));
        }
        let fits = lines.iter().all(|line| line.width() + 4 <= usize::from(area.width.saturating_sub(4).min(100)));
        let choices = [('\n', "Search".to_string()), ('\u{1b}', "Cancel".to_string())];
        let pointer = self.overlay_pointer();
        let (rect, buttons) =
            choice_dialog(area, buf, "Find in files", lines, &choices, (self.styles(), self.glyphs().set()), pointer);
        self.record([(rect, Hit::Overlay)]);
        if fits {
            let (x, y) = (rect.x + 1, rect.y + 2);
            for row in 0..ROWS {
                let at = y.saturating_add(u16::try_from(row).unwrap_or(u16::MAX));
                let hit = Rect { x, y: at, width: rect.width.saturating_sub(2), height: 1 };
                self.record([(hit, Hit::Picker(row))]);
            }
        }
        self.record_buttons(buttons);
    }
}

/// A hit's row in `room` cells: its line number, then its text with the
/// match on `search.match`, leading blanks dropped, and cut at the left
/// when the match would be past the middle.
fn hit_line(found: &Found, pattern: Option<&Regex>, room: usize, (styles, set): (&Styles, GlyphSet)) -> Line<'static> {
    let text = &found.text;
    let at = floor(text, found.column.saturating_sub(1));
    let range = pattern
        .and_then(|pattern| pattern.find_at(text, at).or_else(|| pattern.find(text)))
        .map_or(at..at, |found| found.range());
    // Leading blanks are dropped, unless the match is among them.
    let from = (text.len() - text.trim_start().len()).min(range.start);
    let shown = |part: &str| part.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let number = format!("{:>5}: ", found.line);
    let mut before = shown(&text[from..range.start]);
    let half = room.saturating_sub(width(&number)) / 2;
    if width(&before) > half {
        let kept: Vec<char> = before.chars().rev().take(half.saturating_sub(1)).collect();
        before = format!("…{}", kept.into_iter().rev().collect::<String>());
    }
    let line = Line::from(vec![
        Span::styled(number, styles.of(Role::TextMuted)),
        Span::raw(before),
        Span::styled(shown(&text[range.clone()]), styles.of(Role::SearchMatch)),
        Span::raw(shown(&text[range.end..])),
    ]);
    chrome::fit_end(&line, room, set)
}

/// A file's header row in `room` cells: its path below its root in
/// `title`, then the root in `dim`. The root is cut first; then the path is
/// cut at its start, keeping its end.
fn file_head(shown: &str, root: &str, room: usize, (title, dim): (Style, Style), set: GlyphSet) -> Line<'static> {
    if width(shown) > room {
        return Line::from(Span::styled(chrome::fit_path(shown, room, set), title));
    }
    let head = Line::from(vec![Span::styled(shown.to_string(), title), Span::styled(format!("  {root}"), dim)]);
    chrome::fit_end(&head, room, set)
}

/// `at`, or the start of the character it falls in.
fn floor(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests;
