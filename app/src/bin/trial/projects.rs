//! Projects in `workspace.json`: a folder list and an older layout become
//! one project that a relaunch keeps; `scryne PATH` selects PATH in the
//! project holding it, or makes a project of its own. The Projects panel:
//! one listing per directory behind every tree showing it, session rows,
//! the project and item menus' commands, Rename, and reveal.

use std::{cell::RefCell, collections::BTreeMap, path::Path, rc::Rc, time::Duration};

use anyhow::Context as _;
use gpui_kit::component::{WindowExt as _, dock::DockPlacement};
use gpui_kit::{AnyWindowHandle, AppContext, Context, Entity, Focusable, WindowBounds, px, size};
use scryne::{
    actions::NewTerminal,
    config::{Config, Profile},
    headless::Headless,
    panels::{
        PanelKind, ProjectsPanel,
        projects::{CopyPath, model::RowKey},
    },
    picker::PickerTarget,
    sessions::{Sessions, TerminalSession, identity, launch::SessionProfile},
    workspace::{
        PanelEntity, Workspace, WorkspaceOptions,
        projects::{ProjectId, Projects},
        window_state::{self, WindowMode},
    },
};
use serde_json::{Value, json};

use crate::harness::{Trial, WINDOW, bash_norc, ms_opt};

const AREA: &str = "projects";

/// A second app on `workspace.json` at `folders` and the layout at `layout`.
struct App2 {
    h: Headless,
    w: AnyWindowHandle,
    ws: Entity<Workspace>,
}

impl App2 {
    fn open(folders: &Path, layout: &Path) -> anyhow::Result<Self> {
        let mut h = Headless::new();
        let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::default();
        let options = || WorkspaceOptions {
            folder: None,
            layout_path: Some(layout.to_path_buf()),
            folders_path: Some(folders.to_path_buf()),
        };
        let handle = h.open(size(px(WINDOW.0), px(WINDOW.1)), {
            let cell = cell.clone();
            let options = options();
            move |window, cx| {
                let ws = cx.new(|cx| Workspace::open(options, window, cx));
                *cell.borrow_mut() = Some(ws.clone());
                ws
            }
        })?;
        let w: AnyWindowHandle = handle.into();
        let ws = cell.borrow().clone().context("workspace")?;
        h.settle(w, Duration::from_millis(1200));
        Ok(Self { h, w, ws })
    }

