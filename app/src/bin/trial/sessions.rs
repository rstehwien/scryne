//! Starting sessions: New session lists the profiles in file order, then a
//! directory step; sessions open in their profile's area; New terminal and
//! New session with no profiles; Edit profiles… and save-to-reload.

use std::path::{Path, PathBuf};

use gpui_kit::component::dock::NodeId;
use gpui_kit::{AppContext, Entity};
use scryne::{
    config::Config,
    panels::{FilePanel, PanelKind, ProjectsPanel, TerminalPanel},
    picker::PickerTarget,
    sessions::identity::{IconSource, color},
    workspace::{MoveTarget, PanelEntity, area_name},
};
use serde_json::json;

use crate::harness::Trial;

const AREA: &str = "sessions";

pub fn new_session(t: &mut Trial) -> anyhow::Result<()> {
    let dir = t.out.join("new-session");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("settings.jsonc");
    let bash = r#"["bash", "--norc", "--noprofile"]"#;
    // The file's order is no sort order: by label, ignoring case, or by name.
    std::fs::write(
        &file,
        format!(
            r#"{{
  "profiles": {{
    "mid": {{ "shell": {bash}, "icon": "server", "area": "right" }},
    "alpha": {{ "shell": {bash}, "command": "true", "agent": true, "icon": "claude", "color": "orange" }},
    "zeta": {{ "shell": {bash}, "label": "Zeta shell" }},
  }},
}}"#
        ),
    )?;
    let previous = t.app(|_, cx| {
        let previous = cx.global::<Config>().file().to_path_buf();
        cx.set_global(Config::load(file.clone()));
        previous
    });
    let picker = t.read(|ws, _| ws.picker().clone());
    let entries = |t: &mut Trial| -> Vec<(String, PickerTarget)> {
        t.app(|_, cx| picker.read(cx).entries().iter().map(|e| (e.label.to_string(), e.target.clone())).collect())
    };
    let labels =
        |entries: &[(String, PickerTarget)]| entries.iter().map(|(label, _)| label.clone()).collect::<Vec<_>>();
    let step = |t: &mut Trial| -> Option<Option<String>> {
        t.app(|_, cx| picker.read(cx).new_session_step().map(|step| step.map(str::to_string)))
    };
    let highlighted = |t: &mut Trial| t.app(|_, cx| picker.read(cx).highlighted(cx));
    let mut started: Vec<String> = Vec::new();

    // With the Projects panel focused, the default directory is its
    // selection (spec R4.2).
    let selected = t.root.join("docs");
    let explorer = t.panels().into_iter().find_map(|info| match info.entity {
        PanelEntity::Explorer(explorer) => Some(explorer),
        _ => None,
    });
    let selected_ok = match &explorer {
        Some(explorer) => t.app(|_, cx| explorer.update(cx, |e: &mut ProjectsPanel, cx| e.select_path(&selected, cx))),
        None => false,
    };

    // Ctrl+Shift+N: the profiles in file order, then Edit profiles….
    let agent = t.shared.agent_key.clone();
    let projects_key =
        t.panels().into_iter().find(|info| info.kind == PanelKind::Explorer).map(|info| info.key.to_string());
    t.focus_key(projects_key.as_deref().unwrap_or_default());
    t.key("ctrl-shift-n")?;
    t.settle(200);
    let first_step = step(t);
    let listed = entries(t);
    let glyphs = t.app(|_, cx| {
        let entries = picker.read(cx).entries();
        let glyph = |ix: usize| entries.get(ix).and_then(|e| e.glyph.clone());
        let claude =
            glyph(1).is_some_and(|(svg, tint)| *svg == *IconSource::Glyph("claude").svg() && tint == color("orange"));
        let server = glyph(0).is_some_and(|(svg, tint)| *svg == *IconSource::Glyph("server").svg() && tint.is_none());
        claude && server
    });
    let first_highlight = highlighted(t);
    let shot = t.shot("new-session-profiles");
    t.check_shot(
        "sessions.new-session-order",
        AREA,
        "New session (Ctrl+Shift+N) lists the profiles with their icons, tints and labels in the file's order, then Edit profiles…",
        Some(
            first_step == Some(None)
                // The fixture project is one folder: the agent also offers
                // Choose directory (spec 009 R5.2).
                && labels(&listed) == ["mid", "alpha", "Zeta shell", "Choose directory for alpha…", "Edit profiles…"]
                && glyphs
                && first_highlight == Some(0),
        ),
        json!({"step": first_step, "labels": labels(&listed), "icons_and_tints": glyphs, "highlighted": first_highlight}),
        shot,
    );

    // Choose directory for alpha (an agent; alpha itself would start in
    // the project's one folder unasked): the directory step highlights the
    // default, and Enter starts the session there, in Main.
    let choose = labels(&listed).iter().position(|label| label == "Choose directory for alpha…").unwrap_or(1);
    t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(choose, window, cx)));
    t.settle(200);
    let second_step = step(t);
    let dirs = entries(t);
    let dir_highlight = highlighted(t);
    let default_first = matches!(dirs.first(), Some((_, PickerTarget::StartIn(dir))) if *dir == selected);
    t.key("enter")?;
    t.settle(300);
    let first = focused_terminal(t);
    started.extend(first.as_ref().map(|s| s.key.clone()));
    let default_ok = first.as_ref().is_some_and(|s| {
        s.profile.as_deref() == Some("alpha") && s.cwd.as_deref() == Some(selected.as_path()) && s.area == "Main"
    });

    // A typed directory, with a space in its name.
    let spaced = dir.join("dir with space");
    std::fs::create_dir_all(&spaced)?;
    let spaced = spaced.canonicalize()?;
    t.key("ctrl-shift-n")?;
    t.settle(200);
    t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(choose, window, cx)));
    t.settle(200);
    t.app(|window, cx| picker.update(cx, |p, cx| p.set_query(&spaced.to_string_lossy(), window, cx)));
    t.settle(100);
    let typed_first = matches!(entries(t).first(), Some((_, PickerTarget::StartIn(dir))) if *dir == spaced);
    t.key("enter")?;
    t.settle(300);
    let typed = focused_terminal(t);
    started.extend(typed.as_ref().map(|s| s.key.clone()));
    let typed_ok = typed.as_ref().is_some_and(|s| s.cwd.as_deref() == Some(spaced.as_path()));
    let open_after = t.app(|_, cx| picker.read(cx).is_open());
    t.check(
        "sessions.new-session-directory",
        AREA,
        "Choose directory for a profile, with the Projects panel focused, asks for a directory with its selection first and highlighted; Enter starts the agent there in Main, and a typed directory (with a space) works too",
        Some(
            selected_ok
                && second_step == Some(Some("alpha".into()))
                && dir_highlight == Some(0)
                && default_first
                && default_ok
                && typed_first
                && typed_ok
                && !open_after,
        ),
        json!({"explorer_selected": selected_ok, "step": second_step, "dirs": labels(&dirs), "highlighted": dir_highlight,
               "started": first.map(|s| s.to_json()), "typed_entry_first": typed_first, "typed": typed.map(|s| s.to_json()),
               "picker_open": open_after}),
    );

    // Areas: a Terminal profile opens in Utilities and `area` wins. A new
    // agent joins the center group that last held a focused agent, not the
    // center group that has focus now.
    let alpha_key = started.first().cloned().unwrap_or_default();
    let alpha_group = t.panel(&alpha_key).map(|info| info.group);
    let root = t.root.clone();
    let start = |t: &mut Trial, started: &mut Vec<String>, name: &str| -> Option<(&'static str, NodeId)> {
        let panel = t.with_ws(|ws, window, cx| ws.start_profile(name, root.clone(), window, cx))?;
        t.settle(200);
        let key = t.h.cx.read_entity(&panel, |p: &TerminalPanel, cx| p.session().read(cx).key().to_string());
        started.push(key.clone());
        t.panel(&key).map(|info| (area_name(info.placement), info.group))
    };
    let zeta = start(t, &mut started, "zeta");
    let mid = start(t, &mut started, "mid");
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# Notes\n")?;
    let (notes_key, notes_panel) = t.open_file(&notes)?;
    let split = t.with_ws(|ws, window, cx| {
        ws.move_panel_to(&notes_key, &MoveTarget::SplitRightOf(alpha_key.clone().into()), window, cx)
    });
    t.focus_key(&notes_key);
    t.settle(200);
    let notes_group = t.panel(&notes_key).map(|info| info.group);
    let second = start(t, &mut started, "alpha");
    let last_agent_group = t.read(|ws, _| ws.last_agent_group());
    t.check(
        "sessions.areas",
        AREA,
        "A Terminal profile opens in Utilities, `area` places a session, and a new agent joins the center group that last held a focused agent while another center group has focus",
        Some(
            zeta.map(|z| z.0) == Some("Bottom")
                && mid.map(|m| m.0) == Some("Right")
                && split
                && alpha_group.is_some()
                && notes_group != alpha_group
                && last_agent_group == alpha_group
                && second.map(|s| (s.0, Some(s.1))) == Some(("Main", alpha_group)),
        ),
        json!({"zeta": zeta.map(|z| z.0), "mid": mid.map(|m| m.0), "split": split,
               "agent_group": format!("{alpha_group:?}"), "focused_group": format!("{notes_group:?}"),
               "last_agent_group": format!("{last_agent_group:?}"), "second_agent_group": second.map(|s| format!("{:?}", s.1))}),
    );

    // No profiles: New session offers only Edit profiles…, and New terminal
    // opens a built-in shell with no profile.
    let missing = dir.join("missing").join("settings.jsonc");
    t.app(|_, cx| cx.set_global(Config::empty(missing.clone())));
    t.focus_key(&agent);
    t.key("ctrl-shift-n")?;
    t.settle(200);
    let empty_labels = labels(&entries(t));
    t.app(|window, cx| picker.update(cx, |p, cx| p.close(window, cx)));
    t.settle(100);
    t.focus_key(&agent);
    t.key("ctrl-shift-t")?;
    t.settle(300);
    let built_in = focused_terminal(t);
    started.extend(built_in.as_ref().map(|s| s.key.clone()));
    t.check(
        "sessions.no-profiles",
        AREA,
        "With no profiles, New session lists only Edit profiles…, and New terminal opens a built-in $SHELL session with no profile in Utilities",
        Some(
            empty_labels == ["Edit profiles…"]
                && built_in
                    .as_ref()
                    .is_some_and(|s| s.area == "Bottom" && s.profile.is_none() && s.title.is_empty() && !s.program),
        ),
        json!({"labels": empty_labels, "new_terminal": built_in.map(|s| s.to_json())}),
    );

    // Edit profiles… writes the starter file when there is none and opens
    // it; saving it from the panel reloads the settings.
    t.focus_key(&agent);
    t.key("ctrl-shift-n")?;
    t.settle(200);
    let edit_ix = entries(t).iter().position(|(_, target)| *target == PickerTarget::EditProfiles);
    if let Some(ix) = edit_ix {
        t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(ix, window, cx)));
        t.settle(300);
    }
    let written = missing.is_file();
    let opened = file_panel(t, &missing);
    let mut reloaded = Vec::new();
    if let Some((key, panel)) = &opened {
        let doc = t.h.cx.read_entity(panel, |p, _| p.document().cloned().expect("a document"));
        let editor = t.app(|_, cx| doc.read(cx).editor().clone());
        t.app(|window, cx| {
            editor.update(cx, |e, cx| e.set_value("{ \"profiles\": { \"edited\": {} } }\n", window, cx));
        });
        t.focus_key(key);
        t.settle(100);
        t.key("ctrl-s")?;
        t.settle(300);
        reloaded = t.app(|_, cx| scryne::config::settings(cx).profiles.keys().cloned().collect());
    }
    t.check(
        "sessions.edit-profiles",
        AREA,
        "Edit profiles… writes the starter settings.jsonc when missing and opens it in a file panel; saving it there reloads the settings",
        Some(written && opened.is_some() && reloaded == ["edited"]),
        json!({"written": written, "opened": opened.is_some(), "profiles_after_save": reloaded}),
    );

    // Leave the layout as it was for the sections after this one.
    for key in &started {
        crate::workspace::close_terminal(t, key)?;
    }
    let files = [Some(notes_panel), opened.map(|(_, panel)| panel)];
    let ws = t.ws.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        for panel in files.into_iter().flatten() {
            area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
        }
    });
    t.app(|_, cx| cx.set_global(Config::empty(previous)));
    t.settle(200);
    Ok(())
}

