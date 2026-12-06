//! Scripted scenarios: the dialogs for behavior the implemented protocol
//! and this prototype do not provide (scratch Save as, destination
//! collisions, Trash, configuration reset with an affected draft, backup
//! failure, cancellation), walked through as the design describes them.
//!
//! Every screen says it is scripted, and every ending says nothing was
//! written: choosing here never produces an effect, so no destination,
//! configuration or other file is touched.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

use super::app::{App, Effect, Hit};

/// A scripted scenario.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scenario {
    SaveAs,
    Collision,
    Trash,
    ConfigReset,
    BackupFailure,
}

/// Where a choice leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Step(usize),
    /// The scenario ends with this outcome.
    End(&'static str),
}

/// One screen of a scenario.
pub struct Step {
    pub title: &'static str,
    pub lines: &'static [&'static str],
    pub choices: &'static [(char, &'static str, Next)],
}

const NOTHING: &str = "Scripted: nothing was written.";
const CANCELLED: Next = Next::End("Cancelled: everything stays as it was.");

impl Scenario {
    pub const ALL: [Self; 5] = [Self::SaveAs, Self::Collision, Self::Trash, Self::ConfigReset, Self::BackupFailure];

    pub fn label(self) -> &'static str {
        match self {
            Self::SaveAs => "Save as: a scratch to a new file",
            Self::Collision => "Save as: the destination exists",
            Self::Trash => "Delete a scratch to Trash, restore or empty it",
            Self::ConfigReset => "Restore defaults with an affected draft",
            Self::BackupFailure => "Restore defaults when the backup fails",
        }
    }

    pub fn steps(self) -> &'static [Step] {
        match self {
            Self::SaveAs => SAVE_AS,
            Self::Collision => COLLISION,
            Self::Trash => TRASH,
            Self::ConfigReset => CONFIG_RESET,
            Self::BackupFailure => BACKUP_FAILURE,
        }
    }
}

const SAVE_AS: &[Step] = &[
    Step {
        title: "Save as · scratch “Meeting notes”",
        lines: &[
            "Workspace: alpha · Path: atlas/docs/meeting-notes.md",
            "Nothing is at that path, so Save as creates the file only if it is still absent; no replacement prompt.",
        ],
        choices: &[
            ('s', "Save", Next::Step(1)),
            ('t', "Keep typing while it saves", Next::Step(2)),
            ('c', "Cancel", CANCELLED),
        ],
    },
    Step {
        title: "Save as · saving",
        lines: &[
            "The save is sent with its operation ID; the scratch and that record are kept until the daemon answers.",
        ],
        choices: &[
            (
                'o',
                "It succeeds",
                Next::End("The scratch is now the file, in Following file, with its view and undo kept."),
            ),
            ('f', "It fails", Next::End("The scratch is kept as it was; Save as can be tried again.")),
            (
                'u',
                "The outcome is unknown",
                Next::End(
                    "The scratch and its pending save are kept, and the save is looked up before any retry; it is never sent again with a new ID.",
                ),
            ),
        ],
    },
    Step {
        title: "Save as · typed during the save",
        lines: &["You typed more after the save was sent."],
        choices: &[(
            'o',
            "It succeeds",
            Next::End("The submitted text becomes the file's saved base; your newer typing stays in Editing draft."),
        )],
    },
];

const COLLISION: &[Step] = &[
    Step {
        title: "Save as · atlas/notes.md exists",
        lines: &["The path you chose already holds a file."],
        choices: &[
            ('n', "It is not open in this client", Next::Step(1)),
            ('o', "It is open in this client", Next::Step(2)),
            (
                'a',
                "It appeared after you chose the path",
                Next::End("Reported as a collision; the file that appeared is never replaced by itself."),
            ),
            ('c', "Cancel", CANCELLED),
        ],
    },
    Step {
        title: "Replace atlas/notes.md?",
        lines: &[
            "Replacing it needs your explicit choice and a save checked against the revision you saw.",
            "If it changes meanwhile, the save conflicts instead of overwriting it.",
        ],
        choices: &[
            ('r', "Replace", Next::End("Replaced with a revision-checked save.")),
            ('p', "Choose another path", Next::Step(0)),
            ('c', "Cancel", CANCELLED),
        ],
    },
    Step {
        title: "atlas/notes.md is open here",
        lines: &[
            "One file has one document: resolve that document (Save, Discard or Cancel) and close it before replacing it.",
            "Two drafts or undo histories are never combined.",
        ],
        choices: &[
            ('p', "Choose another path", Next::Step(0)),
            ('s', "Show existing document", Next::End("The existing document is shown; nothing was replaced.")),
            ('c', "Cancel", CANCELLED),
        ],
    },
];