    /// Each project's name and items.
    fn projects(&mut self) -> Vec<(u64, String, Vec<String>)> {
        self.h
            .update(self.w, |_, cx| {
                let projects = Projects::global(cx).map(|p| p.read(cx).projects().to_vec()).unwrap_or_default();
                projects
                    .into_iter()
                    .map(|p| (p.id, p.name, p.items.iter().map(|i| i.display().to_string()).collect()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Each session's id (from the layout) and project.
    fn sessions(&mut self) -> BTreeMap<String, Option<u64>> {
        self.h
            .update(self.w, |_, cx| {
                Sessions::global(cx)
                    .read(cx)
                    .all()
                    .iter()
                    .map(|s| {
                        let s = s.read(cx);
                        (s.spec.session_id.to_string(), s.spec.project)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn save_layout(&mut self) -> anyhow::Result<()> {
        let ws = self.ws.clone();
        self.h.update(self.w, |_, cx| ws.update(cx, |ws, cx| ws.save_layout(cx)))?
    }
}

/// `layout` without the sessions' projects, as an older Scryne saved it.
fn without_projects(layout: &str) -> anyhow::Result<String> {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("project");
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value: Value = serde_json::from_str(layout)?;
    strip(&mut value);
    Ok(serde_json::to_string_pretty(&value)?)
}

pub fn projects(t: &mut Trial) -> anyhow::Result<()> {
    let base = t.out.join("projects");
    let _ = std::fs::remove_dir_all(&base);
    for dir in ["alpha", "beta", "src/scryne/app", "src/dragon-academy", "x"] {
        std::fs::create_dir_all(base.join(dir))?;
    }
    let base = base.canonicalize()?;
    migrate(t, &base)?;
    expansion(t, &base)?;
    window_size(t, &base)?;
    cli_path(t, &base)?;
    shared_tree(t, &base)?;
    session_rows(t, &base)?;
    remove(t, &base)?;
    file_item(t, &base)?;
    rename(t)?;
    reveal(t, &base)?;
    copy_path(t, &base)?;
    with_profiles(t, &base, |t| {
        new_project(t, &base)?;
        new_project_current(t, &base)?;
        session_project(t, &base)?;
        single_folder(t, &base)
    })
}

/// Run `f` with a `shell` and a `claude` (agent) profile, then put the
/// settings back.
fn with_profiles(t: &mut Trial, base: &Path, f: impl FnOnce(&mut Trial) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let file = base.join("settings.jsonc");
    let bash = r#"["bash", "--norc", "--noprofile"]"#;
    std::fs::write(
        &file,
        format!(
            r#"{{
  "default_profile": "shell",
  "profiles": {{
    "shell": {{ "shell": {bash} }},
    "claude": {{ "shell": {bash}, "command": "true", "agent": true, "icon": "claude" }},
  }},
}}"#
        ),
    )?;
    let previous = t.app(|_, cx| {
        let previous = cx.global::<Config>().file().to_path_buf();
        cx.set_global(Config::load(file.clone()));
        previous
    });
    let result = f(t);
    t.app(|_, cx| cx.set_global(Config::empty(previous)));
    result
}

/// The sessions listed under `project`, with their start directories.
fn sessions_of(t: &mut Trial, project: ProjectId) -> Vec<(u64, Option<std::path::PathBuf>, String)> {
    t.app(|_, cx| {
        Sessions::global(cx)
            .read(cx)
            .all()
            .iter()
            .filter(|s| s.read(cx).spec.project == Some(project))
            .map(|s| {
                let s = s.read(cx);
                (s.id, s.spec.cwd.clone(), s.key().to_string())
            })
            .collect()
    })
}

/// Spec acceptance 2: New project… `tunnels` with no items and the shell
/// profile makes one terminal in the home directory under it; New
/// terminal from its row adds a second; both are saved under it. Escape
/// makes nothing, and Create waits for a name and an item or a profile.
fn new_project(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let projects = projects_entity(t);
    // The trial's workspace saves nowhere; save this check's projects to a
    // file of its own, and read that back.
    let saved = base.join("new-project-workspace.json");
    _ = std::fs::remove_file(&saved);
    t.app(|_, cx| projects.update(cx, |p, _| p.set_path(Some(saved.clone()))));
    let count = |t: &mut Trial| t.app(|_, cx| projects.read(cx).projects().len());
    let before = count(t);

    // Escape makes nothing.
    let dialog = t.with_ws(|ws, window, cx| ws.open_new_project(window, cx));
    t.settle(200);
    let input = t.app(|_, cx| dialog.read(cx).name_input().clone());
    t.app(|window, cx| input.update(cx, |input, cx| input.set_value("discarded", window, cx)));
    t.app(|_, cx| dialog.update(cx, |d, cx| d.set_profile(Some("shell".into()), cx)));
    t.key("escape")?;
    t.settle(200);
    let escaped = count(t) == before && !t.app(|window, cx| window.has_active_dialog(cx));
    drop(dialog);

    // Create's rule, then Create.
    let dialog = t.with_ws(|ws, window, cx| ws.open_new_project(window, cx));
    t.settle(200);
    let input = t.app(|_, cx| dialog.read(cx).name_input().clone());
    let can = |t: &mut Trial| t.app(|_, cx| dialog.read(cx).can_create(cx));
    let empty = can(t);
    t.app(|window, cx| input.update(cx, |input, cx| input.set_value("tunnels", window, cx)));
    let named_only = can(t);
    t.app(|_, cx| dialog.update(cx, |d, cx| d.set_profile(Some("shell".into()), cx)));
    let with_profile = can(t);
    let shot = t.shot("projects-new-project-dialog");
    let id = t.app(|window, cx| dialog.update(cx, |d, cx| d.create(window, cx)));
    t.settle(400);
    let closed = !t.app(|window, cx| window.has_active_dialog(cx));
    let Some(id) = id else {
        t.app(|_, cx| projects.update(cx, |p, _| p.set_path(None)));
        t.check("projects.new-project", AREA, "New project… makes a project", Some(false), json!({"created": false}));
        return Ok(());
    };
    let e = explorer(t)?;
    let selected = t.app(|_, cx| e.read(cx).selected_key().cloned()) == Some(RowKey::Project(id));
    let home = scryne::paths::home();
    let first = sessions_of(t, id);
    let first_ok = first.len() == 1 && first[0].1.as_deref() == Some(home.as_path());

    // New terminal from the project's row.
    let ekey =
        t.panels().into_iter().find(|i| i.kind == PanelKind::Explorer).map(|i| i.key.to_string()).unwrap_or_default();
    t.focus_key(&ekey);
    t.app(|_, cx| e.update(cx, |e, cx| e.select_project(id, cx)));
    // From the panel's focus, after its update, as the row's menu does.
    let focus = t.app(|_, cx| e.read(cx).focus_handle(cx));
    t.app(|window, cx| focus.dispatch_action(&NewTerminal, window, cx));
    t.settle(400);
    let both = sessions_of(t, id);
    let second_ok = both.len() == 2 && both.iter().all(|(_, cwd, _)| cwd.as_deref() == Some(home.as_path()));

    // Saved: the layout gives both sessions the project, workspace.json has it.
    let layout = t.read(|ws, cx| ws.layout_json(cx));
    let keys: Vec<String> = both.iter().map(|(_, _, key)| key.clone()).collect();
    let in_layout = {
        fn walk(value: &Value, id: ProjectId, found: &mut usize) {
            match value {
                Value::Object(map) => {
                    if map.contains_key("session_id") && map.get("project") == Some(&json!(id)) {
                        *found += 1;
                    }
                    map.values().for_each(|v| walk(v, id, found));
                }
                Value::Array(items) => items.iter().for_each(|v| walk(v, id, found)),
                _ => {}
            }
        }
        let value: Value = serde_json::from_str(&layout)?;
        let mut found = 0;
        walk(&value, id, &mut found);
        found
    };
    t.app(|_, cx| projects.update(cx, |p, _| p.set_path(None)));
    let on_disk = std::fs::read_to_string(&saved)
        .ok()
        .and_then(|json| scryne::workspace::projects::ProjectsFile::parse(&json).ok())
        .is_some_and(|file| file.projects.iter().any(|p| p.id == id && p.name == "tunnels" && p.items.is_empty()));
    t.check_shot(
        "projects.new-project",
        AREA,
        "New project… tunnels with no items and the shell profile makes and selects the project with one terminal in the home directory; New terminal from its row adds a second; both are saved under it; Create waits for a name and an item or a profile; Escape makes nothing",
        Some(escaped && !empty && !named_only && with_profile && closed && selected && first_ok && second_ok && in_layout == 2 && on_disk),
        json!({"escape_made_nothing": escaped, "create_enabled": {"empty": empty, "name_only": named_only, "name_and_profile": with_profile},
               "closed": closed, "selected": selected, "sessions": both.iter().map(|(_, cwd, key)| (key.clone(), cwd.clone())).collect::<Vec<_>>(),
               "in_layout": in_layout, "in_workspace_json": on_disk}),
        shot,
    );
    for key in keys {
        if let Ok(session) = t.terminal_session(&key) {
            exit(t, &session);
        }
        let _ = close_tab(t, &key);
    }
    remove_projects(t, &[id]);
    Ok(())
}

/// Spec acceptance 3: with a folder of B selected in the panel, New session
/// with claude offers that folder, names B, and starts there under B, its
/// tooltip naming B; with an agent of A focused, New session offers A and
/// that agent's start directory.
fn session_project(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (a_dir, b_dir) = (base.join("session-a"), base.join("session-b"));
    let (a_sub, b_sub) = (a_dir.join("work"), b_dir.join("lib"));
    std::fs::create_dir_all(&a_sub)?;
    std::fs::create_dir_all(&b_sub)?;
    // Two folders each: an agent still asks where (spec 009 R5.2).
    let (a2, b2) = (base.join("session-a2"), base.join("session-b2"));
    std::fs::create_dir_all(&a2)?;
    std::fs::create_dir_all(&b2)?;
    let a = create(t, "A", vec![a_dir.clone(), a2]);
    let b = create(t, "B", vec![b_dir.clone(), b2]);
    let e = explorer(t)?;
    let picker = t.read(|ws, _| ws.picker().clone());
    let claude_ix = |t: &mut Trial| {
        t.app(|_, cx| picker.read(cx).entries().iter().position(|entry| entry.label.as_ref() == "claude"))
    };
    let default_dir = |t: &mut Trial| {
        t.app(|_, cx| match picker.read(cx).entries().first().map(|entry| entry.target.clone()) {
            Some(PickerTarget::StartIn(dir)) => Some(dir),
            _ => None,
        })
    };
    let named = |t: &mut Trial| t.app(|_, cx| picker.read(cx).new_session_project().map(str::to_string));

    // B's folder selected, the panel focused: Ctrl+Shift+N.
    let ekey =
        t.panels().into_iter().find(|i| i.kind == PanelKind::Explorer).map(|i| i.key.to_string()).unwrap_or_default();
    let (sub, item) = (b_sub.clone(), b_dir.clone());
    t.app(|_, cx| e.update(cx, |e, cx| e.reveal_in_item(b, &item, &sub, cx)));
    t.settle(300);
    t.focus_key(&ekey);
    t.key("ctrl-shift-n")?;
    t.settle(200);
    let names_b = named(t);
    let ix = claude_ix(t).unwrap_or(0);
    t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(ix, window, cx)));
    t.settle(200);
    let offered_b = default_dir(t);
    let names_b_dir = named(t);
    t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(0, window, cx)));
    t.settle(400);
    let in_b = sessions_of(t, b);
    let started = in_b.iter().find(|(_, cwd, _)| cwd.as_deref() == Some(b_sub.as_path())).cloned();
    let tooltip = match &started {
        Some((_, _, key)) => {
            let session = t.terminal_session(key)?;
            t.app(|_, cx| {
                identity::tooltip(
                    &session.read(cx).spec,
                    Projects::name(session.read(cx).spec.project, cx).as_deref(),
                    None,
                )
            })
        }
        None => String::new(),
    };
    let listed_under_b = started.as_ref().is_some_and(|(id, _, _)| {
        let e = e.clone();
        let id = *id;
        t.app(move |_, cx| e.read(cx).session_rows().contains(&(b, id)))
    });

    // An agent of A focused: Ctrl+Shift+N offers A and its directory.
    let (agent_key, agent) = shell_in(t, "agent-a", &a_sub, a, true)?;
    t.focus_key(&agent_key);
    t.key("ctrl-shift-n")?;
    t.settle(200);
    let names_a = named(t);
    let ix = claude_ix(t).unwrap_or(0);
    t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(ix, window, cx)));
    t.settle(200);
    let offered_a = default_dir(t);
    t.key("escape")?;
    t.settle(200);
    let shot = t.shot("projects-session-project");
    t.check_shot(
        "projects.session-project",
        AREA,
        "With a folder of B selected in the focused Projects panel, New session names B, offers that folder, and starts claude there under B, its tooltip naming B; with an agent of A focused, New session names A and offers the agent's start directory",
        Some(
            names_b.as_deref() == Some("B")
                && names_b_dir.as_deref() == Some("B")
                && offered_b.as_deref() == Some(b_sub.as_path())
                && started.is_some()
                && listed_under_b
                && tooltip.ends_with(" · B")
                && names_a.as_deref() == Some("A")
                && offered_a.as_deref() == Some(a_sub.as_path()),
        ),
        json!({"named_b": names_b, "offered_b": offered_b, "started_in_b": started.as_ref().map(|s| s.2.clone()),
               "listed_under_b": listed_under_b, "tooltip": tooltip, "named_a": names_a, "offered_a": offered_a}),
        shot,
    );
    exit(t, &agent);
    let _ = close_tab(t, &agent_key);
    if let Some((_, _, key)) = started {
        if let Ok(session) = t.terminal_session(&key) {
            exit(t, &session);
        }
        let _ = close_tab(t, &key);
    }
    remove_projects(t, &[a, b]);
    Ok(())
}

/// Spec 009 R5.1: in focus mode, a project made by New project… is current
/// before its first session shows, so that session's tab shows and the
/// previous project's hide; Escape leaves the current project as it was.
fn new_project_current(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (x_dir, new_dir) = (base.join("focus-x"), base.join("focus-new"));
    std::fs::create_dir_all(&x_dir)?;
    std::fs::create_dir_all(&new_dir)?;
    let x = create(t, "focus-x", vec![x_dir.clone()]);
    let (x_key, x_shell) = shell_in(t, "focus-x-shell", &x_dir, x, false)?;
    let state = t.read(|ws, _| ws.focus_state());
    if !state.on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(x), cx));
    let current = |t: &mut Trial| t.read(|ws, _| ws.focus_state().current);
    let shows = |t: &mut Trial, key: &str| t.app(|_, cx| scryne::panels::tab::TabFilter::shows(key, cx));
    let projects = projects_entity(t);
    let count = |t: &mut Trial| t.app(|_, cx| projects.read(cx).projects().len());
    let before = count(t);