/// The focused terminal's session, as the checks read it.
struct Started {
    key: String,
    area: &'static str,
    profile: Option<String>,
    cwd: Option<PathBuf>,
    title: String,
    program: bool,
}

impl Started {
    fn to_json(&self) -> serde_json::Value {
        json!({"key": self.key, "area": self.area, "profile": self.profile, "cwd": self.cwd, "title": self.title, "program": self.program})
    }
}

fn focused_terminal(t: &mut Trial) -> Option<Started> {
    t.with_ws(|ws, window, cx| {
        let info = ws.focused_panel(window, cx)?;
        let PanelEntity::Terminal(panel) = &info.entity else {
            return None;
        };
        let s = panel.read(cx).session().read(cx);
        Some(Started {
            key: info.key.to_string(),
            area: area_name(info.placement),
            profile: s.spec.profile.as_ref().map(|p| p.name.clone()),
            cwd: s.spec.cwd.clone(),
            title: s.spec.title.to_string(),
            program: s.spec.program.is_some(),
        })
    })
}

/// The file panel showing `path`, if any.
fn file_panel(t: &mut Trial, path: &Path) -> Option<(String, Entity<FilePanel>)> {
    let path = path.canonicalize().ok()?;
    t.panels().into_iter().find_map(|info| match &info.entity {
        PanelEntity::File(panel) if *t.h.cx.read_entity(panel, |p, _| p.path().clone()) == path => {
            Some((info.key.to_string(), panel.clone()))
        }
        _ => None,
    })
}
