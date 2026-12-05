//! Tests of the model and screen together: routing, focus, command targets,
//! the palette and menus, mouse, compact collapse and persistence.

use std::collections::BTreeMap;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_protocol::events::{Action, RowChange};

use super::*;
use crate::tui::model::fixtures::*;
use crate::tui::model::{Link, Update};
use crate::tui::parse_keys;

fn workspaces() -> Vec<Workspace> {
    let now = Instant::now();
    let mut alpha = Workspace::new("alpha", id("w1"), true);
    alpha.apply(
        Update::Snapshot(vec![
            project("p1", "atlas", &["r1"]),
            project("p2", "notes", &[]),
            root("r1", "/s/atlas", Some("g1")),
            repository("g1", "r1", [1, 0, 0, 0], 0),
            session("s1", Some("p1"), "running", "fixture agent"),
            attention("s1", "needsInput", true, true),
            session("s2", Some("p1"), "running", "build shell"),
            session("s3", Some("p2"), "running", "notes agent"),
            attention("s3", "idle", false, true),
        ]),
        now,
    );
    alpha.apply(
        Update::Repository {
            id: id("g1"),
            changes: Some(crate::tui::model::Changes {
                files: vec![crate::tui::model::ChangedFile {
                    path: "README.md".into(),
                    status: "modified".into(),
                    staged: true,
                    unstaged: false,
                }],
                truncated: false,
            }),
        },
        now,
    );
    alpha.apply(Update::Link(Link::Connected), now);
    let beta = Workspace::new("beta", id("w2"), false);
    vec![alpha, beta]
}

fn app() -> App {
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false);
    app.color = false;
    screen(&mut app, 160, 40);
    app
}

fn screen(app: &mut App, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer())
}

fn shown(app: &mut App) -> String {
    screen(app, 160, 40).join("\n")
}

fn press(app: &mut App, code: KeyCode) -> Vec<Effect> {
    app.key(plain(code))
}

/// Presses keys named as `--keys` names them.
fn keys(app: &mut App, names: &str) -> Vec<Effect> {
    parse_keys(names).unwrap().into_iter().flat_map(|key| app.key(key)).collect()
}

fn mouse(app: &mut App, kind: MouseEventKind, column: u16, row: u16) -> Vec<Effect> {
    app.mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE })
}

fn select_session(app: &mut App, session: &str) {
    app.nav.activate("alpha", &id(if session == "s3" { "p2" } else { "p1" }));
    app.nav.select(Key::Session("alpha".into(), id(if session == "s3" { "p2" } else { "p1" }), id(session)));
}

fn group_of(app: &App, resource: &Resource) -> Option<String> {
    app.panels.find(resource).and_then(|(tab, _)| app.panels.tab(tab)).map(|tab| tab.group.clone())
}

fn session_resource(session: &str) -> Resource {
    Resource::Session { workspace: "alpha".into(), session: session.into() }
}

fn only_persist(effects: &[Effect]) -> bool {
    effects.iter().all(|effect| *effect == Effect::Persist)
}

#[test]
fn the_default_layout_shows_both_workspaces_attention_and_the_input_destination() {
    let mut app = app();
    let rows = screen(&mut app, 160, 40);
    let all = rows.join("\n");
    assert!(all.contains("▶ Projects") && all.contains("Focus mode"), "{all}");
    assert!(all.contains("▾ alpha") && all.contains("▸ atlas") && all.contains("▾ beta  Connecting…"), "{all}");
    assert!(all.contains("? alpha · atlas · fixture agent"), "{all}");
    assert!(all.contains("Documents") && all.contains("Terminals") && all.contains("Agents"), "{all}");
    assert!(rows[39].starts_with("Input → Projects navigator"), "{}", rows[39]);
    assert!(rows[39].contains("Ctrl+K Commands") && rows[39].contains("F1 Palette"), "{}", rows[39]);
}