    let dialog = t.with_ws(|ws, window, cx| ws.open_new_project(window, cx));
    t.settle(200);
    let input = t.app(|_, cx| dialog.read(cx).name_input().clone());
    t.app(|window, cx| input.update(cx, |input, cx| input.set_value("focus-cancelled", window, cx)));
    t.key("escape")?;
    t.settle(200);
    let cancelled = count(t) == before && current(t) == Some(x) && shows(t, &x_key);
    drop(dialog);

    let dialog = t.with_ws(|ws, window, cx| ws.open_new_project(window, cx));
    t.settle(200);
    let input = t.app(|_, cx| dialog.read(cx).name_input().clone());
    t.app(|window, cx| input.update(cx, |input, cx| input.set_value("focus-new", window, cx)));
    let dir = new_dir.clone();
    t.app(|_, cx| {
        dialog.update(cx, |d, cx| {
            d.add_items(vec![dir], cx);
            d.set_profile(Some("shell".into()), cx);
        });
    });
    let id = t.app(|window, cx| dialog.update(cx, |d, cx| d.create(window, cx)));
    // Current as Create returns, before anything settles.
    let current_at_once = id.is_some() && current(t) == id;
    t.settle(300);
    let sessions = id.map(|id| sessions_of(t, id)).unwrap_or_default();
    let first = sessions.first().map(|(_, _, key)| key.clone());
    let new_shown = first.as_ref().is_some_and(|key| shows(t, key));
    let x_hidden = !shows(t, &x_key);
    let shot = t.shot("projects-new-project-current");
    t.check_shot(
        "projects.new-project-current",
        AREA,
        "In focus mode with project X current, New project… with a folder and the shell profile makes the new project current as it is created, so its first terminal shows and X's hides; Escape on the dialog made nothing and left X current",
        Some(cancelled && current_at_once && sessions.len() == 1 && new_shown && x_hidden),
        json!({"escape_left_x_current": cancelled, "current_when_created": current_at_once, "sessions": sessions.len(),
               "new_session_shown": new_shown, "x_session_hidden": x_hidden}),
        shot,
    );
    if !state.on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.with_ws(|ws, _, cx| ws.set_current_project(state.current, cx));
    for (_, _, key) in sessions {
        if let Ok(session) = t.terminal_session(&key) {
            exit(t, &session);
        }
        let _ = close_tab(t, &key);
    }
    exit(t, &x_shell);
    let _ = close_tab(t, &x_key);
    remove_projects(t, &[x].into_iter().chain(id).collect::<Vec<_>>());
    Ok(())
}

/// The New session step the picker is at (`None`: closed).
type Step = Option<Option<String>>;
/// A session of a project: id, start directory, panel key.
type SessionRow = (u64, Option<std::path::PathBuf>, String);