const TRASH: &[Step] = &[
    Step {
        title: "Delete scratch “Old ideas”",
        lines: &["It moves to Trash, which never expires by itself; Restore brings it back."],
        choices: &[('d', "Move to Trash", Next::Step(1)), ('c', "Cancel", CANCELLED)],
    },
    Step {
        title: "Trash · “Old ideas”",
        lines: &["Deleted scratches stay here until you restore them or empty Trash."],
        choices: &[
            ('r', "Restore", Next::End("Restored: the scratch is back with its text.")),
            ('e', "Empty trash…", Next::Step(2)),
            ('c', "Close", Next::End("It stays in Trash.")),
        ],
    },
    Step {
        title: "Empty trash?",
        lines: &["This deletes everything in Trash permanently."],
        choices: &[
            ('e', "Empty trash", Next::End("Trash emptied permanently.")),
            ('c', "Cancel", Next::End("Trash is unchanged.")),
        ],
    },
];

const CONFIG_RESET: &[Step] = &[
    Step {
        title: "Restore defaults · preferences",
        lines: &[
            "Backs up tui.toml, then writes default preferences. Connections, credentials, drafts, scratches, Trash, projects, agents and shells stay.",
            "tui.toml is open in Editing draft (even with no differences left): resolve it first.",
        ],
        choices: &[
            ('s', "Save the draft", Next::Step(1)),
            ('d', "Discard the draft", Next::Step(2)),
            ('c', "Cancel", Next::End("Reset cancelled; the draft is kept.")),
        ],
    },
    Step {
        title: "Saving tui.toml",
        lines: &["The reset waits for a confirmed save."],
        choices: &[
            ('o', "The save succeeds", Next::Step(2)),
            ('f', "The save fails", Next::End("The save failed, so the reset stopped; the draft is kept.")),
            (
                'u',
                "The outcome is unknown",
                Next::End("The save's outcome is unknown, so the reset stopped until it is resolved."),
            ),
        ],
    },
    Step {
        title: "Backing up tui.toml",
        lines: &["The current file is copied, and checked for external changes, before anything replaces it."],
        choices: &[
            (
                'o',
                "The backup succeeds",
                Next::End(
                    "Backed up and reset atomically; open views show the confirmed result and the valid settings apply.",
                ),
            ),
            (
                'f',
                "The backup fails",
                Next::End("The backup failed, so the reset aborted: nothing was replaced and recovery is kept."),
            ),
        ],
    },
];

const BACKUP_FAILURE: &[Step] = &[
    Step {
        title: "Restore defaults · layouts",
        lines: &["Layouts reset separately from other preferences. No layout is being edited."],
        choices: &[('r', "Restore defaults", Next::Step(1)), ('c', "Cancel", CANCELLED)],
    },
    Step {
        title: "Backing up layouts.toml",
        lines: &["The disk refuses the backup copy."],
        choices: &[(
            'o',
            "Continue",
            Next::End(
                "The backup failed, so the reset aborted: layouts.toml is unchanged and the running layout stays.",
            ),
        )],
    },
];

/// A scenario being walked through: its screen, or how it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub scenario: Scenario,
    pub step: usize,
    pub ended: Option<&'static str>,
}

impl Script {
    pub fn new(scenario: Scenario) -> Self {
        Self { scenario, step: 0, ended: None }
    }

    /// The choices shown now, by key and label.
    pub fn choices(&self) -> Vec<(char, String)> {
        if self.ended.is_some() {
            return vec![('\n', "Close".into())];
        }
        let step = &self.scenario.steps()[self.step];
        step.choices.iter().map(|(key, label, _)| (*key, (*label).to_string())).collect()
    }