#[test]
fn opening_routes_by_type_regardless_of_focus_and_reveals_existing_panels() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
    assert_eq!(app.focus, "agents", "opening focuses the panel");
    // From the agents group, a shell routes to terminals and a file to documents.
    let target = Target {
        item: Item::Session { workspace: "alpha".into(), project: Some(id("p1")), session: id("s2") },
        tab: None,
        group: None,
    };
    app.invoke(Cmd::Open, target);
    assert_eq!(group_of(&app, &session_resource("s2")).as_deref(), Some("terminals"));
    let change =
        Item::Change { workspace: "alpha".into(), project: id("p1"), repository: id("g1"), path: "README.md".into() };
    app.focus = "agents".into();
    app.invoke(Cmd::Open, Target { item: change, tab: None, group: None });
    let file = Resource::File { workspace: "alpha".into(), path: "/s/atlas/README.md".into() };
    assert_eq!(group_of(&app, &file).as_deref(), Some("documents"));
    // Opening again reveals the one panel rather than adding another.
    let count = app.panels.tabs.len();
    select_session(&mut app, "s1");
    app.focus_group("projects");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.panels.tabs.len(), count);
    assert_eq!(app.focus, "agents");
}

#[test]
fn opening_an_attention_item_activates_its_project_and_opens_its_session() {
    let mut app = app();
    keys(&mut app, "ctrl+k,i,a");
    assert_eq!(app.focus, "attention");
    press(&mut app, KeyCode::Down);
    assert_eq!(app.nav.active, None, "highlighting activates nothing");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.nav.active, Some(("alpha".into(), id("p1"))));
    assert_eq!(app.nav.selected, Some(Key::Session("alpha".into(), id("p1"), id("s1"))));
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
    assert!(shown(&mut app).contains("Input → agent fixture agent · atlas · alpha"));
}

#[test]
fn switching_layouts_routes_whole_tabs_and_closing_never_ends_a_session() {
    let mut app = app();
    select_session(&mut app, "s2");
    press(&mut app, KeyCode::Enter);
    let tab = app.panels.find(&session_resource("s2")).unwrap().0;
    app.panels.add_view(tab, session_resource("s1"), true);
    assert_eq!(group_of(&app, &session_resource("s2")).as_deref(), Some("terminals"));
    app.focus_group("projects");
    let effects = keys(&mut app, "ctrl+k,w,l");
    assert!(only_persist(&effects));
    let effects = keys(&mut app, "s,h,a,r,e,d,enter");
    assert!(only_persist(&effects), "{effects:?}");
    assert_eq!(app.live.name, "shared-work");
    assert_eq!(group_of(&app, &session_resource("s2")).as_deref(), Some("work"));
    let moved = app.panels.tab(tab).unwrap();
    assert_eq!(
        (moved.views.len(), moved.stacked, moved.role),
        (2, true, Role::Terminal),
        "internal split and role kept"
    );
    // Closing views sends nothing to the daemon and the sessions stay.
    app.focus_group("work");
    assert!(only_persist(&keys(&mut app, "ctrl+w")));
    assert!(only_persist(&keys(&mut app, "ctrl+w")));
    assert!(app.panels.find(&session_resource("s2")).is_none() && app.panels.find(&session_resource("s1")).is_none());
    assert!(
        app.workspaces[0].row("session", &id("s1")).is_some() && app.workspaces[0].row("session", &id("s2")).is_some()
    );
}

#[test]
fn directional_focus_prefers_overlap_and_stops_at_the_edge() {
    let mut app = app();
    assert_eq!(app.focus, "projects");
    keys(&mut app, "ctrl+k,right");
    assert_eq!(app.focus, "terminals", "terminals overlaps projects most along the shared edge");
    keys(&mut app, "ctrl+k,up");
    assert_eq!(app.focus, "documents");
    keys(&mut app, "ctrl+k,right");
    assert_eq!(app.focus, "agents");
    keys(&mut app, "ctrl+k,right");
    assert_eq!(app.focus, "agents", "at the outer edge focus stays put");
    keys(&mut app, "ctrl+k,left");
    assert_eq!(app.focus, "documents");
    keys(&mut app, "ctrl+k,up");
    assert_eq!(app.focus, "documents");
    keys(&mut app, "ctrl+k,w,b");
    assert_eq!(app.focus, "agents", "previous view");
}

#[test]
fn group_cycling_wraps_in_layout_order_and_skips_hidden_areas() {
    let mut app = app();
    let mut order = Vec::new();
    for _ in 0..5 {
        keys(&mut app, "ctrl+k,tab");
        order.push(app.focus.clone());
    }
    assert_eq!(order, ["documents", "terminals", "agents", "attention", "projects"]);
    keys(&mut app, "f6");
    assert_eq!(app.focus, "documents");
    keys(&mut app, "shift+f6,ctrl+k,shift+tab");
    assert_eq!(app.focus, "attention", "backwards, wrapping");
    app.focus_group("agents");
    app.live.hidden.insert("terminals".into());
    screen(&mut app, 160, 40);
    keys(&mut app, "ctrl+k,shift+tab");
    assert_eq!(app.focus, "documents", "terminals is hidden");
}