/// Spec 009 R5.2: choosing claude (an agent) for a project of exactly one
/// existing folder starts it there with no directory step, under that
/// project; the shell profile, two folders, a file, a folder and a file, and
/// a folder that has gone (before or while the picker is open) still ask;
/// Choose directory for claude… asks too, and starts where chosen.
fn single_folder(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let dir = |name: &str| -> anyhow::Result<std::path::PathBuf> {
        let dir = base.join(name);
        std::fs::create_dir_all(&dir)?;
        Ok(dir.canonicalize()?)
    };
    let (one, m1, m2, mixed, other, vanishing) =
        (dir("one")?, dir("multi-1")?, dir("multi-2")?, dir("mixed")?, dir("elsewhere")?, dir("vanishing")?);
    let file = base.join("only-file.md");
    std::fs::write(&file, "")?;
    let gone = base.join("never-there");
    let e = explorer(t)?;
    let picker = t.read(|ws, _| ws.picker().clone());
    let ekey =
        t.panels().into_iter().find(|i| i.kind == PanelKind::Explorer).map(|i| i.key.to_string()).unwrap_or_default();
    let projects = [
        ("one", vec![one.clone()]),
        ("multi", vec![m1.clone(), m2]),
        ("file-only", vec![file.clone()]),
        ("mixed", vec![mixed, file.clone()]),
        ("missing", vec![gone]),
        ("vanishing", vec![vanishing.clone()]),
    ];
    let ids: Vec<ProjectId> = projects.iter().map(|(name, items)| create(t, name, items.clone())).collect();
    // New session from a project's row, then `label` chosen: the step it
    // left the picker at (`None`: it closed), and the sessions started.
    let choose = |t: &mut Trial,
                  ix: usize,
                  label: &str,
                  before: &dyn Fn(&mut Trial)|
     -> anyhow::Result<(Step, Vec<SessionRow>)> {
        let id = ids[ix];
        if t.app(|_, cx| picker.read(cx).is_open()) {
            t.key("escape")?;
            t.settle(100);
        }
        t.focus_key(&ekey);
        t.app(|_, cx| e.update(cx, |e, cx| e.select_project(id, cx)));
        t.settle(100);
        t.key("ctrl-shift-n")?;
        t.settle(200);
        before(t);
        let at = t.app(|_, cx| picker.read(cx).entries().iter().position(|entry| entry.label.as_ref() == label));
        let at = at.with_context(|| format!("{label} offered"))?;
        t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(at, window, cx)));
        t.settle(400);
        let step = t.app(|_, cx| picker.read(cx).new_session_step().map(|step| step.map(str::to_string)));
        Ok((step, sessions_of(t, id)))
    };
    let nothing = |_: &mut Trial| {};
    let asks = Some(Some("claude".to_string()));

    let (step, started) = choose(t, 0, "claude", &nothing)?;
    let quick = step.is_none() && started.len() == 1 && started[0].1.as_deref() == Some(one.as_path());
    let agent_started = started.first().map(|s| s.2.clone());
    let (step, shell) = choose(t, 0, "shell", &nothing)?;
    let shell_asks = step == Some(Some("shell".to_string())) && shell.len() == 1;
    t.key("escape")?;
    let mut ambiguous = serde_json::Map::new();
    for (ix, (name, _)) in projects.iter().enumerate().take(5).skip(1) {
        let (step, started) = choose(t, ix, "claude", &nothing)?;
        ambiguous.insert(name.to_string(), json!(step == asks && started.is_empty()));
        t.key("escape")?;
    }
    let all_ask = ambiguous.values().all(|v| v == &json!(true));
    // The folder goes while the picker is open: it asks, it never starts in home.
    let doomed = vanishing.clone();
    let (step, vanished) = choose(t, 5, "claude", &move |_| {
        let _ = std::fs::remove_dir_all(&doomed);
    })?;
    let vanish_asks = step == asks && vanished.is_empty();
    t.key("escape")?;
    // Choose directory for claude…: the directory step, then a typed one.
    let (step, _) = choose(t, 0, "Choose directory for claude…", &nothing)?;
    let override_asks = step == asks;
    let typed = other.display().to_string();
    t.app(|window, cx| picker.update(cx, |p, cx| p.set_query(&typed, window, cx)));
    t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(0, window, cx)));
    t.settle(400);
    let started = sessions_of(t, ids[0]);
    let overridden = started.iter().any(|(_, cwd, _)| cwd.as_deref() == Some(other.as_path()));
    let shot = t.shot("projects-single-folder");
    t.check_shot(
        "projects.single-folder-agent",
        AREA,
        "Choosing claude for a project of one existing folder starts it in that folder under the project with no directory step; the shell profile, two folders, only a file, a folder and a file, a missing folder and a folder removed while the picker is open all ask; Choose directory for claude… asks and starts in the directory typed",
        Some(quick && shell_asks && all_ask && vanish_asks && override_asks && overridden),
        json!({"agent_started_in_folder": quick, "agent_session": agent_started, "shell_asks": shell_asks, "claude_asks": ambiguous,
               "folder_removed_while_open_asks": vanish_asks, "choose_directory_asks": override_asks, "started_where_typed": overridden}),
        shot,
    );
    for (_, _, key) in sessions_of(t, ids[0]) {
        if let Ok(session) = t.terminal_session(&key) {
            exit(t, &session);
        }
        let _ = close_tab(t, &key);
    }
    remove_projects(t, &ids);
    Ok(())
}

fn explorer(t: &mut Trial) -> anyhow::Result<Entity<ProjectsPanel>> {
    t.panels()
        .into_iter()
        .find_map(|p| match p.entity {
            PanelEntity::Explorer(e) => Some(e),
            _ => None,
        })
        .context("projects panel")
}

fn projects_entity(t: &mut Trial) -> Entity<Projects> {
    t.read(|ws, _| ws.projects().clone())
}

fn create(t: &mut Trial, name: &str, items: Vec<std::path::PathBuf>) -> ProjectId {
    let projects = projects_entity(t);
    let id = t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            let id = p.create(name, items);
            p.changed(cx);
            id
        })
    });
    t.settle(200);
    id
}

fn remove_projects(t: &mut Trial, ids: &[ProjectId]) {
    let projects = projects_entity(t);
    t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            for &id in ids {
                p.remove(id);
            }
            p.changed(cx);
        });
    });
    t.settle(200);
}

fn exists(t: &mut Trial, id: ProjectId) -> bool {
    let projects = projects_entity(t);
    t.app(|_, cx| projects.read(cx).get(id).is_some())
}

/// A shell in `project`; an agent's profile when `agent`.
fn shell_in(
    t: &mut Trial,
    title: &str,
    dir: &Path,
    project: ProjectId,
    agent: bool,
) -> anyhow::Result<(String, Entity<TerminalSession>)> {
    let mut spec = bash_norc(title, dir, Some("$ "), &[]);
    spec.project = Some(project);
    if agent {
        spec.profile =
            Some(SessionProfile { name: "agent".into(), profile: Profile { agent: true, ..Profile::default() } });
    }
    let (key, _) = t.new_terminal(spec, DockPlacement::Bottom)?;
    t.settle(200);
    let session = t.terminal_session(&key)?;
    Ok((key, session))
}

/// Stop a shell and wait for it to exit.
fn exit(t: &mut Trial, session: &Entity<TerminalSession>) -> bool {
    t.write(session, "exit\r");
    let s = session.clone();
    t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&s, |s, _| !s.is_alive())).is_some()
}

/// Close a tab the way its close button does, leaving the session to the
/// workspace (a running one keeps running).
fn close_tab(t: &mut Trial, key: &str) -> anyhow::Result<()> {
    let panel = t.terminal_panel(key)?;
    let ws = t.ws.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
    });
    t.settle(200);
    Ok(())
}

fn session_id(t: &mut Trial, session: &Entity<TerminalSession>) -> u64 {
    t.h.cx.read_entity(session, |s, _| s.id)
}

