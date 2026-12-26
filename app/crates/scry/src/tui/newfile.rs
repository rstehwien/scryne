//! New file here: a name typed for a folder, checked, then an empty draft
//! in a Kept tab, a Markdown file's in Edit and any other's in Source.
//! Nothing is written until Save, whose first save
//! creates the file only if nothing has its name ([`super::editing`]).
//!
//! A name may hold folders: the name is checked here (not empty, nothing
//! above the folder), and the folders by a worker's [`FileCommand::Probe`]
//! before the draft opens. Folders in the name that are not there yet are
//! made by the first save, before it creates the file; a folder chosen
//! that has gone is refused with the reason. A name already taken still
//! opens the draft, saying so; its save writes nothing and offers Replace
//! or another name ([`super::saveas`]).

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use scryne_protocol::types::{Id, Location, Name};

use super::app::{App, Effect, Hit, Overlay};
use super::buffer::Buffer as TextBuffer;
use super::commands::Target;
use super::document::{self, Document, Format, Presentation, State};
use super::editing::choice_dialog;
use super::fetch::{FileCommand, Probed};
use super::layout::Role;
use super::link::Command;
use super::model::field;
use super::panels::{ProjectRef, Resource};
use super::style;

/// The name prompt: where the file goes and what has been typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub workspace: String,
    pub project: Option<Id>,
    /// The folder, as a location under its root.
    pub folder: Location,
    /// The folder's path on its host, for display and the file's path.
    pub folder_path: String,
    pub separator: char,
    pub name: String,
    /// Why the name was refused.
    pub reason: Option<String>,
}

/// A new file whose folder is being checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub prompt: Prompt,
    /// The name's parts below the folder.
    pub parts: Vec<String>,
    pub file: Location,
    /// The file's path on its host.
    pub path: String,
    /// The folder the file goes in, under its root.
    pub folder: Location,
}

/// What only New file here uses: the new files whose folder is being
/// checked, by request number.
#[derive(Default)]
pub struct Probes {
    waiting: BTreeMap<u64, Draft>,
}

impl Probes {
    /// No folder check is under way.
    pub(super) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }
}

/// The parts of a typed name below its folder, or why it is refused: it
/// must name something, stay inside the folder (no `.` or `..` part, no
/// leading separator or drive) and have no empty part. `/` separates
/// folders, and on a Windows host `\` too.
pub fn parts(name: &str, separator: char) -> Result<Vec<String>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("type a name for the file".into());
    }
    let windows = separator == '\\';
    let drive = windows && name.chars().nth(1) == Some(':');
    if name.starts_with('/') || (windows && name.starts_with('\\')) || drive {
        return Err("the name is inside the folder, so it cannot start with a separator or a drive".into());
    }
    let mut parts = Vec::new();
    for part in name.split(|c| c == '/' || (windows && c == '\\')) {
        match part {
            "" => return Err("the name has an empty part: a doubled or trailing separator".into()),
            "." | ".." => return Err("the name stays inside the folder: no `.` or `..` parts".into()),
            part if part.chars().any(char::is_control) => {
                return Err("the name has a control character".into());
            }
            part => parts.push(part.to_string()),
        }
    }
    Ok(parts)
}

impl App {
    /// New file here: asks for a name in the target's folder, a file's
    /// folder, or the active project's first root.
    pub(super) fn new_file_prompt(&mut self, target: &Target) {
        if let Some(reason) = self.recovery().read_only() {
            self.notify(format!("New file here: {reason}, so this one opens documents read only"));
            return;
        }
        let Some(place) = self.place_of(target) else { return };
        let Some(space) = self.workspace(&place.workspace) else { return };
        let folder = place.cwd(&space.workspace_id);
        self.open_overlay(Overlay::Prompt(Box::new(Prompt {
            workspace: place.workspace.clone(),
            project: place.project.clone(),
            folder,
            folder_path: place.folder_path(),
            separator: place.separator,
            name: String::new(),
            reason: None,
        })));
    }

