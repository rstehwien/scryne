//! The New project dialog (spec R3): a name, folders or files chosen with
//! the native picker, and a profile to start, None at first. Create makes
//! the project and starts the profile's session; Escape or Cancel makes
//! nothing.

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::{Workspace, folders::display_path, projects::ProjectId};

pub struct NewProjectDialog {
    workspace: WeakEntity<Workspace>,
    name: Entity<InputState>,
    items: Vec<PathBuf>,
    /// Each profile's name and label, in the file's order.
    profiles: Vec<(String, SharedString)>,
    profile: Option<String>,
    _subscription: Subscription,
}

impl NewProjectDialog {
    /// Open the dialog over `window`.
    pub fn open(workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let profiles = crate::config::settings(cx)
            .profiles
            .iter()
            .map(|(name, profile)| {
                let label = profile.label.clone().filter(|label| !label.is_empty()).unwrap_or_else(|| name.clone());
                (name.clone(), label.into())
            })
            .collect();
        let dialog = cx.new(|cx| {
            let name = cx.new(|cx| InputState::new(window, cx).placeholder("Project name"));
            // Create's enable rule follows the name as it is typed.
            let subscription = cx.subscribe(&name, |_, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            });
            Self { workspace, name, items: Vec::new(), profiles, profile: None, _subscription: subscription }
        });
        let focus = dialog.read(cx).name.read(cx).focus_handle(cx);
        let content = dialog.clone();
        window.open_dialog(cx, move |modal, _, _| {
            let content = content.clone();
            modal.title("New project").w(px(440.)).content(move |this, _, _| this.child(content.clone()))
        });
        window.defer(cx, move |window, cx| focus.focus(window, cx));
        dialog
    }

    pub fn name_input(&self) -> &Entity<InputState> {
        &self.name
    }

    pub fn items(&self) -> &[PathBuf] {
        &self.items
    }

    /// Add chosen folders or files, each once.
    pub fn add_items(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            let path = path.canonicalize().unwrap_or(path);
            if !self.items.contains(&path) {
                self.items.push(path);
            }
        }
        cx.notify();
    }

    /// The profile to start, by name (`None`: no session).
    pub fn set_profile(&mut self, profile: Option<String>, cx: &mut Context<Self>) {
        self.profile = profile.filter(|name| self.profiles.iter().any(|(n, _)| n == name));
        cx.notify();
    }

    /// A name, and at least one item or a profile.
    pub fn can_create(&self, cx: &App) -> bool {
        !self.name.read(cx).value().trim().is_empty() && (!self.items.is_empty() || self.profile.is_some())
    }

    /// Make the project, select it and start the profile's session; then
    /// close. Nothing while [`Self::can_create`] is false.
    pub fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<ProjectId> {
        if !self.can_create(cx) {
            return None;
        }
        let name = self.name.read(cx).value().trim().to_string();
        let (items, profile) = (self.items.clone(), self.profile.clone());
        let id = self
            .workspace
            .update(cx, |workspace, cx| workspace.create_project(&name, items, profile.as_deref(), window, cx))
            .ok()?;
        window.close_dialog(cx);
        Some(id)
    }

    /// Add folders or files…: the native picker.
    fn choose_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let paths = match chosen.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(err)) => {
                    eprintln!("scryne: the picker failed: {err:#}");
                    return;
                }
            };
            _ = this.update(cx, |this, cx| this.add_items(paths, cx));
        })
        .detach();
    }

    fn profile_row(
        &self,
        ix: usize,
        name: Option<String>,
        label: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let chosen = self.profile == name;
        h_flex()
            .id(("new-project-profile", ix))
            .gap_2()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .cursor_pointer()
            .when(chosen, |this| this.bg(theme.list_active))
            .when(!chosen, |this| this.hover(|s| s.bg(theme.list_hover)))
            .child(div().w(px(14.)).when(chosen, |this| this.child(Icon::new(IconName::Check).xsmall())))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.set_profile(name.clone(), cx)))
    }
}

impl Render for NewProjectDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let folders: Vec<PathBuf> = self.items.clone();
        let items = v_flex().gap_0p5().text_sm().map(|this| {
            if folders.is_empty() {
                this.child(div().text_color(muted).child("None yet"))
            } else {
                this.children(self.items.iter().map(|item| div().truncate().child(display_path(item, &[]))))
            }
        });
        let none = self.profile_row(0, None, "None".into(), cx).into_any_element();
        let rows: Vec<AnyElement> = self
            .profiles
            .clone()
            .into_iter()
            .enumerate()
            .map(|(ix, (name, label))| self.profile_row(ix + 1, Some(name), label, cx).into_any_element())
            .collect();
        let heading = |text: &'static str| div().text_xs().font_semibold().text_color(muted).child(text);
        v_flex()
            .gap_3()
            .child(v_flex().gap_1().child(heading("NAME")).child(Input::new(&self.name)))
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex().justify_between().child(heading("FOLDERS AND FILES")).child(
                            Button::new("new-project-add")
                                .xsmall()
                                .label("Add folders or files…")
                                .on_click(cx.listener(|this, _, window, cx| this.choose_items(window, cx))),
                        ),
                    )
                    .child(items),
            )
            .child(v_flex().gap_1().child(heading("START A SESSION")).child(none).children(rows))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("new-project-cancel")
                            .ghost()
                            .small()
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("new-project-create")
                            .primary()
                            .small()
                            .label("Create")
                            .disabled(!self.can_create(cx))
                            .on_click(cx.listener(|this, _, window, cx| _ = this.create(window, cx))),
                    ),
            )
    }
}