/// Spec acceptance 4: with A holding `src` and B holding `src/scryne`,
/// `src/scryne/app` and `src/dragon-academy`, a change under
/// `src/scryne/app` shows, with its Git status, in all three trees; the
/// watches are one per listed directory plus one per repository.
fn shared_tree(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (src, scryne, app, dragon) =
        (base.join("src"), base.join("src/scryne"), base.join("src/scryne/app"), base.join("src/dragon-academy"));
    let cargo = app.join("Cargo.toml");
    std::fs::write(&cargo, "[package]\nname = \"app\"\n")?;
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(["-c", "user.name=trial", "-c", "user.email=trial@example.com", "-C"])
            .arg(&scryne)
            .args(args)
            .output()
    };
    let _ = std::fs::remove_dir_all(scryne.join(".git"));
    let made = git(&["init", "-q"]).is_ok() && git(&["add", "."]).is_ok() && git(&["commit", "-qm", "init"]).is_ok();
    let a = create(t, "A", vec![src.clone()]);
    let b = create(t, "B", vec![scryne.clone(), app.clone(), dragon.clone()]);
    let e = explorer(t)?;
    for (project, item) in [(a, &src), (b, &scryne), (b, &app)] {
        let (item, target) = (item.clone(), cargo.clone());
        t.app(|_, cx| e.update(cx, |e, cx| e.reveal_in_item(project, &item, &target, cx)));
        let e2 = e.clone();
        let target = cargo.clone();
        t.wait_until(Duration::from_secs(5), move |t| {
            t.h.cx.read_entity(&e2, |e, _| {
                e.selected().is_some_and(|(p, path)| p == project && path == target) && !e.is_loading()
            })
        });
    }
    let before = t.app(|_, cx| e.read(cx).rows_showing(&cargo));

    // The change: Cargo.toml edited, a file added beside it.
    let added = app.join("added.txt");
    std::fs::write(&cargo, "[package]\nname = \"app\"\nversion = \"0.1.0\"\n")?;
    std::fs::write(&added, "new\n")?;
    let (e2, cargo2, added2) = (e.clone(), cargo.clone(), added.clone());
    let shown = t.wait_until(Duration::from_secs(5), move |t| {
        t.h.cx.read_entity(&e2, |e, _| e.rows_showing(&added2) == 3 && e.git_status_letter(&cargo2) == Some("M"))
    });
    let (rows_added, letter, added_letter) = t.app(|_, cx| {
        let e = e.read(cx);
        (e.rows_showing(&added), e.git_status_letter(&cargo), e.git_status_letter(&added))
    });
    let watched = t.app(|_, cx| e.read(cx).watched_count());
    let (dirs, git_dirs) = t.app(|_, cx| e.read(cx).watch_needs());
    let shot = t.shot("projects-shared-tree");
    t.check_shot(
        "projects.shared-tree",
        AREA,
        "A change under src/scryne/app shows, with its Git status, in A's src tree and in B's scryne and app trees; watches equal the distinct listed directories plus one Git directory per tracked repository",
        Some(made && before == 3 && rows_added == 3 && letter == Some("M") && shown.is_some() && watched == dirs + git_dirs),
        json!({"git_repo": made, "cargo_rows": before, "added_rows": rows_added, "cargo_status": letter, "added_status": added_letter,
               "shown_ms": ms_opt(shown), "watched": watched, "listed_dirs": dirs, "git_dirs": git_dirs}),
        shot,
    );
    remove_projects(t, &[a, b]);
    Ok(())
}

/// Spec R2.2, R2.3, R1.2 and the tunnel case of acceptance 2: a project's
/// sessions are listed agents first; a click focuses a session's tab, or
/// shows a session with none again; an exited session stays, marked, until
/// its tab closes, and then a project with no item goes with it.
fn session_rows(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let e = explorer(t)?;
    let tunnels = create(t, "tunnels", Vec::new());
    let (tunnel_key, tunnel) = shell_in(t, "tunnel", base, tunnels, false)?;
    let (agent_key, agent) = shell_in(t, "agent", base, tunnels, true)?;
    let (tunnel_id, agent_id) = (session_id(t, &tunnel), session_id(t, &agent));
    let rows = |t: &mut Trial| -> Vec<u64> {
        let e = e.clone();
        t.app(move |_, cx| {
            e.read(cx).session_rows().into_iter().filter(|(p, _)| *p == tunnels).map(|(_, s)| s).collect()
        })
    };
    let listed = rows(t);
    let agents_first = listed == [agent_id, tunnel_id];

    // A click on the tunnel's row focuses its tab.
    t.focus_key(&agent_key);
    t.app(|window, cx| e.update(cx, |e, cx| e.show_session(tunnel_id, window, cx)));
    t.settle(200);
    let focused = t.focused_key();
    let focuses = focused.as_deref() == Some(tunnel_key.as_str());

    // With its tab closed, the running tunnel stays listed; a click shows it again.
    close_tab(t, &tunnel_key)?;
    let detached_listed = rows(t).contains(&tunnel_id);
    t.app(|window, cx| e.update(cx, |e, cx| e.show_session(tunnel_id, window, cx)));
    t.settle(300);
    let reattached = t.panel(&tunnel_key).is_some();

    // Exited: still listed, marked, until its tab closes.
    let exited = exit(t, &tunnel);
    t.settle(200);
    let still_listed = rows(t).contains(&tunnel_id);
    let alive_after = t.h.cx.read_entity(&tunnel, |s, _| s.is_alive());
    let shot = t.shot("projects-session-rows");
    close_tab(t, &tunnel_key)?;
    let gone_after_close = !rows(t).contains(&tunnel_id);

    // The agent too: then the item-less project has nothing left and goes.
    let agent_exited = exit(t, &agent);
    close_tab(t, &agent_key)?;
    let project_gone = !exists(t, tunnels);
    t.check_shot(
        "projects.session-rows",
        AREA,
        "A project lists its sessions, agents first; a click focuses a session's tab, or shows it again once its tab is closed; an exited session stays listed (marked exited) until its tab closes; a project with no item goes with its last session",
        Some(agents_first && focuses && detached_listed && reattached && exited && still_listed && !alive_after && gone_after_close && agent_exited && project_gone),
        json!({"listed": listed, "agent": agent_id, "tunnel": tunnel_id, "focused": focused, "listed_while_detached": detached_listed,
               "reattached": reattached, "exited": exited, "listed_while_exited": still_listed, "gone_after_close": gone_after_close,
               "project_gone": project_gone}),
        shot,
    );
    Ok(())
}

