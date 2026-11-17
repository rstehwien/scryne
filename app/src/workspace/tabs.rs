//! Closing tabs (spec 008 R2) and the tab menu (R3).
//!
//! Every way of closing a Scryne tab comes here: its X, the tab menu and the
//! Close panel key. Terminal, file and image panels tell the Kit dock they
//! are not closable (see `ScryneTab`), so nothing in the dock can close one
//! behind Scryne's back and skip the unsaved-file prompt.

use std::path::PathBuf;

use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{PopupMenu, PopupMenuItem},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Context, Entity, ParentElement, SharedString, Styled, WeakEntity, Window, div};

use super::{MoveTarget, PanelEntity, Workspace, folders::display_path};
use crate::{
    documents::{Documents, SaveConflict},
    sessions::{
        Sessions,
        status::Status,
        terminal::{TerminalSession, end_failed},
    },
};

/// Files listed by name in the prompt; the rest are counted.
const SHOWN: usize = 12;

/// Which tabs of a group a Close item closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseScope {
    This,
    Others,
    ToTheRight,
    Saved,
    All,
}

impl CloseScope {
    pub const ALL: [Self; 5] = [Self::This, Self::Others, Self::ToTheRight, Self::Saved, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::This => "Close",
            Self::Others => "Close others",
            Self::ToTheRight => "Close to the right",
            Self::Saved => "Close saved",
            Self::All => "Close all",
        }
    }
}

/// One tab of a group, as the Close items see it.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupTab {
    pub key: SharedString,
    /// A file with unsaved edits.
    pub dirty: bool,
    /// Drawn: Close items pass over a tab focus mode hides.
    pub shown: bool,
}

/// The tabs `scope` closes when chosen on `clicked`, in tab order.
pub fn to_close(scope: CloseScope, tabs: &[GroupTab], clicked: &str) -> Vec<SharedString> {
    let at = tabs.iter().position(|tab| tab.key == clicked);
    tabs.iter()
        .enumerate()
        .filter(|(_, tab)| tab.shown)
        .filter(|(ix, tab)| match scope {
            CloseScope::This => tab.key == clicked,
            CloseScope::Others => tab.key != clicked,
            CloseScope::ToTheRight => at.is_some_and(|at| *ix > at),
            CloseScope::Saved => !tab.dirty,
            CloseScope::All => true,
        })
        .map(|(_, tab)| tab.key.clone())
        .collect()
}

/// What closing some tabs asks first (R2.3, R2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Nothing,
    /// One tab, an unsaved file: Save, Discard or Cancel.
    One,
    /// Several tabs with unsaved files among them: Save all, Discard all or
    /// Cancel, once.
    Several,
}

/// What closing `closing` tabs, `dirty` of them unsaved files, asks.
pub fn ask(closing: usize, dirty: usize) -> Ask {
    match (closing, dirty) {
        (_, 0) => Ask::Nothing,
        (1, _) => Ask::One,
        _ => Ask::Several,
    }
}

/// Whether End session asks first: while an agent works or needs the owner.
pub fn end_asks(status: Status) -> bool {
    status == Status::Working || status.is_needs()
}

/// The open close prompt: what it closes and the unsaved files it names.
#[derive(Clone, Debug, PartialEq)]
pub struct ClosePrompt {
    pub keys: Vec<SharedString>,
    pub paths: Vec<PathBuf>,
    /// The files as the prompt names them.
    pub files: Vec<String>,
    pub ask: Ask,
}

/// The owner's answer to a [`ClosePrompt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseAnswer {
    Save,
    Discard,
    Cancel,
}

impl Workspace {
    /// The tabs of the group holding `key`, in tab order.
    pub fn group_tabs(&self, key: &str, cx: &App) -> Vec<GroupTab> {
        let panels = self.panels(cx);
        let Some(group) = panels.iter().find(|info| info.key == key).map(|info| info.group) else {
            return Vec::new();
        };
        panels
            .iter()
            .filter(|info| info.group == group)
            .map(|info| GroupTab {
                key: info.key.clone(),
                dirty: self.is_dirty(&info.entity, cx),
                shown: crate::panels::tab::TabFilter::shows(&info.key, cx),
            })
            .collect()
    }

    fn is_dirty(&self, entity: &PanelEntity, cx: &App) -> bool {
        match entity {
            PanelEntity::File(panel) => panel.read(cx).document().is_some_and(|doc| doc.read(cx).is_dirty()),
            _ => false,
        }
    }

    /// A Close item on `key`'s tab.
    pub fn close_scope(&mut self, key: &str, scope: CloseScope, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let keys = to_close(scope, &self.group_tabs(key, cx), key);
        self.close_tabs(&keys, window, cx)
    }