#[test]
fn composite_views_take_directional_focus_and_group_cycling_restores_the_last_view() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    let tab = app.panels.find(&session_resource("s1")).unwrap().0;
    app.panels.add_view(tab, session_resource("s3"), false);
    screen(&mut app, 160, 40);
    assert_eq!(app.point().view, 1);
    keys(&mut app, "ctrl+k,left");
    assert_eq!((app.focus.as_str(), app.point().view), ("agents", 0), "the left view of the composite");
    keys(&mut app, "ctrl+k,left");
    assert_eq!(app.focus, "documents");
    keys(&mut app, "ctrl+k,tab");
    assert_eq!((app.focus.as_str(), app.point().view), ("terminals", 0));
    keys(&mut app, "ctrl+k,tab");
    assert_eq!((app.focus.as_str(), app.point().view), ("agents", 0), "the last focused view is restored");
}

#[test]
fn the_focus_picker_reaches_groups_and_views_by_name() {
    let mut app = app();
    keys(&mut app, "ctrl+k,w,f");
    assert!(matches!(&app.overlay, Some(Overlay::Picker(picker, _)) if picker.title == "Focus view"));
    keys(&mut app, "t,e,r,m,enter");
    assert_eq!(app.focus, "terminals");
    assert!(app.overlay.is_none());
}

#[test]
fn the_palette_matches_shows_keys_and_runs_with_the_captured_target() {
    let mut app = app();
    keys(&mut app, "ctrl+k,w,l,esc");
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "f1");
    let Some(Overlay::Picker(picker, target)) = &app.overlay else { panic!("no palette") };
    assert_eq!(app.breadcrumb(target), "alpha › atlas › fixture agent");
    assert_eq!(picker.current().unwrap().label, "Switch layout", "the most recent command first");
    keys(&mut app, "s,p,l,i,t,space,r,i,g,h,t");
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no palette") };
    assert_eq!(picker.labels()[0], "Split group right");
    assert_eq!(picker.current().unwrap().hint, "Ctrl+K w r");
    let all = shown(&mut app);
    assert!(all.contains("Target: alpha › atlas › fixture agent") && all.contains("Split group right"), "{all}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("split-1"));
    assert!(app.live.def.nodes["screen"].children.contains(&"split-1".to_string()));
}

#[test]
fn unavailable_commands_are_found_with_their_reason_and_never_run() {
    let mut app = app();
    keys(&mut app, "ctrl+shift+p,s,a,v,e");
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no palette") };
    assert_eq!(picker.current().unwrap().label, "Save");
    assert_eq!(picker.current().unwrap().disabled.as_deref(), Some("editing arrives in Phase 05"));
    press(&mut app, KeyCode::Enter);
    assert!(app.overlay.is_some(), "the palette stays open");
    assert_eq!(app.notice.as_deref(), Some("Save: editing arrives in Phase 05"));
    press(&mut app, KeyCode::Esc);
    // In the progressive menu, too: the menu stays with the reason.
    app.notice = None;
    keys(&mut app, "ctrl+k,f,s");
    assert_eq!(app.menu, Some(Menu::Category { category: super::super::commands::Category::Files, selected: 0 }));
    assert_eq!(app.notice.as_deref(), Some("Save: editing arrives in Phase 05"));
    keys(&mut app, "esc");
    app.notice = None;
    assert_eq!(keys(&mut app, "ctrl+s"), Vec::new(), "the direct binding says why, too");
    assert_eq!(app.notice.as_deref(), Some("Save: editing arrives in Phase 05"));
}