/// Spec acceptance 6: Remove project is disabled while a project's terminal
/// runs; Remove from project on a folder with an open file leaves the
/// file's tab open, and so does Remove project.
fn remove(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let folder = base.join("remove-me");
    std::fs::create_dir_all(&folder)?;
    let note = folder.join("note.md");
    std::fs::write(&note, "# Note\n")?;
    let e = explorer(t)?;
    let p = create(t, "remove", vec![folder.clone()]);
    let (key, shell) = shell_in(t, "remove-shell", &folder, p, false)?;
    let disabled = t.app(|_, cx| ProjectsPanel::project_runs(p, cx));
    let refused = !t.with_ws(|ws, window, cx| ws.remove_project(p, window, cx)) && exists(t, p);
    let (file_key, _) = t.open_file(&note)?;
    let f = folder.clone();
    t.app(|_, cx| e.update(cx, |e, cx| e.remove_item(p, &f, cx)));
    t.settle(200);
    let item_gone = {
        let projects = projects_entity(t);
        t.app(|_, cx| projects.read(cx).get(p).is_some_and(|project| project.items.is_empty()))
    };
    let file_kept = t.panel(&file_key).is_some();
    let exited = exit(t, &shell);
    let enabled = !t.app(|_, cx| ProjectsPanel::project_runs(p, cx));
    // An exited session keeps the item-less project; Remove project closes
    // the session's tab and leaves the file open.
    let kept_by_session = exists(t, p);
    let removed = t.with_ws(|ws, window, cx| ws.remove_project(p, window, cx));
    t.settle(200);
    let tab_closed = t.panel(&key).is_none();
    let file_still = t.panel(&file_key).is_some();
    let gone = !exists(t, p);
    t.check(
        "projects.remove",
        AREA,
        "Remove project is disabled while the project's terminal runs; Remove from project on a folder with an open file keeps the file's tab; once the terminal exits, Remove project closes its tab and keeps the file's",
        Some(disabled && refused && item_gone && file_kept && exited && enabled && kept_by_session && removed && gone && tab_closed && file_still),
        json!({"disabled_while_running": disabled, "remove_refused": refused, "item_removed": item_gone, "file_kept": file_kept,
               "enabled_after_exit": enabled, "kept_by_exited_session": kept_by_session, "removed": removed,
               "terminal_tab_closed": tab_closed, "file_tab_kept": file_still}),
    );
    if let Ok(panel) = t.file_panel(&file_key) {
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
        });
        t.settle(100);
    }
    Ok(())
}

/// Spec acceptance 7: a file item opens as a file row would (Enter, or a
/// double-click).
fn file_item(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let file = base.join("item.md");
    std::fs::write(&file, "# Item\n")?;
    let e = explorer(t)?;
    let p = create(t, "file-item", vec![file.clone()]);
    let ekey =
        t.panels().into_iter().find(|i| i.kind == PanelKind::Explorer).map(|i| i.key.to_string()).unwrap_or_default();
    t.focus_key(&ekey);
    let f = file.clone();
    let selected = t.app(|_, cx| e.update(cx, |e, cx| e.select_path(&f, cx)));
    t.key("enter")?;
    let key = format!("file:{}", file.display());
    let k = key.clone();
    let opened = t.wait_until(Duration::from_secs(3), move |t| t.panel(&k).is_some());
    t.check(
        "projects.file-item",
        AREA,
        "Enter on a project's file item opens the file, as on a file row",
        Some(selected && opened.is_some()),
        json!({"selected": selected, "opened_ms": ms_opt(opened)}),
    );
    if let Ok(panel) = t.file_panel(&key) {
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
        });
    }
    remove_projects(t, &[p]);
    Ok(())
}

/// Spec R2.4: Rename edits the name in the row; Enter keeps a name that is
/// not empty, refuses an empty one, and Escape keeps the old name.
fn rename(t: &mut Trial) -> anyhow::Result<()> {
    let e = explorer(t)?;
    let p = create(t, "before", Vec::new());
    let name = |t: &mut Trial| {
        let projects = projects_entity(t);
        t.app(|_, cx| projects.read(cx).get(p).map(|p| p.name.clone()))
    };
    let attempt = |t: &mut Trial, text: &str, key: &str| -> anyhow::Result<bool> {
        t.app(|window, cx| e.update(cx, |e, cx| e.start_rename(p, window, cx)));
        t.settle(100);
        let Some((_, input)) = t.app(|_, cx| e.read(cx).rename_input()) else { return Ok(false) };
        let text = text.to_string();
        t.app(|window, cx| input.update(cx, |input, cx| input.set_value(text, window, cx)));
        t.key(key)?;
        t.settle(100);
        Ok(t.app(|_, cx| e.read(cx).rename_input().is_none()))
    };
    let empty_done = attempt(t, "   ", "enter")?;
    let after_empty = name(t);
    let named_done = attempt(t, "after", "enter")?;
    let after_named = name(t);
    let escaped_done = attempt(t, "ignored", "escape")?;
    let after_escape = name(t);
    t.check(
        "projects.rename",
        AREA,
        "Rename edits the project's name in its row: Enter refuses an empty name and keeps a new one; Escape keeps the old name",
        Some(
            empty_done
                && after_empty.as_deref() == Some("before")
                && named_done
                && after_named.as_deref() == Some("after")
                && escaped_done
                && after_escape.as_deref() == Some("after"),
        ),
        json!({"after_empty": after_empty, "after_enter": after_named, "after_escape": after_escape,
               "ended": [empty_done, named_done, escaped_done]}),
    );
    remove_projects(t, &[p]);
    Ok(())
}

/// Spec R2.9: a link reveals its path in the focused session's project
/// when it holds the path, else in the first project holding it, under the
/// deepest item; a path in no project changes nothing.
fn reveal(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (src, scryne) = (base.join("src"), base.join("src/scryne"));
    let target = base.join("src/scryne/app/Cargo.toml");
    let e = explorer(t)?;
    let a = create(t, "A", vec![src.clone()]);
    let b = create(t, "B", vec![scryne.clone()]);
    let (key, shell) = shell_in(t, "reveal-shell", &scryne, b, false)?;
    t.focus_key(&key);
    let selected = |t: &mut Trial| t.app(|_, cx| e.read(cx).selected().map(|(p, path)| (p, path.to_path_buf())));
    let wait = |t: &mut Trial, project: ProjectId| {
        let (e, target) = (e.clone(), target.clone());
        t.wait_until(Duration::from_secs(5), move |t| {
            t.h.cx.read_entity(&e, |e, _| e.selected().is_some_and(|(p, path)| p == project && path == target))
        })
    };
    let tp = target.clone();
    t.with_ws(|ws, window, cx| ws.reveal_path(&tp, window, cx));
    let in_b = wait(t, b).is_some();
    let after_b = selected(t);
    let ekey =
        t.panels().into_iter().find(|i| i.kind == PanelKind::Explorer).map(|i| i.key.to_string()).unwrap_or_default();
    t.focus_key(&ekey);
    let tp = target.clone();
    t.with_ws(|ws, window, cx| ws.reveal_path(&tp, window, cx));
    let in_a = wait(t, a).is_some();
    let after_a = selected(t);
    let outside = base.join("nowhere.md");
    t.with_ws(|ws, window, cx| ws.reveal_path(&outside, window, cx));
    t.settle(100);
    let unchanged = selected(t) == after_a;
    let place_of =
        |sel: &Option<(ProjectId, std::path::PathBuf)>| sel.as_ref().map(|(p, path)| (*p, path.display().to_string()));
    t.check(
        "projects.reveal",
        AREA,
        "A reveal from a session of B selects the path under B's item; with no session focused, under the first project holding it (A); a path in no project changes nothing",
        Some(in_b && in_a && unchanged),
        json!({"a": a, "b": b, "from_session_of_b": place_of(&after_b), "from_the_panel": place_of(&after_a), "outside_unchanged": unchanged}),
    );
    exit(t, &shell);
    close_tab(t, &key)?;
    remove_projects(t, &[a, b]);
    Ok(())
}