    /// Takes a choice; false when the dialog closes.
    pub fn choose(&mut self, key: char) -> bool {
        if self.ended.is_some() {
            return !matches!(key, '\n' | '\u{1b}');
        }
        if key == '\u{1b}' {
            self.ended = Some("Cancelled: everything stays as it was.");
            return true;
        }
        let step = &self.scenario.steps()[self.step];
        if let Some((_, _, next)) = step.choices.iter().find(|(choice, ..)| *choice == key) {
            match next {
                Next::Step(index) => self.step = *index,
                Next::End(outcome) => self.ended = Some(outcome),
            }
        }
        true
    }

    fn lines(&self) -> (String, Vec<Line<'static>>) {
        let label = format!("Scripted scenario · {}", self.scenario.label());
        let banner = Line::styled(
            "Scripted: this protocol and prototype do not do this yet. Nothing here writes a file.",
            Style::new().add_modifier(Modifier::ITALIC | Modifier::DIM),
        );
        let mut lines = vec![banner, Line::from("")];
        if let Some(outcome) = self.ended {
            lines.push(Line::styled(outcome, Style::new().bold()));
            lines.push(Line::from(NOTHING));
        } else {
            let step = &self.scenario.steps()[self.step];
            lines.push(Line::styled(step.title, Style::new().bold()));
            lines.extend(step.lines.iter().map(|line| Line::from(*line)));
        }
        (label, lines)
    }
}

impl App {
    /// A key for a scripted dialog: a choice's letter, Escape to cancel,
    /// Enter to close once it ended. Never an effect.
    pub(super) fn scripted_key(&mut self, mut script: Script, code: crossterm::event::KeyCode) -> Vec<Effect> {
        use crossterm::event::KeyCode;
        let key = match code {
            KeyCode::Char(c) => c.to_ascii_lowercase(),
            KeyCode::Enter => '\n',
            KeyCode::Esc => '\u{1b}',
            _ => '\0',
        };
        if script.choose(key) {
            self.overlay = Some(super::app::Overlay::Scripted(Box::new(script)));
        }
        Vec::new()
    }

    pub(super) fn draw_scripted(&mut self, script: &Script, area: Rect, buf: &mut Buffer) {
        let (title, lines) = script.lines();
        let (rect, buttons) = super::editing::choice_dialog(area, buf, &title, lines, &script.choices());
        self.hits.push((rect, Hit::Overlay));
        self.hits.extend(buttons.into_iter().map(|(rect, key)| (rect, Hit::Choice(key))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every path through every scenario, by its choices.
    fn paths(scenario: Scenario) -> Vec<Vec<char>> {
        let mut done = Vec::new();
        let mut open = vec![Vec::new()];
        while let Some(path) = open.pop() {
            let mut script = Script::new(scenario);
            for key in &path {
                script.choose(*key);
            }
            if script.ended.is_some() {
                done.push(path);
                continue;
            }
            // Choosing another path loops; a loop's paths are cut short.
            if path.len() > 6 {
                continue;
            }
            for (key, _) in script.choices() {
                let mut next = path.clone();
                next.push(key);
                open.push(next);
            }
        }
        done
    }

    #[test]
    fn every_scenario_ends_saying_nothing_was_written_and_escape_cancels() {
        for scenario in Scenario::ALL {
            let all = paths(scenario);
            assert!(all.len() >= 2, "{scenario:?} has choices");
            for path in all {
                let mut script = Script::new(scenario);
                for key in &path {
                    assert!(script.choose(*key));
                }
                assert!(script.ended.is_some(), "{scenario:?} {path:?} ends");
                let (title, lines) = script.lines();
                assert!(title.starts_with("Scripted scenario"));
                let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
                assert!(text.iter().any(|line| line == NOTHING), "{text:?}");
                assert!(!script.choose('\n'), "Enter closes the ended dialog");
            }
            let mut script = Script::new(scenario);
            script.choose('\u{1b}');
            assert_eq!(script.ended, Some("Cancelled: everything stays as it was."));
        }
    }
}