#[test]
fn a_target_that_vanishes_is_explained_never_replaced() {
    let mut app = app();
    select_session(&mut app, "s2");
    keys(&mut app, "ctrl+k,/");
    let Some(Overlay::Picker(_, target)) = &app.overlay else { panic!("no palette") };
    let captured = target.clone();
    // Background updates do not retarget the open palette...
    app.apply(Message {
        workspace: 0,
        update: Update::Changes(vec![RowChange {
            action: Action::Remove,
            kind: "session".into(),
            id: id("s2"),
            row: None,
        }]),
    });
    let Some(Overlay::Picker(_, target)) = &app.overlay else { panic!("no palette") };
    assert_eq!(*target, captured);
    // ...and running on the vanished session explains instead of opening another.
    keys(&mut app, "o,p,e,n,enter");
    assert!(
        app.notice.as_deref().is_some_and(|notice| notice.contains("is gone; choose the target again")),
        "{:?}",
        app.notice
    );
    assert_eq!(app.panels.tabs.len(), 2, "only Projects and Attention");
}

#[test]
fn ctrl_k_sequences_never_leak_and_ctrl_close_bracket_never_quits() {
    let mut app = app();
    let selected = app.nav.selected.clone();
    assert_eq!(keys(&mut app, "ctrl+k,z"), Vec::new());
    assert!(app.menu.is_some(), "an invalid continuation stays in the menu");
    assert_eq!(app.notice.as_deref(), Some("Ctrl+K z is not a command"));
    keys(&mut app, "esc");
    assert_eq!(app.menu, None);
    assert_eq!(app.nav.selected, selected, "nothing reached the navigator");
    keys(&mut app, "ctrl+k,ctrl+k");
    assert!(app.notice.as_deref().is_some_and(|notice| notice.contains("literal Ctrl+K")));
    assert_eq!(keys(&mut app, "ctrl+]"), Vec::new());
    assert_eq!(app.key(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::CONTROL)), Vec::new(), "legacy Ctrl+]");
    assert_eq!(keys(&mut app, "q"), Vec::new(), "no single-letter quit");
    assert_eq!(keys(&mut app, "ctrl+q"), [Effect::Quit]);
    assert_eq!(keys(&mut app, "ctrl+k,f,q")[0], Effect::Quit);
}

#[test]
fn the_menu_shows_its_hints_after_the_delay_and_names_the_target() {
    let mut app = app();
    app.nav.select(Key::Workspace("beta".into()));
    keys(&mut app, "ctrl+k");
    let all = shown(&mut app);
    assert!(all.contains("Ctrl+K …") && !all.contains("Arrows: move focus"), "{all}");
    assert!(app.wake_at().is_some());
    app.now += crate::tui::menus::HINT_DELAY;
    let all = shown(&mut app);
    assert!(all.contains("Arrows: move focus · Enter: browse commands") && all.contains("Target: beta"), "{all}");
    keys(&mut app, "w");
    let all = shown(&mut app);
    assert!(all.contains("r  Split group right") && all.contains("m  Move panel to group"), "{all}");
}

#[test]
fn right_click_opens_context_actions_for_the_row_without_moving_focus() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    app.focus_group("documents");
    screen(&mut app, 160, 40);
    let (rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::NavRow { key: Key::Session(_, _, s), .. } if s.as_str() == "s1"))
        .unwrap()
        .clone();
    let selected = app.nav.selected.clone();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), rect.x + 2, rect.y);
    assert_eq!(app.focus, "documents");
    assert_eq!(app.nav.selected, selected);
    let Some(Overlay::Context(menu)) = &app.overlay else { panic!("no context menu") };
    assert_eq!(app.breadcrumb(&menu.target), "alpha › atlas › fixture agent");
    assert_eq!(menu.commands[..2], [Cmd::Open, Cmd::EndSession]);
    let all = shown(&mut app);
    assert!(all.contains("End session  the prototype never ends sessions"), "{all}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
}

fn tab_hit(app: &App, resource: &Resource) -> Rect {
    let tab = app.panels.find(resource).unwrap().0;
    app.hits.iter().find(|(_, hit)| matches!(hit, Hit::Tab { tab: t, .. } if *t == tab)).unwrap().0
}