/// Spec R2.6: a file row's menu copies its full path, or its path
/// relative to its item; the item's own row copies only the full path.
fn copy_path(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (item, target) = (base.join("src/scryne"), base.join("src/scryne/app/Cargo.toml"));
    let e = explorer(t)?;
    let p = create(t, "Copy", vec![item.clone()]);
    let (ti, tt) = (item.clone(), target.clone());
    let revealed = t.app(|_, cx| e.update(cx, |e, cx| e.reveal_in_item(p, &ti, &tt, cx)));
    t.settle(200);
    let paths_of = |t: &mut Trial, path: &Path| {
        let path = path.to_path_buf();
        t.app(|_, cx| {
            let e = e.read(cx);
            let place = match e.selected_key() {
                Some(RowKey::Node(place, at)) if *at == path => Some(*place),
                _ => None,
            };
            place.map(|place| e.row_paths(place, &path))
        })
    };
    let file = paths_of(t, &target);
    let ekey =
        t.panels().into_iter().find(|i| i.kind == PanelKind::Explorer).map(|i| i.key.to_string()).unwrap_or_default();
    t.focus_key(&ekey);
    let focus = t.app(|_, cx| e.read(cx).focus_handle(cx));
    let mut copied = Vec::new();
    for path in file.iter().flat_map(|(full, rel)| std::iter::once(full.clone()).chain(rel.clone())) {
        t.app(|window, cx| focus.dispatch_action(&CopyPath { path }, window, cx));
        t.settle(30);
        copied.push(t.app(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())).unwrap_or_default());
    }
    t.app(|_, cx| e.update(cx, |e, cx| e.select_path(&item, cx)));
    t.settle(30);
    let item_row = paths_of(t, &item);
    let want = [target.display().to_string(), "app/Cargo.toml".to_string()];
    t.check(
        "projects.copy-path",
        AREA,
        "A file row's menu copies its full path and its path relative to its item; the item's own row offers only the full path",
        Some(revealed && copied == want && item_row.as_ref().is_some_and(|(full, rel)| *full == item && rel.is_none())),
        json!({"revealed": revealed, "copied": copied, "item_row_relative": item_row.and_then(|(_, rel)| rel)}),
    );
    remove_projects(t, &[p]);
    Ok(())
}

/// Spec acceptance 1: two folders in a version 1 `workspace.json` and two
/// sessions in a layout with no projects start as one project; a relaunch
/// changes nothing.
fn migrate(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (alpha, beta) = (base.join("alpha"), base.join("beta"));
    let folders = base.join("workspace.json");
    let layout = base.join("layout.json");

    // An older layout with two sessions: the default one and a shell.
    let mut first = App2::open(&base.join("first-workspace.json"), &layout)?;
    let ws = first.ws.clone();
    first.h.update(first.w, |window, cx| {
        ws.update(cx, |ws, cx| {
            ws.new_terminal(bash_norc("second", &alpha, None, &[]), DockPlacement::Bottom, window, cx)
        })
    })?;
    first.h.settle(first.w, Duration::from_millis(300));
    let json = first.h.update(first.w, |_, cx| ws.read(cx).layout_json(cx))?;
    std::fs::write(&layout, without_projects(&json)?)?;
    drop(first);
    std::fs::write(
        &folders,
        serde_json::to_string_pretty(&json!({"version": 1, "open": [alpha, beta], "recent": [base.join("old")]}))?,
    )?;

    let mut second = App2::open(&folders, &layout)?;
    let projects = second.projects();
    let sessions = second.sessions();
    let terminals = second.h.update(second.w, |_, cx| {
        second.ws.read(cx).panels(cx).iter().filter(|p| p.kind == PanelKind::Terminal).count()
    })?;
    let want_items = vec![alpha.display().to_string(), beta.display().to_string()];
    let one = matches!(projects.as_slice(), [(_, name, items)] if name == "alpha" && *items == want_items);
    let id = projects.first().map(|p| p.0);
    let all_in = sessions.len() == 2 && sessions.values().all(|p| *p == id && id.is_some());
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&folders)?)?;
    let kept_recent = saved["version"] == 2 && saved["recent"] == json!([base.join("old")]);
    second.save_layout()?;
    let shot = {
        let file = "projects-migrate.png".to_string();
        second.h.screenshot(second.w, t.out.join(&file)).ok().map(|()| file)
    };
    drop(second);
    t.check_shot(
        "projects.migrate",
        AREA,
        "A version 1 workspace.json with two folders and a layout with two sessions start as one project named after the first folder, holding both folders and both sessions; the closed-folder list is kept",
        Some(one && all_in && terminals == 2 && kept_recent),
        json!({"projects": projects, "sessions": sessions, "terminals": terminals, "saved_version": saved["version"], "recent": saved["recent"]}),
        shot,
    );

    let mut third = App2::open(&folders, &layout)?;
    let again = third.projects();
    let sessions_again = third.sessions();
    drop(third);
    t.check(
        "projects.relaunch",
        AREA,
        "A relaunch keeps the project, its name and items, and each session in it",
        Some(one && again == projects && sessions_again == sessions),
        json!({"before": projects, "after": again, "sessions_before": sessions, "sessions_after": sessions_again}),
    );
    Ok(())
}