    pub(super) fn prompt_key(&mut self, mut prompt: Prompt, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Esc => return Vec::new(),
            KeyCode::Enter => return self.submit(prompt),
            KeyCode::Backspace => {
                prompt.name.pop();
                prompt.reason = None;
            }
            KeyCode::Char(c) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                prompt.name.push(c);
                prompt.reason = None;
            }
            _ => {}
        }
        self.open_overlay(Overlay::Prompt(Box::new(prompt)));
        Vec::new()
    }

    /// The prompt again, saying why the name was refused.
    fn refuse(&mut self, mut prompt: Prompt, reason: String) {
        prompt.reason = Some(reason);
        self.open_overlay(Overlay::Prompt(Box::new(prompt)));
    }

    /// A name was entered: checked here, then its folder by the worker.
    fn submit(&mut self, prompt: Prompt) -> Vec<Effect> {
        let parts = match parts(&prompt.name, prompt.separator) {
            Ok(parts) => parts,
            Err(reason) => {
                self.refuse(prompt, reason);
                return Vec::new();
            }
        };
        let path = format!(
            "{}{}{}",
            prompt.folder_path.trim_end_matches(prompt.separator),
            prompt.separator,
            parts.join(&prompt.separator.to_string())
        );
        let resource = Resource::File { workspace: prompt.workspace.clone(), path: path.clone() };
        if self.panels().find(&resource).is_some() && !self.unreadable(&prompt.workspace, &path) {
            self.open_resource(resource, Role::Document, None, None);
            self.notify(format!("{} is already open here", parts.join("/")));
            return Vec::new();
        }
        let Some(index) = self.workspaces().iter().position(|space| space.name == prompt.workspace) else {
            return Vec::new();
        };
        if !self.workspaces()[index].live() {
            let reason = format!("{} is not connected; try again once it is", prompt.workspace);
            self.refuse(prompt, reason);
            return Vec::new();
        }
        let mut file = prompt.folder.clone();
        file.segments.extend(parts.iter().map(Name::utf8));
        let mut folder = file.clone();
        folder.segments.pop();
        let request = self.new_request();
        self.notify(format!("New file {}: checking its folder…", parts.join("/")));
        self.probes_mut()
            .waiting
            .insert(request, Draft { prompt, parts, file: file.clone(), path, folder: folder.clone() });
        vec![Effect::Link(index, Command::Files(FileCommand::Probe { request, folder, file }))]
    }

    /// The folder check came back: folders in the name that are not there
    /// are made by the first save; a folder chosen that has gone is refused
    /// with the reason. Otherwise the draft opens.
    pub(super) fn probed(&mut self, request: u64, outcome: Probed) {
        let Some(draft) = self.probes_mut().waiting.remove(&request) else {
            // Or a name in use that Save as or a first save is looking at.
            self.conflict_checked(request, outcome);
            return;
        };
        let (taken, missing) = match outcome {
            Probed::Missing(_) if draft.parts.len() > 1 => (false, true),
            Probed::Missing(reason) => {
                let text = format!("{} could not be listed ({reason})", draft.prompt.folder_path);
                if self.overlay().is_none() {
                    self.refuse(draft.prompt, text);
                } else {
                    self.notify(format!("New file: {text}"));
                }
                return;
            }
            Probed::Taken(_) => (true, false),
            Probed::Free => (false, false),
        };
        self.open_draft(draft, taken, missing);
    }

    /// An empty draft of the new file, in a Kept tab, focused, with its
    /// cursor placed.
    fn open_draft(&mut self, draft: Draft, taken: bool, missing: bool) {
        let Draft { prompt, parts, file, path, folder } = draft;
        let workspace = prompt.workspace.clone();
        let key = (workspace.clone(), path.clone());
        let resource = Resource::File { workspace: workspace.clone(), path };
        let name = parts.join("/");
        if self.panels().find(&resource).is_some() && !self.unreadable(&workspace, &key.1) {
            self.open_resource(resource, Role::Document, None, None);
            self.notify(format!("{name} is already open here"));
            return;
        }
        // A document whose last tab just closed goes once the views are
        // reconciled; its watch, if any, passes to the draft until then.
        let watched = self.documents().get(&key).is_some_and(|doc| doc.watched);
        let repository = self
            .workspace(&workspace)
            .and_then(|space| space.row("root", &file.root_id))
            .and_then(|root| field(root, "repositoryId"))
            .and_then(|id| Id::new(id).ok());
        let mut doc = Document::new(prompt.separator);
        doc.location = Some(file);
        doc.repository = repository;
        doc.state = State::Editing;
        doc.new_file = true;
        doc.folder = missing.then_some(folder);
        doc.recheck = false;
        doc.watched = watched;
        doc.buffer = Some(TextBuffer::new(""));
        doc.placed = true;
        // Not what a document that was at this path last showed.
        let presentation = match document::format_of(&key.1) {
            Format::Markdown => Presentation::Preview,
            _ => Presentation::Source,
        };
        self.documents_mut().insert(key, doc);
        self.panels_mut().presentation.insert(resource.key(), presentation);
        let home = prompt.project.map(|project| ProjectRef { workspace, project: project.as_str().to_string() });
        self.open_resource(resource, Role::Document, home, None);
        self.notify(if taken {
            format!(
                "{name} already exists: Save writes nothing and offers Replace or another name; Files or Find file opens it"
            )
        } else if missing {
            let above = parts[..parts.len() - 1].join("/");
            format!("New file {name}: nothing is written until Save (Ctrl+S) makes {above} and creates it")
        } else {
            format!("New file {name}: nothing is written until Save (Ctrl+S) creates it")
        });
    }

    /// An open document that could not be read, such as a restored tab
    /// whose file was deleted: a new file's draft takes its place.
    fn unreadable(&self, workspace: &str, path: &str) -> bool {
        self.documents().get(&(workspace.to_string(), path.to_string())).is_some_and(|doc| {
            doc.content.is_none() && doc.buffer.is_none() && doc.reading.is_none() && doc.problem.is_some()
        })
    }

    pub(super) fn draw_prompt(&mut self, prompt: &Prompt, area: Rect, buf: &mut Buffer) {
        let project = prompt
            .project
            .as_ref()
            .and_then(|project| Some(self.workspace(&prompt.workspace)?.project_name(project)))
            .map(|name| format!(" › {name}"))
            .unwrap_or_default();
        let dim = self.styles().of(style::Role::TextMuted);
        let mut lines = vec![
            Line::from(format!("In {} · {}{project}", prompt.folder_path, prompt.workspace)),
            Line::styled(format!("Name: {}▏", prompt.name), self.styles().of(style::Role::Input)),
        ];
        if let Some(reason) = &prompt.reason {
            lines.push(Line::from(format!("Not created: {reason}")));
        }
        lines.push(Line::styled(
            "Use / for folders; Save makes any that are missing. Nothing is written until Save creates the file, only if absent.",
            dim,
        ));
        let choices = [('\n', "Create draft".to_string()), ('\u{1b}', "Cancel".to_string())];
        let (rect, buttons) = choice_dialog(
            area,
            buf,
            "New file here",
            lines,
            &choices,
            (self.styles(), self.glyphs().set()),
            self.overlay_pointer(),
        );
        self.record([(rect, Hit::Overlay)]);
        self.record_buttons(buttons);
    }
}