    /// Close these tabs, first asking about unsaved files among them (R2).
    /// Returns whether they closed now; false while the prompt is open.
    pub fn close_tabs(&mut self, keys: &[SharedString], window: &mut Window, cx: &mut Context<Self>) -> bool {
        let panels = self.panels(cx);
        let closing: Vec<_> = panels.iter().filter(|info| keys.contains(&info.key)).collect();
        if closing.is_empty() {
            return true;
        }
        // A file another tab still shows keeps its edits there.
        let paths: Vec<PathBuf> = closing
            .iter()
            .filter(|info| self.is_dirty(&info.entity, cx))
            .filter_map(|info| info.entity.file_path(cx))
            .filter(|path| {
                !panels
                    .iter()
                    .any(|other| !keys.contains(&other.key) && other.entity.file_path(cx).as_ref() == Some(path))
            })
            .collect();
        let keys: Vec<SharedString> = closing.iter().map(|info| info.key.clone()).collect();
        let ask = ask(keys.len(), paths.len());
        if ask == Ask::Nothing {
            self.remove_tabs(&keys, window, cx);
            return true;
        }
        let folders = self.folders(cx);
        let files = paths.iter().map(|path| display_path(path, &folders)).collect();
        let prompt = ClosePrompt { keys, paths, files, ask };
        if self.close_prompt.is_some() {
            window.close_all_dialogs(cx);
        }
        open_close_prompt(&prompt, cx.entity().downgrade(), window, cx);
        self.close_prompt = Some(prompt);
        false
    }

    /// The open close prompt.
    pub fn close_prompt(&self) -> Option<&ClosePrompt> {
        self.close_prompt.as_ref()
    }

    /// Answer the open close prompt. Save keeps open any file whose save
    /// failed; Cancel closes nothing.
    pub fn answer_close(&mut self, answer: CloseAnswer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.close_prompt.take() else { return };
        window.close_dialog(cx);
        let mut keys = prompt.keys;
        match answer {
            CloseAnswer::Cancel => return,
            CloseAnswer::Save => {
                for path in &prompt.paths {
                    let Some(doc) = Documents::global(cx).read(cx).get(path) else { continue };
                    if let Err(err) = doc.update(cx, |doc, cx| doc.save(cx)) {
                        if !err.is::<SaveConflict>() {
                            window.push_notification(format!("Cannot save {}: {err:#}", path.display()), cx);
                        }
                        let key: SharedString = format!("file:{}", path.display()).into();
                        keys.retain(|k| *k != key);
                    }
                }
            }
            CloseAnswer::Discard => {}
        }
        self.remove_tabs(&keys, window, cx);
        if answer == CloseAnswer::Discard {
            // No tab shows them now: the next open reads the file again.
            Documents::global(cx).update(cx, |docs, cx| {
                for path in &prompt.paths {
                    docs.close(path, cx);
                }
            });
        }
    }

    /// Remove these tabs from the dock, asking nothing. A running session
    /// keeps running; an exited one closes (see `on_layout_changed`).
    pub(super) fn remove_tabs(&mut self, keys: &[SharedString], window: &mut Window, cx: &mut Context<Self>) {
        let entities: Vec<PanelEntity> =
            self.panels(cx).into_iter().filter(|info| keys.contains(&info.key)).map(|info| info.entity).collect();
        self.dock_area.update(cx, |area, cx| {
            for entity in entities {
                match entity {
                    PanelEntity::Terminal(p) => area.remove_panel(p, window, cx),
                    PanelEntity::File(p) => area.remove_panel(p, window, cx),
                    PanelEntity::Image(p) => area.remove_panel(p, window, cx),
                    PanelEntity::Asset(p) => area.remove_panel(p, window, cx),
                    PanelEntity::Explorer(p) => area.remove_panel(p, window, cx),
                    PanelEntity::Inbox(p) => area.remove_panel(p, window, cx),
                    PanelEntity::Browser(p) => area.remove_panel(p, window, cx),
                }
            }
        });
        cx.notify();
    }

    /// The Close panel key: close the focused tab.
    pub(super) fn on_close_tab(&mut self, _: &crate::actions::CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self.focused_panel(window, cx) {
            self.close_tabs(&[info.key], window, cx);
        }
    }