#[test]
fn dragging_a_tab_moves_it_or_splits_a_group_and_a_border_resizes() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    screen(&mut app, 160, 40);
    let tab = tab_hit(&app, &session_resource("s1"));
    let documents = app.arranged.rect("documents").unwrap();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), tab.x + 1, tab.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), documents.x + 5, documents.y + 5);
    assert!(shown(&mut app).contains("Drop: move to Documents"));
    let effects = mouse(&mut app, MouseEventKind::Up(MouseButton::Left), documents.x + 5, documents.y + 5);
    assert_eq!(effects, [Effect::Persist]);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("documents"));
    assert_eq!(app.panels.placement["session alpha s1"], "documents");
    // Onto the right edge of terminals: a new group there.
    screen(&mut app, 160, 40);
    let tab = tab_hit(&app, &session_resource("s1"));
    let terminals = app.arranged.rect("terminals").unwrap();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), tab.x + 1, tab.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), terminals.right() - 2, terminals.y + 2);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), terminals.right() - 2, terminals.y + 2);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("split-1"));
    // The navigation border: drag it right.
    screen(&mut app, 160, 40);
    let projects = app.arranged.rect("projects").unwrap();
    let border = projects.right() - 1;
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), border, projects.y + 3);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), border + 6, projects.y + 3);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), border + 6, projects.y + 3);
    screen(&mut app, 160, 40);
    assert_eq!(app.arranged.rect("projects").unwrap().width, projects.width + 6);
}

#[test]
fn every_drag_has_a_keyboard_equivalent() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    // Move panel to group: the destination chooser.
    keys(&mut app, "ctrl+k,w,m,m,o,v,e,space,t,o,space,d,o,c,enter");
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("documents"));
    // Split group down, on the focused tab.
    keys(&mut app, "ctrl+k,w,d");
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("split-1"));
    assert_eq!(app.live.def.nodes["center"].children, ["documents", "split-1", "terminals"]);
    // Resize split: arrows move the focused group's boundary; Esc undoes.
    app.focus_group("projects");
    let before = app.arranged.rect("projects").unwrap().width;
    keys(&mut app, "ctrl+k,w,s,right,right");
    assert_eq!(app.arranged.rect("projects").unwrap().width, before + 4);
    keys(&mut app, "esc");
    assert_eq!(app.arranged.rect("projects").unwrap().width, before);
    let effects = keys(&mut app, "ctrl+k,w,s,right,enter");
    assert!(effects.contains(&Effect::Persist));
    assert_eq!(app.arranged.rect("projects").unwrap().width, before + 2);
}

#[test]
fn an_emptied_split_group_goes_away_and_a_configured_one_stays() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "ctrl+k,w,r");
    assert_eq!(app.focus, "split-1");
    keys(&mut app, "ctrl+w");
    assert!(!app.live.is_group("split-1"));
    assert!(app.live.is_group("agents"));
    assert!(app.workspaces[0].row("session", &id("s1")).is_some());
}

#[test]
fn focus_mode_shows_each_projects_tabs_and_keeps_global_panels() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    select_session(&mut app, "s3");
    app.focus_group("projects");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.nav.active, Some(("alpha".into(), id("p2"))));
    let agents_title = |app: &mut App| {
        let rows = screen(app, 160, 40);
        rows.iter().find(|row| row.contains(" Agents ")).cloned().unwrap()
    };
    let title = agents_title(&mut app);
    assert!(title.contains(" notes agent ") && !title.contains(" fixture agent "), "{title}");
    app.nav.activate("alpha", &id("p1"));
    let title = agents_title(&mut app);
    assert!(title.contains(" fixture agent ") && !title.contains(" notes agent "), "{title}");
    let all = shown(&mut app);
    assert!(all.contains("Projects") && all.contains("Attention"));
    keys(&mut app, "ctrl+k,p,f");
    let title = agents_title(&mut app);
    assert!(title.contains(" fixture agent ") && title.contains(" notes agent "), "Focus mode off shows both: {title}");
}

#[test]
fn compact_collapse_hides_navigation_keeps_attention_reachable_and_restores() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    let rows = screen(&mut app, 80, 24);
    let status = rows.last().unwrap();
    assert!(status.contains("Compact: navigation hidden"), "{status}");
    assert!(status.contains("? 1 need you"), "the attention indicator: {status}");
    assert!(app.arranged.rect("projects").is_none());
    // The focus picker still reaches the hidden Projects; focusing it shows it.
    keys(&mut app, "ctrl+k,w,f,p,r,o,j,e,c,t,s,enter");
    screen(&mut app, 80, 24);
    assert_eq!(app.focus, "projects");
    assert!(app.arranged.rect("projects").is_some());
    // Space returns: everything is back, the saved layout untouched.
    let before = app.live.def.clone();
    screen(&mut app, 160, 40);
    assert_eq!(app.arranged.groups.len(), 5);
    assert_eq!(app.live.def, before);
    assert_eq!(screen(&mut app, 12, 4)[0], "Terminal too");
}