#[cfg(test)]
mod tests {
    use super::parts;

    #[test]
    fn names_stay_inside_their_folder() {
        assert_eq!(parts("spec.md", '/'), Ok(vec!["spec.md".to_string()]));
        assert_eq!(parts(" docs/spec.md ", '/'), Ok(vec!["docs".to_string(), "spec.md".to_string()]));
        assert_eq!(parts(r"a\b.md", '/'), Ok(vec![r"a\b.md".to_string()]), "a backslash is a name on Unix");
        assert_eq!(parts(r"docs\spec.md", '\\'), Ok(vec!["docs".to_string(), "spec.md".to_string()]));
        for (name, why) in [
            ("", "type a name"),
            ("   ", "type a name"),
            ("../spec.md", "no `.` or `..`"),
            ("docs/../../x", "no `.` or `..`"),
            ("./x", "no `.` or `..`"),
            ("/etc/passwd", "cannot start"),
            ("docs//x", "empty part"),
            ("docs/", "empty part"),
            ("a\u{7}b", "control character"),
        ] {
            let refused = parts(name, '/').unwrap_err();
            assert!(refused.contains(why), "{name:?}: {refused}");
        }
        assert!(parts(r"C:\x", '\\').unwrap_err().contains("drive"));
        assert!(parts(r"\x", '\\').unwrap_err().contains("cannot start"));
    }
}
