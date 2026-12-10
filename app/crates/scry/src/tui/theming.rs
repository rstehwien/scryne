//! Theme…: the picker of every theme, which previews the selected theme
//! while it is open, restores the theme in use when it closes without a
//! choice, and keeps the theme chosen with Enter (spec 017, Themes 6).

use super::app::{App, Effect, Overlay, Pick};
use super::commands::Target;
use super::palette::{Choice, Picker};
use super::style::{Catalogue, Theme};

/// The picker's title, by which it is told from other pickers.
pub const THEME: &str = "Theme";

/// The themes there are, and the theme in use while Theme… previews others.
#[derive(Clone, Debug, Default)]
pub struct Theming {
    catalogue: Catalogue,
    /// The theme in use when Theme… opened; none while it is closed.
    before: Option<Theme>,
}

impl Theming {
    pub fn new(catalogue: Catalogue) -> Self {
        Self { catalogue, before: None }
    }

    pub fn catalogue(&self) -> &Catalogue {
        &self.catalogue
    }
}

impl App {
    /// Opens Theme… with every theme, the one in use selected. A theme
    /// whose file has a problem is listed with it, and cannot be chosen.
    pub(super) fn theme_picker(&mut self, target: Target) {
        let current = self.styles().theme().name().to_string();
        let choices = self
            .theming()
            .catalogue()
            .list()
            .into_iter()
            .map(|listed| {
                let mut choice = Choice::new(listed.name, Pick::Theme(listed.name.to_string()));
                let source = listed.file.unwrap_or("built-in");
                choice.detail =
                    if listed.name == current { format!("{source} · current") } else { source.to_string() };
                choice.disabled = listed.problem.map(str::to_string);
                choice
            })
            .collect();
        let mut picker = Picker::new(THEME, "Built-in and your themes", choices);
        if let Some(at) = picker.labels().iter().position(|label| *label == current) {
            picker.select(at);
        }
        picker.note = "the selection previews; Esc restores".into();
        let before = self.styles().theme().clone();
        self.theming_mut().before.get_or_insert(before);
        self.open_overlay(Overlay::Picker(Box::new(picker), target));
    }

    /// After each key, click and paste: while Theme… is open, draws with
    /// its selected theme, or with the theme in use when the selection is
    /// none or cannot be used; once it has closed without a choice, draws
    /// with the theme in use again.
    pub(super) fn preview_theme(&mut self) {
        let open = match self.overlay() {
            Some(Overlay::Picker(picker, _)) if picker.title == THEME => {
                Some(picker.current().and_then(|choice| match (&choice.value, &choice.disabled) {
                    (Pick::Theme(name), None) => Some(name.clone()),
                    _ => None,
                }))
            }
            _ => None,
        };
        let theme = match open {
            Some(selected) => {
                let previewed = selected.and_then(|name| self.theming().catalogue.theme(&name)).and_then(Result::ok);
                previewed.or_else(|| self.theming().before.clone())
            }
            None => self.theming_mut().before.take(),
        };
        if let Some(theme) = theme
            && theme.name() != self.styles().theme().name()
        {
            self.set_theme(theme);
        }
    }

    /// Theme…'s choice: drawn with from now on and written to `tui.toml`.
    pub(super) fn keep_theme(&mut self, name: &str) -> Vec<Effect> {
        match self.theming().catalogue.theme(name) {
            Some(Ok(theme)) => {
                self.theming_mut().before = None;
                self.set_theme(theme);
                vec![Effect::SaveTheme(name.to_string())]
            }
            Some(Err(why)) => {
                self.notify(format!("theme {name:?} not applied: {why}"));
                Vec::new()
            }
            None => {
                self.notify(format!("there is no theme {name:?}"));
                Vec::new()
            }
        }
    }
}