    /// End session on `key`'s tab: stop its process, first asking while an
    /// agent works or needs the owner. The tab stays, showing the exit.
    /// Returns whether it ended now.
    pub fn end_session(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(session) = Sessions::global(cx).read(cx).all().into_iter().find(|s| s.read(cx).key() == key) else {
            return false;
        };
        if !session.read(cx).is_alive() {
            return false;
        }
        let status = session.read(cx).status().status();
        if !end_asks(status) {
            return end(&session, window, cx);
        }
        let label = super::quit::shown_label(&session, cx);
        let workspace = cx.entity().downgrade();
        let closed = workspace.clone();
        let end: SharedString = key.to_string().into();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let end = end.clone();
            let workspace = workspace.clone();
            let closed = closed.clone();
            alert
                .title(format!("End {label}?"))
                .description(format!("It is {}. Ending it stops its process.", status.label()))
                .show_cancel(true)
                .ok_text("End session")
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    _ = workspace.update(cx, |workspace, cx| workspace.confirm_end(&end, window, cx));
                    true
                })
                .on_close(move |_, _, cx| {
                    _ = closed.update(cx, |workspace, _| workspace.end_prompt = None);
                })
        });
        self.end_prompt = Some(key.to_string().into());
        false
    }

    /// The session End session is asking about.
    pub fn end_prompt(&self) -> Option<&SharedString> {
        self.end_prompt.as_ref()
    }

    /// End the session the open End session prompt asks about.
    pub fn confirm_end(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.end_prompt.take().is_some_and(|asked| asked == key) {
            window.close_dialog(cx);
            if let Some(session) = Sessions::global(cx).read(cx).all().into_iter().find(|s| s.read(cx).key() == key) {
                end(&session, window, cx);
            }
        }
    }

    /// The tab menu for `key`'s tab (R3.1), after the panel's own items.
    pub fn tab_menu(&self, key: &str, mut menu: PopupMenu, cx: &App) -> PopupMenu {
        let tabs = self.group_tabs(key, cx);
        let key: SharedString = key.to_string().into();
        for scope in CloseScope::ALL {
            let empty = to_close(scope, &tabs, &key).is_empty();
            let key = key.clone();
            menu = menu.item(PopupMenuItem::new(scope.label()).disabled(empty).on_click(move |_, window, cx| {
                let key = key.clone();
                window.defer(cx, move |window, cx| {
                    super::update_workspace(window, cx, |ws, window, cx| ws.close_scope(&key, scope, window, cx));
                });
            }));
        }
        menu = menu.separator();
        let info = self.panel(&key, cx);
        if info.as_ref().is_some_and(|info| info.entity.flags(cx).preview) {
            let key = key.clone();
            menu = menu.item(PopupMenuItem::new("Keep open").on_click(move |_, window, cx| {
                let key = key.clone();
                window.defer(cx, move |window, cx| {
                    super::update_workspace(window, cx, |ws, _, cx| ws.keep_open(&key, cx));
                });
            }));
        }
        // The Projects panel and the Inbox are never hidden, so never pinned.
        if let Some(info) = info.filter(|info| {
            matches!(
                info.entity,
                PanelEntity::Terminal(_) | PanelEntity::File(_) | PanelEntity::Image(_) | PanelEntity::Asset(_)
            )
        }) {
            let (key, pinned) = (key.clone(), info.entity.flags(cx).pinned);
            menu =
                menu.item(PopupMenuItem::new(if pinned { "Unpin" } else { "Pin" }).on_click(move |_, window, cx| {
                    let key = key.clone();
                    window.defer(cx, move |window, cx| {
                        super::update_workspace(window, cx, |ws, _, cx| ws.set_pinned(&key, !pinned, cx));
                    });
                }));
        }
        for (label, below) in [("Split right", false), ("Split down", true)] {
            let key = key.clone();
            menu = menu.item(PopupMenuItem::new(label).disabled(tabs.len() < 2).on_click(move |_, window, cx| {
                let key = key.clone();
                window.defer(cx, move |window, cx| {
                    super::update_workspace(window, cx, |ws, window, cx| {
                        let target = if below {
                            MoveTarget::SplitBelow(key.clone())
                        } else {
                            MoveTarget::SplitRightOf(key.clone())
                        };
                        ws.move_panel_to(&key, &target, window, cx)
                    });
                });
            }));
        }
        let running =
            Sessions::global(cx).read(cx).all().into_iter().any(|s| s.read(cx).key() == key && s.read(cx).is_alive());
        if running {
            let key = key.clone();
            menu = menu.separator().item(PopupMenuItem::new("End session").on_click(move |_, window, cx| {
                let key = key.clone();
                window.defer(cx, move |window, cx| {
                    super::update_workspace(window, cx, |ws, window, cx| ws.end_session(&key, window, cx));
                });
            }));
        }
        menu
    }
}