#[test]
fn hiding_an_area_is_kept_until_shown_again() {
    let mut app = app();
    keys(&mut app, "ctrl+k,w,h,t,e,r,m,enter");
    assert!(app.live.hidden.contains("terminals"));
    screen(&mut app, 200, 50);
    assert!(app.arranged.rect("terminals").is_none(), "a manual collapse survives space");
    keys(&mut app, "ctrl+k,w,e");
    screen(&mut app, 200, 50);
    assert!(app.arranged.rect("terminals").is_some());
}

#[test]
fn restart_restores_placement_open_tabs_and_disclosure_and_keeps_closed_tabs_closed() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "ctrl+k,w,m,m,o,v,e,space,t,o,space,d,o,c,enter");
    select_session(&mut app, "s2");
    app.focus_group("projects");
    press(&mut app, KeyCode::Enter);
    app.nav.collapsed_workspaces.insert("beta".into());
    // Close s1's tab explicitly; s2's stays open.
    app.focus_group("documents");
    keys(&mut app, "ctrl+w");
    let state = app.state();
    let text = crate::tui::persist::to_text(&state).unwrap();
    let state: crate::tui::persist::State = toml::from_str(&text).unwrap();

    let mut again = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false);
    again.configure(Layouts::built_in(), Some(state));
    assert_eq!(again.nav.active, Some(("alpha".into(), id("p1"))));
    assert!(again.nav.collapsed_workspaces.contains("beta"));
    assert!(again.panels.find(&session_resource("s1")).is_none(), "explicitly closed stays closed");
    assert_eq!(group_of(&again, &session_resource("s2")).as_deref(), Some("terminals"));
    // Reopening s1 returns it to where it was moved.
    select_session(&mut again, "s1");
    again.focus_group("projects");
    press(&mut again, KeyCode::Enter);
    assert_eq!(group_of(&again, &session_resource("s1")).as_deref(), Some("documents"));
    // An explicit layout switch forgets that placement.
    again.switch_layout("documents-centered");
    again.close_view(again.panels.find(&session_resource("s1")).unwrap().0, true);
    select_session(&mut again, "s1");
    again.focus_group("projects");
    press(&mut again, KeyCode::Enter);
    assert_eq!(group_of(&again, &session_resource("s1")).as_deref(), Some("agents"));
}

#[test]
fn a_restored_view_of_a_session_that_is_gone_stays_and_relaunches_nothing() {
    let mut app = app();
    let tab = app.panels.open("agents", Role::Agent, None, session_resource("s9"));
    app.focus_group("agents");
    assert_eq!(app.point().tab, Some(tab));
    let all = shown(&mut app);
    assert!(all.contains("Not among alpha's sessions now") && all.contains("Nothing is relaunched"), "{all}");
}

#[test]
fn the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands() {
    let mut app = App::new(Vec::new(), GlyphSet::Nerd, BTreeMap::new(), true);
    let all = screen(&mut app, 120, 20).join("\n");
    assert!(all.contains("Glyph check") && all.contains("2 unicode  |±|?|✗|●|◇|↻|◌|⊘|◆|❯|▸|·|"), "{all}");
    assert_eq!(press(&mut app, KeyCode::Esc), [Effect::SaveGlyphs(GlyphSet::Nerd)]);
    assert!(screen(&mut app, 120, 20).join("\n").contains("No workspaces."));
    keys(&mut app, "ctrl+k,?,g,3");
    assert_eq!(press(&mut app, KeyCode::Enter), [Effect::SaveGlyphs(GlyphSet::Ascii)]);
    keys(&mut app, "ctrl+k,?,k");
    let all = screen(&mut app, 160, 60).join("\n");
    assert!(all.contains("Ctrl+K Ctrl+K sends one literal Ctrl+K"), "{all}");
    assert!(all.contains("Ctrl+K w c · Ctrl+W") && all.contains("Close view"), "{all}");
}

#[test]
fn reconnect_targets_the_selected_workspace() {
    let mut app = app();
    app.nav.select(Key::Workspace("beta".into()));
    assert_eq!(keys(&mut app, "ctrl+k,p,r")[0], Effect::Reconnect(Some(1)));
    assert_eq!(keys(&mut app, "ctrl+k,p,c")[0], Effect::Reconnect(None));
}