/// Expansion survives a relaunch without an explicit save: each place's
/// expanded folders (a folder in two projects expands per project), a
/// collapsed item root and a collapsed project. A folder deleted while
/// Scryne is closed is dropped.
fn expansion(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (src, scryne, app, dragon, x) = (
        base.join("src"),
        base.join("src/scryne"),
        base.join("src/scryne/app"),
        base.join("src/dragon-academy"),
        base.join("x"),
    );
    let folders = base.join("expansion-workspace.json");
    let layout = base.join("expansion-layout.json");
    _ = std::fs::remove_file(&layout);
    std::fs::write(
        &folders,
        serde_json::to_string_pretty(&json!({"version": 2, "next_id": 4, "projects": [
            {"id": 1, "name": "src", "items": [src]},
            {"id": 2, "name": "scryne", "items": [scryne]},
            {"id": 3, "name": "x", "items": [x]},
        ]}))?,
    )?;

    let mut first = App2::open(&folders, &layout)?;
    let e = explorer_of(&mut first)?;
    let step = |app: &mut App2, f: &dyn Fn(&mut ProjectsPanel, &mut Context<ProjectsPanel>)| -> anyhow::Result<()> {
        app.h.update(app.w, |_, cx| e.update(cx, |e, cx| f(e, cx)))?;
        app.h.settle(app.w, Duration::from_millis(300));
        Ok(())
    };
    step(&mut first, &|e, cx| e.set_expanded_in(1, &scryne, true, cx))?;
    step(&mut first, &|e, cx| e.set_expanded_in(1, &app, true, cx))?;
    step(&mut first, &|e, cx| e.set_expanded_in(1, &dragon, true, cx))?;
    step(&mut first, &|e, cx| e.set_expanded_in(2, &scryne, false, cx))?;
    step(&mut first, &|e, cx| e.set_project_expanded(3, false, cx))?;
    // Past the save's debounce; nothing saves explicitly.
    first.h.settle(first.w, Duration::from_millis(800));
    let before = first.h.update(first.w, |_, cx| e.read(cx).visible_paths())?;
    drop(first);
    let saved = std::fs::read_to_string(&layout).unwrap_or_default();
    let in_file = saved.contains("\"expanded\"") && saved.contains(&*app.to_string_lossy());
    std::fs::remove_dir(&dragon)?;

    let mut second = App2::open(&folders, &layout)?;
    second.h.settle(second.w, Duration::from_millis(600));
    let e = explorer_of(&mut second)?;
    let (src_open, scryne_in_1, app_in_1, scryne_in_2, x_project, after) = second.h.update(second.w, |_, cx| {
        let e = e.read(cx);
        (
            e.is_expanded_in(1, &src),
            e.is_expanded_in(1, &scryne),
            e.is_expanded_in(1, &app),
            e.is_expanded_in(2, &scryne),
            e.is_project_expanded(3),
            e.visible_paths(),
        )
    })?;
    let shot = {
        let file = "projects-expansion.png".to_string();
        second.h.screenshot(second.w, t.out.join(&file)).ok().map(|()| file)
    };
    drop(second);
    std::fs::create_dir_all(&dragon)?;
    let same = after == before.iter().filter(|p| **p != dragon).cloned().collect::<Vec<_>>();
    t.check_shot(
        "projects.expansion",
        AREA,
        "Expanded folders, a collapsed item and a collapsed project come back after a relaunch without an explicit save; a folder in two projects keeps each project's expansion; a folder deleted while closed is dropped",
        Some(in_file && src_open && scryne_in_1 && app_in_1 && !scryne_in_2 && !x_project && same && !after.contains(&dragon)),
        json!({"saved_without_asking": in_file, "src_expanded": src_open, "scryne_expanded_in_src": scryne_in_1, "app_expanded_in_src": app_in_1,
               "scryne_item_expanded": scryne_in_2, "x_project_expanded": x_project, "rows_match": same,
               "rows_before": before, "rows_after": after}),
        shot,
    );
    Ok(())
}

/// The Projects panel of `app`.
fn explorer_of(app: &mut App2) -> anyhow::Result<Entity<ProjectsPanel>> {
    let ws = app.ws.clone();
    app.h
        .update(app.w, |_, cx| {
            ws.read(cx).panels(cx).into_iter().find_map(|p| match p.entity {
                PanelEntity::Explorer(e) => Some(e),
                _ => None,
            })
        })?
        .context("the Projects panel")
}

/// Spec acceptance 5: `scryne PATH` selects PATH in the project holding it
/// as an item, and makes a project of its own for a path no project holds.
fn cli_path(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let (src, scryne, app, dragon, x) = (
        base.join("src"),
        base.join("src/scryne"),
        base.join("src/scryne/app"),
        base.join("src/dragon-academy"),
        base.join("x"),
    );
    let projects = t.read(|ws, _| ws.projects().clone());
    let (a, b) = t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            let a = p.create("A", vec![src.clone()]);
            let b = p.create("B", vec![scryne.clone(), app.clone(), dragon.clone()]);
            p.changed(cx);
            (a, b)
        })
    });
    t.settle(200);
    let explorer = t
        .panels()
        .into_iter()
        .find_map(|p| match p.entity {
            PanelEntity::Explorer(e) => Some(e),
            _ => None,
        })
        .context("explorer")?;
    let count = |t: &mut Trial| t.app(|_, cx| projects.read(cx).projects().len());
    let before = count(t);
    let got = t.with_ws(|ws, _, cx| ws.open_path_arg(&scryne, cx));
    t.settle(200);
    let selected = t.app(|_, cx| explorer.read(cx).selected().map(|(p, path)| (p, path.to_path_buf())));
    let in_b = got == b && selected == Some((b, scryne.clone())) && count(t) == before;

    let got_x = t.with_ws(|ws, _, cx| ws.open_path_arg(&x, cx));
    let shown = t.wait_until(Duration::from_secs(5), |t| {
        let e = explorer.clone();
        let x = x.clone();
        t.app(move |_, cx| e.read(cx).selected().is_some_and(|(_, path)| path == x))
    });
    let made = t.app(|_, cx| projects.read(cx).get(got_x).map(|p| (p.name.clone(), p.items.clone())));
    let made_ok =
        made.as_ref().is_some_and(|(name, items)| name == "x" && *items == [x.clone()]) && count(t) == before + 1;
    let shot = t.shot("projects-cli-path");
    t.check_shot(
        "projects.cli-path",
        AREA,
        "scryne PATH selects PATH in the project holding it as an item (B, not A whose folder holds it); a path in no project gets a project of its own named after it",
        Some(in_b && made_ok && shown.is_some()),
        json!({"a": a, "b": b, "got": got, "selected": selected.map(|(p, path)| (p, path.display().to_string())),
               "made": made, "selected_x_ms": ms_opt(shown)}),
        shot,
    );

    // Leave the fixture project alone, as later sections expect.
    t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            for id in [a, b, got_x] {
                p.remove(id);
            }
            p.changed(cx);
        });
    });
    t.settle(200);
    Ok(())
}

/// A resized window is saved with the layout without an explicit save, and
/// is what the next launch opens with.
fn window_size(t: &mut Trial, base: &Path) -> anyhow::Result<()> {
    let folders = base.join("window-workspace.json");
    let layout = base.join("window-layout.json");
    _ = std::fs::remove_file(&layout);
    std::fs::write(
        &folders,
        serde_json::to_string_pretty(&json!({"version": 2, "next_id": 2, "projects": [
            {"id": 1, "name": "src", "items": [base.join("src")]},
        ]}))?,
    )?;
    let mut app = App2::open(&folders, &layout)?;
    app.h.update(app.w, |window, cx| {
        window.resize(size(px(1000.), px(700.)));
        window.bounds_changed(cx);
    })?;
    // Past the save's debounce; nothing saves explicitly.
    app.h.settle(app.w, Duration::from_millis(800));
    drop(app);
    let saved = window_state::read(&layout);
    let opens_with = saved.map(|saved| saved.to_bounds(&[], size(px(760.), px(480.))));
    let pass = saved.is_some_and(|s| {
        (s.width - 1000.).abs() < 0.5 && (s.height - 700.).abs() < 0.5 && s.mode == WindowMode::Windowed
    }) && matches!(opens_with, Some(WindowBounds::Windowed(b)) if b.size == size(px(1000.), px(700.)));
    t.check(
        "projects.window-size",
        AREA,
        "A resized window is saved with the layout without an explicit save, and the next launch opens at that size",
        Some(pass),
        json!({"saved": saved.map(|s| json!({"width": s.width, "height": s.height, "mode": format!("{:?}", s.mode)})),
               "opens_with": format!("{opens_with:?}")}),
    );
    Ok(())
}