/// Open the close prompt. Each button answers it; Escape cancels.
fn open_close_prompt(prompt: &ClosePrompt, workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let mut files: Vec<String> = prompt.files.iter().take(SHOWN).cloned().collect();
    if prompt.files.len() > SHOWN {
        files.push(format!("and {} more", prompt.files.len() - SHOWN));
    }
    let several = prompt.ask == Ask::Several;
    let title = match (several, prompt.files.len()) {
        (false, _) => format!("Save changes to {}?", prompt.files.first().cloned().unwrap_or_default()),
        (true, 1) => "Save changes to 1 file before closing?".to_string(),
        (true, n) => format!("Save changes to {n} files before closing?"),
    };
    window.open_alert_dialog(cx, move |alert, _, _| {
        let button = |id: &'static str, label: &'static str, answer: CloseAnswer| {
            let workspace = workspace.clone();
            Button::new(id).small().label(label).on_click(move |_, window, cx| {
                _ = workspace.update(cx, |workspace, cx| workspace.answer_close(answer, window, cx));
            })
        };
        let closed = workspace.clone();
        alert
            .title(title.clone())
            .when(several, |this| {
                this.description(v_flex().children(files.iter().map(|file| div().text_sm().child(file.clone()))))
            })
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(button("close-prompt-cancel", "Cancel", CloseAnswer::Cancel).ghost())
                    .child(
                        button(
                            "close-prompt-discard",
                            if several { "Discard all" } else { "Discard" },
                            CloseAnswer::Discard,
                        )
                        .danger(),
                    )
                    .child(
                        button("close-prompt-save", if several { "Save all" } else { "Save" }, CloseAnswer::Save)
                            .primary(),
                    ),
            )
            .on_close(move |_, _, cx| {
                _ = closed.update(cx, |workspace, _| workspace.close_prompt = None);
            })
    });
}

/// Ends `session`, or says that the end did not reach scryned. Returns
/// whether it was sent.
fn end(session: &Entity<TerminalSession>, window: &mut Window, cx: &mut App) -> bool {
    match session.update(cx, |session, _| session.shutdown().map_err(|err| end_failed(session, &err))) {
        Ok(()) => true,
        Err(err) => {
            window.push_notification(err, cx);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Ask, CloseScope, GroupTab, ask, end_asks, to_close};
    use crate::sessions::status::Status;

    fn tabs(spec: &str) -> Vec<GroupTab> {
        // `a` a saved tab, `A` an unsaved file, `-` before a hidden one.
        let mut out = Vec::new();
        let mut shown = true;
        for c in spec.chars() {
            if c == '-' {
                shown = false;
                continue;
            }
            out.push(GroupTab { key: c.to_ascii_lowercase().to_string().into(), dirty: c.is_uppercase(), shown });
            shown = true;
        }
        out
    }

    fn close(scope: CloseScope, spec: &str, clicked: &str) -> String {
        to_close(scope, &tabs(spec), clicked).concat()
    }

    #[test]
    fn each_close_item_closes_its_tabs_in_order() {
        assert_eq!(close(CloseScope::This, "abcd", "b"), "b");
        assert_eq!(close(CloseScope::Others, "abcd", "b"), "acd");
        assert_eq!(close(CloseScope::ToTheRight, "abcd", "b"), "cd");
        assert_eq!(close(CloseScope::ToTheRight, "abcd", "d"), "");
        assert_eq!(close(CloseScope::Saved, "aBcD", "a"), "ac");
        assert_eq!(close(CloseScope::All, "aBcD", "c"), "abcd");
    }

    #[test]
    fn close_items_pass_over_hidden_tabs() {
        assert_eq!(close(CloseScope::Others, "a-bc", "c"), "a");
        assert_eq!(close(CloseScope::ToTheRight, "ab-cd", "a"), "bd");
        assert_eq!(close(CloseScope::All, "-ab", "b"), "b");
        assert_eq!(close(CloseScope::Saved, "a-b", "a"), "a");
    }

    #[test]
    fn a_disabled_item_has_nothing_to_close() {
        let found = to_close(CloseScope::Others, &tabs("a"), "a");
        assert!(found.is_empty(), "{found:?}");
        let found = to_close(CloseScope::Saved, &tabs("AB"), "a");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn only_unsaved_files_ask_and_several_ask_once() {
        assert_eq!(ask(1, 0), Ask::Nothing);
        assert_eq!(ask(5, 0), Ask::Nothing);
        assert_eq!(ask(1, 1), Ask::One);
        assert_eq!(ask(5, 2), Ask::Several);
        assert_eq!(ask(2, 1), Ask::Several);
    }

    #[test]
    fn end_session_asks_while_an_agent_works_or_needs_the_owner() {
        for status in [Status::Working, Status::NeedsPermission, Status::NeedsInput, Status::NeedsAuth] {
            assert!(end_asks(status), "{status:?}");
        }
        for status in [Status::Unknown, Status::Idle, Status::Done, Status::Error, Status::Exited] {
            assert!(!end_asks(status), "{status:?}");
        }
    }
}
