//! Reload settings from the picker: a good file loads, and a bad one keeps
//! the settings in use and says why in a prompt.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::*;
use scryne::{config::Config, picker::PickerTarget};
use serde_json::json;

use crate::harness::*;

/// A prompt the workspace raised, recorded instead of drawn.
struct RecordedPrompt {
    message: String,
    detail: String,
    focus: FocusHandle,
}

impl Render for RecordedPrompt {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus)
    }
}

impl EventEmitter<PromptResponse> for RecordedPrompt {}

impl Focusable for RecordedPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub fn reload(t: &mut Trial) -> anyhow::Result<()> {
    let dir = t.out.join("settings");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("settings.jsonc");
    std::fs::write(&file, "{ \"profiles\": { \"probe\": { \"program\": \"true\" } } }")?;

    let prompts: Rc<RefCell<Vec<Entity<RecordedPrompt>>>> = Rc::default();
    let previous = t.app(|_, cx| {
        let previous = cx.global::<Config>().file().to_path_buf();
        cx.set_global(Config::empty(file.clone()));
        let prompts = prompts.clone();
        cx.set_prompt_builder(move |_, message, detail, _, handle, window, cx| {
            let view = cx.new(|cx| RecordedPrompt {
                message: message.to_string(),
                detail: detail.unwrap_or_default().to_string(),
                focus: cx.focus_handle(),
            });
            prompts.borrow_mut().push(view.clone());
            handle.with_view(view, window, cx)
        });
        previous
    });
    let profiles = |t: &mut Trial| -> Vec<String> {
        t.app(|_, cx| scryne::config::settings(cx).profiles.keys().cloned().collect())
    };

    // Choose the picker's first entry for `query`; returns its label.
    let picker = t.read(|ws, _| ws.picker().clone());
    let choose = |t: &mut Trial, query: &str, shot: Option<&str>| -> (Option<String>, Option<String>) {
        t.with_ws(|ws, window, cx| ws.open_picker(window, cx));
        t.settle(150);
        t.app(|window, cx| picker.update(cx, |p, cx| p.set_query(query, window, cx)));
        t.settle(100);
        let first = t.app(|_, cx| {
            picker.read(cx).entries().first().map(|e| (e.label.to_string(), e.target.clone()))
        });
        let shot = shot.and_then(|name| t.shot(name));
        if matches!(first, Some((_, PickerTarget::Command(_)))) {
            t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(0, window, cx)));
        } else {
            t.app(|window, cx| picker.update(cx, |p, cx| p.close(window, cx)));
        }
        t.settle(150);
        (first.map(|(label, _)| label), shot)
    };

    let (good_entry, shot) = choose(t, "reload settings", Some("picker-reload-settings"));
    let good_profiles = profiles(t);
    let good_prompts = prompts.borrow().len();

    std::fs::write(&file, "{\n  \"profiles\": {\n    \"probe\": { \"comand\": \"x\" }\n  }\n}")?;
    let (bad_entry, _) = choose(t, "reload", None);
    let bad_profiles = profiles(t);
    let recorded: Vec<(String, String)> = t.app(|_, cx| {
        prompts.borrow().iter().map(|p| (p.read(cx).message.clone(), p.read(cx).detail.clone())).collect()
    });
    let prompt_ok = recorded.len() == 1
        && recorded[0].0 == "Settings not loaded"
        && recorded[0].1.contains("settings.jsonc:3:")
        && recorded[0].1.contains("unknown field `comand`");

    // Reset layout is listed too; choosing it is not run here, as it would
    // rebuild the layout the later sections use.
    let reset_listed = {
        t.with_ws(|ws, window, cx| ws.open_picker(window, cx));
        t.settle(100);
        t.app(|window, cx| picker.update(cx, |p, cx| p.set_query("reset layout", window, cx)));
        t.settle(100);
        let first = t.app(|_, cx| picker.read(cx).entries().first().map(|e| e.label.to_string()));
        t.app(|window, cx| picker.update(cx, |p, cx| p.close(window, cx)));
        t.settle(100);
        first.as_deref() == Some("Reset layout")
    };

    // Answer the prompts, and put back the settings and the prompt renderer.
    let views = prompts.borrow().clone();
    t.app(|_, cx| {
        for view in views {
            view.update(cx, |_, cx| cx.emit(PromptResponse(0)));
        }
        cx.reset_prompt_builder();
        cx.set_global(Config::empty(previous));
    });
    t.settle(100);

    let probe = vec!["probe".to_string()];
    t.check_shot(
        "settings.reload-from-picker",
        "settings",
        "The picker's Reload settings loads a good settings.jsonc; on a bad one it keeps the settings in use and shows the file, line and error in a prompt. Reset layout is listed too",
        Some(
            good_entry.as_deref() == Some("Reload settings")
                && good_profiles == probe
                && good_prompts == 0
                && bad_entry.as_deref() == Some("Reload settings")
                && bad_profiles == probe
                && prompt_ok
                && reset_listed,
        ),
        json!({"first_entry": good_entry, "profiles_after_good": good_profiles, "prompts_after_good": good_prompts,
               "first_entry_bad": bad_entry, "profiles_after_bad": bad_profiles, "prompts": recorded,
               "reset_layout_listed": reset_listed}),
        shot,
    );
    Ok(())
}
