//! Tests of the model and screen together: routing, focus, command targets,
//! the palette and menus, mouse, compact collapse and persistence.

use std::collections::BTreeMap;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_protocol::events::{Action, RowChange};

use super::*;
use crate::tui::commands::Target;
use crate::tui::menus::Row;
use crate::tui::model::fixtures::*;
use crate::tui::model::{Link, Update};
use crate::tui::panels::Resource;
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
            profile("fa", "fixture agent", true),
            launched(session("s1", Some("p1"), "running", "fixture agent"), "fa"),
            attention("s1", "needsInput", true, true),
            session("s2", Some("p1"), "running", "build shell"),
            launched(session("s3", Some("p2"), "running", "notes agent"), "fa"),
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
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, false);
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

/// What a menu row labelled `label` shows after the label: its key.
fn key_after(all: &str, label: &str) -> String {
    let line = all.lines().find(|line| line.contains(&format!("{label} "))).unwrap_or_default();
    let rest = line.split_once(&format!("{label} ")).map_or("", |(_, rest)| rest);
    rest.trim_start().split("  ").next().unwrap_or_default().trim_end().to_string()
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
    app.nav.select(Key::Session("alpha".into(), Some(id(if session == "s3" { "p2" } else { "p1" })), id(session)));
}

fn group_of(app: &App, resource: &Resource) -> Option<String> {
    app.panels.find(resource).and_then(|tab| app.panels.tab(tab)).map(|tab| tab.group.clone())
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
    assert!(rows[0].starts_with(" Attention") && all.contains(" Projects ") && all.contains("Focus mode"), "{all}");
    assert!(all.contains("▣ alpha") && all.contains("▸ ◇ atlas") && all.contains("local ●"), "{all}");
    assert!(all.contains("▣ beta") && all.contains("ssh ◌") && all.contains("Projects not yet known"), "{all}");
    assert!(all.contains("? alpha · atlas · fixtur…  input"), "the state at the right: {all}");
    assert!(all.contains("Documents") && all.contains("Terminals") && all.contains("Agents"), "{all}");
    assert!(rows[39].starts_with(" Input → Projects navigator"), "{}", rows[39]);
    assert!(rows[39].ends_with(" Ctrl+K  Commands   Ctrl+P  Palette"), "{}", rows[39]);
}

#[test]
fn the_screen_draws_through_roles_the_same_with_and_without_colour() {
    use crate::tui::style::Role as Paint;
    let draw = |color: bool| {
        let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, color);
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        (app, terminal.backend().buffer().clone())
    };
    let (colored, shown) = draw(true);
    let (mono, plain) = draw(false);
    assert_eq!(text(&shown), text(&plain), "colour changes no text or layout");
    let blank = ratatui::buffer::Cell::default();
    let coloured: Vec<&ratatui::buffer::Cell> =
        plain.content().iter().filter(|cell| cell.fg != blank.fg || cell.bg != blank.bg).collect();
    assert!(coloured.is_empty(), "under NO_COLOR every cell keeps the terminal's colours: {:?}", coloured.first());
    assert!(shown.content().iter().any(|cell| cell.fg != blank.fg), "with colour, some roles colour their cells");
    // The focused group's title, the navigator's, is drawn in title.focused,
    // whatever the colour.
    for (app, buf) in [(&colored, &shown), (&mono, &plain)] {
        let focus = app.focus().to_string();
        let selected = app.selected_tab(&focus).map(|tab| tab.id);
        let (rect, _) = app
            .hits()
            .iter()
            .find(|(_, hit)| matches!(hit, Hit::Tab { group, tab } if *group == focus && Some(*tab) == selected))
            .cloned()
            .expect("the focused group's title");
        let cell = &buf[(rect.x + 1, rect.y)];
        let role = app.styles().of(Paint::TitleFocused);
        assert_eq!(role.fg.unwrap_or_default(), cell.fg);
        assert!(cell.modifier.contains(role.add_modifier), "{cell:?} holds {role:?}");
        // An unfocused panel's title row names it in text.muted.
        let (rect, _) = app
            .hits()
            .iter()
            .find(|(_, hit)| matches!(hit, Hit::Tab { group, .. } if group == "attention"))
            .cloned()
            .expect("Attention's title");
        let cell = &buf[(rect.x, rect.y)];
        let muted = app.styles().of(Paint::TextMuted);
        assert_eq!((muted.fg.unwrap_or_default(), muted.add_modifier), (cell.fg, cell.modifier), "{cell:?}");
    }
}

#[test]
fn a_theme_changes_colours_only_and_draws_on_its_surface() {
    use crate::tui::style::{self, Role as Paint};
    let draw = |theme: Option<&str>, color: bool| {
        let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, color);
        if let Some(name) = theme {
            app.set_theme(style::built_in(name).unwrap());
        }
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        (app, terminal.backend().buffer().clone())
    };
    let (_, plain) = draw(None, true);
    for name in ["tokyo-night", "catppuccin-latte", "high-contrast"] {
        let (app, shown) = draw(Some(name), true);
        assert_eq!(app.styles().theme().name(), name);
        assert_eq!(text(&shown), text(&plain), "{name} changes no text or layout");
        let surface = app.styles().of(Paint::Surface).bg.expect("an RGB surface");
        let bare = shown.content().iter().filter(|cell| cell.bg == ratatui::style::Color::Reset).count();
        assert_eq!(bare, 0, "{name}: every cell has a background");
        assert!(shown.content().iter().any(|cell| cell.bg == surface), "{name} draws on its surface");
        let (_, mono) = draw(Some(name), false);
        let blank = ratatui::buffer::Cell::default();
        assert!(
            mono.content().iter().all(|cell| cell.fg == blank.fg && cell.bg == blank.bg),
            "{name} under NO_COLOR draws no colour"
        );
    }
}

/// The name of the theme the screen is drawn with.
fn theme_of(app: &App) -> &str {
    app.styles().theme().name()
}

#[test]
fn theme_previews_the_selection_escape_restores_and_enter_keeps_it_changing_no_text() {
    use crate::tui::style::{Catalogue, Overrides};
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    let broken = ("broken".to_string(), "themes/broken.toml".to_string(), Ok("[roles]\nnope = {}\n".to_string()));
    let dusk = ("dusk".to_string(), "themes/dusk.toml".to_string(), Ok("extends = \"tokyo-night\"\n".to_string()));
    app.set_themes(Catalogue::from_files(vec![broken, dusk], Overrides::default()));
    let before = screen(&mut app, 160, 40);
    keys(&mut app, "ctrl+k,w,t");
    let all = shown(&mut app);
    assert!(all.contains("› terminal  built-in · current") && all.contains("dusk  themes/dusk.toml"), "{all}");
    assert!(all.contains("broken  themes/broken.toml") && !all.contains("is not a role"), "no reason beside it: {all}");
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no picker") };
    let broken = picker.labels().iter().position(|label| *label == "broken").unwrap();
    assert!(picker.whole(broken).unwrap().contains("line 2: \"nope\" is not a role"), "the status line's");
    // Each step previews; Escape restores the theme in use and writes nothing.
    assert_eq!(press(&mut app, KeyCode::Down), [], "a preview writes nothing");
    assert_eq!(theme_of(&app), "tokyo-night");
    press(&mut app, KeyCode::Down);
    assert_eq!(theme_of(&app), "catppuccin-latte");
    assert_eq!(press(&mut app, KeyCode::Esc), []);
    assert_eq!((theme_of(&app), app.overlay().is_none()), ("terminal", true));
    // Typing filters, and the match previews; Enter keeps it and writes it.
    keys(&mut app, "ctrl+k,w,t");
    keys(&mut app, "d,u,s,k");
    assert_eq!(theme_of(&app), "dusk");
    assert_eq!(press(&mut app, KeyCode::Enter), [Effect::SaveTheme("dusk".into())]);
    assert_eq!((theme_of(&app), app.overlay().is_none()), ("dusk", true));
    assert_eq!(screen(&mut app, 160, 40), before, "a theme changes no text or layout");
    // A theme with a problem is not previewed, and Enter tells its line.
    keys(&mut app, "ctrl+k,w,t");
    assert!(shown(&mut app).contains("› dusk  themes/dusk.toml · current"));
    keys(&mut app, "b,r,o,k");
    assert_eq!(theme_of(&app), "dusk", "the theme in use stays");
    assert_eq!(press(&mut app, KeyCode::Enter), []);
    let notice = app.notice().unwrap_or_default().to_string();
    assert!(notice.contains("themes/broken.toml line 2: \"nope\" is not a role"), "{notice}");
    assert!(matches!(app.overlay(), Some(Overlay::Picker(..))), "the picker stays open");
    // Closing it any other way restores too: Ctrl+K, or a click outside.
    keys(&mut app, "backspace,backspace,backspace,backspace,down,down");
    assert_eq!(theme_of(&app), "catppuccin-latte");
    keys(&mut app, "ctrl+k");
    assert_eq!(theme_of(&app), "dusk");
    keys(&mut app, "esc,ctrl+k,w,t,up,up");
    assert_eq!(theme_of(&app), "high-contrast");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 0, 0);
    assert_eq!((theme_of(&app), app.overlay().is_none()), ("dusk", true));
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
    assert_eq!(app.nav.selected, Some(Key::Session("alpha".into(), Some(id("p1")), id("s1"))));
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
    assert!(shown(&mut app).contains("Input → agent fixture agent · atlas · alpha"));
}

#[test]
fn switching_layouts_routes_whole_tabs_and_closing_never_ends_a_session() {
    let mut app = app();
    select_session(&mut app, "s2");
    press(&mut app, KeyCode::Enter);
    let tab = app.panels.find(&session_resource("s2")).unwrap();
    assert_eq!(group_of(&app, &session_resource("s2")).as_deref(), Some("terminals"));
    app.focus_group("projects");
    let effects = keys(&mut app, "ctrl+k,w,l");
    assert!(only_persist(&effects));
    let effects = keys(&mut app, "s,h,a,r,e,d,enter");
    assert!(only_persist(&effects), "{effects:?}");
    assert_eq!(app.live.name, "shared-work");
    assert_eq!(group_of(&app, &session_resource("s2")).as_deref(), Some("work"));
    let moved = app.panels.tab(tab).unwrap();
    assert_eq!((&moved.view, moved.role), (&session_resource("s2"), Role::Terminal), "its view and role kept");
    // Closing the view sends nothing to the daemon and the session stays.
    app.focus_group("work");
    assert!(only_persist(&keys(&mut app, "ctrl+w")));
    assert!(app.panels.find(&session_resource("s2")).is_none());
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
    app.hide_area("terminals");
    screen(&mut app, 160, 40);
    keys(&mut app, "ctrl+k,shift+tab");
    assert_eq!(app.focus, "documents", "terminals is hidden");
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
    assert_eq!(picker.current().unwrap().label, "Switch layout…", "the most recent command first");
    keys(&mut app, "s,p,l,i,t,space,r,i,g,h,t");
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no palette") };
    assert_eq!(picker.labels()[0], "Split right");
    assert_eq!(picker.current().unwrap().hint, "Ctrl+K w r");
    let all = shown(&mut app);
    assert!(all.contains("Target: alpha › atlas › fixture agent") && all.contains("Split right"), "{all}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("split-1"));
    assert!(app.live.def.nodes["screen"].children.contains(&"split-1".to_string()));
}

#[test]
fn unavailable_commands_are_found_with_their_reason_and_never_run() {
    let mut app = app();
    keys(&mut app, "ctrl+shift+p,c,o,p,y,space,s,e,t,t,i,n,g,s,space,e,n,t,r,y");
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no palette") };
    assert_eq!(picker.current().unwrap().label, "Copy settings entry");
    let reason = "choose a profile first: right-click it in New agent here or New shell here";
    assert_eq!(picker.current().unwrap().disabled.as_deref(), Some(reason));
    press(&mut app, KeyCode::Enter);
    assert!(app.overlay.is_some(), "the palette stays open");
    assert_eq!(app.notice, Some(format!("Copy settings entry: {reason}")));
    press(&mut app, KeyCode::Esc);
    // In the progressive menu, too: the menu stays with the reason.
    app.notice = None;
    keys(&mut app, "ctrl+k,a,y");
    assert!(
        matches!(app.menu, Some(Menu::Category { category: super::super::commands::Category::Agents, .. })),
        "{:?}",
        app.menu
    );
    assert_eq!(app.notice, Some(format!("Copy settings entry: {reason}")));
    keys(&mut app, "esc");
    app.notice = None;
    assert_eq!(keys(&mut app, "ctrl+s"), Vec::new(), "the direct binding says why, too");
    assert_eq!(app.notice.as_deref(), Some("Save: select an open document first"));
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
        generation: 0,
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
    assert_eq!(app.menu, None, "an invalid continuation closes the menu");
    assert_eq!(app.notice.as_deref(), Some("Ctrl+K z is not a command"), "its notice shown");
    assert!(shown(&mut app).contains("Ctrl+K z is not a command"));
    assert_eq!(app.nav.selected, selected, "nothing reached the navigator");
    keys(&mut app, "ctrl+k");
    assert!(matches!(app.menu, Some(Menu::Pending { .. })), "the next Ctrl+K starts afresh");
    keys(&mut app, "esc");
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
    let status = all.lines().last().unwrap();
    assert!(status.contains("Arrows: move focus · Enter: browse commands"), "the hints are the status line's: {all}");
    assert!(all.contains("Target: beta"), "{all}");
    keys(&mut app, "w");
    let all = shown(&mut app);
    assert_eq!(key_after(&all, " Split right"), "r", "{all}");
    assert_eq!(key_after(&all, " Move panel to group"), "m", "{all}");
    // The selected row says what it does, then come the category's hints.
    let status = screen(&mut app, 220, 40)[39].clone();
    let said = format!("   {}   ↑↓ choose · Enter run · Backspace up", Cmd::SwitchLayout.meta().about);
    assert!(status.contains(&said), "{status}");
    let above: Vec<&str> = all.lines().take(39).collect();
    assert!(above.iter().all(|line| !line.contains("Backspace up")), "no hints at the menu's foot: {all}");
}

#[test]
fn right_click_selects_the_row_under_the_pointer_then_opens_its_context_actions() {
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
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), rect.x + 2, rect.y);
    assert_eq!(app.focus, "projects", "as a click would, before the menu opens");
    assert_eq!(app.nav.selected, Some(Key::Session("alpha".into(), Some(id("p1")), id("s1"))));
    let Some(Overlay::Context(menu)) = &app.overlay else { panic!("no context menu") };
    assert_eq!(app.breadcrumb(&menu.target), "alpha › atlas › fixture agent");
    assert_eq!(
        menu.commands(),
        [
            Cmd::Copy,
            Cmd::Open,
            Cmd::RenameSession,
            Cmd::MoveSession,
            Cmd::ScrollHistory,
            Cmd::EndSession,
            Cmd::ResumeSession,
            Cmd::RemoveSession
        ]
    );
    assert_eq!(menu.entries[1], crate::tui::menus::Entry::Separator, "Copy is a group of its own");
    assert_eq!(menu.entries[6], crate::tui::menus::Entry::Separator, "End begins a group");
    assert_eq!(menu.entries.last(), Some(&crate::tui::menus::Entry::More));
    let all = shown(&mut app);
    assert!(all.contains(" Resume agent or shell ") && !all.contains("it is still running"), "{all}");
    // A refused entry keeps the menu open, its reason in the status line.
    let (resume, _) = app.hits.iter().find(|(_, hit)| *hit == Hit::Context(Cmd::ResumeSession)).unwrap().clone();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), resume.x + 1, resume.y);
    assert!(matches!(app.overlay, Some(Overlay::Context(_))), "the menu stays");
    let notice = app.notice.as_deref();
    assert!(notice.is_some_and(|notice| notice.starts_with("Resume agent or shell: ")), "{notice:?}");
    assert!(screen(&mut app, 160, 40)[39].contains("it is still running"), "the hovered row's reason");
    press(&mut app, KeyCode::Enter);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
}

fn tab_hit(app: &App, resource: &Resource) -> Rect {
    let tab = app.panels.find(resource).unwrap();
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
    // The navigation divider: drag it right.
    screen(&mut app, 160, 40);
    let projects = app.arranged.rect("projects").unwrap();
    let border = projects.right();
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
        rows.iter().find(|row| row.ends_with(" Agents")).cloned().unwrap()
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

/// Spec Structure 7: in Focus mode, ← on the active project selects its
/// workspace band and never collapses the project; with Focus mode off,
/// ← collapses it.
#[test]
fn left_on_the_active_project_in_focus_mode_selects_its_band() {
    let mut app = app();
    assert!(app.nav.focus_mode, "Focus mode starts enabled");
    app.activate_project("alpha", &id("p1"));
    app.focus_group("projects");
    app.select_row(Key::Project("alpha".into(), id("p1")));
    press(&mut app, KeyCode::Left);
    assert_eq!(app.nav.selected, Some(Key::Workspace("alpha".into())));
    assert!(app.nav.is_expanded("alpha", &id("p1")), "the project stays expanded");
    assert!(shown(&mut app).contains("▾ ◇ atlas"));

    keys(&mut app, "ctrl+k,p,f");
    assert!(!app.nav.focus_mode);
    app.select_row(Key::Project("alpha".into(), id("p1")));
    press(&mut app, KeyCode::Left);
    assert_eq!(app.nav.selected, Some(Key::Project("alpha".into(), id("p1"))), "the selection stays");
    assert!(!app.nav.is_expanded("alpha", &id("p1")), "outside Focus mode the project collapses");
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
fn a_long_status_line_ends_in_an_ellipsis_a_cell_before_the_indicators() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    let cut = |app: &mut App| {
        let rows = screen(app, 80, 24);
        let status = rows.last().unwrap().clone();
        let at = status.find("Compact: navigation hidden").unwrap_or_else(|| panic!("the indicator: {status}"));
        assert!(status[..at].ends_with("… "), "cut with … and a cell before the indicator: {status:?}");
        status
    };
    let status = cut(&mut app);
    assert!(status.starts_with(" Input → agent fixture agent "), "the long target itself is cut: {status:?}");
    app.notify("Theme: dusk is not applied: themes/dusk.toml line 3: unknown role text.loud");
    let status = cut(&mut app);
    assert!(status.starts_with(" Theme: dusk"), "a notice before the target: {status:?}");
}

/// 017 Phase 18 (spec Scrollbars 7): a notice's path keeps its end in the
/// status line, a daemon's reason holding a path too.
#[test]
fn a_notice_holding_a_path_keeps_the_paths_end_in_the_status_line() {
    let mut app = app();
    let path = "/s/atlas/documents/drafts/archive/2026/december/meeting-notes.md";
    app.notify(format!("Moved meeting-notes.md to {path}"));
    let status = screen(&mut app, 80, 24).last().unwrap().clone();
    assert!(status.contains("Moved meeting-notes.md to …/") && status.contains("/meeting-notes.md ·"), "{status:?}");
    app.notify(format!("Not saved: cannot write {path}: permission denied"));
    let status = screen(&mut app, 80, 24).last().unwrap().clone();
    assert!(status.contains("Not saved: cannot write …/") && status.contains("/meeting-notes.md: perm"), "{status:?}");
}

/// 017 Phase 18: a file under two roots; Copy relative path offers a path
/// relative to each.
fn copy_relative_path_picker() -> App {
    let mut app = app();
    let roots = vec![
        put(root("r2", "/s/atlas/documents/drafts/archive/2026", None)),
        put(project("p1", "atlas", &["r1", "r2"])),
    ];
    app.apply(Message { workspace: 0, generation: 0, update: Update::Changes(roots) });
    let file = Item::File {
        workspace: "alpha".into(),
        path: "/s/atlas/documents/drafts/archive/2026/december/meeting-notes.md".into(),
    };
    app.invoke(Cmd::CopyRelativePath, Target { item: file, ..Target::none() });
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.choices.len(), 2, "{:?}", picker.labels());
    app
}

/// 017 Phase 18: a picker's paths keep their end: its rows' labels, its
/// target, and the status line's target and selected row.
#[test]
fn a_pickers_rows_target_and_status_line_keep_their_paths_end() {
    let mut app = copy_relative_path_picker();
    let rows = screen(&mut app, 44, 24);
    let all = rows.join("\n");
    let row = rows.iter().find(|row| row.contains("› …/")).unwrap_or_else(|| panic!("a cut label: {all}"));
    assert!(row.trim_end().trim_end_matches('│').trim_end().ends_with("/december/meeting-notes.md"), "{all}");
    let target = rows.iter().find(|row| row.contains("Target: ")).unwrap_or_else(|| panic!("{all}"));
    assert!(target.contains("Target: …") && target.trim_end().ends_with("/meeting-notes.md"), "{target:?}");
    // The target's breadcrumb, then the selected row's name: its label's
    // path keeps its end, and so does its detail's.
    let status = screen(&mut app, 100, 24).last().unwrap().clone();
    assert!(status.contains("target …") && status.contains("-notes.md "), "{status:?}");
    let status = screen(&mut app, 180, 24).last().unwrap().clone();
    assert!(status.contains("   …/") && status.contains("/meeting-notes.md  relative to /s/atlas"), "{status:?}");
}

#[test]
fn hiding_an_area_is_kept_until_shown_again() {
    let mut app = app();
    keys(&mut app, "ctrl+k,w,h,t,e,r,m,enter");
    assert!(app.hidden_areas().contains("terminals"));
    screen(&mut app, 200, 50);
    assert!(app.arranged.rect("terminals").is_none(), "a manual collapse survives space");
    keys(&mut app, "ctrl+k,w,e");
    screen(&mut app, 200, 50);
    assert!(app.arranged.rect("terminals").is_some());
}

fn file_resource(path: &str) -> Resource {
    Resource::File { workspace: "alpha".into(), path: path.into() }
}

fn groups_shown(app: &App) -> Vec<&str> {
    app.arranged.groups.iter().map(|(group, _)| group.as_str()).collect()
}

#[test]
fn join_puts_the_tabs_after_the_neighbours_and_focuses_it() {
    let mut app = app();
    let d1 = app.panels.open("documents", Role::Document, None, file_resource("/s/atlas/a.md"));
    let d2 = app.panels.open("documents", Role::Document, None, file_resource("/s/atlas/b.md"));
    let t1 = app.panels.open("terminals", Role::Terminal, None, session_resource("s2"));
    let t2 = app.panels.open("terminals", Role::Terminal, None, session_resource("s9"));
    app.panels.placement.insert("file alpha /s/atlas/c.md".into(), "terminals".into());
    app.set_focus(Point { group: "terminals".into(), tab: Some(t2) });
    app.join();
    assert_eq!(app.point(), Point { group: "documents".into(), tab: Some(t2) }, "focus follows its tab");
    let order: Vec<u64> = app.panels.shown("documents", &app.filter()).map(|tab| tab.id).collect();
    assert_eq!(order, [d1, d2, t1, t2], "in order after the neighbour's");
    assert!(!app.live.is_group("terminals"));
    assert_eq!(app.panels.placement["file alpha /s/atlas/c.md"], "documents");
    let request = crate::tui::layout::Request { role: Role::Terminal, workspace: None, project: None, profile: None };
    assert_eq!(app.live.route(&request, None, None).0, "documents", "terminals route to it now");
    screen(&mut app, 160, 40);
    assert_eq!(groups_shown(&app), ["attention", "projects", "documents", "agents"]);
    // The navigator stays.
    app.focus_group("projects");
    app.join();
    assert_eq!(app.notice(), Some("the navigator stays; Close area hides it"));
    assert_eq!(app.live.groups().len(), 4);
}

#[test]
fn dragging_out_a_groups_last_tab_joins_it_away_but_never_the_navigators() {
    let mut app = app();
    let t1 = app.panels.open("terminals", Role::Terminal, None, session_resource("s2"));
    app.move_tab(t1, "agents");
    assert!(!app.live.is_group("terminals"), "the emptied group joined away");
    assert_eq!(group_of(&app, &session_resource("s2")).as_deref(), Some("agents"));
    assert_eq!(app.focus, "agents");
    let a1 = app.panels.open("documents", Role::Document, None, file_resource("/s/atlas/a.md"));
    app.insert_tab(a1, "agents", None);
    assert_eq!(app.live.groups(), ["attention", "projects", "agents"], "a strip drop joins too");
    let attention = app.panels.find(&Resource::Attention).unwrap();
    app.move_tab(attention, "agents");
    assert!(app.live.is_group("attention"), "the navigator's group stays, empty");
}

#[test]
fn maximize_fills_all_but_the_navigator_until_chosen_again_or_focus_moves() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    app.reconcile();
    assert_eq!(app.focus, "terminals");
    app.toggle_maximize();
    assert_eq!(app.maximized(), Some("terminals"));
    screen(&mut app, 172, 48);
    assert_eq!(groups_shown(&app), ["attention", "projects", "terminals"]);
    assert_eq!(app.arranged.rect("terminals").map(|rect| (rect.x, rect.width)), Some((35, 137)));
    assert!(resizes(&app.reconcile()).is_empty(), "Maximize never resizes the terminal");
    // Chosen again: restored.
    app.toggle_maximize();
    screen(&mut app, 172, 48);
    assert_eq!(app.maximized(), None);
    assert_eq!(groups_shown(&app).len(), 5);
    // Focusing another group restores it too.
    app.toggle_maximize();
    app.focus_group("terminals");
    assert_eq!(app.maximized(), Some("terminals"), "focusing the same group keeps it");
    app.focus_group("agents");
    screen(&mut app, 172, 48);
    assert_eq!(app.maximized(), None);
    assert_eq!(groups_shown(&app).len(), 5);
    assert!(resizes(&app.reconcile()).is_empty(), "nor does restoring");
    // The navigator is not maximized.
    app.focus_group("projects");
    app.toggle_maximize();
    assert_eq!(app.maximized(), None);
    assert!(app.notice().is_some_and(|notice| notice.contains("navigator")));
}

#[test]
fn the_navigator_is_34_columns_wide_at_172() {
    let mut app = app();
    screen(&mut app, 172, 48);
    assert_eq!(app.arranged.rect("projects").map(|rect| rect.width), Some(34));
    assert_eq!(app.arranged.rect("attention").map(|rect| rect.width), Some(34));
}

#[test]
fn closed_areas_are_kept_per_project_and_return_when_something_routes_there() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    keys(&mut app, "ctrl+k,w,h,t,e,r,m,enter");
    screen(&mut app, 160, 40);
    assert!(app.hidden_areas().contains("terminals") && app.arranged.rect("terminals").is_none());
    app.nav.activate("alpha", &id("p2"));
    screen(&mut app, 160, 40);
    assert!(app.hidden_areas().is_empty() && app.arranged.rect("terminals").is_some(), "another project's");
    app.nav.activate("alpha", &id("p1"));
    screen(&mut app, 160, 40);
    assert!(app.arranged.rect("terminals").is_none());

    // Saved per project.
    let text = crate::tui::persist::to_text(&app.state()).unwrap();
    assert!(text.contains("[[closed_areas]]") && text.contains("hidden_areas = []"), "{text}");
    let mut again = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    again.configure(Layouts::built_in(), Some(toml::from_str(&text).unwrap()));
    screen(&mut again, 160, 40);
    assert!(again.arranged.rect("terminals").is_none(), "closed in atlas after a restart");

    // A shell routed to Terminals shows the area again.
    select_session(&mut app, "s2");
    press(&mut app, KeyCode::Enter);
    screen(&mut app, 160, 40);
    assert_eq!(group_of(&app, &session_resource("s2")).as_deref(), Some("terminals"));
    assert!(app.arranged.rect("terminals").is_some() && app.hidden_areas().is_empty());
}

#[test]
fn hidden_areas_saved_before_019_load_as_the_client_wide_set() {
    let text = "version = 1\nlayout = \"documents-centered\"\nhidden_areas = [\"terminals\"]\n";
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    app.configure(Layouts::built_in(), Some(toml::from_str(text).unwrap()));
    screen(&mut app, 160, 40);
    assert!(app.nav.active.is_none() && app.arranged.rect("terminals").is_none(), "with no project active");
    app.nav.activate("alpha", &id("p1"));
    screen(&mut app, 160, 40);
    assert!(app.arranged.rect("terminals").is_some(), "a project starts with none closed");
}

/// Spec Layout 5: the named layout, its sizes and splits are one per
/// client, the same in every project and after a restart; Maximize is not
/// saved.
#[test]
fn the_layout_its_sizes_and_splits_are_one_per_client_and_maximize_is_not_saved() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    app.switch_layout("agents-centered");
    let tab = app.panels.open("terminals", Role::Terminal, None, session_resource("s2"));
    app.split_into(tab, "terminals", true);
    let split = app.focus.clone();
    assert!(split.starts_with("split-"), "{split}");
    app.focus_group("agents");
    app.nudge(true, 4);
    app.toggle_maximize();
    assert_eq!(app.maximized(), Some("agents"));
    let arranged = app.live.def.clone();
    assert_ne!(arranged, app.layouts.layouts["agents-centered"], "split and resized");

    // Another project has the same arrangement.
    app.nav.activate("alpha", &id("p2"));
    screen(&mut app, 160, 40);
    assert_eq!((app.live.name.as_str(), &app.live.def), ("agents-centered", &arranged));

    // Saved once for the client, without Maximize.
    let text = crate::tui::persist::to_text(&app.state()).unwrap();
    assert!(!text.to_lowercase().contains("maximi"), "{text}");
    let mut again = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    again.configure(Layouts::built_in(), Some(toml::from_str(&text).unwrap()));
    screen(&mut again, 160, 40);
    assert_eq!(again.nav.active, Some(("alpha".into(), id("p2"))));
    assert_eq!((again.live.name.as_str(), &again.live.def), ("agents-centered", &arranged));
    assert_eq!(again.maximized(), None);
    assert_eq!(groups_shown(&again).len(), 6, "every group shown, the split's too");
    again.nav.activate("alpha", &id("p1"));
    screen(&mut again, 160, 40);
    assert_eq!(again.live.def, arranged, "the same in the first project");
}

#[test]
fn reset_layout_brings_back_the_configured_layout_and_the_projects_closed_areas() {
    let mut app = app();
    let configured = app.live.def.clone();
    app.nav.activate("alpha", &id("p2"));
    app.hide_area("agents");
    app.nav.activate("alpha", &id("p1"));
    app.hide_area("terminals");
    app.focus_group("documents");
    app.live.split("documents", true);
    app.toggle_maximize();
    app.reset_layout();
    assert_eq!(app.live.def, configured);
    assert!(app.hidden_areas().is_empty() && app.maximized().is_none());
    assert_eq!(app.notice(), Some("Layout reset: Documents centered"));
    app.nav.activate("alpha", &id("p2"));
    assert!(app.hidden_areas().contains("agents"), "other projects keep theirs");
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

    let mut again = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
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
    again.close_tab(again.panels.find(&session_resource("s1")).unwrap());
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
    assert!(all.contains("Not among alpha's agents and shells now") && all.contains("Nothing is relaunched"), "{all}");
}

#[test]
fn the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands() {
    let mut app = App::new(Vec::new(), GlyphSet::Nerd, BTreeMap::new(), true, true);
    let all = screen(&mut app, 120, 20).join("\n");
    assert!(all.contains("Glyph check") && all.contains("2 unicode  |±|?|✗|●|◇|↻|◌|⊘|◆|❯|▸|·|"), "{all}");
    assert_eq!(press(&mut app, KeyCode::Esc), [Effect::SaveGlyphs(GlyphSet::Nerd)]);
    assert!(screen(&mut app, 120, 20).join("\n").contains("No workspaces."));
    keys(&mut app, "ctrl+k,?,g,3");
    assert_eq!(press(&mut app, KeyCode::Enter), [Effect::SaveGlyphs(GlyphSet::Ascii)]);
    keys(&mut app, "ctrl+k,?,k");
    let all = screen(&mut app, 160, 60).join("\n");
    assert!(all.contains("Ctrl+K Ctrl+K sends one literal Ctrl+K"), "{all}");
    // Past the part on this terminal's keys (its heading, its lines and a
    // blank line), the Files commands, Export draft among them, and the
    // Agents commands, Copy settings entry and Detect profiles among them.
    let terminal = crate::tui::keyboard::help(app.keyboard(), cfg!(windows)).len() + 2;
    for _ in 0..62 + terminal {
        press(&mut app, KeyCode::Down);
    }
    let all = screen(&mut app, 160, 60).join("\n");
    assert!(all.contains("Ctrl+K w c · Ctrl+W") && all.contains("Close  The tab; agents"), "{all}");
}

/// The half-block cells drawn: the image check's picture in a terminal
/// without a graphics protocol, as in tests.
fn half_blocks(buf: &ratatui::buffer::Buffer) -> usize {
    buf.content().iter().filter(|cell| matches!(cell.symbol(), "▀" | "▄" | "█")).count()
}

/// Draws `app` at 120 × 40 and returns the buffer.
fn drawn_at_120(app: &mut App) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    terminal.backend().buffer().clone()
}

/// Spec 022, Terminal checks 5: the first-start check draws a picture with
/// the graphics protocol's name and asks whether it shows, Shows by
/// default. Shows keeps images on; Does not show turns them off now and
/// writes `inline-graphics = false`. Help › Glyph check asks both again.
#[test]
fn the_image_check_asks_whether_the_picture_shows() {
    let question = "Does a picture show at the left? Images use half blocks.";
    let mut app = App::new(Vec::new(), GlyphSet::Nerd, BTreeMap::new(), true, true);
    let buf = drawn_at_120(&mut app);
    let all = text(&buf).join("\n");
    assert!(all.contains(question) && all.contains("› Shows     Does not show"), "{all}");
    assert!(all.contains("↑↓ or 1–3 choose · ←→ answer · Enter use · Esc keeps nerd"), "{all}");
    let (cols, rows) = crate::tui::render::SAMPLE;
    assert_eq!(half_blocks(&buf), usize::from(cols * rows), "the picture, whole: {all}");
    let row = text(&buf).iter().position(|row| row.contains(question)).unwrap();
    assert!(text(&buf)[row].contains("▀▀▀▀▀▀▀▀▀▀  Does a picture show"), "beside its question: {all}");
    // Shows, the default: only the glyph set is recorded.
    keys(&mut app, "right,left");
    assert_eq!(press(&mut app, KeyCode::Enter), [Effect::SaveGlyphs(GlyphSet::Nerd)]);
    assert!(app.documents().settings().graphics);
    assert_eq!(half_blocks(&drawn_at_120(&mut app)), 0, "the picture goes with the dialog");

    // Help › Glyph check asks both again; Does not show turns images off.
    keys(&mut app, "ctrl+k,?,g,2,right");
    let all = text(&drawn_at_120(&mut app)).join("\n");
    assert!(all.contains("  Shows   › Does not show") && all.contains("Esc cancels"), "{all}");
    assert_eq!(
        press(&mut app, KeyCode::Enter),
        [Effect::SaveGlyphs(GlyphSet::Unicode), Effect::SaveInlineGraphics(false)]
    );
    assert!(!app.documents().settings().graphics, "off now");
    assert!(text(&drawn_at_120(&mut app)).join("\n").contains("Inline images off: About's Turn on brings them back"));
}

/// 022 Phase 13 (walkthrough 17.4): the local daemon's started line, come
/// after the first-start check was answered Does not show, waits behind
/// the answer's line for the next key rather than taking its place, as it
/// does when it comes while the check is open.
#[test]
fn the_started_line_waits_behind_the_first_checks_answer_whenever_it_comes() {
    let started = |app: &mut App| app.apply(Message { workspace: 0, generation: 0, update: Update::Started });
    for before in [true, false] {
        let mut app = App::new(workspaces(), GlyphSet::Nerd, BTreeMap::new(), true, true);
        drawn_at_120(&mut app);
        if before {
            started(&mut app);
        }
        keys(&mut app, "right");
        press(&mut app, KeyCode::Enter);
        if !before {
            started(&mut app);
        }
        let answer = app.notice().map(str::to_string);
        assert!(answer.as_deref().is_some_and(|said| said.starts_with("Inline images off")), "{answer:?}");
        keys(&mut app, "down");
        assert_eq!(app.notice(), Some(STARTED), "started before the answer: {before}");
    }
}

/// With inline images already off, or where Preview draws no pictures
/// either (half blocks without truecolor), the glyph check draws no
/// picture and asks nothing of it.
#[test]
fn the_glyph_check_has_no_image_row_when_images_are_off() {
    let no_truecolor = crate::tui::docview::DocSettings { truecolor: false, ..Default::default() };
    for off in [None, Some(no_truecolor)] {
        let mut app = App::new(Vec::new(), GlyphSet::Nerd, BTreeMap::new(), true, true);
        match off {
            None => _ = app.documents_mut().toggle_graphics(),
            Some(settings) => app.set_documents(settings),
        }
        let buf = drawn_at_120(&mut app);
        let all = text(&buf).join("\n");
        assert!(all.contains("Glyph check") && !all.contains("Does a picture show"), "{all}");
        assert!(all.contains("↑↓ or 1–3 choose · Enter use · Esc keeps nerd"), "{all}");
        assert_eq!(half_blocks(&buf), 0, "{all}");
        keys(&mut app, "right,3");
        assert_eq!(press(&mut app, KeyCode::Enter), [Effect::SaveGlyphs(GlyphSet::Ascii)]);
    }
}

/// The picture is drawn only where it fits whole: a screen too short for
/// its rows draws none of it.
#[test]
fn the_image_checks_picture_is_drawn_whole_or_not_at_all() {
    let mut app = App::new(Vec::new(), GlyphSet::Nerd, BTreeMap::new(), true, true);
    let (cols, rows) = crate::tui::render::SAMPLE;
    assert_eq!(half_blocks(&drawn_at_120(&mut app)), usize::from(cols * rows));
    // The dialog's question fits; the picture's last row does not.
    let mut terminal = Terminal::new(TestBackend::new(120, 15)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let buf = terminal.backend().buffer().clone();
    assert!(text(&buf).join("\n").contains("Does a picture show"), "{:?}", text(&buf));
    assert_eq!(half_blocks(&buf), 0, "{:?}", text(&buf));
}

/// About names the images' protocol, or says they are off and offers Turn
/// on, which turns them on and writes `inline-graphics = true`.
#[test]
fn about_turns_images_back_on() {
    let mut app = App::new(Vec::new(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    keys(&mut app, "ctrl+k,?,a");
    let all = text(&drawn_at_120(&mut app)).join("\n");
    assert!(all.contains("Images: half blocks · cells 10×20 px") && !all.contains("Turn on"), "{all}");
    assert_eq!(press(&mut app, KeyCode::Char('t')), Vec::new(), "nothing to turn on");
    assert!(app.overlay.is_some());
    press(&mut app, KeyCode::Esc);

    app.documents_mut().toggle_graphics();
    keys(&mut app, "ctrl+k,?,a");
    let all = text(&redraw(&mut app)).join("\n");
    assert!(all.contains("Images: off") && all.contains("[ Turn on images ]"), "{all}");
    assert_eq!(press(&mut app, KeyCode::Char('t')), [Effect::SaveInlineGraphics(true)]);
    assert!(app.documents().settings().graphics && app.overlay.is_none());
    assert!(text(&redraw(&mut app)).join("\n").contains("the next start detects the terminal's graphics again"));

    // The button does the same.
    app.documents_mut().toggle_graphics();
    keys(&mut app, "ctrl+k,?,a");
    redraw(&mut app);
    let button = hit_rect(&app, |hit| *hit == Hit::Choice('t'));
    assert_eq!(click_in(&mut app, button), [Effect::SaveInlineGraphics(true)]);
    assert!(app.documents().settings().graphics);
}

/// Glyph check shows each set's chrome icons under its status marks, the
/// bars in line, and every `nerd` file-type icon.
#[test]
fn glyph_check_shows_the_chrome_and_file_type_icons() {
    use crate::tui::glyphs::{Glyph, icon_sample, sample};
    let mut app = App::new(Vec::new(), GlyphSet::Unicode, BTreeMap::new(), false, false);
    keys(&mut app, "ctrl+k,?,g");
    let rows = screen(&mut app, 120, 40);
    let all = rows.join("\n");
    for set in GlyphSet::ALL {
        let marks = rows.iter().position(|row| row.contains(sample(set).trim_end())).unwrap_or_else(|| panic!("{all}"));
        let icons = &rows[marks + 1];
        assert!(icons.contains(icon_sample(set).trim_end()), "{} icons under its marks: {all}", set.name());
        if set != GlyphSet::Ascii {
            let column = |row: &str, text: &str| crate::tui::glyphs::width(&row[..row.find(text).unwrap()]);
            assert_eq!(column(&rows[marks], &sample(set)), column(icons, &icon_sample(set)), "{all}");
        }
    }
    for glyph in Glyph::ICONS {
        assert!(all.contains(glyph.text(GlyphSet::Nerd)), "{}: {all}", glyph.name());
    }
    assert!(all.contains("File types in nerd"), "{all}");
    for icon in crate::tui::icons::distinct() {
        assert!(all.contains(icon), "{icon:?}: {all}");
    }
}

#[test]
fn reconnect_targets_the_selected_workspace() {
    let mut app = app();
    app.nav.select(Key::Workspace("beta".into()));
    assert_eq!(keys(&mut app, "ctrl+k,p,r")[0], Effect::Reconnect(Some(1)));
    assert_eq!(keys(&mut app, "ctrl+k,p,c")[0], Effect::Reconnect(None));
}

// Live terminals and file actions.

use crate::tui::host::{Action as HostAction, Open, Opened};
use crate::tui::link::Command;
use crate::tui::model::{DaemonInfo, Message, Term as TermEvent};
use crate::tui::terminal::{Attach, CTRL_K};
use scryne_protocol::methods::OpenMode;
use scryne_protocol::types::{Location, Name, Size, Version};

fn put(row: scryne_protocol::types::Row) -> RowChange {
    RowChange { action: Action::Put, kind: row.kind.clone(), id: row.id.clone(), row: Some(row) }
}

fn terminal_event(app: &mut App, session: &str, event: TermEvent) {
    app.apply(Message { workspace: 0, generation: 0, update: Update::Terminal { session: id(session), event } });
}

/// Opens a session's view and attaches it with a `cols`×`rows` screen.
fn attached(app: &mut App, session: &str, cols: u32, rows: u32) {
    select_session(app, session);
    press(app, KeyCode::Enter);
    screen(app, 160, 40);
    let effects = app.reconcile();
    assert!(effects.contains(&Effect::Link(0, Command::Attach(id(session)))), "{effects:?}");
    let replica = crate::tui::terminal::tests::term(cols, rows, 30).replica.unwrap();
    terminal_event(app, session, TermEvent::Checkpoint(Box::new(replica)));
    screen(app, 160, 40);
}

/// Effects other than saving the client state.
fn io(effects: Vec<Effect>) -> Vec<Effect> {
    effects.into_iter().filter(|effect| *effect != Effect::Persist).collect()
}

fn resizes(effects: &[Effect]) -> Vec<Size> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(_, Command::Resize { size, .. }) => Some(*size),
            _ => None,
        })
        .collect()
}

/// What [`input`] finds when nothing was sent.
const NO_INPUT: [Vec<u8>; 0] = [];

fn input(effects: &[Effect]) -> Vec<Vec<u8>> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(_, Command::Input { bytes, .. }) => Some(bytes.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_terminal_view_draws_the_daemons_screen_with_its_status_and_cursor() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    let all = shown(&mut app);
    assert!(all.contains("s0") && all.contains("s4"), "{all}");
    assert!(all.contains("20×5 padded") && all.contains("Ctrl+K commands"), "{all}");
    assert!(all.contains("Input → shell build shell"), "{all}");
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let body = app.pane(&session_resource("s2")).unwrap();
    assert_eq!(app.cursor, Some((body.x + 2, body.y + 1)), "the screen's cursor, in the view");
}

#[test]
fn attaching_focus_and_automatic_collapse_never_resize_only_deliberate_resizes_do() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    let effects = app.reconcile();
    assert!(resizes(&effects).is_empty(), "attaching keeps the daemon's size: {effects:?}");
    assert!(effects.contains(&Effect::Link(0, Command::Focus { session: id("s2"), focused: true })));
    keys(&mut app, "ctrl+k,w,n");
    screen(&mut app, 160, 40);
    let effects = app.reconcile();
    assert!(resizes(&effects).is_empty(), "moving focus: {effects:?}");
    assert!(effects.contains(&Effect::Link(0, Command::Focus { session: id("s2"), focused: false })));
    screen(&mut app, 90, 24);
    assert!(resizes(&app.reconcile()).is_empty(), "automatic collapse");
    screen(&mut app, 160, 40);
    app.resized();
    screen(&mut app, 160, 40);
    let pane = app.pane_size(&session_resource("s2")).unwrap();
    assert_eq!(resizes(&app.reconcile()), [pane], "a window resize fits the view");
    assert!(resizes(&app.reconcile()).is_empty(), "once, while it is under way");
}

#[test]
fn a_refused_resize_shows_the_note_and_typing_sends_no_resize() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    app.reconcile();
    let pane = app.pane_size(&session_resource("s2")).unwrap();
    assert_eq!(resizes(&keys(&mut app, "ctrl+k,a,f")), [pane]);
    terminal_event(&mut app, "s2", TermEvent::Occupied(pane));
    assert_eq!(app.notice.as_deref(), Some("Sized by another client · Take control"));
    assert!(shown(&mut app).contains("Sized by another client · Take control"), "{}", shown(&mut app));
    assert!(resizes(&app.reconcile()).is_empty(), "never retried by itself");
    let typed = keys(&mut app, "x");
    assert_eq!(input(&typed), [b"x".to_vec()]);
    assert!(resizes(&typed).is_empty(), "typing here sends no resize: {typed:?}");
    assert!(resizes(&app.reconcile()).is_empty(), "nor does the next draw");
    assert_eq!(io(keys(&mut app, "ctrl+k,a,c")), [Effect::Link(0, Command::TakeControl(id("s2")))]);
}

#[test]
fn a_running_terminal_takes_every_key_but_ctrl_k() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    assert_eq!(input(&keys(&mut app, "a")), [b"a".to_vec()]);
    assert_eq!(input(&keys(&mut app, "ctrl+c")), [vec![0x03]]);
    assert_eq!(input(&keys(&mut app, "ctrl+q")), [vec![0x11]], "Ctrl+Q is the program's");
    assert_eq!(input(&keys(&mut app, "ctrl+]")), [vec![0x1d]], "and so is Ctrl+]");
    assert_eq!(input(&keys(&mut app, "f1")), [b"\x1bOP".to_vec()]);
    assert_eq!(input(&keys(&mut app, "ctrl+k,ctrl+k")), [vec![CTRL_K]], "a literal Ctrl+K");
    assert_eq!(input(&app.paste("one\ntwo")), [b"one\rtwo".to_vec()]);
    assert_eq!(keys(&mut app, "ctrl+k,f,q")[0], Effect::Quit, "Ctrl+K still reaches Scry");
    // History scrolls by page here, and typing returns to the live screen.
    assert_eq!(keys(&mut app, "shift+pageup"), Vec::new());
    let term = &app.terms[&("alpha".to_string(), "s2".to_string())];
    assert!(term.top.is_some(), "scrolled into history");
    keys(&mut app, "z");
    assert_eq!(app.terms[&("alpha".to_string(), "s2".to_string())].top, None);
}

fn term_of<'a>(app: &'a App, session: &str) -> &'a crate::tui::terminal::Term {
    &app.terms[&("alpha".to_string(), session.to_string())]
}

#[test]
fn scroll_history_enters_a_history_view_whose_cursor_keys_move_and_typing_or_escape_leave() {
    use crate::tui::terminal::Spot;
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    let start = term_of(&app, "s2").screen_start();
    let caret = |app: &App| term_of(app, "s2").caret.expect("the history view's cursor");
    // From the Ctrl+K menu: the view stays at the live screen, marked, its
    // cursor on the bottom line shown.
    assert!(only_persist(&keys(&mut app, "ctrl+k,a,h")));
    assert!(term_of(&app, "s2").history && term_of(&app, "s2").top.is_none());
    assert_eq!(caret(&app), Spot::new(start + 4, 0), "the screen's last row, the bottom line shown");
    assert!(shown(&mut app).contains("History view at the end"), "{}", shown(&mut app));
    // Its keys move the cursor, scrolling to keep it shown, and none
    // reaches the program. A page key scrolls a page, the cursor along.
    assert_eq!(input(&keys(&mut app, "pageup")), NO_INPUT);
    let paged = term_of(&app, "s2").top.unwrap();
    assert!(paged < start, "a page into history");
    assert_eq!(caret(&app).row, paged + 4, "as far from the top as before");
    assert_eq!(input(&keys(&mut app, "up,up,down,right,right")), NO_INPUT);
    assert_eq!(caret(&app), Spot::new(paged + 3, 2));
    assert_eq!(term_of(&app, "s2").top, Some(paged), "the cursor is shown: no scroll");
    assert!(shown(&mut app).contains(&format!("History view −{}", start - paged)));
    keys(&mut app, "home");
    assert_eq!(caret(&app), Spot::new(paged + 3, 0));
    keys(&mut app, "end");
    let text = format!("h{}", paged + 3);
    assert_eq!(caret(&app), Spot::new(paged + 3, u32::try_from(text.len()).unwrap()), "after {text}");
    assert_eq!(input(&keys(&mut app, "ctrl+home")), NO_INPUT);
    assert_eq!((caret(&app), term_of(&app, "s2").top), (Spot::new(0, 0), Some(0)), "the oldest row, shown");
    for _ in 0..3 {
        keys(&mut app, "up");
    }
    assert_eq!(caret(&app), Spot::new(0, 0), "never above it");
    assert_eq!(input(&keys(&mut app, "ctrl+end")), NO_INPUT);
    assert_eq!(caret(&app), Spot::new(start + 4, 2), "after the last row's text");
    assert!(term_of(&app, "s2").history && term_of(&app, "s2").top.is_none(), "the end, still in the view");
    // Typing returns to the live screen and goes to the program.
    keys(&mut app, "pageup");
    assert_eq!(input(&keys(&mut app, "x")), [b"x".to_vec()]);
    assert!(!term_of(&app, "s2").history && term_of(&app, "s2").top.is_none());
    assert_eq!(term_of(&app, "s2").caret, None, "no cursor outside the history view");
    assert!(!shown(&mut app).contains("History view"));
    // Escape returns without sending anything; the palette reaches it too.
    let target = app.capture();
    assert!(only_persist(&app.invoke(Cmd::ScrollHistory, target)));
    keys(&mut app, "pageup");
    assert_eq!(input(&keys(&mut app, "esc")), NO_INPUT);
    assert!(!term_of(&app, "s2").history && term_of(&app, "s2").top.is_none());
    // Shift+PageUp enters the same view, where plain PageUp pages on.
    keys(&mut app, "shift+pageup");
    assert!(term_of(&app, "s2").history);
    let top = term_of(&app, "s2").top.unwrap();
    let height = u64::from(app.terminal_view(&session_resource("s2")).unwrap().height);
    assert_eq!(caret(&app).row, (top + height - 1).min(start + 4), "on the bottom line shown");
    assert_eq!(input(&keys(&mut app, "pageup")), NO_INPUT);
    assert!(term_of(&app, "s2").top.unwrap() < top);
    // Outside the view, PageUp and the arrows are the program's.
    keys(&mut app, "esc");
    assert_eq!(input(&keys(&mut app, "pageup")), [b"\x1b[5~".to_vec()]);
    assert_eq!(input(&keys(&mut app, "up")), [b"\x1b[A".to_vec()]);
}

#[test]
fn wheel_up_puts_only_that_view_in_its_history_view_and_another_keeps_following() {
    let mut app = app();
    attached(&mut app, "s1", 20, 5);
    // The second opens beside the first, both on screen.
    keys(&mut app, "ctrl+k,w,r");
    app.open_item(&Item::Session { workspace: "alpha".into(), project: Some(id("p1")), session: id("s2") });
    screen(&mut app, 160, 40);
    assert!(app.reconcile().contains(&Effect::Link(0, Command::Attach(id("s2")))));
    let replica = crate::tui::terminal::tests::term(20, 5, 30).replica.unwrap();
    terminal_event(&mut app, "s2", TermEvent::Checkpoint(Box::new(replica)));
    screen(&mut app, 160, 40);
    assert!(app.pane(&session_resource("s1")).is_some(), "both on screen");
    let body = app.pane(&session_resource("s2")).unwrap();
    mouse(&mut app, MouseEventKind::ScrollUp, body.x + 1, body.y + 1);
    assert!(term_of(&app, "s2").history && term_of(&app, "s2").top.is_some());
    let other = term_of(&app, "s1");
    assert!(!other.history && other.top.is_none(), "another view keeps following");
    let status = crate::tui::terminal::status(other, &crate::tui::terminal::Control::Mine, Size::new(20, 5).unwrap());
    assert!(!status.contains("istory"), "{status}");
    // The same command on the other leaves this one where it is.
    let first = term_of(&app, "s2").top;
    app.enter_history("alpha", "s1");
    assert!(term_of(&app, "s1").history && term_of(&app, "s2").history);
    assert_eq!(term_of(&app, "s2").top, first);
    // Wheel-down past the end leaves the view.
    focus_session(&mut app, "s2");
    let body = app.pane(&session_resource("s2")).unwrap();
    for _ in 0..20 {
        mouse(&mut app, MouseEventKind::ScrollDown, body.x + 1, body.y + 1);
    }
    assert!(!term_of(&app, "s2").history && term_of(&app, "s2").top.is_none());
}

/// A program on the alternate screen has no history here, so the wheel is
/// its own, unless another client has control.
#[test]
fn the_wheel_scrolls_a_program_on_the_alternate_screen() {
    let mut app = app();
    attached(&mut app, "s1", 20, 5);
    let mut replica = crate::tui::terminal::tests::term(20, 5, 30).replica.unwrap();
    replica.screen.active = scryne_protocol::screen::ScreenName::Alternate;
    replica.screen.modes.mouse = scryne_protocol::screen::Mouse::Any;
    replica.screen.modes.mouse_encoding = scryne_protocol::screen::MouseEncoding::Sgr;
    terminal_event(&mut app, "s1", TermEvent::Checkpoint(Box::new(replica)));
    screen(&mut app, 160, 40);
    let body = app.pane(&session_resource("s1")).unwrap();
    let up = mouse(&mut app, MouseEventKind::ScrollUp, body.x + 1, body.y + 2);
    assert_eq!(input(&up), [b"\x1b[<64;2;3M".to_vec()]);
    let down = mouse(&mut app, MouseEventKind::ScrollDown, body.x, body.y);
    assert_eq!(input(&down), [b"\x1b[<65;1;1M".to_vec()]);
    assert!(!term_of(&app, "s1").history);
}

/// Focuses a session's view, wherever it is.
fn focus_session(app: &mut App, session: &str) {
    let tab = app.panels.find(&session_resource(session)).unwrap();
    let group = app.panels.tab(tab).unwrap().group.clone();
    app.set_focus(Point { group, tab: Some(tab) });
    screen(app, 160, 40);
}

/// A terminal's copies among effects.
fn copies(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Host(HostAction::Copy { text, .. }) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn mouse_with(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16), modifiers: KeyModifiers) -> Vec<Effect> {
    app.mouse(MouseEvent { kind, column, row, modifiers })
}

fn selected_text(app: &App, session: &str) -> Option<String> {
    term_of(app, session).selected_text().unwrap()
}

/// Selection 2 and 7, Clipboard 2: on a terminal's live screen, a drag
/// selects and its release copies nothing; double- and triple-clicks
/// select a word and a row, Shift+click extends; Shift with the arrows,
/// Home and End moves an existing selection's end (Selection 8). Ctrl+C
/// copies and clears it, then interrupts; a key sent to the program ends
/// a selection. The program, in mouse mode, never gets the mouse.
#[test]
fn a_terminal_selects_with_the_mouse_and_ctrl_c_copies_then_interrupts() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    let key = ("alpha".to_string(), "s2".to_string());
    let replica = app.terms.get_mut(&key).unwrap().replica.as_mut().unwrap();
    replica.screen.modes.mouse = scryne_protocol::screen::Mouse::Any;
    let area = app.terminal_view(&session_resource("s2")).unwrap();
    let at = |col: u16, row: u16| (area.x + col, area.y + row);
    let (down, drag, up) = (
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    );
    let mut sent = Vec::new();

    // A drag from `s0` to the second cell of the next row; the release
    // copies nothing.
    sent.extend(mouse_with(&mut app, down, at(0, 0), KeyModifiers::NONE));
    sent.extend(mouse_with(&mut app, drag, at(1, 1), KeyModifiers::NONE));
    let released = mouse_with(&mut app, up, at(1, 1), KeyModifiers::NONE);
    assert!(io(released.clone()).is_empty(), "a release copies nothing: {released:?}");
    assert_eq!(selected_text(&app, "s2").as_deref(), Some("s0\ns"));
    let all = shown(&mut app);
    assert!(all.contains("selected: Ctrl+C copies"), "{all}");

    // Shift with the arrows and End moves its end; nothing is sent.
    assert_eq!(input(&keys(&mut app, "shift+right")), NO_INPUT);
    assert_eq!(selected_text(&app, "s2").as_deref(), Some("s0\ns1"));
    assert_eq!(input(&keys(&mut app, "shift+down,shift+end")), NO_INPUT);
    assert_eq!(selected_text(&app, "s2").as_deref(), Some("s0\ns1\ns2"));

    // Ctrl+C copies and clears it; the next Ctrl+C is the program's.
    let copied = keys(&mut app, "ctrl+c");
    assert_eq!((copies(&copied), input(&copied)), (vec!["s0\ns1\ns2".to_string()], vec![]));
    assert_eq!(term_of(&app, "s2").selection, None);
    assert_eq!(input(&keys(&mut app, "ctrl+c")), [vec![0x03]], "the second interrupts");
    assert_eq!(input(&keys(&mut app, "shift+left")), [b"\x1b[1;2D".to_vec()], "no selection: the program's");

    // A double-click selects the word, a third click the row; Shift+click
    // reaches the click.
    for _ in 0..2 {
        sent.extend(mouse_with(&mut app, down, at(1, 2), KeyModifiers::NONE));
        sent.extend(mouse_with(&mut app, up, at(1, 2), KeyModifiers::NONE));
    }
    assert_eq!(selected_text(&app, "s2").as_deref(), Some("s2"));
    let word = term_of(&app, "s2").selection.unwrap();
    assert_eq!((word.anchor.col, word.head.col), (0, 2), "the word, not the row");
    sent.extend(mouse_with(&mut app, down, at(1, 2), KeyModifiers::NONE));
    sent.extend(mouse_with(&mut app, up, at(1, 2), KeyModifiers::NONE));
    let row = term_of(&app, "s2").selection.unwrap();
    assert_eq!((row.anchor.col, row.head.col), (0, 20), "the whole row");
    sent.extend(mouse_with(&mut app, down, at(1, 3), KeyModifiers::SHIFT));
    sent.extend(mouse_with(&mut app, up, at(1, 3), KeyModifiers::SHIFT));
    assert_eq!(selected_text(&app, "s2").as_deref(), Some("s2\ns"));
    // Ctrl+Shift+C, delivered apart, copies too; without a selection it
    // says so and sends nothing.
    assert_eq!(copies(&keys(&mut app, "ctrl+shift+c")), ["s2\ns"]);
    let effects = keys(&mut app, "ctrl+shift+c");
    assert!(input(&effects).is_empty() && copies(&effects).is_empty(), "{effects:?}");
    assert!(app.notice.as_deref().is_some_and(|notice| notice.starts_with("Copy: select text")), "{:?}", app.notice);

    // A key sent to the program ends a selection.
    mouse_with(&mut app, down, at(0, 0), KeyModifiers::NONE);
    mouse_with(&mut app, drag, at(2, 0), KeyModifiers::NONE);
    mouse_with(&mut app, up, at(2, 0), KeyModifiers::NONE);
    assert!(term_of(&app, "s2").selected().is_some());
    assert_eq!(input(&keys(&mut app, "a")), [b"a".to_vec()]);
    assert_eq!(term_of(&app, "s2").selection, None);

    // None of it reached the program.
    assert!(input(&sent).is_empty(), "{sent:?}");
}

/// Selection 9 and Clipboard 2: in the history view, Shift with its keys
/// selects; Escape clears the selection, then leaves; a drag past the
/// view's top scrolls into history; Ctrl+C copies, and Copy is the first
/// entry of the shell's menu, disabled with its reason while nothing is
/// selected.
#[test]
fn the_history_view_selects_with_shift_escape_clears_then_leaves_and_the_menu_copies() {
    use crate::tui::terminal::Spot;
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    app.set_theme(crate::tui::style::built_in("tokyo-night").unwrap());
    screen(&mut app, 160, 40);
    attached(&mut app, "s2", 20, 5);
    let start = term_of(&app, "s2").screen_start();
    keys(&mut app, "ctrl+k,a,h");
    assert_eq!(input(&keys(&mut app, "up,up,shift+down,shift+end")), NO_INPUT);
    assert_eq!(term_of(&app, "s2").caret, Some(Spot::new(start + 3, 2)));
    assert_eq!(selected_text(&app, "s2").as_deref(), Some("s2\ns3"));
    // Drawn: the selection on `selection`, the cursor on `cursor`.
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let area = app.terminal_view(&session_resource("s2")).unwrap();
    let buffer = terminal.backend().buffer();
    let styles = app.styles().clone();
    let top = term_of(&app, "s2").view_top(area.height);
    let y = |row: u64| area.y + u16::try_from(row - top).unwrap();
    let on = |cell: &ratatui::buffer::Cell, role: ratatui::style::Style| {
        role.bg.is_none_or(|bg| cell.bg == bg) && cell.modifier.contains(role.add_modifier)
    };
    let selection = styles.of(crate::tui::style::Role::Selection);
    let cursor = styles.of(crate::tui::style::Role::Cursor);
    assert!(on(&buffer[(area.x + 2, y(start + 2))], selection), "the row before the last, to its line break");
    assert!(!on(&buffer[(area.x + 5, y(start + 2))], selection), "not its blanks after (Phase 12)");
    assert!(on(&buffer[(area.x + 1, y(start + 3))], selection));
    assert!(on(&buffer[(area.x + 2, y(start + 3))], cursor), "the cursor after the selection");
    assert!(!on(&buffer[(area.x + 3, y(start + 3))], selection));
    assert_eq!(app.cursor, None, "the program's cursor is not drawn in the history view");

    // Ctrl+C copies from the history view and stays in it.
    let copied = keys(&mut app, "ctrl+c");
    assert_eq!((copies(&copied), input(&copied)), (vec!["s2\ns3".to_string()], vec![]));
    assert!(term_of(&app, "s2").history);
    // Escape clears a selection, then leaves.
    keys(&mut app, "shift+up");
    assert!(term_of(&app, "s2").selected().is_some());
    assert_eq!(input(&keys(&mut app, "esc")), NO_INPUT);
    assert!(term_of(&app, "s2").selection.is_none() && term_of(&app, "s2").history);
    assert_eq!(input(&keys(&mut app, "esc")), NO_INPUT);
    assert!(!term_of(&app, "s2").history && term_of(&app, "s2").caret.is_none());

    // A drag past the view's top scrolls into the history view.
    screen(&mut app, 160, 40);
    let area = app.terminal_view(&session_resource("s2")).unwrap();
    let (down, drag) = (MouseEventKind::Down(MouseButton::Left), MouseEventKind::Drag(MouseButton::Left));
    mouse_with(&mut app, down, (area.x + 2, area.y + 1), KeyModifiers::NONE);
    for _ in 0..3 {
        mouse_with(&mut app, drag, (area.x, area.y.saturating_sub(1)), KeyModifiers::NONE);
    }
    mouse_with(&mut app, MouseEventKind::Up(MouseButton::Left), (area.x, area.y), KeyModifiers::NONE);
    assert!(term_of(&app, "s2").history);
    assert_eq!(term_of(&app, "s2").top, Some(start - 3));
    assert_eq!(selected_text(&app, "s2").as_deref(), Some("h27\nh28\nh29\ns0\ns1"));

    // The shell's menu starts with Copy, which copies the selection.
    screen(&mut app, 160, 40);
    mouse_with(&mut app, MouseEventKind::Down(MouseButton::Right), (area.x + 3, area.y + 2), KeyModifiers::NONE);
    let Some(Overlay::Context(menu)) = &app.overlay else { panic!("no context menu") };
    assert_eq!(menu.commands()[0], Cmd::Copy);
    let target = menu.target.clone();
    assert_eq!(app.check(Cmd::Copy, &target), Ok(()), "the right-click kept the selection");
    press(&mut app, KeyCode::Enter);
    assert!(app.overlay.is_none());
    assert_eq!(term_of(&app, "s2").selection, None, "copied and cleared");
    let reason = app.check(Cmd::Copy, &target).unwrap_err();
    assert!(reason.starts_with("select text in the terminal first"), "{reason}");
}

/// An ended session's last screen still selects and copies: with no
/// program to take Ctrl+C, it is Copy's binding, which says why it cannot
/// copy while nothing is selected.
#[test]
fn an_ended_sessions_screen_still_selects_and_copies() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    terminal_event(&mut app, "s2", TermEvent::Ended);
    screen(&mut app, 160, 40);
    let effects = keys(&mut app, "ctrl+c");
    assert!(copies(&effects).is_empty() && input(&effects).is_empty());
    assert!(app.notice.as_deref().is_some_and(|notice| notice.starts_with("Copy: select text")), "{:?}", app.notice);
    let area = app.terminal_view(&session_resource("s2")).unwrap();
    for _ in 0..2 {
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), area.x, area.y + 1);
        mouse(&mut app, MouseEventKind::Up(MouseButton::Left), area.x, area.y + 1);
    }
    assert_eq!(copies(&keys(&mut app, "ctrl+c")), ["s1"]);
}

#[test]
fn a_session_not_running_or_a_lost_connection_sends_no_keys() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    app.apply(Message { workspace: 0, generation: 0, update: Update::Link(Link::Connecting) });
    let term = &app.terms[&("alpha".to_string(), "s2".to_string())];
    assert_eq!(term.attach, Attach::None);
    assert!(term.stale.is_some() && term.replica.is_some(), "the last screen stays, marked stale");
    assert_eq!(input(&keys(&mut app, "a")), NO_INPUT);
    assert!(shown(&mut app).contains("not connected"));
    assert!(app.reconcile().iter().all(|effect| !matches!(effect, Effect::Link(_, Command::Attach(_)))));
}

#[test]
fn closing_a_view_detaches_and_ending_leaves_the_last_screen() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    app.reconcile();
    terminal_event(&mut app, "s2", TermEvent::Ended);
    assert!(input(&keys(&mut app, "a")).is_empty(), "an ended session takes no keys");
    assert!(shown(&mut app).contains("s0"));
    let mut app = self::app();
    attached(&mut app, "s2", 20, 5);
    keys(&mut app, "ctrl+k,w,c");
    screen(&mut app, 160, 40);
    let effects = app.reconcile();
    assert!(effects.contains(&Effect::Link(0, Command::Detach(id("s2")))), "{effects:?}");
    assert!(app.terms.is_empty());
}

fn change_target() -> Target {
    Target {
        item: Item::Change {
            workspace: "alpha".into(),
            project: id("p1"),
            repository: id("g1"),
            path: "README.md".into(),
        },
        tab: None,
        group: None,
    }
}

/// `host.open` of `path` under root `r1`, as Open in default app or Show
/// in file manager asks workspace `index` for it.
fn host_open(index: usize, workspace: &str, root: &str, path: &str, mode: OpenMode) -> Effect {
    let segments: Vec<&str> = path.rsplit_once(root).map_or("", |(_, rest)| rest).split('/').collect();
    let location = Location {
        workspace_id: id(workspace),
        root_id: id("r1"),
        segments: segments.iter().filter(|name| !name.is_empty()).map(|name| Name::utf8(*name)).collect(),
    };
    let open = Open { location, path: path.into(), mode, allow_executable: false };
    Effect::Link(index, Command::Open(Box::new(open)))
}

#[test]
fn file_actions_copy_through_the_host_boundary_and_open_and_show_through_the_daemon() {
    let mut app = app();
    let copy = app.invoke(Cmd::CopyPath, change_target());
    assert_eq!(copy, [Effect::Host(HostAction::Copy { text: "/s/atlas/README.md".into(), what: "the path".into() })]);
    let relative = app.invoke(Cmd::CopyRelativePath, change_target());
    assert!(
        matches!(&relative[..], [Effect::Host(HostAction::Copy { text, .. })] if text == "README.md"),
        "{relative:?}"
    );
    let open = app.invoke(Cmd::OpenDefaultApp, change_target());
    assert_eq!(open, [host_open(0, "w1", "/s/atlas", "/s/atlas/README.md", OpenMode::Default)]);
    let reveal = app.invoke(Cmd::ShowInFileManager, change_target());
    assert_eq!(reveal, [host_open(0, "w1", "/s/atlas", "/s/atlas/README.md", OpenMode::Show)]);
    let root =
        Target { item: Item::Root { workspace: "alpha".into(), project: id("p1"), root: id("r1") }, ..Target::none() };
    assert_eq!(app.invoke(Cmd::CopyPath, root.clone()).len(), 1);
    assert!(app.check(Cmd::CopyRelativePath, &root).unwrap_err().contains("no path relative"));
    app.hosted(crate::tui::host::Outcome::Dialog { text: "/s/atlas".into(), reason: "tmux".into() });
    assert!(shown(&mut app).contains("No clipboard took the copy: tmux"));
    keys(&mut app, "esc");
    assert!(app.overlay.is_none());
    // The daemon's answer is the notice.
    let Effect::Link(_, Command::Open(asked)) = reveal[0].clone() else { unreachable!() };
    app.apply(Message { workspace: 0, generation: 0, update: Update::Opened { open: asked, outcome: Opened::Done } });
    assert!(shown(&mut app).contains("Showed README.md in the file manager"));
}

/// The daemon decides what is a program: an `executable` conflict asks,
/// and Enter asks again with `allowExecutable`.
#[test]
fn opening_a_program_asks_first() {
    let mut app = app();
    let file =
        Target { item: Item::File { workspace: "alpha".into(), path: "/s/atlas/run.sh".into() }, ..Target::none() };
    let asked = app.invoke(Cmd::OpenDefaultApp, file);
    assert_eq!(asked, [host_open(0, "w1", "/s/atlas", "/s/atlas/run.sh", OpenMode::Default)]);
    let Effect::Link(_, Command::Open(open)) = asked[0].clone() else { unreachable!() };
    let why = "run.sh: it is marked executable, so opening it may run it".to_string();
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Opened { open: open.clone(), outcome: Opened::Executable(why) },
    });
    assert!(shown(&mut app).contains("opening it may run it. Enter opens it"));
    let again = Open { allow_executable: true, ..*open.clone() };
    assert_eq!(io(press(&mut app, KeyCode::Enter)), [Effect::Link(0, Command::Open(Box::new(again)))]);
    // Esc asks nothing again.
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Opened { open, outcome: Opened::Executable("run.sh: a program".into()) },
    });
    assert_eq!(io(press(&mut app, KeyCode::Esc)), Vec::new());
    assert!(app.overlay.is_none());
}

/// A remote workspace opens on its own host through its own connection;
/// one not connected cannot.
#[test]
fn a_remote_workspace_opens_and_shows_on_its_own_host() {
    let now = Instant::now();
    let mut spaces = workspaces();
    spaces[1].apply(Update::Snapshot(vec![project("q1", "remote", &["r1"]), root("r1", "/home/me/remote", None)]), now);
    let mut app = App::new(spaces, GlyphSet::Unicode, BTreeMap::new(), false, true);
    let target =
        Target { item: Item::Root { workspace: "beta".into(), project: id("q1"), root: id("r1") }, ..Target::none() };
    for cmd in [Cmd::OpenDefaultApp, Cmd::ShowInFileManager] {
        assert_eq!(app.check(cmd, &target).unwrap_err(), "beta is not connected");
    }
    app.apply(Message { workspace: 1, generation: 0, update: Update::Link(Link::Connected) });
    app.workspaces[1]
        .apply(Update::Snapshot(vec![project("q1", "remote", &["r1"]), root("r1", "/home/me/remote", None)]), now);
    assert_eq!(
        app.invoke(Cmd::ShowInFileManager, target.clone()),
        [host_open(1, "w2", "/home/me/remote", "/home/me/remote", OpenMode::Show)]
    );
    let copy = app.invoke(Cmd::CopyPath, target);
    assert_eq!(copy, [Effect::Host(HostAction::Copy { text: "/home/me/remote".into(), what: "the path".into() })]);
}

/// A `no-desktop` answer disables Open in default app and Show in file
/// manager for that workspace, with the daemon's reason, until its
/// connection changes; other workspaces are not affected.
#[test]
fn a_host_with_no_desktop_disables_open_and_show_until_it_reconnects() {
    let mut app = app();
    let asked = app.invoke(Cmd::ShowInFileManager, change_target());
    let Effect::Link(_, Command::Open(open)) = asked[0].clone() else { unreachable!() };
    let why = "the daemon's user has no desktop session on this host".to_string();
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Opened { open, outcome: Opened::NoDesktop(why.clone()) },
    });
    assert!(shown(&mut app).contains("Showing README.md failed: the daemon's user has no desktop session"));
    for cmd in [Cmd::OpenDefaultApp, Cmd::ShowInFileManager] {
        assert_eq!(app.check(cmd, &change_target()).unwrap_err(), format!("alpha opens nothing on its host: {why}"));
    }
    assert!(app.check(Cmd::CopyPath, &change_target()).is_ok(), "copying still works");
    let now = app.now;
    app.workspaces[0].apply(Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }), now);
    app.workspaces[0].apply(Update::Link(Link::Connected), now);
    app.workspaces[0].apply(Update::Snapshot(Vec::new()), now);
    assert_eq!(app.workspaces[0].no_desktop, None, "asked again after reconnecting");
}

#[test]
fn new_shell_here_picks_a_profile_and_opens_the_started_shell() {
    let now = Instant::now();
    let mut app = app();
    let profiles =
        vec![put(profile("pa", "claude", true)), put(profile("ps", "bash", false)), put(profile("pz", "zsh", false))];
    app.workspaces[0].apply(Update::Changes(profiles), now);
    let effects = app.invoke(Cmd::NewShellHere, change_target());
    assert_eq!(effects, Vec::new());
    let rows = screen(&mut app, 160, 40);
    let all = rows.join("\n");
    assert!(all.contains("New shell here") && all.contains("bash") && !all.contains("claude  "), "{all}");
    // The filter prompt is labeled; only the selected row carries ›.
    let prompt = rows.iter().find(|row| row.contains("Search: ▏")).expect("the prompt");
    // The filter, up to the scope right of it.
    let prompt = &prompt[prompt.find("Search: ▏").unwrap_or_default()..];
    let prompt = prompt.split("  ").next().unwrap_or_default();
    assert!(!prompt.contains('›'), "{prompt}");
    // One profile row is selected.
    let picked = rows.iter().filter(|row| row.contains("› bash") || row.contains("› zsh")).count();
    assert_eq!(picked, 1, "{all}");
    let effects = io(press(&mut app, KeyCode::Enter));
    let [Effect::Link(0, Command::Create(create))] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!(create.profile, id("ps"));
    assert_eq!(create.project, Some(id("p1")));
    assert!(create.cwd.segments.is_empty(), "README.md's folder is the root");
    let terminals = app.arranged.rect("terminals").unwrap();
    assert_eq!(
        create.size,
        // The group's width; its height less the strip and the footer.
        Size::new(u32::from(terminals.width), u32::from(terminals.height - 2)).unwrap(),
        "the size its view will have"
    );
    app.workspaces[0].apply(Update::Changes(vec![put(session("s9", Some("p1"), "running", "bash"))]), now);
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Created { request: create.request, outcome: Ok(id("s9")) },
    });
    assert_eq!(group_of(&app, &session_resource("s9")).as_deref(), Some("terminals"));
    assert_eq!(app.reconcile().first(), Some(&Effect::Link(0, Command::Attach(id("s9")))));
}

#[test]
fn one_shell_profile_starts_without_asking_and_new_agent_lists_its_one_profile() {
    let now = Instant::now();
    let mut app = app();
    let fixture = RowChange { action: Action::Remove, kind: "profile".into(), id: id("fa"), row: None };
    app.workspaces[0].apply(
        Update::Changes(vec![fixture, put(profile("pa", "claude", true)), put(profile("ps", "bash", false))]),
        now,
    );
    let effects = io(app.invoke(Cmd::NewShellHere, change_target()));
    assert!(app.overlay.is_none(), "no picker for one shell profile");
    let [Effect::Link(0, Command::Create(create))] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!((&create.profile, create.project.as_ref()), (&id("ps"), Some(&id("p1"))));
    // New agent here lists its one profile, then how to add another.
    assert_eq!(io(app.invoke(Cmd::NewAgentHere, change_target())), []);
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("New agent here lists its profiles") };
    assert_eq!(picker.labels(), ["claude", "Add an agent"]);
    let effects = io(press(&mut app, KeyCode::Enter));
    let [Effect::Link(0, Command::Create(create))] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!((&create.profile, create.project.as_ref()), (&id("pa"), Some(&id("p1"))));
    assert!(app.notice.as_deref().is_some_and(|notice| notice.starts_with("Starting claude in")), "{:?}", app.notice);
}

#[test]
fn dismissing_attention_sends_the_attention_rows_revision() {
    let mut app = app();
    select_session(&mut app, "s1");
    let effects = io(keys(&mut app, "ctrl+k,i,d"));
    let [Effect::Link(0, Command::Mutate { method, params })] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!(method, "attention.clear");
    assert_eq!(params["sessionId"], "s1");
    assert_eq!(params["expectedRevision"], "r1");
    select_session(&mut app, "s3");
    keys(&mut app, "ctrl+k,i,d");
    assert!(app.notice.as_deref().is_some_and(|notice| notice.contains("nothing to dismiss")), "{:?}", app.notice);
}

#[test]
fn the_daemon_connection_names_who_holds_control() {
    let mut app = app();
    let info = DaemonInfo {
        version: "0.0.1".into(),
        protocol: Version { major: 0, minor: 2 },
        platform: "linux".into(),
        workspace_id: id("w1"),
        connection_id: id("c1"),
        credential_id: id("k1"),
        git: None,
    };
    app.apply(Message { workspace: 0, generation: 0, update: Update::Daemon(info) });
    attached(&mut app, "s2", 20, 5);
    let held = |holder: &str| {
        let mut row = session("s2", Some("p1"), "running", "build shell");
        row.value.insert(
            "control".into(),
            serde_json::json!({"generation": "3", "holder": holder, "leaseRemainingMs": 1000}),
        );
        row
    };
    app.workspaces[0].apply(Update::Changes(vec![put(held("c1"))]), Instant::now());
    assert!(shown(&mut app).contains("control yours"));
    app.workspaces[0].apply(Update::Changes(vec![put(held("c2"))]), Instant::now());
    assert!(shown(&mut app).contains("view only"));
}

// Phase 09 adjustments.

fn picker_of(app: &App) -> (&str, &str, Vec<&str>) {
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no picker") };
    (picker.title.as_str(), picker.query.as_str(), picker.labels())
}

#[test]
fn ctrl_p_opens_the_palette_with_its_prompt_and_deleting_it_finds_files() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    keys(&mut app, "ctrl+p");
    let (title, query, _) = picker_of(&app);
    assert_eq!((title, query), ("Command palette", ">"));
    assert!(shown(&mut app).contains("Search: >▏"), "the prompt shows the >");
    keys(&mut app, "s,p,l,i,t,space,r,i,g,h,t");
    assert_eq!(picker_of(&app).2[0], "Split right", "matched without the >");
    for _ in 0.."split right".len() {
        press(&mut app, KeyCode::Backspace);
    }
    assert_eq!(picker_of(&app).1, ">");
    // Deleting the > turns it into Find file over the active project.
    press(&mut app, KeyCode::Backspace);
    let (title, query, labels) = picker_of(&app);
    assert_eq!((title, query), ("Find file", ""));
    assert_eq!(labels, ["README.md", "/s/atlas"]);
    let status = screen(&mut app, 160, 40)[39].clone();
    assert!(status.contains("> lists commands"), "in the status line: {status}");
    // Typing > into the empty finder goes back to commands.
    keys(&mut app, ">");
    let (title, query, _) = picker_of(&app);
    assert_eq!((title, query), ("Command palette", ">"));
    keys(&mut app, "esc");
    // F1, Ctrl+Shift+P and Ctrl+K / are the same palette.
    for names in ["f1", "ctrl+shift+p", "ctrl+k,/"] {
        keys(&mut app, names);
        assert_eq!(picker_of(&app).0, "Command palette", "{names}");
        assert_eq!(picker_of(&app).1, ">", "{names}");
        keys(&mut app, "esc");
    }
}

#[test]
fn without_an_active_project_the_palette_keeps_its_prompt() {
    let mut app = app();
    keys(&mut app, "ctrl+p,backspace");
    assert_eq!(picker_of(&app).0, "Command palette");
    assert_eq!(picker_of(&app).1, ">");
    assert!(app.notice.as_deref().is_some_and(|notice| notice.contains("Activate a project")), "{:?}", app.notice);
}

#[test]
fn the_ctrl_k_root_has_a_command_palette_row() {
    let mut app = app();
    keys(&mut app, "ctrl+k");
    app.now += crate::tui::menus::HINT_DELAY;
    let all = shown(&mut app);
    assert_eq!(key_after(&all, " Command palette"), "/", "{all}");
    let (rect, _) = app.hits.iter().find(|(_, hit)| *hit == Hit::Menu(Row::Palette)).unwrap().clone();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), rect.x + 2, rect.y);
    assert_eq!(picker_of(&app).0, "Command palette");
    keys(&mut app, "esc,ctrl+k,enter,enter");
    assert_eq!(picker_of(&app).0, "Command palette", "the root's first row, by keyboard");
}

#[test]
fn a_tab_holds_one_view_and_a_saved_split_tab_restores_as_tabs() {
    for id in ["view.split-tab", "view.treat-as"] {
        assert_eq!(Cmd::by_id(id), None, "{id} is gone");
    }
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    let target = app.capture();
    let commands = crate::tui::commands::context_more(crate::tui::commands::Kind::Tab, &target.item);
    assert!(commands.contains(&Cmd::MovePanel) && commands.contains(&Cmd::CloseView), "{commands:?}");
    // A state saved by an earlier version with an internal split: s1 and s3
    // in one agents tab.
    let text = crate::tui::persist::to_text(&app.state()).unwrap();
    let mut saved: toml::Table = toml::from_str(&text).unwrap();
    let s1 = toml::Value::try_from(session_resource("s1")).unwrap();
    let tabs = saved["panels"]["tabs"].as_array_mut().unwrap();
    let tab = tabs.iter_mut().find(|tab| tab["views"].as_array() == Some(&vec![s1.clone()])).unwrap();
    tab["views"].as_array_mut().unwrap().push(toml::Value::try_from(session_resource("s3")).unwrap());
    tab.as_table_mut().unwrap().insert("stacked".into(), true.into());
    let state: crate::tui::persist::State = toml::from_str(&toml::to_string(&saved).unwrap()).unwrap();
    let mut again = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    again.configure(Layouts::built_in(), Some(state));
    let s1 = again.panels.find(&session_resource("s1")).unwrap();
    let s3 = again.panels.find(&session_resource("s3")).unwrap();
    assert_ne!(s1, s3, "each view in its own tab");
    assert_eq!(group_of(&again, &session_resource("s3")).as_deref(), Some("agents"));
    again.nav.focus_mode = false;
    let title = screen(&mut again, 160, 40).into_iter().find(|row| row.ends_with(" Agents")).unwrap();
    assert!(title.contains(" fixture agent ") && title.contains(" notes agent "), "{title}");
}

#[test]
fn a_terminal_tab_is_named_by_its_profile_and_last_folder_never_its_path() {
    let now = Instant::now();
    let mut app = app();
    let shell = |id: &str, segments: &[&str], live: Option<&[&str]>| {
        let at = |segments: &[&str]| {
            let names: Vec<serde_json::Value> =
                segments.iter().map(|name| serde_json::json!({"encoding": "utf8", "value": name})).collect();
            serde_json::json!({"workspaceId": "w1", "rootId": "r1", "segments": names})
        };
        row(
            "session",
            id,
            serde_json::json!({"projectId": "p1", "profileId": "ps", "argv": ["/bin/bash"], "label": null,
                               "title": "res@host: /home/res/src/atlas/src/deep/widgets", "state": "running",
                               "cwd": at(segments), "liveCwd": live.map(at),
                               "startedAt": "2026-12-01T00:00:09.000Z"}),
        )
    };
    let rows = vec![
        put(profile("ps", "bash", false)),
        put(shell("t1", &["src"], Some(&["src", "deep", "widgets"]))),
        put(shell("t2", &[], None)),
    ];
    app.workspaces[0].apply(Update::Changes(rows), now);
    for (session, title) in [("t1", "bash · widgets"), ("t2", "bash · atlas")] {
        app.open_item(&Item::Session { workspace: "alpha".into(), project: Some(id("p1")), session: id(session) });
        let tab = app.panels.find(&session_resource(session)).unwrap();
        assert_eq!(app.tab_label(app.panels.tab(tab).unwrap()), title);
    }
    let rows = screen(&mut app, 160, 40);
    let strip = rows.iter().find(|row| row.contains("Terminals")).unwrap();
    assert!(strip.contains(" ❯ bash · widgets ×   ❯ bash · atlas × ") && !strip.contains("/home/res"), "{strip}");
    // Nor do the navigator's rows show the title, a path (spec 018
    // Navigator 5).
    assert!(rows.iter().all(|row| !row.contains("res@host")), "{}", rows.join("\n"));
    // A file's tab is its name.
    let file = Item::File { workspace: "alpha".into(), path: "/s/atlas/docs/design.md".into() };
    app.open_item(&file);
    let tab = app.panels.find(&Resource::File { workspace: "alpha".into(), path: "/s/atlas/docs/design.md".into() });
    assert_eq!(app.tab_label(app.panels.tab(tab.unwrap()).unwrap()), "~design.md");
}

#[test]
fn no_visible_label_says_session() {
    use crate::tui::commands::{Category, Needs};
    use crate::tui::glyphs::Glyph;
    use crate::tui::navigator::Group;
    let says = |text: &str| text.to_lowercase().contains("session");
    for cmd in Cmd::ALL {
        let meta = cmd.meta();
        assert!(!says(meta.label) && !says(meta.about), "{cmd:?}: {} · {}", meta.label, meta.about);
        if let Needs::Later(reason) = meta.needs {
            assert!(!says(reason), "{cmd:?}: {reason}");
        }
    }
    for category in Category::ALL {
        assert!(!says(category.label()), "{}", category.label());
    }
    for group in [Group::Agents, Group::Shells, Group::Scratch, Group::Files] {
        assert!(!says(group.label()), "{}", group.label());
    }
    for glyph in Glyph::ALL {
        assert!(!says(glyph.meaning()), "{}", glyph.meaning());
    }
    let help: Vec<String> = crate::tui::screen::help_lines(
        &crate::tui::style::Styles::terminal(false),
        crate::tui::probe::Keyboard::Missing,
    )
    .iter()
    .map(ToString::to_string)
    .collect();
    assert!(help.iter().all(|line| !says(line)), "{help:#?}");
    // On screen: the navigator, a context menu on an agent, the menus and the notices.
    let mut app = app();
    select_session(&mut app, "s1");
    assert!(!says(&shown(&mut app)), "{}", shown(&mut app));
    let target = app.capture();
    app.open_context(target, None);
    assert!(!says(&shown(&mut app)), "{}", shown(&mut app));
    keys(&mut app, "esc,ctrl+k,a");
    app.now += crate::tui::menus::HINT_DELAY;
    assert!(!says(&shown(&mut app)), "{}", shown(&mut app));
    keys(&mut app, "esc,ctrl+k,i,d");
    keys(&mut app, "esc");
    app.focus_group("documents");
    keys(&mut app, "ctrl+k,a,c");
    assert!(app.notice.as_deref().is_some_and(|notice| !says(notice)), "{:?}", app.notice);
    keys(&mut app, "esc");
    app.workspaces[0].apply(Update::Changes(vec![put(profile("ps", "bash", false))]), Instant::now());
    let effects = io(app.invoke(Cmd::NewShellHere, change_target()));
    let [Effect::Link(0, Command::Create(create))] = &effects[..] else { panic!("{effects:?}") };
    let outcome = Err("no such program".into());
    app.apply(Message { workspace: 0, generation: 0, update: Update::Created { request: create.request, outcome } });
    assert_eq!(app.notice.as_deref(), Some("Starting the shell failed: no such program"));
}

/// The fields of a struct declared in a source file, from its `struct Name {`
/// line to the closing brace at the same indentation; `None` when the file
/// declares no such struct.
fn struct_fields<'a>(source: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let header = format!("struct {name} {{");
    let mut lines = source.lines().skip_while(|line| {
        let line = line.trim_start();
        let visibility = line.strip_suffix(&header).unwrap_or("-");
        !(visibility.is_empty() || visibility.starts_with("pub"))
    });
    let header = lines.next()?;
    let indent = header.len() - header.trim_start().len();
    let close = format!("{}}}", " ".repeat(indent));
    Some(
        lines
            .take_while(|line| *line != close)
            .map(str::trim_start)
            .filter(|line| !line.is_empty() && !line.starts_with("//") && !line.starts_with('#'))
            .collect(),
    )
}

#[test]
fn app_and_each_concerns_state_keep_their_fields_private() {
    let owned = [
        ("app.rs", include_str!("../app.rs"), "App"),
        ("app/connection.rs", include_str!("connection.rs"), "Syncing"),
        ("app/focus.rs", include_str!("focus.rs"), "Focusing"),
        ("app/mouse.rs", include_str!("mouse.rs"), "Pointing"),
        ("docview.rs", include_str!("../docview.rs"), "Documents"),
        ("entries.rs", include_str!("../entries.rs"), "Operations"),
        ("newfile.rs", include_str!("../newfile.rs"), "Probes"),
        ("saveas.rs", include_str!("../saveas.rs"), "Checks"),
        ("recovery.rs", include_str!("../recovery.rs"), "Recovery"),
        ("browse.rs", include_str!("../browse.rs"), "Finder"),
        ("theming.rs", include_str!("../theming.rs"), "Theming"),
        ("tabstrip.rs", include_str!("../tabstrip.rs"), "Strips"),
    ];
    let mut wider = Vec::new();
    for (file, source, name) in owned {
        let fields = struct_fields(source, name).unwrap_or_else(|| panic!("{file} declares no struct {name}"));
        assert!(!fields.is_empty(), "{file}: struct {name} has no fields");
        wider.extend(
            fields.into_iter().filter(|field| field.starts_with("pub")).map(|field| format!("{file}: {name}: {field}")),
        );
    }
    assert!(wider.is_empty(), "fields wider than private:\n{}", wider.join("\n"));
}

#[test]
fn the_ownership_check_reads_struct_fields() {
    let source =
        "pub struct Shown {\n    pub key: u8,\n    // a note\n    area: u8,\n}\nstruct Other {\n    x: u8,\n}\n";
    assert_eq!(struct_fields(source, "Shown"), Some(vec!["pub key: u8,", "area: u8,"]));
    assert_eq!(struct_fields(source, "Other"), Some(vec!["x: u8,"]));
    assert_eq!(struct_fields(source, "Missing"), None);
}

// 017 Phase 07: panels, dividers, status line and session footers.

use crate::tui::style::Role as Paint;

/// An app in `tokyo-night` and a glyph set, drawn at 160 × 40.
fn drawn(set: GlyphSet, focus: &str) -> (App, ratatui::buffer::Buffer) {
    let mut app = App::new(workspaces(), set, BTreeMap::new(), false, true);
    app.set_theme(crate::tui::style::built_in("tokyo-night").unwrap());
    app.focus_group(focus);
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    (app, terminal.backend().buffer().clone())
}

#[test]
fn groups_are_one_divider_cell_apart_with_strips_and_no_boxes() {
    let (app, buf) = drawn(GlyphSet::Unicode, "documents");
    let arranged = app.arranged().clone();
    let (attention, projects) = (arranged.rect("attention").unwrap(), arranged.rect("projects").unwrap());
    let documents = arranged.rect("documents").unwrap();
    assert_eq!((attention.x, attention.y, projects.x), (0, 0, 0), "no outer border");
    assert_eq!(attention.bottom() + 1, projects.y);
    assert_eq!(projects.right() + 1, documents.x);
    assert_eq!(documents.y, 0);
    let rows = text(&buf);
    // The navigator and Attention alone: title rows, counts and toggles right.
    let left = |row: &str| row.split(['│', '┃']).next().unwrap_or_default().to_string();
    assert!(left(&rows[0]).starts_with(" Attention ") && left(&rows[0]).ends_with(" 1 "), "{}", rows[0]);
    let title = left(&rows[usize::from(projects.y)]);
    assert!(title.starts_with(" Projects ") && title.ends_with(" Focus mode ◉ "), "{title}");
    assert!(!rows.iter().any(|row| row.contains('▶')), "no ▶ marker:\n{}", rows.join("\n"));
    // Title rows on surface.strip, the navigator under it on surface.navigation.
    let styles = app.styles().clone();
    assert_eq!(buf[(projects.x + 20, projects.y)].bg, styles.of(Paint::SurfaceStrip).bg.unwrap());
    assert_eq!(buf[(projects.x + 30, projects.y + 10)].bg, styles.of(Paint::SurfaceNavigation).bg.unwrap());
    // A tab group: its strip names it at the right, its content on surface.
    let strip = &rows[0][..];
    assert!(strip.contains(" Documents ┃"), "{strip}");
    assert_eq!(buf[(documents.x + 5, documents.y)].bg, styles.of(Paint::SurfaceStrip).bg.unwrap());
    assert_eq!(buf[(documents.x + 5, documents.y + 10)].bg, styles.of(Paint::Surface).bg.unwrap());
    // The divider cell is the boundary a drag moves.
    assert!(matches!(app.hit_at(projects.right(), projects.y + 3), Some(Hit::Divider(_))));
}

#[test]
fn the_focused_groups_edges_are_heavy_in_each_glyph_set() {
    for set in GlyphSet::ALL {
        let (app, buf) = drawn(set, "projects");
        let styles = app.styles().clone();
        let projects = app.arranged().rect("projects").unwrap();
        let documents = app.arranged().rect("documents").unwrap();
        let at = |x: u16, y: u16| (buf[(x, y)].symbol().to_string(), buf[(x, y)].style());
        let (top, right) = (projects.y - 1, projects.right());
        let ascii = set == GlyphSet::Ascii;
        // Its top edge, its right edge, and their join with Attention's divider.
        // The join: heavy left and down, Attention's light edge up.
        let (across, along, join) = if ascii { ("=", "|", "+") } else { ("━", "┃", "┪") };
        for (cell, want) in [(at(5, top), across), (at(right, projects.y + 5), along), (at(right, top), join)] {
            assert_eq!(cell.0, want, "{}", set.name());
            assert_eq!(cell.1.fg, styles.of(Paint::BorderFocused).fg, "{}", set.name());
            assert_eq!(
                cell.1.add_modifier.contains(ratatui::style::Modifier::BOLD),
                ascii,
                "bold only in ascii: {}",
                set.name()
            );
        }
        // Other dividers are light, in `divider`.
        let (light, cross) = if ascii { ("|", "-") } else { ("│", "─") };
        let middle = documents.right();
        assert_eq!(at(middle, 3), (light.to_string(), at(middle, 3).1));
        assert_eq!(at(middle, 3).1.fg, styles.of(Paint::Divider).fg);
        assert_eq!(at(documents.x + 3, documents.bottom()).0, cross);
        // Where the light divider below Documents meets the focused edge.
        let meet = at(right, documents.bottom()).0;
        assert_eq!(meet, if ascii { "+" } else { "┠" }, "{}", set.name());
    }
    // Focus elsewhere moves the heavy edges: Documents' joins, as in the mockup.
    let (app, buf) = drawn(GlyphSet::Unicode, "documents");
    let documents = app.arranged().rect("documents").unwrap();
    let corner = |x: u16| buf[(x, documents.bottom())].symbol().to_string();
    assert_eq!((corner(documents.x - 1), corner(documents.right())), ("┡".into(), "┩".into()));
    assert_eq!(buf[(documents.x + 4, documents.bottom())].symbol(), "━");
}

#[test]
fn an_unfocused_groups_content_draws_as_a_focused_groups_does() {
    let (app, focused) = drawn(GlyphSet::Unicode, "projects");
    let (_, unfocused) = drawn(GlyphSet::Unicode, "documents");
    let content = crate::tui::chrome::content(app.arranged().rect("projects").unwrap());
    for y in content.top()..content.bottom() {
        for x in content.left()..content.right() {
            assert_eq!(focused[(x, y)], unfocused[(x, y)], "the navigator's cell {x},{y}");
        }
    }
    // The selected row stays on surface.selected.
    let selected = app.styles().of(Paint::SurfaceSelected).bg;
    assert!((content.left()..content.right()).any(|x| unfocused[(x, content.y)].bg == selected.unwrap()));
}

#[test]
fn the_status_line_names_where_input_goes_the_selections_path_and_has_keycaps() {
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    app.set_theme(crate::tui::style::built_in("tokyo-night").unwrap());
    app.nav.activate("alpha", &id("p1"));
    app.nav.select(Key::Project("alpha".into(), id("p1")));
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let buf = terminal.backend().buffer().clone();
    let row = &text(&buf)[39];
    assert!(row.starts_with(" Input → Projects navigator   /s/atlas"), "{row}");
    assert!(row.ends_with(" Ctrl+K  Commands   Ctrl+P  Palette"), "{row}");
    let styles = app.styles().clone();
    let x = |needle: &str| u16::try_from(row.find(needle).unwrap()).unwrap();
    let at = |needle: &str| buf[(x(needle), 39)].style();
    assert_eq!(at("Input").fg, styles.of(Paint::TextMuted).fg);
    assert_eq!(at("Projects").fg, styles.of(Paint::Text).fg);
    assert_eq!(at("/s/atlas").fg, styles.of(Paint::TextDisabled).fg);
    let cap = styles.of(Paint::SurfaceSelected).patch(styles.of(Paint::TextAccent));
    assert_eq!((at("Ctrl+K").fg, at("Ctrl+K").bg), (cap.fg, cap.bg));
    assert_eq!(at("Palette").fg, styles.of(Paint::TextMuted).fg);
    assert_eq!(app.hit_at(x("Commands"), 39), Some(Hit::Commands));
    assert_eq!(app.hit_at(x("Ctrl+P"), 39), Some(Hit::Palette));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), x("Palette"), 39);
    assert!(matches!(app.overlay, Some(Overlay::Picker(..))), "the Palette keycap opens the palette");

    // A document names its project, as the mockup's status line does.
    app.close_overlay();
    let change =
        Item::Change { workspace: "alpha".into(), project: id("p1"), repository: id("g1"), path: "README.md".into() };
    app.invoke(Cmd::Open, Target { item: change, tab: None, group: None });
    let row = screen(&mut app, 160, 40)[39].clone();
    assert!(row.contains(" Input → document README.md · atlas · alpha ("), "{row}");
}

#[test]
fn a_session_footer_sits_under_its_screen_in_each_control_state_and_fit_leaves_it_room() {
    let mut app = app();
    let info = DaemonInfo {
        version: "0.0.1".into(),
        protocol: Version { major: 0, minor: 2 },
        platform: "linux".into(),
        workspace_id: id("w1"),
        connection_id: id("c1"),
        credential_id: id("k1"),
        git: None,
    };
    app.apply(Message { workspace: 0, generation: 0, update: Update::Daemon(info) });
    attached(&mut app, "s2", 20, 5);
    let group = app.arranged().rect(&group_of(&app, &session_resource("s2")).unwrap()).unwrap();
    let pane = app.pane(&session_resource("s2")).unwrap();
    assert_eq!(pane, Rect { y: group.y + 1, height: group.height - 2, ..group }, "under the strip, over the footer");
    assert_eq!(
        app.pane_size(&session_resource("s2")),
        Size::new(u32::from(group.width), u32::from(group.height - 2)),
        "Fit asks for the view less the footer"
    );
    let footer = |app: &mut App, holder: Option<&str>| {
        let mut row = session("s2", Some("p1"), "running", "build shell");
        let control = match holder {
            Some(holder) => serde_json::json!({"generation": "3", "holder": holder, "leaseRemainingMs": 1000}),
            None => serde_json::json!({"generation": "3"}),
        };
        row.value.insert("control".into(), control);
        app.workspaces[0].apply(Update::Changes(vec![put(row)]), Instant::now());
        let rows = screen(app, 160, 40);
        let line = &rows[usize::from(group.bottom() - 1)];
        let end = line.char_indices().nth(usize::from(group.right())).map_or(line.len(), |(at, _)| at);
        line[..end].to_string()
    };
    // Right-aligned with a cell to spare; a footer too long keeps its start.
    for (holder, state) in [(None, "control free"), (Some("c1"), "control yours"), (Some("c2"), "view only")] {
        let line = footer(&mut app, holder);
        assert!(line.contains(state) && line.ends_with(' '), "{holder:?}: {line:?}");
        if holder.is_none() {
            assert!(line.ends_with(" · 20×5 padded · Ctrl+K commands "), "{line:?}");
        }
    }
}

#[test]
fn a_panel_showing_a_disconnected_workspace_is_marked_stale() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "projects");
    select_session(&mut app, "s2");
    press(&mut app, KeyCode::Enter);
    let group = group_of(&app, &session_resource("s2")).unwrap();
    let title = |app: &mut App| {
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let rect = app.arranged().rect(&group).unwrap();
        let row = text(&buf)[usize::from(rect.y)].trim_end_matches(['┃', '│', ' ']).to_string();
        let at = row.find(" Terminals").map(|at| row[..at].chars().count()).unwrap();
        let x = u16::try_from(at).unwrap();
        (row, buf[(x - 1, rect.y)].clone(), buf[(x + 1, rect.y)].clone())
    };
    let (row, _, name) = title(&mut app);
    assert!(row.contains(" build shell ") && row.ends_with("   Terminals"), "{row}");
    assert_eq!(name.fg, app.styles().of(Paint::TextMuted).fg.unwrap());
    let lost = Link::Disconnected { reason: "gone".into(), retry: None };
    app.workspaces[0].apply(Update::Link(lost), Instant::now());
    let (row, mark, name) = title(&mut app);
    assert!(row.ends_with(" ◌ Terminals"), "the stale mark before the name: {row}");
    assert_eq!(mark.symbol(), "◌");
    assert_eq!(mark.fg, app.styles().of(Paint::WorkspaceDisconnected).fg.unwrap());
    assert_eq!(name.fg, app.styles().of(Paint::TextMuted).fg.unwrap());
}

// 017 Phase 08: hover and drag.

/// Draws the app again at 160 × 40 and returns the buffer.
fn redraw(app: &mut App) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    terminal.backend().buffer().clone()
}

/// The recorded rectangle of the first hit `wanted` accepts.
fn hit_rect(app: &App, wanted: impl Fn(&Hit) -> bool) -> Rect {
    app.hits.iter().find(|(_, hit)| wanted(hit)).map(|(rect, _)| *rect).expect("a recorded hit")
}

fn nav_row(app: &App, key: &Key) -> Rect {
    hit_rect(app, |hit| matches!(hit, Hit::NavRow { key: row, .. } if row == key))
}

#[test]
fn a_pointer_move_redraws_only_when_the_hovered_target_changes() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "projects");
    app.take_dirty();
    let workspace = nav_row(&app, &Key::Workspace("alpha".into()));
    let project = nav_row(&app, &Key::Project("alpha".into(), id("p1")));
    let documents = crate::tui::chrome::content(app.arranged().rect("documents").unwrap());
    // A group's content is no control: nothing hovered before or after.
    mouse(&mut app, MouseEventKind::Moved, documents.x + 5, documents.y + 5);
    assert!(app.take_quiet(), "onto no control");
    mouse(&mut app, MouseEventKind::Moved, workspace.x + 2, workspace.y);
    assert!(!app.take_quiet(), "onto a row");
    redraw(&mut app);
    mouse(&mut app, MouseEventKind::Moved, workspace.x + 6, workspace.y);
    assert!(app.take_quiet(), "along the same row");
    assert!(!app.take_quiet(), "reading clears it");
    mouse(&mut app, MouseEventKind::Moved, project.x + 6, project.y);
    assert!(!app.take_quiet(), "onto another row");
    redraw(&mut app);
    mouse(&mut app, MouseEventKind::Moved, documents.x + 5, documents.y + 5);
    assert!(!app.take_quiet(), "off the row");
    // Anything but a move draws.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), documents.x + 5, documents.y + 5);
    assert!(!app.take_quiet(), "a click");
}

#[test]
fn hovered_rows_and_controls_highlight_and_name_themselves_in_the_status_line() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    app.nav.select(Key::Workspace("alpha".into()));
    redraw(&mut app);
    let styles = app.styles().clone();
    let status = |buf: &ratatui::buffer::Buffer| text(buf)[39].clone();
    let hover = |app: &mut App, rect: Rect, dx: u16| {
        mouse(app, MouseEventKind::Moved, rect.x + dx, rect.y);
        redraw(app)
    };

    // A navigator row: surface.hover, its whole name where the path goes.
    let project = nav_row(&app, &Key::Project("alpha".into(), id("p1")));
    let buf = hover(&mut app, project, 3);
    assert_eq!(buf[(project.x + 3, project.y)].bg, styles.of(Paint::SurfaceHover).bg.unwrap());
    assert!(status(&buf).contains("Input → Documents (empty)   /s/atlas"), "{}", status(&buf));
    // The selected row stays selected under the pointer.
    let workspace = nav_row(&app, &Key::Workspace("alpha".into()));
    let buf = hover(&mut app, workspace, 3);
    assert_eq!(buf[(workspace.x + 3, workspace.y)].bg, styles.of(Paint::SurfaceSelected).bg.unwrap());
    assert_eq!(buf[(project.x + 3, project.y)].bg, styles.of(Paint::SurfaceRaised).bg.unwrap());

    // An Attention row names its session.
    let row = hit_rect(&app, |hit| matches!(hit, Hit::AttentionRow { index: 0, .. }));
    let buf = hover(&mut app, row, 3);
    assert_eq!(buf[(row.x + 3, row.y)].bg, styles.of(Paint::SurfaceHover).bg.unwrap());
    assert!(status(&buf).contains("   alpha › atlas › fixture agent"), "{}", status(&buf));

    // A divider lights up whole and says it resizes.
    let divider = hit_rect(&app, |hit| matches!(hit, Hit::Divider(divider) if divider.row));
    let buf = hover(&mut app, divider, 0);
    for y in [divider.top(), divider.bottom() - 1] {
        assert_eq!(buf[(divider.x, y)].fg, styles.of(Paint::DividerHover).fg.unwrap(), "row {y}");
    }
    assert!(status(&buf).starts_with(" Divider: drag left or right to resize · Input →"), "{}", status(&buf));

    // A keycap's label lights up; it says what a click does.
    let commands = hit_rect(&app, |hit| *hit == Hit::Commands);
    let buf = hover(&mut app, commands, 1);
    let label = commands.right() - 2;
    assert_eq!(buf[(label, commands.y)].bg, styles.of(Paint::SurfaceHover).bg.unwrap());
    assert!(status(&buf).starts_with(" Click: the commands menu, as Ctrl+K opens it"), "{}", status(&buf));

    // A panel's title is its tab.
    let title = hit_rect(&app, |hit| matches!(hit, Hit::Tab { group, .. } if group == "attention"));
    let buf = hover(&mut app, title, 1);
    assert!(status(&buf).starts_with(" Attention: click to show, drag to move"), "{}", status(&buf));

    // Under an overlay nothing hovers.
    keys(&mut app, "ctrl+p");
    let buf = hover(&mut app, project, 3);
    assert_ne!(buf[(project.x + 3, project.y)].bg, styles.of(Paint::SurfaceHover).bg.unwrap());
    assert!(!status(&buf).contains("/s/atlas"), "{}", status(&buf));
}

#[test]
fn a_pressed_tab_moves_only_once_dragged_three_cells() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    screen(&mut app, 160, 40);
    let tab = tab_hit(&app, &session_resource("s1"));
    let documents = app.arranged.rect("documents").unwrap();
    // Two cells off: still a click.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), tab.x + 1, tab.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), tab.x + 3, tab.y + 2);
    assert!(matches!(app.dragging(), Some(Drag::Tab { moved: false, .. })), "{:?}", app.dragging());
    assert_eq!(app.dropping(), None);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), tab.x + 3, tab.y + 2);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
    // Three cells down: it moves, and stays moving when the pointer comes back.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), tab.x + 1, tab.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), tab.x + 1, tab.y + 3);
    assert!(matches!(app.dragging(), Some(Drag::Tab { moved: true, .. })), "{:?}", app.dragging());
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), tab.x + 2, tab.y);
    assert!(matches!(app.dragging(), Some(Drag::Tab { moved: true, .. })));
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), documents.x + 5, documents.y + 5);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), documents.x + 5, documents.y + 5);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("documents"));
}

#[test]
fn a_dragged_tab_draws_its_drop_zone_where_it_would_land() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "projects");
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    redraw(&mut app);
    let styles = app.styles().clone();
    let tab = tab_hit(&app, &session_resource("s1"));
    let documents = app.arranged.rect("documents").unwrap();
    let content = crate::tui::chrome::content(documents);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), tab.x + 1, tab.y);
    let drag = |app: &mut App, x: u16, y: u16| {
        mouse(app, MouseEventKind::Drag(MouseButton::Left), x, y);
        redraw(app)
    };
    let corner = |buf: &ratatui::buffer::Buffer, x: u16, y: u16| {
        let cell = &buf[(x, y)];
        (cell.symbol().to_string(), cell.fg, cell.bg)
    };
    let (border, wash) = (styles.of(Paint::DropzoneBorder).fg.unwrap(), styles.of(Paint::Dropzone).bg.unwrap());

    // The centre moves: the whole content, washed inside a box.
    let buf = drag(&mut app, documents.x + 5, documents.y + 5);
    assert_eq!(app.dropping(), Some(&Drop::Move("documents".into())));
    assert_eq!(app.drop_zone(app.dropping().unwrap()), Some(content));
    assert_eq!(corner(&buf, content.x, content.y), ("┌".into(), border, wash));
    assert_eq!(corner(&buf, content.right() - 1, content.bottom() - 1), ("┘".into(), border, wash));
    assert_eq!(buf[(content.x + 3, content.y + 3)].bg, wash);
    assert!(
        text(&buf).iter().any(|row| row.contains("documents, scratches open here.")),
        "the text stays readable:\n{}",
        text(&buf).join("\n")
    );
    assert!(text(&buf)[39].starts_with(" Drop: move to Documents"));

    // The right quarter splits right: the right half.
    let buf = drag(&mut app, documents.right() - 2, documents.y + 5);
    assert_eq!(app.dropping(), Some(&Drop::Split { group: "documents".into(), right: true }));
    let half = content.x + content.width / 2;
    assert_eq!(corner(&buf, half, content.y).0, "┌");
    assert_ne!(buf[(half - 1, content.y + 3)].bg, wash, "the left half is not washed");
    assert!(text(&buf)[39].starts_with(" Drop: split Documents right"));

    // The bottom quarter splits down: the bottom half.
    let buf = drag(&mut app, documents.x + 5, documents.bottom() - 2);
    assert_eq!(app.dropping(), Some(&Drop::Split { group: "documents".into(), right: false }));
    let half = content.y + content.height / 2;
    assert_eq!(corner(&buf, content.x, half).0, "┌");
    assert_ne!(buf[(content.x + 3, half - 1)].bg, wash, "the top half is not washed");

    // Outside any zone nothing is drawn, and a release there leaves the tab.
    let buf = drag(&mut app, 70, 39);
    assert_eq!(app.dropping(), None);
    let washed = |x: u16, y: u16| buf[(x, y)].bg == wash;
    assert!((0..160).all(|x| (1..40).all(|y| !washed(x, y))), "no zone");
    assert!(washed(tab.x + 1, tab.y), "the dragged tab is washed as it is held");
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), 70, 39);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
}

#[test]
fn a_held_divider_stays_lit_and_resizes_live() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let projects = app.arranged().rect("projects").unwrap();
    let (x, y) = (projects.right(), projects.y + 3);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), x, y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), x + 4, y);
    let buf = redraw(&mut app);
    assert_eq!(app.arranged().rect("projects").unwrap().width, projects.width + 4, "live, before the release");
    assert_eq!(buf[(x + 4, y)].fg, app.styles().of(Paint::DividerHover).fg.unwrap(), "lit while held");
    assert!(text(&buf)[39].starts_with(" Resizing: release to keep the new sizes"), "{}", text(&buf)[39]);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), x + 4, y);
    assert_eq!(app.dragging(), None);
}

// 017 Phase 09: tab strip and presentation row.

use ratatui::style::Modifier;

/// Opens files of atlas as kept tabs, in Documents.
fn file_tabs(app: &mut App, names: &[&str]) -> Vec<u64> {
    names
        .iter()
        .map(|name| {
            let path = format!("/s/atlas/{name}");
            app.open_item(&Item::File { workspace: "alpha".into(), path: path.clone() });
            let tab = app.panels.find(&Resource::File { workspace: "alpha".into(), path }).unwrap();
            app.keep(tab);
            tab
        })
        .collect()
}

fn tab_rect(app: &App, tab: u64) -> Rect {
    hit_rect(app, |hit| matches!(hit, Hit::Tab { tab: of, .. } if *of == tab))
}

fn close_rect(app: &App, tab: u64) -> Rect {
    hit_rect(app, |hit| matches!(hit, Hit::TabClose { tab: of, .. } if *of == tab))
}

/// A group's strip row as drawn.
fn strip_of(app: &App, buf: &ratatui::buffer::Buffer, group: &str) -> String {
    let rect = app.arranged().rect(group).unwrap();
    (rect.x..rect.right()).map(|x| buf[(x, rect.y)].symbol().to_string()).collect()
}

#[test]
fn tabs_draw_active_inactive_hovered_and_temporary_with_a_close_button_that_closes_on_release() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let [first, second] = file_tabs(&mut app, &["a.md", "b.md"])[..] else { panic!() };
    app.open_item(&Item::File { workspace: "alpha".into(), path: "/s/atlas/c.md".into() });
    let temporary =
        app.panels.find(&Resource::File { workspace: "alpha".into(), path: "/s/atlas/c.md".into() }).unwrap();
    app.focus_group("documents");
    let buf = redraw(&mut app);
    let styles = app.styles().clone();
    // A margin, then each tab's icon, name and close, one cell between.
    let strip = strip_of(&app, &buf, "documents");
    assert!(strip.starts_with("  · a.md ×   · b.md ×   · c.md × ") && strip.ends_with(" Documents "), "{strip}");
    let name = |app: &App, tab: u64| (tab_rect(app, tab).x + 3, tab_rect(app, tab).y);
    // Active in the focused group, italic while Temporary; inactive on the strip.
    let cell = &buf[name(&app, temporary)];
    assert_eq!((cell.fg, cell.bg), (styles.of(Paint::TabActive).fg.unwrap(), styles.of(Paint::TabActive).bg.unwrap()));
    assert!(cell.modifier.contains(Modifier::ITALIC), "Temporary");
    let cell = &buf[name(&app, first)];
    assert_eq!(
        (cell.fg, cell.bg),
        (styles.of(Paint::TabInactive).fg.unwrap(), styles.of(Paint::SurfaceStrip).bg.unwrap())
    );
    assert!(!cell.modifier.contains(Modifier::ITALIC), "kept");
    // Active in another group: surface.selected and bold.
    app.focus_group("projects");
    let buf = redraw(&mut app);
    let cell = &buf[name(&app, temporary)];
    assert_eq!(cell.bg, styles.of(Paint::TabActiveUnfocused).bg.unwrap());
    assert!(cell.modifier.contains(Modifier::BOLD));

    // Hover lights an inactive tab and names it.
    let (x, y) = name(&app, first);
    mouse(&mut app, MouseEventKind::Moved, x, y);
    let buf = redraw(&mut app);
    assert_eq!(buf[(x, y)].bg, styles.of(Paint::TabHover).bg.unwrap());
    assert!(text(&buf)[39].starts_with(" a.md: click to show, drag to move"), "{}", text(&buf)[39]);
    // Its close button shows a pill and says what a click does.
    let close = close_rect(&app, first);
    assert_eq!(buf[(close.x, close.y)].symbol(), "×");
    mouse(&mut app, MouseEventKind::Moved, close.x, close.y);
    let buf = redraw(&mut app);
    assert_eq!(buf[(close.x, close.y)].bg, styles.of(Paint::TabCloseHover).bg.unwrap(), "the pill");
    assert_eq!(buf[(close.x, close.y)].fg, styles.of(Paint::TabCloseHover).fg.unwrap());
    assert!(text(&buf)[39].starts_with(" Click: close a.md · Input →"), "{}", text(&buf)[39]);
    // Pressed, the pill reverses; released elsewhere, nothing closes.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), close.x, close.y);
    let buf = redraw(&mut app);
    assert!(buf[(close.x, close.y)].modifier.contains(Modifier::REVERSED), "pressed");
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), close.x + 3, close.y);
    let buf = redraw(&mut app);
    assert!(!buf[(close.x, close.y)].modifier.contains(Modifier::REVERSED), "off the button: not pressed");
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), close.x + 3, close.y);
    assert!(app.panels.tab(first).is_some(), "released off the button");
    // Released over it, the tab closes.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), close.x, close.y);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), close.x, close.y);
    assert!(app.panels.tab(first).is_none() && app.panels.tab(second).is_some());
    let buf = redraw(&mut app);
    assert!(strip_of(&app, &buf, "documents").starts_with("  · b.md ×   · c.md × "));
}

#[test]
fn tabs_that_do_not_fit_scroll_between_caps_and_a_new_active_tab_scrolls_into_view() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let names: Vec<String> = (1..=9).map(|n| format!("chapter-{n}.md")).collect();
    let tabs = file_tabs(&mut app, &names.iter().map(String::as_str).collect::<Vec<_>>());
    app.set_focus(Point { group: "documents".into(), tab: tabs.last().copied() });
    let buf = redraw(&mut app);
    let styles = app.styles().clone();
    let documents = app.arranged().rect("documents").unwrap();
    let strip = strip_of(&app, &buf, "documents");
    // The caps take the margin and the last cell; the group's name gives way.
    assert!(strip.starts_with("‹ ") && strip.ends_with('›') && !strip.contains("Documents"), "{strip}");
    assert!(strip.contains("chapter-9.md") && !strip.contains("chapter-1.md"), "the active tab in view: {strip}");
    let (left, right) = ((documents.x, documents.y), (documents.right() - 1, documents.y));
    assert_eq!(buf[left].bg, styles.of(Paint::Button).bg.unwrap(), "more to the left");
    assert_eq!(buf[right].fg, styles.of(Paint::TextDisabled).fg.unwrap(), "nothing more to the right");
    // A cap lights under the pointer and says what it does.
    mouse(&mut app, MouseEventKind::Moved, left.0, left.1);
    let buf = redraw(&mut app);
    assert_eq!(buf[left].bg, styles.of(Paint::ButtonHover).bg.unwrap());
    assert!(text(&buf)[39].starts_with(" Click: scroll the tabs left"), "{}", text(&buf)[39]);
    // ‹ scrolls a tab at a time, to the first.
    for _ in 0..9 {
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), left.0, left.1);
        mouse(&mut app, MouseEventKind::Up(MouseButton::Left), left.0, left.1);
        redraw(&mut app);
    }
    let buf = redraw(&mut app);
    let strip = strip_of(&app, &buf, "documents");
    assert!(strip.starts_with("‹ · chapter-1.md × ") && !strip.contains("chapter-9.md"), "{strip}");
    assert_eq!(buf[left].fg, styles.of(Paint::TextDisabled).fg.unwrap(), "nothing more to the left");
    // › scrolls back one.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), right.0, right.1);
    let buf = redraw(&mut app);
    let strip = strip_of(&app, &buf, "documents");
    assert!(strip.starts_with("‹ · chapter-2.md × "), "{strip}");
    // Another tab chosen scrolls into view.
    app.set_focus(Point { group: "documents".into(), tab: Some(tabs[7]) });
    let buf = redraw(&mut app);
    let strip = strip_of(&app, &buf, "documents");
    assert!(strip.contains("chapter-8.md ×") && !strip.contains("chapter-2.md"), "{strip}");
}

#[test]
fn a_tab_dropped_on_a_strip_goes_in_at_its_insert_mark() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let tabs = file_tabs(&mut app, &["a.md", "b.md", "c.md"]);
    redraw(&mut app);
    let styles = app.styles().clone();
    let order = |app: &App, group: &str| app.panels.shown(group, &app.filter()).map(|tab| tab.id).collect::<Vec<_>>();
    let [a, b, c] = [tabs[0], tabs[1], tabs[2]].map(|tab| tab_rect(&app, tab));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), c.x + 3, c.y);
    // Over the left half of a: before it, marked in the cell before it.
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), a.x + 2, a.y);
    assert_eq!(app.dropping(), Some(&Drop::Insert { group: "documents".into(), before: Some(tabs[0]) }));
    let buf = redraw(&mut app);
    let mark = &buf[(a.x - 1, a.y)];
    assert_eq!(
        (mark.symbol(), mark.fg, mark.bg),
        ("┃", styles.of(Paint::DropzoneBorder).fg.unwrap(), styles.of(Paint::Dropzone).bg.unwrap())
    );
    assert!(text(&buf)[39].starts_with(" Drop: insert in Documents before a.md"), "{}", text(&buf)[39]);
    // Where it already is, it would not move.
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), c.right() - 2, c.y);
    assert_eq!(app.dropping(), None);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), b.right() - 2, b.y);
    assert_eq!(app.dropping(), None, "just after b is where it is");
    // Over the left half of b: dropped between a and b.
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), b.x + 1, b.y);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), b.x + 1, b.y);
    assert_eq!(order(&app, "documents"), [tabs[0], tabs[2], tabs[1]]);
    assert_eq!(app.point().tab, Some(tabs[2]), "focused where it landed");

    // Onto another group's strip: in among its tabs, here the first.
    let buf = redraw(&mut app);
    let agents = app.arranged().rect("agents").unwrap();
    let a = tab_rect(&app, tabs[0]);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), a.x + 3, a.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), agents.x + 6, agents.y);
    assert_eq!(app.dropping(), Some(&Drop::Insert { group: "agents".into(), before: None }));
    let marked = redraw(&mut app);
    assert_eq!(marked[(agents.x, agents.y)].symbol(), "┃", "an empty strip is marked at its start");
    assert_ne!(buf[(agents.x, agents.y)].symbol(), "┃");
    assert!(text(&marked)[39].starts_with(" Drop: insert at the end of Agents"), "{}", text(&marked)[39]);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), agents.x + 6, agents.y);
    assert_eq!(order(&app, "agents"), [tabs[0]]);
    assert_eq!(order(&app, "documents"), [tabs[2], tabs[1]]);
}

#[test]
fn a_session_tab_carries_its_agent_or_shell_mark_and_fixed_panels_no_close() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    app.focus_group("projects");
    select_session(&mut app, "s2");
    press(&mut app, KeyCode::Enter);
    let rows = screen(&mut app, 160, 40);
    let agents = rows.iter().find(|row| row.ends_with(" Agents")).unwrap();
    assert!(agents.contains(" ◆ fixture agent × "), "{agents}");
    let terminals = rows.iter().find(|row| row.contains(" Terminals")).unwrap();
    assert!(terminals.contains(" ❯ build shell × "), "{terminals}");
    // Projects beside another tab: a strip tab with no close button.
    let projects = app.panels.find(&Resource::Projects).unwrap();
    app.move_tab(projects, "agents");
    let rows = screen(&mut app, 160, 40);
    let agents = rows.iter().find(|row| row.contains(" fixture agent × ")).unwrap();
    assert!(agents.contains("  Projects  "), "{agents}");
    assert!(!app.hits.iter().any(|(_, hit)| matches!(hit, Hit::TabClose { tab, .. } if *tab == projects)));
}

// 017 Phase 10: menus, palette, dialogs and row fitting.

/// The palette is raised over a screen blended toward `surface`: its title
/// on `surface.strip`, its body on `surface.raised`, a shadow below and to
/// the right; the status line is not dimmed. Resize dims nothing.
#[test]
fn menus_the_palette_and_dialogs_rise_over_a_dimmed_screen_with_a_shadow() {
    let (mut app, before) = drawn(GlyphSet::Unicode, "documents");
    let styles = app.styles().clone();
    for opened in ["ctrl+p", "ctrl+k,w", "ctrl+k,?,a"] {
        keys(&mut app, opened);
        let buf = redraw(&mut app);
        let rect = hit_rect(&app, |hit| *hit == Hit::Overlay);
        assert_eq!(buf[(rect.x + 1, rect.y)].bg, styles.of(Paint::SurfaceStrip).bg.unwrap(), "{opened}: strip");
        let body = (rect.x + 1, rect.bottom() - 1);
        assert_eq!(buf[body].bg, styles.of(Paint::SurfaceRaised).bg.unwrap(), "{opened}: raised");
        // Behind: the same text, its colours blended, the shadow darker.
        let behind = (rect.right() + 2, rect.y + 1);
        assert_eq!(buf[behind].symbol(), before[behind].symbol(), "{opened}");
        assert_ne!(buf[behind].fg, before[behind].fg, "{opened}: dimmed");
        let shadow = (rect.right(), rect.y + 1);
        assert_ne!(buf[shadow].fg, buf[behind].fg, "{opened}: the shadow");
        assert_eq!(buf[(0, 39)].bg, before[(0, 39)].bg, "{opened}: the status line stays");
        keys(&mut app, "esc");
    }
    let buf = redraw(&mut app);
    assert_eq!(buf, before, "closed, the screen is as it was");
    app.invoke(Cmd::ResizeSplit, Target { item: Item::None, tab: None, group: Some("documents".into()) });
    let buf = redraw(&mut app);
    assert!(app.overlay.is_some());
    assert_eq!(buf[(60, 10)].bg, before[(60, 10)].bg, "Resize dims nothing");
}

/// The parts of a drawn row, split where it has two spaces or more: a
/// row of a menu or the palette is its label and its key, nothing more.
fn row_parts(buf: &ratatui::buffer::Buffer, row: Rect) -> Vec<String> {
    let line: String = (row.left()..row.right()).map(|x| buf[(x, row.y)].symbol()).collect();
    line.split("  ")
        .map(|part| part.trim().trim_start_matches('›').trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

/// Rows of menus and the palette show their label and key only and hover
/// on `surface.hover`; the hovered row, or with none the selected one, puts
/// in the status line what it does, or for a disabled row why it cannot
/// run, before and after a click on it (spec 019 Menus 4, acceptance 4).
#[test]
fn menu_and_palette_rows_hover_and_name_themselves_and_why_they_are_unavailable() {
    use crate::tui::commands::Category;
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let styles = app.styles().clone();
    let status = |buf: &ratatui::buffer::Buffer| text(buf)[39].clone();
    let reason = "select an open document first";

    // A Ctrl+K category: the selected row, then a hovered one.
    keys(&mut app, "ctrl+k,f");
    let at = Cmd::in_category(Category::Files).iter().position(|cmd| *cmd == Cmd::Save).unwrap();
    for _ in 0..at {
        press(&mut app, KeyCode::Down);
    }
    let buf = redraw(&mut app);
    assert!(status(&buf).contains(&format!("   {reason}")), "{}", status(&buf));
    assert!(!status(&buf).contains("Save"), "a whole label is not repeated: {}", status(&buf));
    for (rect, hit) in app.hits.clone() {
        if let Hit::Menu(Row::Command(cmd)) = hit {
            assert_eq!(row_parts(&buf, rect), [cmd.meta().label.to_string(), cmd.meta().key.to_string()]);
        }
    }
    let scratch = hit_rect(&app, |hit| *hit == Hit::Menu(Row::Command(Cmd::Save)));
    assert_eq!(buf[(scratch.x + 1, scratch.y)].fg, styles.of(Paint::TextDisabled).fg.unwrap(), "disabled");
    let second = Cmd::in_category(Category::Files)[usize::from(at == 0)];
    let row = hit_rect(&app, |hit| *hit == Hit::Menu(Row::Command(second)));
    mouse(&mut app, MouseEventKind::Moved, row.x + 2, row.y);
    let buf = redraw(&mut app);
    assert_eq!(buf[(row.right() - 1, row.y)].bg, styles.of(Paint::SurfaceHover).bg.unwrap());
    assert_eq!(buf[(scratch.right() - 1, scratch.y)].bg, styles.of(Paint::SurfaceSelected).bg.unwrap());
    let about = second.meta().about;
    assert!(status(&buf).contains(&format!("   {}", &about[..about.len().min(40)])), "{}", status(&buf));
    mouse(&mut app, MouseEventKind::Moved, row.x + 3, row.y);
    assert!(app.take_quiet(), "the same row: no redraw");
    // A click on the disabled row leaves the menu open, its reason shown.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), scratch.x + 2, scratch.y);
    let buf = redraw(&mut app);
    assert!(app.menu.is_some(), "the menu stays: {:?} {:?}", app.menu, app.notice);
    assert!(status(&buf).contains(reason), "{:?} {:?} {}", app.menu, app.notice, status(&buf));
    keys(&mut app, "esc");

    // A context menu: each row its label and keys.
    app.notice = None;
    app.nav.activate("alpha", &id("p1"));
    screen(&mut app, 160, 40);
    let session =
        hit_rect(&app, |hit| matches!(hit, Hit::NavRow { key: Key::Session(_, _, s), .. } if s.as_str() == "s1"));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), session.x + 2, session.y);
    mouse(&mut app, MouseEventKind::Moved, 0, 39);
    let buf = redraw(&mut app);
    for (rect, hit) in app.hits.clone() {
        if let Hit::Context(cmd) = hit {
            assert_eq!(row_parts(&buf, rect), [cmd.meta().label.to_string(), cmd.keys()]);
        }
    }
    assert!(status(&buf).contains(&format!("   {}", Cmd::Open.meta().about)), "the selected Open: {}", status(&buf));
    let resume = hit_rect(&app, |hit| *hit == Hit::Context(Cmd::ResumeSession));
    mouse(&mut app, MouseEventKind::Moved, resume.x + 2, resume.y);
    let buf = redraw(&mut app);
    assert!(status(&buf).contains("   it is still running"), "{}", status(&buf));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), resume.x + 2, resume.y);
    let buf = redraw(&mut app);
    assert!(matches!(app.overlay, Some(Overlay::Context(_))), "the menu stays");
    assert!(status(&buf).contains("it is still running"), "{}", status(&buf));
    keys(&mut app, "esc");

    // The palette: no category beside a row; hover a row, then the
    // selection names itself again.
    app.notice = None;
    keys(&mut app, "ctrl+p");
    let buf = redraw(&mut app);
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no palette") };
    let labels: Vec<String> = picker.labels().iter().map(ToString::to_string).collect();
    for (rect, hit) in app.hits.clone() {
        if let Hit::Picker(n) = hit {
            let cmd = Cmd::ALL.into_iter().find(|cmd| cmd.meta().label == labels[n]).unwrap();
            assert_eq!(row_parts(&buf, rect), [labels[n].clone(), cmd.keys()]);
        }
    }
    let row = hit_rect(&app, |hit| *hit == Hit::Picker(1));
    mouse(&mut app, MouseEventKind::Moved, row.x + 2, row.y);
    let buf = redraw(&mut app);
    assert_eq!(buf[(row.right() - 1, row.y)].bg, styles.of(Paint::SurfaceHover).bg.unwrap());
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("no palette") };
    let (hovered, selected) = (picker.whole(1).unwrap(), picker.whole(0).unwrap());
    let about = |label: &str| Cmd::ALL.into_iter().find(|cmd| cmd.meta().label == label).unwrap().meta().about;
    assert_eq!(hovered, about(&labels[1]), "a command's description");
    let start = |said: &str| said.chars().take(30).collect::<String>();
    assert!(status(&buf).contains(&format!("   {}", start(&hovered))), "{}", status(&buf));
    mouse(&mut app, MouseEventKind::Moved, 0, 39);
    let buf = redraw(&mut app);
    assert!(status(&buf).contains(&format!("   {}", start(&selected))), "{}", status(&buf));
    keys(&mut app, "s,a,v,e");
    let row = hit_rect(&app, |hit| *hit == Hit::Picker(0));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), row.x + 2, row.y);
    let buf = redraw(&mut app);
    assert!(matches!(app.overlay, Some(Overlay::Picker(..))), "the palette stays");
    assert!(status(&buf).contains(reason), "{}", status(&buf));
    keys(&mut app, "esc");
}

/// Draws `app` on a screen too short for the menus and the palette.
fn short(app: &mut App) {
    screen(app, 100, 14);
}

/// A left click two cells into `rect`.
fn click_in(app: &mut App, rect: Rect) -> Vec<Effect> {
    let mut effects = mouse(app, MouseEventKind::Down(MouseButton::Left), rect.x + 2, rect.y);
    effects.extend(mouse(app, MouseEventKind::Up(MouseButton::Left), rect.x + 2, rect.y));
    effects
}

/// A cell of a navigator row that nothing drawn over it covers.
fn navigator_behind(app: &App) -> (u16, u16) {
    app.hits
        .iter()
        .filter(|(_, hit)| matches!(hit, Hit::NavRow { .. }))
        .flat_map(|(rect, _)| (rect.left()..rect.right()).map(move |x| (x, rect.y)))
        .find(|&(x, y)| matches!(app.hit_at(x, y), Some(Hit::NavRow { .. })))
        .expect("a navigator row beside the list")
}

/// Turns the wheel down `turns` notches over the cell, drawing after each
/// `rows` high.
fn wheel_down_at(app: &mut App, (x, y): (u16, u16), turns: usize, rows: u16) {
    for _ in 0..turns {
        mouse(app, MouseEventKind::ScrollDown, x, y);
        screen(app, 100, rows);
    }
}

fn wheel_down(app: &mut App, at: (u16, u16), turns: usize) {
    wheel_down_at(app, at, turns, 14);
}

/// Spec 019 Menus 1 and 3, acceptance 3: with the mouse alone on a screen
/// too short for the lists, the `Ctrl+K Commands` keycap opens the root as
/// a menu, a click opens a category, the wheel over it scrolls to its last
/// command and a click runs it; the wheel scrolls the palette's list and a
/// context menu's, and a click runs a row. The navigator behind never
/// moves. A click in a menu off its rows keeps it open; one outside closes
/// it, acting on nothing.
#[test]
fn the_mouse_alone_opens_wheels_and_clicks_the_menu_the_palette_and_a_context_menu() {
    use crate::tui::commands::Category;
    let mut app = app();
    app.focus_group("projects");
    app.nav.activate("alpha", &id("p1"));
    short(&mut app);
    let selected = app.nav.selected.clone();
    assert!(selected.is_some());

    // The keycap opens the root, longer than the room it has.
    let rect = hit_rect(&app, |hit| *hit == Hit::Commands);
    click_in(&mut app, rect);
    assert_eq!(app.menu, Some(Menu::Root { selected: 0 }));
    short(&mut app);
    let bar = bar_for(&app, &Scrolls::Menu).expect("the root overflows fourteen rows");
    assert_eq!(bar.extent.offset, 0);
    // The wheel beside the menu moves nothing behind it.
    let behind = navigator_behind(&app);
    wheel_down(&mut app, behind, 2);
    assert_eq!(app.nav.selected, selected, "the navigator behind stays");
    assert_eq!(bar_for(&app, &Scrolls::Menu).unwrap().extent.offset, 0, "nor the menu, from outside it");
    // Over the menu, its list scrolls.
    let palette = hit_rect(&app, |hit| *hit == Hit::Menu(Row::Palette));
    wheel_down(&mut app, (palette.x + 2, palette.y), 1);
    assert!(bar_for(&app, &Scrolls::Menu).unwrap().extent.offset > 0, "{:?}", app.menu);
    assert_eq!(app.nav.selected, selected);
    // A click on the menu's frame keeps it.
    let frame = hit_rect(&app, |hit| *hit == Hit::Overlay);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), frame.x + 1, frame.y);
    assert!(app.menu.is_some(), "a click in the menu off its rows keeps it");

    // A category, wheeled to its last command, which a click runs.
    let views = Row::Category(Category::Views.index());
    let rect = hit_rect(&app, |hit| *hit == Hit::Menu(views));
    click_in(&mut app, rect);
    assert_eq!(app.menu, Some(Menu::Category { category: Category::Views, selected: 0 }));
    short(&mut app);
    let row = hit_rect(&app, |hit| matches!(hit, Hit::Menu(_)));
    wheel_down(&mut app, (row.x + 2, row.y), 20);
    let last = *Cmd::in_category(Category::Views).last().unwrap();
    assert_eq!(last, Cmd::Theme);
    let bar = bar_for(&app, &Scrolls::Menu).unwrap();
    assert_eq!(bar.extent.offset, bar.extent.most(), "wheeled to the end");
    let rect = hit_rect(&app, |hit| *hit == Hit::Menu(Row::Command(last)));
    click_in(&mut app, rect);
    assert!(app.menu.is_none());
    assert_eq!(picker_of(&app).0, "Theme", "Theme… ran");
    assert_eq!(app.nav.selected, selected);
    keys(&mut app, "esc");

    // A click outside the menu closes it and acts on nothing behind.
    short(&mut app);
    let rect = hit_rect(&app, |hit| *hit == Hit::Commands);
    click_in(&mut app, rect);
    short(&mut app);
    let (x, y) = navigator_behind(&app);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), x, y);
    assert!(app.menu.is_none(), "closed");
    assert_eq!(app.nav.selected, selected, "the click went no further");

    // The palette from its keycap: the wheel scrolls its list, keeping the
    // selection in view; a click runs a row.
    short(&mut app);
    let rect = hit_rect(&app, |hit| *hit == Hit::Palette);
    click_in(&mut app, rect);
    short(&mut app);
    let bar = bar_for(&app, &Scrolls::Picker).expect("the palette overflows fourteen rows");
    let behind = navigator_behind(&app);
    wheel_down(&mut app, behind, 1);
    assert_eq!(bar_for(&app, &Scrolls::Picker).unwrap().extent.offset, bar.extent.offset, "not from outside");
    let row = hit_rect(&app, |hit| matches!(hit, Hit::Picker(_)));
    let mut turns = 0;
    let about = loop {
        let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("the palette closed") };
        let at = picker.labels().iter().position(|label| *label == "About");
        if let Some(rect) = at.and_then(|n| app.hits.iter().find(|(_, hit)| *hit == Hit::Picker(n))) {
            break rect.0;
        }
        assert!(turns < 60, "About never scrolled into view");
        wheel_down(&mut app, (row.x + 2, row.y), 1);
        turns += 1;
    };
    let after = bar_for(&app, &Scrolls::Picker).unwrap().extent;
    assert!(after.offset > bar.extent.offset, "the list scrolled: {after:?}");
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!() };
    assert!((after.offset..after.offset + after.view).contains(&picker.selected), "the selection kept in view");
    click_in(&mut app, about);
    assert!(matches!(app.overlay, Some(Overlay::About)), "About ran");
    assert_eq!(app.nav.selected, selected);
    keys(&mut app, "esc");

    // A context menu longer than its room, ten rows: the wheel scrolls it,
    // a click runs an entry shown then.
    screen(&mut app, 100, 10);
    let session =
        hit_rect(&app, |hit| matches!(hit, Hit::NavRow { key: Key::Session(_, _, s), .. } if s.as_str() == "s1"));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), session.x + 2, session.y);
    let selected = app.nav.selected.clone();
    screen(&mut app, 100, 10);
    let bar = bar_for(&app, &Scrolls::Context).expect("the session's menu overflows ten rows");
    assert_eq!(bar.extent.offset, 0);
    let row = hit_rect(&app, |hit| matches!(hit, Hit::Context(_)));
    wheel_down_at(&mut app, (row.x + 2, row.y), 5, 10);
    let bar = bar_for(&app, &Scrolls::Context).unwrap();
    assert_eq!(bar.extent.offset, bar.extent.most(), "wheeled to the end");
    assert_eq!(app.nav.selected, selected, "the navigator behind stays");
    assert!(matches!(&app.overlay, Some(Overlay::Context(_))), "the menu stays open");
    assert!(app.hits.iter().all(|(_, hit)| *hit != Hit::Context(Cmd::Open)), "Open scrolled out");
    assert!(app.hits.iter().any(|(_, hit)| *hit == Hit::More), "More…, the last entry, shown");
    let end = hit_rect(&app, |hit| *hit == Hit::Context(Cmd::EndSession));
    click_in(&mut app, end);
    assert!(!matches!(app.overlay, Some(Overlay::Context(_)) | None), "End ran: {:?}", app.overlay.is_some());
}

/// A row cut to fit ends in `…`; the status line then says its whole
/// label before what it does or why it cannot run.
#[test]
fn a_cut_row_names_its_whole_label_before_its_reason() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    screen(&mut app, 160, 40);
    let session =
        hit_rect(&app, |hit| matches!(hit, Hit::NavRow { key: Key::Session(_, _, s), .. } if s.as_str() == "s1"));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), session.x + 2, session.y);
    let wide = Hit::Context(Cmd::ResumeSession).name(&app).unwrap();
    assert!(wide.starts_with("it is still running"), "whole, the row needs no label: {wide}");
    let all = screen(&mut app, 22, 30).join("\n");
    assert!(all.contains(" Resume agent or …"), "{all}");
    let cut = Hit::Context(Cmd::ResumeSession).name(&app).unwrap();
    assert_eq!(cut, format!("Resume agent or shell: {wide}"));
    assert_eq!(Hit::Context(Cmd::Open).name(&app).unwrap(), Cmd::Open.meta().about, "Open fits");
}

/// A dialog's choices are buttons, `[ Label ]`: the letter that chooses
/// one is underlined, hover lights one and names it, and a press shows it
/// pressed and chooses it only when released over it.
#[test]
fn dialog_buttons_hover_press_and_choose_on_release_over_them() {
    use ratatui::style::Modifier;

    use crate::tui::editing::{Answer, Ask};
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let styles = app.styles().clone();
    let status = |buf: &ratatui::buffer::Buffer| text(buf)[39].clone();
    app.open_overlay(Overlay::Ask(Box::new(Ask {
        title: "Quit?".into(),
        lines: vec!["Leave Scry.".into()],
        choices: vec![('q', "Quit".into(), Answer::Quit), ('c', "Cancel".into(), Answer::Cancel)],
    })));
    let buf = redraw(&mut app);
    let all = text(&buf).join("\n");
    assert!(all.contains("[ Quit ]  [ Cancel ]"), "{all}");
    let quit = hit_rect(&app, |hit| *hit == Hit::Choice('q'));
    let cancel = hit_rect(&app, |hit| *hit == Hit::Choice('c'));
    assert_eq!(buf[(quit.x, quit.y)].bg, styles.of(Paint::Button).bg.unwrap());
    assert!(buf[(quit.x + 2, quit.y)].modifier.contains(Modifier::UNDERLINED), "q chooses it");
    mouse(&mut app, MouseEventKind::Moved, cancel.x + 1, cancel.y);
    let buf = redraw(&mut app);
    assert_eq!(buf[(cancel.x, cancel.y)].bg, styles.of(Paint::ButtonHover).bg.unwrap());
    assert_eq!(buf[(quit.x, quit.y)].bg, styles.of(Paint::Button).bg.unwrap());
    assert!(status(&buf).starts_with(" Click: Cancel (c) · Input →"), "{}", status(&buf));
    // Pressed on Quit, released off it: nothing.
    assert_eq!(mouse(&mut app, MouseEventKind::Down(MouseButton::Left), quit.x + 1, quit.y), Vec::new());
    let buf = redraw(&mut app);
    assert!(buf[(quit.x, quit.y)].modifier.contains(Modifier::REVERSED), "pressed");
    assert_eq!(mouse(&mut app, MouseEventKind::Up(MouseButton::Left), 0, 0), Vec::new());
    assert!(app.overlay.is_some(), "released off the button");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), quit.x + 1, quit.y);
    assert_eq!(mouse(&mut app, MouseEventKind::Up(MouseButton::Left), quit.x + 2, quit.y), vec![Effect::Quit]);
}

/// A navigator row that does not fit ends in `…`, and hovering it names it
/// whole; the status line cuts a long selected path at its start.
#[test]
fn a_long_navigator_row_ends_in_an_ellipsis_and_a_long_path_keeps_its_end() {
    let now = Instant::now();
    let long = format!("/s/{}/atlas-of-everything", ["deeply", "nested", "folders"].repeat(12).join("/"));
    let mut workspaces = workspaces();
    workspaces[0].apply(
        Update::Snapshot(vec![
            project("p1", "an-atlas-whose-name-is-much-too-long-for-the-navigator", &["r1"]),
            project("p2", "notes", &[]),
            root("r1", &long, None),
        ]),
        now,
    );
    let mut app = App::new(workspaces, GlyphSet::Unicode, BTreeMap::new(), false, true);
    app.focus_group("projects");
    let buf = redraw(&mut app);
    let rows = text(&buf);
    let project = nav_row(&app, &Key::Project("alpha".into(), id("p1")));
    let row = &rows[usize::from(project.y)];
    let cells: String = row.chars().skip(usize::from(project.x)).take(usize::from(project.width)).collect();
    assert!(cells.trim_end().ends_with('…') && cells.contains("an-atlas-whose"), "{cells:?}");
    mouse(&mut app, MouseEventKind::Moved, project.x + 3, project.y);
    let buf = redraw(&mut app);
    assert!(text(&buf)[39].contains("an-atlas-whose-name-is-much-too-long-for-the-navigator"), "{}", text(&buf)[39]);
    // The root selected: its path, cut at its start, keeps its end.
    app.nav.select(Key::Root("alpha".into(), id("p1"), id("r1")));
    mouse(&mut app, MouseEventKind::Moved, 0, 39);
    let status = text(&redraw(&mut app))[39].clone();
    assert!(status.contains("   …/") && status.contains("/folders/atlas-of-everything"), "{status}");
    assert!(!status.contains("/s/deeply"), "{status}");
}

// 017 Phase 11: vertical scrollbars.

/// The bar recorded for `scrolls`, as last drawn.
fn bar_for(app: &App, scrolls: &Scrolls) -> Option<crate::tui::scrollbar::Bar> {
    app.hits.iter().find_map(|(_, hit)| match hit {
        Hit::Scrollbar { scrolls: of, bar, thumb: false } if of == scrolls => Some(*bar),
        _ => None,
    })
}

/// Clicks a bar's track at its last cell, below the thumb.
fn page_down(app: &mut App, bar: crate::tui::scrollbar::Bar) {
    let (x, y) = (bar.track.x, bar.track.bottom() - 1);
    mouse(app, MouseEventKind::Down(MouseButton::Left), x, y);
    mouse(app, MouseEventKind::Up(MouseButton::Left), x, y);
}

/// alpha with forty sessions in atlas, each needing input.
fn crowded() -> App {
    let now = Instant::now();
    let mut alpha = Workspace::new("alpha", id("w1"), true);
    let mut rows = vec![project("p1", "atlas", &[])];
    for n in 1..=40 {
        rows.push(session(&format!("s{n}"), Some("p1"), "running", &format!("agent {n}")));
        rows.push(attention(&format!("s{n}"), "needsInput", true, true));
    }
    alpha.apply(Update::Snapshot(rows), now);
    alpha.apply(Update::Link(Link::Connected), now);
    let mut app = App::new(vec![alpha], GlyphSet::Unicode, BTreeMap::new(), false, true);
    app.set_theme(crate::tui::style::built_in("tokyo-night").unwrap());
    app.nav.activate("alpha", &id("p1"));
    app
}

#[test]
fn the_navigator_and_attention_show_bars_on_overflow_that_page_and_keep_the_selection_shown() {
    let mut app = crowded();
    app.focus_group("projects");
    let buf = redraw(&mut app);
    let projects = app.arranged().rect("projects").unwrap();
    let bar = bar_for(&app, &Scrolls::Navigator).expect("forty sessions overflow the navigator");
    assert_eq!(bar.track.x, projects.right() - 1, "its last column");
    assert_eq!(bar.extent.offset, 0);
    let styles = app.styles().clone();
    let thumb = bar.thumb_rect();
    assert_eq!(buf[(thumb.x, thumb.y)].bg, styles.filled(Paint::BorderFocused).bg.unwrap(), "focused");
    // Rows stop short of the bar: a row's hit and hover end before it.
    let row = hit_rect(&app, |hit| matches!(hit, Hit::NavRow { .. }));
    assert_eq!(row.right(), bar.track.x);
    page_down(&mut app, bar);
    redraw(&mut app);
    let paged = bar_for(&app, &Scrolls::Navigator).unwrap();
    assert!(paged.extent.offset > 0, "a page down: {:?}", paged.extent);
    let selected = app.nav.selected.clone().unwrap();
    let selected_row = nav_row(&app, &selected);
    assert!(selected_row.y > projects.y, "the selection came along, shown");
    // The wheel over the bar scrolls the view.
    mouse(&mut app, MouseEventKind::ScrollUp, paged.track.x, paged.track.y);
    redraw(&mut app);
    assert!(bar_for(&app, &Scrolls::Navigator).unwrap().extent.offset < paged.extent.offset);

    // Attention: forty items in a short panel.
    let attention = app.arranged().rect("attention").unwrap();
    let bar = bar_for(&app, &Scrolls::Attention).expect("forty items overflow Attention");
    assert_eq!(bar.track.x, attention.right() - 1);
    assert_eq!(buf[(bar.thumb_rect().x, bar.thumb_rect().y)].bg, styles.of(Paint::ScrollbarThumb).bg.unwrap());
    page_down(&mut app, bar);
    redraw(&mut app);
    assert_eq!(app.panel.top(), bar.extent.view, "one page");
}

#[test]
fn menus_the_palette_and_review_scroll_their_lists_by_the_bar() {
    use crate::tui::commands::Category;
    let mut app = crowded();
    // The palette lists every command, more than its fourteen rows.
    let target = app.capture();
    app.open_palette(target.clone(), None);
    redraw(&mut app);
    let bar = bar_for(&app, &Scrolls::Picker).expect("every command overflows the palette");
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the palette") };
    let rect = hit_rect(&app, |hit| *hit == Hit::Overlay);
    assert_eq!(bar.track.x, rect.right() - 1, "in the right margin");
    let rows = app.hits.iter().filter(|(_, hit)| matches!(hit, Hit::Picker(_))).count();
    assert_eq!(bar.extent, crate::tui::scrollbar::Extent::new(picker.shown.len(), rows, 0));
    page_down(&mut app, bar);
    assert!(app.overlay().is_some(), "the palette stays open");
    redraw(&mut app);
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the palette") };
    assert_eq!(picker.selected, rows, "the selection follows onto the page");
    assert_eq!(bar_for(&app, &Scrolls::Picker).unwrap().extent.offset, rows);
    // The thumb, dragged, scrolls in proportion.
    let bar = bar_for(&app, &Scrolls::Picker).unwrap();
    let thumb = bar.thumb_rect();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), thumb.x, thumb.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), thumb.x, bar.track.bottom() + 3);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), thumb.x, bar.track.bottom() + 3);
    redraw(&mut app);
    assert_eq!(bar_for(&app, &Scrolls::Picker).unwrap().extent.offset, bar.extent.most(), "the end");
    press(&mut app, KeyCode::Esc);

    // A Ctrl+K category longer than a short screen has room for.
    let category = Category::ALL.into_iter().max_by_key(|category| Cmd::in_category(*category).len()).unwrap();
    app.menu = Some(crate::tui::menus::Menu::Category { category, selected: 0 });
    screen(&mut app, 160, 12);
    let bar = bar_for(&app, &Scrolls::Menu).expect("the category overflows twelve rows");
    page_down(&mut app, bar);
    assert!(app.menu.is_some(), "the menu stays open");
    let Some(crate::tui::menus::Menu::Category { selected, .. }) = app.menu else { panic!("{:?}", app.menu) };
    let page = bar.extent.view.min(bar.extent.most());
    assert_eq!(selected, page + bar.extent.view - 1, "the last row of the next page");
    screen(&mut app, 160, 12);
    assert_eq!(bar_for(&app, &Scrolls::Menu).unwrap().extent.offset, page);
    app.menu = None;

    // A context menu at the bottom of a short screen.
    app.open_context(target, Some((10, 2)));
    screen(&mut app, 160, 7);
    let bar = bar_for(&app, &Scrolls::Context).expect("the commands overflow");
    page_down(&mut app, bar);
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("the menu stays open") };
    let page = (bar.extent.offset + bar.extent.view).min(bar.extent.most());
    assert_eq!(menu.top, page, "a page on");
    assert!(
        (page..page + bar.extent.view).contains(&menu.selected) && menu.current().is_some(),
        "the selection scrolled out moves onto the page, never onto a separator: {menu:?}"
    );
}

#[test]
fn reviews_columns_scroll_together_by_their_bars() {
    use crate::tui::docview::tests::{app as documents, opened};
    let mut app = documents();
    let long = (1..=100).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n") + "\n";
    opened(&mut app, "/s/atlas/notes.md", &long);
    app.review(&("alpha".to_string(), "/s/atlas/notes.md".to_string()));
    redraw(&mut app);
    let bars: Vec<_> = app
        .hits
        .iter()
        .filter_map(|(_, hit)| match hit {
            Hit::Scrollbar { scrolls: Scrolls::Review, bar, thumb: false } => Some(*bar),
            _ => None,
        })
        .collect();
    assert_eq!(bars.len(), 3, "one per column");
    assert!(bars.iter().all(|bar| bar.extent == bars[0].extent && bar.track.y == bars[0].track.y));
    page_down(&mut app, bars[1]);
    let Some(Overlay::Review { top, .. }) = app.overlay() else { panic!("Review stays open") };
    assert_eq!(*top, bars[1].extent.view);
}

#[test]
fn a_terminals_history_view_shows_a_bar_over_its_last_column_and_the_live_screen_none() {
    let mut app = app();
    attached(&mut app, "s2", 20, 5);
    redraw(&mut app);
    let tab = app.panels.find(&session_resource("s2")).unwrap();
    assert_eq!(bar_for(&app, &Scrolls::Terminal(tab)), None, "the live screen has no bar");
    keys(&mut app, "shift+pageup");
    redraw(&mut app);
    let body = app.pane(&session_resource("s2")).unwrap();
    let bar = bar_for(&app, &Scrolls::Terminal(tab)).expect("its history view has one");
    assert_eq!(bar.track.x, body.right() - 1, "over the view's last column");
    assert_eq!(bar.extent.total, 30 + usize::from(body.height).max(5));
    let before = term_of(&app, "s2").top;
    page_down(&mut app, bar);
    assert_ne!(term_of(&app, "s2").top, before, "a click on the track pages");
    assert!(term_of(&app, "s2").history, "still in the history view");
}

// 017 Phase 12: horizontal scrolling.

use crate::tui::scrollbar::Extent;

/// The bars that scroll `scrolls`, as last drawn, by axis.
fn bars_for(app: &App, scrolls: &Scrolls) -> (Option<crate::tui::scrollbar::Bar>, Option<crate::tui::scrollbar::Bar>) {
    use crate::tui::scrollbar::Axis;
    let of = |axis: Axis| {
        app.hits.iter().find_map(|(_, hit)| match hit {
            Hit::Scrollbar { scrolls: of, bar, thumb: false } if of == scrolls && bar.axis == axis => Some(*bar),
            _ => None,
        })
    };
    (of(Axis::Vertical), of(Axis::Horizontal))
}

#[test]
fn a_live_screen_larger_than_its_view_shows_both_bars_that_scroll_it_and_fit_asks_for_the_whole_view() {
    let mut app = app();
    attached(&mut app, "s2", 400, 100);
    redraw(&mut app);
    let tab = app.panels.find(&session_resource("s2")).unwrap();
    let body = app.pane(&session_resource("s2")).unwrap();
    let (down, across) = bars_for(&app, &Scrolls::Terminal(tab));
    let (down, across) = (down.expect("taller than the view"), across.expect("wider than the view"));
    assert_eq!(down.track, Rect { x: body.right() - 1, width: 1, ..body }, "over the view's last column");
    assert_eq!(across.track, Rect { y: body.bottom() - 1, height: 1, width: body.width - 1, ..body });
    assert_eq!(down.extent, Extent::new(100, usize::from(body.height - 1), 0), "the screen alone, live");
    assert_eq!(across.extent, Extent::new(400, usize::from(body.width - 1), 0));
    assert!(!term_of(&app, "s2").history, "live, not the history view");

    // The thumb dragged sideways pans; the horizontal wheel pans on.
    let thumb = across.thumb_rect();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), thumb.x, thumb.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), across.track.right() + 5, thumb.y);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), across.track.right() + 5, thumb.y);
    assert_eq!(term_of(&app, "s2").left, 400 - u32::from(body.width - 1), "dragged to the end");
    mouse(&mut app, MouseEventKind::ScrollLeft, body.x + 2, body.y + 2);
    assert_eq!(term_of(&app, "s2").left, 400 - u32::from(body.width - 1) - 4);
    // A click below the vertical thumb pages down the screen.
    page_down(&mut app, down);
    assert_eq!(term_of(&app, "s2").screen_extent(body.height - 1).offset, usize::from(body.height - 1));
    assert!(!term_of(&app, "s2").history, "still live");

    // Fit asks for the view's full size: the bars take none of it.
    let fit = app.fit("alpha", "s2");
    let size = Size::new(u32::from(body.width), u32::from(body.height)).unwrap();
    assert!(matches!(fit, Some(Effect::Link(0, Command::Resize { size: asked, .. })) if asked == size), "{fit:?}");
}

#[test]
fn a_history_view_wider_than_its_view_scrolls_sideways_too() {
    let mut app = app();
    attached(&mut app, "s2", 400, 5);
    keys(&mut app, "shift+pageup");
    redraw(&mut app);
    let tab = app.panels.find(&session_resource("s2")).unwrap();
    let (down, across) = bars_for(&app, &Scrolls::Terminal(tab));
    assert!(down.is_some() && across.is_some(), "history up and down, the screen's width sideways");
    mouse(&mut app, MouseEventKind::ScrollRight, across.unwrap().track.x, across.unwrap().track.y);
    assert_eq!(term_of(&app, "s2").left, 4, "the wheel over the bar");
    assert!(term_of(&app, "s2").history, "still in the history view");
}

#[test]
fn reviews_columns_scroll_sideways_together_when_a_line_is_wider() {
    use crate::tui::docview::tests::{app as documents, opened};
    use crate::tui::scrollbar::Axis;
    let mut app = documents();
    opened(&mut app, "/s/atlas/notes.md", &format!("short\n{}END\n", "z".repeat(300)));
    app.review(&("alpha".to_string(), "/s/atlas/notes.md".to_string()));
    redraw(&mut app);
    let across: Vec<_> = app
        .hits
        .iter()
        .filter_map(|(_, hit)| match hit {
            Hit::Scrollbar { scrolls: Scrolls::Review, bar, thumb: false } if bar.axis == Axis::Horizontal => {
                Some(*bar)
            }
            _ => None,
        })
        .collect();
    assert_eq!(across.len(), 3, "one under each column");
    assert!(across.iter().all(|bar| bar.extent == across[0].extent && bar.track.y == across[0].track.y));
    assert_eq!(across[0].extent.total, 303);
    // The horizontal wheel anywhere over Review scrolls the three.
    mouse(&mut app, MouseEventKind::ScrollRight, across[1].track.x + 2, across[1].track.y - 1);
    let Some(Overlay::Review { left, .. }) = app.overlay() else { panic!("Review stays open") };
    assert_eq!(*left, 4);
    // A thumb dragged to the end shows the line's end in every column.
    let thumb = across[2].thumb_rect();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), thumb.x, thumb.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), across[2].track.right() + 3, thumb.y);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), across[2].track.right() + 3, thumb.y);
    let Some(Overlay::Review { left, .. }) = app.overlay() else { panic!("Review stays open") };
    assert_eq!(*left, across[2].extent.most());
    let screen = screen(&mut app, 160, 40).join("\n");
    assert_eq!(screen.matches("zEND").count(), 2, "the draft and the base; the server's text is still read: {screen}");
}

fn double_click_heading(app: &mut App, key: &Key) -> String {
    redraw(app);
    let row = nav_row(app, key);
    for _ in 0..2 {
        mouse(app, MouseEventKind::Down(MouseButton::Left), row.x + 3, row.y);
        mouse(app, MouseEventKind::Up(MouseButton::Left), row.x + 3, row.y);
    }
    assert!(app.overlay.is_none());
    shown(app)
}

#[test]
fn double_click_folds_groups_and_the_active_project_without_losing_its_single_folder() {
    use crate::tui::navigator::Group;
    let mut app = app();
    let second = launched(session("s4", Some("p1"), "running", "second agent"), "fa");
    app.workspaces[0].apply(Update::Changes(vec![put(second)]), Instant::now());
    let project = Key::Project("alpha".into(), id("p1"));
    let agents = Key::Group("alpha".into(), Some(id("p1")), Group::Agents);
    let files = Key::Group("alpha".into(), Some(id("p1")), Group::Files);
    assert!(double_click_heading(&mut app, &project).contains("second agent"));
    let folded = double_click_heading(&mut app, &agents);
    assert!(folded.contains("▸ AGENTS") && !folded.contains("second agent") && folded.contains("▾ FILES"));
    assert!(double_click_heading(&mut app, &agents).contains("second agent"));
    let folded = double_click_heading(&mut app, &files);
    assert!(folded.contains("▸ FILES") && !folded.contains("Add folder") && folded.contains("second agent"));
    assert_eq!(app.nav.shown_folders(&app.workspaces), []);
    assert!(!double_click_heading(&mut app, &project).contains("FILES"));
    assert!(app.nav.is_active("alpha", &id("p1")));

    let saved = crate::tui::persist::to_text(&app.state()).unwrap();
    let mut again = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    again.configure(Layouts::built_in(), Some(toml::from_str(&saved).unwrap()));
    assert!(shown(&mut again).contains("▸ ◇ atlas"));
    assert!(double_click_heading(&mut again, &project).contains("▸ FILES"));
    assert!(double_click_heading(&mut again, &files).contains("Add folder"));
    assert_eq!(again.nav.shown_folders(&again.workspaces).len(), 1);
}

#[test]
fn a_labels_plus_and_enter_run_its_command_in_the_project() {
    use crate::tui::navigator::Group;
    let now = Instant::now();
    let mut app = app();
    let second = launched(session("s4", Some("p1"), "running", "second agent"), "fa");
    app.workspaces[0].apply(Update::Changes(vec![put(second)]), now);
    app.nav.activate("alpha", &id("p1"));
    redraw(&mut app);
    let agents = Key::Group("alpha".into(), Some(id("p1")), Group::Agents);
    let plus = hit_rect(&app, |hit| matches!(hit, Hit::NavPlus { key, .. } if *key == agents));
    let row = nav_row(&app, &agents);
    assert_eq!((plus.y, plus.width), (row.y, 1));
    assert_eq!(redraw(&mut app)[(plus.x, plus.y)].symbol(), "+");
    mouse(&mut app, MouseEventKind::Moved, plus.x, plus.y);
    let status = text(&redraw(&mut app))[39].clone();
    assert!(status.contains("Click: New agent here in atlas"), "{status}");
    // New agent here lists the one agent profile first; Enter starts it in
    // the label's project.
    assert_eq!(io(mouse(&mut app, MouseEventKind::Down(MouseButton::Left), plus.x, plus.y)), []);
    let effects = io(press(&mut app, KeyCode::Enter));
    let [Effect::Link(0, Command::Create(create))] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!((&create.profile, create.project.as_ref()), (&id("fa"), Some(&id("p1"))));
    assert_eq!(app.nav.selected, Some(agents));
    // Enter on FILES's label: New file here, named in the project's first folder.
    app.focus_group("projects");
    app.nav.select(Key::Group("alpha".into(), Some(id("p1")), Group::Files));
    press(&mut app, KeyCode::Enter);
    let Some(Overlay::Prompt(prompt)) = &app.overlay else { panic!("no name prompt: {:?}", app.notice) };
    assert_eq!(prompt.folder_path, "/s/atlas");
}

#[test]
fn the_focus_mode_toggle_answers_a_click() {
    let mut app = app();
    redraw(&mut app);
    let toggle = hit_rect(&app, |hit| matches!(hit, Hit::FocusMode { .. }));
    let shown = text(&redraw(&mut app));
    assert!(shown[usize::from(toggle.y)].contains("Focus mode ◉"), "{}", shown[usize::from(toggle.y)]);
    mouse(&mut app, MouseEventKind::Moved, toggle.x, toggle.y);
    assert!(text(&redraw(&mut app))[39].contains("Click: turn Focus mode off"));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), toggle.x, toggle.y);
    assert!(!app.nav.focus_mode);
    let shown = text(&redraw(&mut app));
    assert!(shown[usize::from(toggle.y)].contains("Focus mode ○"), "{}", shown[usize::from(toggle.y)]);
}

#[test]
fn a_selected_or_hovered_session_row_names_where_it_runs() {
    let mut app = app();
    let mut shell = session("s2", Some("p1"), "running", "build shell");
    let cwd =
        serde_json::json!({"workspaceId": "w1", "rootId": "r1", "segments": [{"encoding": "utf8", "value": "src"}]});
    shell.value.insert("cwd".into(), cwd);
    app.workspaces[0].apply(Update::Changes(vec![put(shell)]), Instant::now());
    select_session(&mut app, "s2");
    app.focus_group("projects");
    let status = text(&redraw(&mut app))[39].clone();
    assert!(status.contains("/s/atlas/src"), "{status}");
    app.nav.select(Key::Project("alpha".into(), id("p1")));
    redraw(&mut app);
    let row = nav_row(&app, &Key::Session("alpha".into(), Some(id("p1")), id("s2")));
    mouse(&mut app, MouseEventKind::Moved, row.x + 3, row.y);
    let status = text(&redraw(&mut app))[39].clone();
    assert!(status.contains("/s/atlas/src"), "{status}");
}

/// The status line at `width` by 40, with its buffer.
fn status_at(app: &mut App, width: u16) -> (String, ratatui::buffer::Buffer) {
    let mut terminal = Terminal::new(TestBackend::new(width, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (text(&buf)[39].clone(), buf)
}

#[test]
fn the_status_line_ends_with_the_layout_button_then_the_keycaps_and_drops_the_button_first() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let styles = app.styles().clone();
    // At 80 columns the compact indicators stay, and the button and the
    // keycaps go.
    let (row, _) = status_at(&mut app, 80);
    assert!(row.ends_with("Compact: navigation hidden · ? 1 need you"), "{row}");
    assert!(!row.contains("Layout") && !row.contains("Ctrl+K"), "{row}");
    // Maximized, nothing is compact and nothing needs you unseen.
    app.toggle_maximize();
    for width in [172, 80] {
        let (row, buf) = status_at(&mut app, width);
        assert!(row.ends_with(" ⊞ Layout    Ctrl+K  Commands   Ctrl+P  Palette"), "{width}: {row}");
        let button = hit_rect(&app, |hit| *hit == Hit::Layout);
        assert_eq!(buf[(button.x + 1, 39)].symbol(), "⊞");
        assert_eq!(buf[(button.x, 39)].bg, styles.of(Paint::Button).bg.unwrap(), "the button's own cells");
        assert_eq!(button.right() + 2, hit_rect(&app, |hit| *hit == Hit::Commands).x, "two cells to the keycaps");
    }
    // Too narrow for all three: the button goes, the keycaps stay.
    let (row, _) = status_at(&mut app, 70);
    assert!(!row.contains("Layout") && row.ends_with(" Ctrl+K  Commands   Ctrl+P  Palette"), "{row}");
    assert!(!app.hits.iter().any(|(_, hit)| *hit == Hit::Layout));
    let (row, _) = status_at(&mut app, 60);
    assert!(!row.contains("Ctrl+K"), "{row}");
    // Hovered, it lights up and says what a click does.
    status_at(&mut app, 172);
    let button = hit_rect(&app, |hit| *hit == Hit::Layout);
    mouse(&mut app, MouseEventKind::Moved, button.x + 3, 39);
    let (row, buf) = status_at(&mut app, 172);
    assert_eq!(buf[(button.x + 3, 39)].bg, styles.of(Paint::ButtonHover).bg.unwrap());
    assert!(row.starts_with(" Click: the Layout menu"), "{row}");
}

#[test]
fn the_layout_button_opens_the_layout_menu_whose_join_and_maximize_name_their_reasons() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "projects");
    status_at(&mut app, 172);
    let button = hit_rect(&app, |hit| *hit == Hit::Layout);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), button.x + 2, 39);
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("the Layout menu") };
    assert_eq!(menu.title.as_deref(), Some("Layout"));
    assert_eq!(menu.commands(), crate::tui::commands::LAYOUT);
    let target = menu.target.clone();
    let (_, buf) = status_at(&mut app, 172);
    let all = text(&buf).join("\n");
    for label in ["Layout", "Switch layout…", "Split right", "Split down", "Join", "Maximize", "Reset layout"] {
        assert!(all.contains(label), "{label}:\n{all}");
    }
    assert!(all.contains("Input → Layout · target"), "{all}");
    // Raised over the button: above the status line, reaching its column.
    let rows: Vec<Rect> =
        app.hits.iter().filter(|(_, hit)| matches!(hit, Hit::Context(_))).map(|(rect, _)| *rect).collect();
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|row| row.bottom() < 39 && row.right() > button.x), "{rows:?} over {button:?}");
    // On the navigator, Join and Maximize are disabled with their reasons.
    let join = app.check(Cmd::Join, &target).unwrap_err();
    assert!(join.contains("navigator stays"), "{join}");
    assert!(app.check(Cmd::Maximize, &target).unwrap_err().contains("navigator"));
    let row = rows[3];
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), row.x + 2, row.y);
    assert!(matches!(app.overlay(), Some(Overlay::Context(_))), "a disabled row leaves the menu open");
    assert!(app.notice().is_some_and(|notice| notice.contains("navigator stays")));
    assert!(app.live.is_group("attention") && app.live.is_group("projects"));
    // Ctrl+K w y opens it too.
    app.close_overlay();
    keys(&mut app, "ctrl+k,w,y");
    assert!(matches!(app.overlay(), Some(Overlay::Context(menu)) if menu.title.as_deref() == Some("Layout")));
}

#[test]
fn maximize_from_the_layout_menu_marks_the_strip_whose_restore_mark_restores() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "agents");
    let styles = app.styles().clone();
    status_at(&mut app, 172);
    let button = hit_rect(&app, |hit| *hit == Hit::Layout);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), button.x + 2, 39);
    status_at(&mut app, 172);
    let maximize = hit_rect(&app, |hit| *hit == Hit::Context(Cmd::Maximize));
    let effects = mouse(&mut app, MouseEventKind::Down(MouseButton::Left), maximize.x + 2, maximize.y);
    assert!(resizes(&effects).is_empty(), "nothing is resized");
    assert_eq!(app.maximized(), Some("agents"));
    let (_, buf) = status_at(&mut app, 172);
    assert_eq!(groups_shown(&app), ["attention", "projects", "agents"]);
    let strip = app.arranged.rect("agents").unwrap();
    let mark = hit_rect(&app, |hit| matches!(hit, Hit::Restore { group } if group == "agents"));
    assert_eq!((mark.x, mark.y), (strip.right() - 2, strip.y), "before the strip's last cell");
    assert_eq!(buf[(mark.x, mark.y)].symbol(), "⊟");
    assert_eq!(buf[(mark.x, mark.y)].fg, styles.of(Paint::TextAccent).fg.unwrap());
    assert!(text(&buf)[usize::from(strip.y)].contains("Agents ⊟"), "{}", text(&buf)[usize::from(strip.y)]);
    // Hovered, it names what a click does; clicked, it restores.
    mouse(&mut app, MouseEventKind::Moved, mark.x, mark.y);
    let (row, _) = status_at(&mut app, 172);
    assert!(row.starts_with(" Click: restore the arrangement; Agents is maximized"), "{row}");
    let effects = mouse(&mut app, MouseEventKind::Down(MouseButton::Left), mark.x, mark.y);
    assert!(resizes(&effects).is_empty(), "nothing is resized");
    assert_eq!(app.maximized(), None);
    status_at(&mut app, 172);
    assert_eq!(groups_shown(&app).len(), 5);
    assert!(!app.hits.iter().any(|(_, hit)| matches!(hit, Hit::Restore { .. })), "no mark once restored");
}

#[test]
fn join_from_the_layout_menu_joins_the_focused_group_into_its_neighbour() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "terminals");
    status_at(&mut app, 172);
    let button = hit_rect(&app, |hit| *hit == Hit::Layout);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), button.x + 2, 39);
    status_at(&mut app, 172);
    let join = hit_rect(&app, |hit| *hit == Hit::Context(Cmd::Join));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), join.x + 2, join.y);
    assert!(app.overlay().is_none());
    assert!(!app.live.is_group("terminals"));
    assert_eq!(app.focus, "documents");
    // Reset layout brings it back.
    keys(&mut app, "ctrl+k,w,v");
    assert!(app.live.is_group("terminals"));
    // The last group beside nothing is refused with its reason.
    let target = Target { item: Item::None, tab: None, group: Some("documents".into()) };
    for group in ["terminals", "agents"] {
        app.focus_group(group);
        app.join();
    }
    let reason = app.check(Cmd::Join, &target).unwrap_err();
    assert_eq!(reason, "Documents has no group beside it to join");
}

#[test]
fn close_is_one_command_and_an_old_close_tab_in_recent_reads_as_it() {
    let text = "version = 1\nrecent = [\"view.close-tab\", \"view.close\", \"view.split-right\"]\n";
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, true);
    app.configure(Layouts::built_in(), Some(toml::from_str(text).unwrap()));
    assert_eq!(app.recent(), [Cmd::CloseView, Cmd::SplitRight], "listed once");
    let saved = crate::tui::persist::to_text(&app.state()).unwrap();
    assert!(saved.contains("\"view.close\"") && !saved.contains("close-tab"), "{saved}");
    // Ctrl+W closes the tab; the shell keeps running.
    let mut app = self::app();
    select_session(&mut app, "s2");
    press(&mut app, KeyCode::Enter);
    let effects = keys(&mut app, "ctrl+w");
    assert!(only_persist(&effects), "nothing is ended: {effects:?}");
    assert_eq!(app.panels.find(&session_resource("s2")), None);
    assert!(app.workspaces[0].row("session", &id("s2")).is_some());
}

#[test]
fn a_middle_press_on_a_tab_closes_it_and_never_ends_its_session() {
    let mut app = app();
    select_session(&mut app, "s1");
    press(&mut app, KeyCode::Enter);
    app.focus_group("projects");
    select_session(&mut app, "s2");
    press(&mut app, KeyCode::Enter);
    screen(&mut app, 160, 40);
    let tab = tab_hit(&app, &session_resource("s1"));
    let effects = mouse(&mut app, MouseEventKind::Down(MouseButton::Middle), tab.x + 1, tab.y);
    assert!(only_persist(&effects), "nothing is ended: {effects:?}");
    assert_eq!(app.panels.find(&session_resource("s1")), None);
    assert!(app.panels.find(&session_resource("s2")).is_some(), "only the tab under the pointer");
    assert!(app.workspaces[0].row("session", &id("s1")).is_some());
    // Projects stays open, saying why.
    screen(&mut app, 160, 40);
    let projects = app.panels.find(&Resource::Projects).unwrap();
    let rect = app.hits.iter().find(|(_, hit)| matches!(hit, Hit::Tab { tab, .. } if *tab == projects)).unwrap().0;
    mouse(&mut app, MouseEventKind::Down(MouseButton::Middle), rect.x + 1, rect.y);
    assert!(app.panels.find(&Resource::Projects).is_some());
    assert!(app.notice().is_some_and(|notice| notice.contains("stay open")), "{:?}", app.notice());
}

#[test]
fn close_others_closes_the_groups_other_tabs_and_is_refused_on_a_lone_tab() {
    let mut app = app();
    let d1 = app.panels.open("documents", Role::Document, None, file_resource("/s/atlas/a.md"));
    let d2 = app.panels.open("documents", Role::Document, None, file_resource("/s/atlas/b.md"));
    let d3 = app.panels.open("documents", Role::Document, None, file_resource("/s/atlas/c.md"));
    let t1 = app.panels.open("terminals", Role::Terminal, None, session_resource("s2"));
    let target = app.tab_target(d2, "documents".into());
    assert!(app.check(Cmd::CloseOthers, &target).is_ok());
    let effects = app.invoke(Cmd::CloseOthers, target.clone());
    assert!(effects.is_empty(), "{effects:?}");
    let left: Vec<u64> = app.panels.tabs.iter().map(|tab| tab.id).collect();
    assert!(left.contains(&d2) && left.contains(&t1), "{left:?}");
    assert!(!left.contains(&d1) && !left.contains(&d3), "{left:?}");
    assert_eq!(app.point(), Point { group: "documents".into(), tab: Some(d2) });
    assert_eq!(app.check(Cmd::CloseOthers, &target), Err("Documents has no other tab to close".into()));
    let projects = app.panels.find(&Resource::Projects).unwrap();
    let target = app.tab_target(projects, "projects".into());
    assert!(app.check(Cmd::CloseOthers, &target).is_err(), "Projects' group keeps Projects");
}

#[test]
fn open_to_the_side_opens_right_of_where_it_would_open_or_splits_one_off() {
    let mut app = app();
    let readme = Item::File { workspace: "alpha".into(), path: "/s/atlas/README.md".into() };
    let target = Target { item: readme.clone(), tab: None, group: None };
    assert!(app.check(Cmd::OpenToSide, &target).is_ok());
    app.invoke(Cmd::OpenToSide, target.clone());
    let resource = file_resource("/s/atlas/README.md");
    assert_eq!(group_of(&app, &resource).as_deref(), Some("agents"), "right of Documents");
    assert_eq!(app.focus, "agents");
    let tab = app.panels.find(&resource).unwrap();
    assert!(!app.panels.tab(tab).unwrap().temporary, "kept");
    // From Agents, nothing is to the right: a group splits off.
    app.invoke(Cmd::OpenToSide, target);
    let group = group_of(&app, &resource).unwrap();
    assert!(group.starts_with("split-"), "{group}");
    assert_eq!(app.live.right_of("agents"), Some(group.clone()));
    assert_eq!(app.focus, group);
    // An agent or shell opens with Open.
    let session = Target {
        item: Item::Session { workspace: "alpha".into(), project: Some(id("p1")), session: id("s2") },
        tab: None,
        group: None,
    };
    assert!(app.check(Cmd::OpenToSide, &session).is_err());
}

#[test]
fn go_to_tab_lists_every_tab_with_its_group_and_project_and_switches_to_it() {
    let mut app = app();
    let home = crate::tui::panels::ProjectRef { workspace: "alpha".into(), project: "p1".into() };
    let doc = app.panels.open("documents", Role::Document, Some(home), file_resource("/s/atlas/a.md"));
    let shell = app.panels.open("terminals", Role::Terminal, None, session_resource("s2"));
    app.set_focus(Point { group: "terminals".into(), tab: Some(shell) });
    keys(&mut app, "ctrl+k,w,o");
    let Some(Overlay::Picker(picker, _)) = &app.overlay else { panic!("a picker: {:?}", app.overlay) };
    assert_eq!(picker.title, "Go to tab");
    let choice = picker.choices.iter().find(|choice| choice.label.contains("a.md")).expect("the document's tab");
    assert_eq!(choice.detail, "Documents · alpha › atlas");
    assert!(picker.choices.iter().any(|choice| choice.detail.starts_with("Terminals")), "every group's tabs");
    keys(&mut app, "a,.,m,d,enter");
    assert_eq!(app.point(), Point { group: "documents".into(), tab: Some(doc) });
    assert!(app.overlay.is_none());
}

#[test]
fn go_to_attention_selects_the_first_item_that_needs_input() {
    let mut app = app();
    keys(&mut app, "ctrl+k,i,a");
    assert_eq!(app.focus, "attention");
    assert_eq!(app.panel.selected, Some((0, id("s1"))), "s1 needs input");
    // Enter acts on it at once.
    press(&mut app, KeyCode::Enter);
    assert_eq!(group_of(&app, &session_resource("s1")).as_deref(), Some("agents"));
}

// 019 Phase 06: context menus.

/// alpha's atlas with README.md kept open and src/main.rs open beside it:
/// their tabs.
fn two_documents(app: &mut App) -> (u64, u64) {
    let home = || Some(crate::tui::panels::ProjectRef { workspace: "alpha".into(), project: "p1".into() });
    let file = |path: &str| Resource::File { workspace: "alpha".into(), path: path.into() };
    app.open_document(file("/s/atlas/README.md"), home());
    let readme = app.panels.find(&file("/s/atlas/README.md")).unwrap();
    app.keep(readme);
    app.open_document(file("/s/atlas/src/main.rs"), home());
    let main = app.panels.find(&file("/s/atlas/src/main.rs")).unwrap();
    screen(app, 160, 40);
    (readme, main)
}

/// Spec 019 acceptance 1: every target's context menu holds at most eight
/// entries, in groups divided by separator lines, then More…, which opens
/// the palette over that target's commands and no others.
#[test]
fn every_targets_context_menu_is_at_most_eight_entries_then_more_with_its_commands_only() {
    use crate::tui::commands::{CONTEXT_MOST, Kind, context_more};
    use crate::tui::menus::Entry;
    let mut app = app();
    let (readme, main) = two_documents(&mut app);
    let tab = |tab: u64| {
        let found = app.panels.tab(tab).unwrap();
        (found.view.clone(), found.group.clone())
    };
    let (readme_view, documents) = tab(readme);
    let (main_view, _) = tab(main);
    let at = |item, tab, group: &str| Target { item, tab, group: Some(group.to_string()) };
    let file = |path: &str| Item::File { workspace: "alpha".into(), path: path.into() };
    let entry = |segments: &[&str], folder| Item::Entry {
        workspace: "alpha".into(),
        project: id("p1"),
        root: id("r1"),
        segments: segments.iter().map(ToString::to_string).collect(),
        folder,
    };
    // A document's text is its presentation's.
    app.panels.presentation.insert(main_view.key(), crate::tui::document::Presentation::Diff);
    let readme_text = at(file("/s/atlas/README.md"), Some(readme), &documents);
    assert_eq!(app.context_kind(&readme_text), Kind::Edit);
    assert_eq!(app.context_kind(&at(file("/s/atlas/src/main.rs"), Some(main), &documents)), Kind::Diff);
    app.panels.presentation.insert(readme_view.key(), crate::tui::document::Presentation::Source);
    assert_eq!(app.context_kind(&readme_text), Kind::Source);
    app.panels.presentation.remove(&readme_view.key());
    let session = Item::Session { workspace: "alpha".into(), project: Some(id("p1")), session: id("s1") };
    let targets = [
        (Kind::File, at(entry(&["README.md"], false), None, "projects")),
        (Kind::Folder, at(entry(&["docs"], true), None, "projects")),
        (
            Kind::ProjectFolder,
            at(Item::Root { workspace: "alpha".into(), project: id("p1"), root: id("r1") }, None, "projects"),
        ),
        (Kind::Project, at(Item::Project("alpha".into(), id("p1")), None, "projects")),
        (Kind::Workspace, at(Item::Workspace("alpha".into()), None, "projects")),
        (Kind::Filter, at(Item::Files { workspace: "alpha".into(), project: id("p1") }, None, "projects")),
        (Kind::Session, at(session, None, "attention")),
        (Kind::Tab, at(file("/s/atlas/README.md"), Some(readme), &documents)),
        (Kind::Edit, readme_text.clone()),
        (Kind::Preview, at(file("/s/atlas/data.json"), None, &documents)),
        (Kind::Source, readme_text),
        (Kind::Diff, at(file("/s/atlas/src/main.rs"), Some(main), &documents)),
        (Kind::Empty, at(Item::None, None, "agents")),
    ];
    for (kind, target) in targets {
        app.close_overlay();
        app.open_context_as(target.clone(), kind, Some((60, 4)));
        screen(&mut app, 160, 40);
        let Some(Overlay::Context(menu)) = app.overlay() else { panic!("{kind:?}: no menu") };
        let commands = menu.commands();
        assert!(!commands.is_empty() && commands.len() <= CONTEXT_MOST, "{kind:?}: {commands:?}");
        assert_eq!(menu.entries.last(), Some(&Entry::More), "{kind:?}: More… last");
        assert_ne!(menu.entries[0], Entry::Separator, "{kind:?}");
        assert!(
            menu.entries.windows(2).all(|pair| !(pair[0] == Entry::Separator && pair[1] == Entry::Separator)),
            "{kind:?}: {:?}",
            menu.entries
        );
        let more: Vec<&str> = context_more(kind, &target.item).iter().map(|cmd| cmd.meta().label).collect();
        assert!(commands.iter().all(|cmd| more.contains(&cmd.meta().label)), "{kind:?}: {commands:?} in {more:?}");
        let row = hit_rect(&app, |hit| *hit == Hit::More);
        click_in(&mut app, row);
        let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("{kind:?}: More… opens the palette") };
        let listed: Vec<&str> = picker.choices.iter().map(|choice| choice.label.as_str()).collect();
        assert_eq!(listed, more, "{kind:?}: only the target's commands");
        assert_eq!(picker.scope, format!("Commands › {}", kind.label()));
        assert_eq!(picker.query, "", "{kind:?}: no > prompt");
    }
}

/// Spec 019 Context menus 1: a right-click focuses the panel it lands in,
/// as a click does, before its menu opens: a tab in an unfocused group, a
/// terminal's view, an empty group, whose Layout… opens the Layout menu.
#[test]
fn a_right_click_focuses_its_panel_first_and_an_empty_areas_layout_opens_the_layout_menu() {
    use crate::tui::commands::Kind;
    let mut app = app();
    let (readme, main) = two_documents(&mut app);
    select_session(&mut app, "s2");
    app.focus_group("projects");
    press(&mut app, KeyCode::Enter);
    app.focus_group("projects");
    screen(&mut app, 160, 40);
    // README.md's tab, not the active one, in Documents, not focused.
    let tab = hit_rect(&app, |hit| matches!(hit, Hit::Tab { tab, .. } if *tab == readme));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), tab.x + 1, tab.y);
    assert_eq!(app.point().tab, Some(readme), "focused and shown, as a click would");
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no menu") };
    assert_eq!((menu.kind, menu.target.tab), (Some(Kind::Tab), Some(readme)));
    assert_eq!(menu.commands()[..3], [Cmd::CloseView, Cmd::CloseOthers, Cmd::KeepOpen]);
    press(&mut app, KeyCode::Esc);
    assert_ne!(app.point().tab, Some(main));
    // The build shell's terminal, in Terminals: its session's menu.
    app.focus_group("projects");
    screen(&mut app, 160, 40);
    let view = hit_rect(
        &app,
        |hit| matches!(hit, Hit::View { tab, .. } if app.panels.tab(*tab).is_some_and(|tab| tab.view == session_resource("s2"))),
    );
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), view.x + 2, view.y + 1);
    assert_eq!(app.focused_resource(), Some(&session_resource("s2")));
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no menu") };
    assert_eq!(menu.kind, Some(Kind::Session));
    press(&mut app, KeyCode::Esc);
    // Agents, empty: its menu's Layout… opens the Layout menu.
    let agents = hit_rect(&app, |hit| matches!(hit, Hit::Content { group } if group == "agents"));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), agents.x + 2, agents.y + 2);
    assert_eq!(app.focus(), "agents");
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no menu") };
    assert_eq!(menu.kind, Some(Kind::Empty));
    screen(&mut app, 160, 40);
    let layout = hit_rect(&app, |hit| *hit == Hit::Context(Cmd::LayoutMenu));
    click_in(&mut app, layout);
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("the Layout menu") };
    assert_eq!((menu.title.as_deref(), menu.kind), (Some("Layout"), None));
    assert_eq!(menu.commands(), crate::tui::commands::LAYOUT);
    assert!(!menu.entries.contains(&crate::tui::menus::Entry::More), "the Layout menu has no More…");
}

/// 017 Phase 14's finding: a file's or a session's tab lists Rename under
/// More…, and it runs; More…'s row says what it opens.
#[test]
fn a_file_or_session_tabs_more_lists_rename_which_runs() {
    let mut app = app();
    let (readme, _) = two_documents(&mut app);
    select_session(&mut app, "s2");
    app.focus_group("projects");
    press(&mut app, KeyCode::Enter);
    let shell = app.panels.find(&session_resource("s2")).unwrap();
    screen(&mut app, 160, 40);
    for (tab, rename, opened) in
        [(readme, "Rename", "Name: README.md"), (shell, "Rename agent or shell…", "build shell")]
    {
        let rect = hit_rect(&app, |hit| matches!(hit, Hit::Tab { tab: of, .. } if *of == tab));
        mouse(&mut app, MouseEventKind::Down(MouseButton::Right), rect.x + 1, rect.y);
        screen(&mut app, 160, 40);
        let more = hit_rect(&app, |hit| *hit == Hit::More);
        mouse(&mut app, MouseEventKind::Moved, more.x + 2, more.y);
        let status = screen(&mut app, 160, 40)[39].clone();
        assert!(status.contains("Every command on this tab, in the palette"), "{status}");
        click_in(&mut app, more);
        let Some(Overlay::Picker(picker, target)) = app.overlay() else { panic!("the palette") };
        assert_eq!(target.tab, Some(tab));
        let index = picker.choices.iter().position(|choice| choice.label == rename).expect(rename);
        assert_eq!(picker.choices[index].disabled, None, "{rename} can run");
        let row = picker.shown.iter().position(|shown| *shown == index).unwrap();
        if let Some(Overlay::Picker(picker, _)) = app.overlay_mut() {
            picker.select(row);
        }
        press(&mut app, KeyCode::Enter);
        assert!(
            !matches!(app.overlay(), Some(Overlay::Picker(..)) | None),
            "{rename} ran: {}",
            screen(&mut app, 160, 40).join("\n")
        );
        assert!(screen(&mut app, 160, 40).join("\n").contains(opened), "{rename}");
        app.close_overlay();
        screen(&mut app, 160, 40);
    }
}

/// 019 Phase 10 (Phase 09 finding 1): an open file's target names it
/// under its project, `alpha › atlas › docs/design.md`, never by its path
/// on the host, so the tab's menu, the Ctrl+K menu and the pickers that
/// title it are no wider than their rows. A file under no root keeps its
/// path.
#[test]
fn an_open_files_target_names_it_under_its_project_not_by_its_host_path() {
    let mut app = app();
    let home = Some(crate::tui::panels::ProjectRef { workspace: "alpha".into(), project: "p1".into() });
    let tab = app.panels.open("documents", Role::Document, home, file_resource("/s/atlas/docs/design.md"));
    app.set_focus(Point { group: "documents".into(), tab: Some(tab) });
    let crumb = "alpha › atlas › docs/design.md";
    assert_eq!(app.breadcrumb(&app.tab_target(tab, "documents".into())), crumb, "the tab's");
    assert_eq!(app.breadcrumb(&app.capture()), crumb, "the document text's, as the Ctrl+K menu captures it");
    // With no home, the project listing its root.
    let loose = app.panels.open("documents", Role::Document, None, file_resource("/s/atlas/README.md"));
    assert_eq!(app.breadcrumb(&app.tab_target(loose, "documents".into())), "alpha › atlas › README.md");
    let outside = app.panels.open("documents", Role::Document, None, file_resource("/elsewhere/x.md"));
    assert_eq!(app.breadcrumb(&app.tab_target(outside, "documents".into())), "alpha › /elsewhere/x.md");
    // The Ctrl+K menu: its target line, as narrow as its rows allow.
    app.set_focus(Point { group: "documents".into(), tab: Some(tab) });
    keys(&mut app, "ctrl+k,f");
    let rows = screen(&mut app, 160, 40);
    let target = rows.iter().find(|row| row.contains("Target: ")).expect("the menu's target");
    assert!(target.contains(&format!("Target: {crumb}")) && !target.contains("/s/"), "{target}");
    // Go to tab's picker names the same target.
    keys(&mut app, "esc,ctrl+k,w,o");
    let rows = screen(&mut app, 160, 40);
    let target = rows.iter().find(|row| row.contains("Target: ")).expect("the picker's target");
    assert!(target.contains(&format!("Target: {crumb}")), "{target}");
}

/// 019 Phase 10 (Phase 09 finding 2): in `ascii` the status line's
/// `Input ->` and a breadcrumb's `>` draw no East Asian ambiguous-width
/// arrow.
#[test]
fn in_ascii_the_status_lines_input_arrow_and_breadcrumbs_are_ascii() {
    let mut app = App::new(workspaces(), GlyphSet::Ascii, BTreeMap::new(), false, true);
    app.focus_group("projects");
    screen(&mut app, 160, 40);
    let project = nav_row(&app, &Key::Project("alpha".into(), id("p1")));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), project.x + 3, project.y);
    assert!(matches!(app.overlay, Some(Overlay::Context(_))), "a context menu");
    let rows = screen(&mut app, 160, 40);
    let status = &rows[39];
    assert!(status.starts_with(" Input -> Context actions · target alpha > atlas"), "{status}");
    assert!(rows.iter().any(|row| row.contains(" alpha > atlas ")), "the menu's title:\n{}", rows.join("\n"));
    assert!(!rows.iter().any(|row| row.contains(['→', '›'])), "{}", rows.join("\n"));
}

/// 019 Phase 10 (Phase 09 finding 3), spec Menus 4: at 100 columns, while
/// a list is open, a notice never cuts away the row's description: a
/// refused click's own notice yields once another row is named and clears
/// when the list closes; one from before the list waits until it closes.
#[test]
fn a_notice_never_cuts_away_an_open_lists_row_and_a_refused_clicks_clears_with_the_list() {
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    let reason = "select an open document first";
    keys(&mut app, "ctrl+k,f");
    status_at(&mut app, 100);
    let scratch = hit_rect(&app, |hit| *hit == Hit::Menu(Row::Command(Cmd::Save)));
    mouse(&mut app, MouseEventKind::Moved, scratch.x + 2, scratch.y);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), scratch.x + 2, scratch.y);
    assert!(app.menu.is_some(), "the menu stays open");
    let (row, _) = status_at(&mut app, 100);
    assert!(row.contains(reason), "the clicked row's reason: {row}");
    // Another row hovered: its description, not the earlier refusal.
    let find = hit_rect(&app, |hit| *hit == Hit::Menu(Row::Command(Cmd::FindFile)));
    mouse(&mut app, MouseEventKind::Moved, find.x + 2, find.y);
    let (row, _) = status_at(&mut app, 100);
    assert!(row.contains("   Every file under"), "{row}");
    // Closed, the refusal goes with the list.
    keys(&mut app, "esc");
    assert!(app.menu.is_none());
    let (row, _) = status_at(&mut app, 100);
    assert!(!row.contains(reason), "{row}");
    assert_eq!(app.notice(), None);
    // A notice from before the palette opened waits while it is open; the
    // palette's longer target needs 150 columns for the row's reason.
    app.notify("Layout: Default, with every area in its place and nothing hidden");
    mouse(&mut app, MouseEventKind::Moved, 1, 1);
    keys(&mut app, "ctrl+p");
    keys(&mut app, "s,a,v,e");
    let (row, _) = status_at(&mut app, 150);
    assert!(!row.contains("Layout: Default") && row.contains(&format!("   {reason}")), "{row}");
    keys(&mut app, "esc");
    let (row, _) = status_at(&mut app, 150);
    assert!(row.contains("Layout: Default"), "back once the palette closes: {row}");
}

// 020 Phase 06: go to line, line numbers, the presentation row's chips,
// and a file's language and a project's recent files kept.

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn picker_title(app: &App) -> Option<String> {
    match app.overlay() {
        Some(Overlay::Picker(picker, _)) => Some(picker.title.clone()),
        _ => None,
    }
}

fn caret(app: &App, path: &str) -> (usize, usize) {
    let buffer = app.docs()[&("alpha".to_string(), path.to_string())].buffer.as_ref().unwrap();
    buffer.position(buffer.cursor())
}

fn chip_rect(app: &App, wanted: crate::tui::goto::Chip) -> Rect {
    hit_rect(app, |hit| matches!(hit, Hit::Chip { chip, .. } if *chip == wanted))
}

/// Go to line and language 1 to 3: `:42` and `:42:7` in the palette, Go
/// to line…, a line past the end, Edit's cursor moved to the line; the
/// position chip opens Go to line…; `line-numbers = false` drops the gutter.
#[test]
fn go_to_line_moves_the_cursor_of_source_and_edit() {
    use crate::tui::docview::tests::{app as documents, opened, settle};
    use crate::tui::goto::{Chip, GO_TO_LINE};
    const LONG: &str = "/s/atlas/long.txt";
    const NOTES: &str = "/s/atlas/notes.md";
    let mut app = documents();
    let text = (1..=100).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n") + "\n";
    opened(&mut app, LONG, &text);

    // Ctrl+P, then `:42`: `>` gives way to Go to line.
    keys(&mut app, "ctrl+p");
    typed(&mut app, ":42");
    assert_eq!(picker_title(&app).as_deref(), Some(GO_TO_LINE));
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { unreachable!() };
    assert_eq!((picker.query.as_str(), picker.labels()), (":42", vec!["Line 42"]));
    press(&mut app, KeyCode::Enter);
    assert_eq!(caret(&app, LONG), (41, 0));
    let all = crate::tui::docview::tests::draw(&mut app);
    assert!(all.contains("42:1"), "the position chip follows: {all}");

    keys(&mut app, "ctrl+p");
    typed(&mut app, ":42:7");
    press(&mut app, KeyCode::Enter);
    assert_eq!(caret(&app, LONG), (41, 6));

    // Go to line… opens the palette at `:`; Backspace past it lists commands.
    let target = app.capture();
    app.invoke(Cmd::GoToLine, target);
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the palette") };
    assert_eq!(picker.query, ":");
    assert!(picker.current().unwrap().disabled.is_some(), "nothing typed yet");
    typed(&mut app, "x");
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the palette") };
    assert_eq!(picker.labels(), vec!["Not a line: x"]);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the palette") };
    assert_eq!((picker.title.as_str(), picker.query.as_str()), (crate::tui::actions::PALETTE, ">"));
    press(&mut app, KeyCode::Esc);

    // A line past the end is the last, and it says so.
    keys(&mut app, "ctrl+p");
    typed(&mut app, ":500");
    press(&mut app, KeyCode::Enter);
    assert_eq!(caret(&app, LONG), (100, 0));
    assert!(app.notice().is_some_and(|notice| notice.contains("has 101 lines")), "{:?}", app.notice());

    // The position chip opens Go to line….
    crate::tui::docview::tests::draw(&mut app);
    let chip = chip_rect(&app, Chip::Position);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), chip.x, chip.y);
    assert_eq!(picker_title(&app).as_deref(), Some(GO_TO_LINE));
    typed(&mut app, "3");
    press(&mut app, KeyCode::Enter);
    assert_eq!(caret(&app, LONG), (2, 0));

    // Line numbers, then none.
    let numbered = shown(&mut app);
    assert!(numbered.contains("  3 line 3"), "{numbered}");
    app.set_documents(crate::tui::docview::DocSettings { line_numbers: false, ..app.documents().settings().clone() });
    let plain = shown(&mut app);
    assert!(plain.contains("line 3") && !plain.contains("3 line 3"), "{plain}");

    // Edit's cursor goes there, scrolled into view and its line open; Diff
    // has no lines to go to.
    let markdown =
        "# Title\n\n".to_string() + &(1..=60).map(|n| format!("Para *{n}*")).collect::<Vec<_>>().join("\n\n");
    opened(&mut app, NOTES, &markdown);
    keys(&mut app, "ctrl+p");
    typed(&mut app, ":61");
    press(&mut app, KeyCode::Enter);
    settle(&mut app);
    let doc = &app.docs()[&("alpha".to_string(), NOTES.to_string())];
    assert!(doc.scroll(crate::tui::document::Presentation::Preview) > 0);
    let preview = shown(&mut app);
    assert!(preview.contains("Para *30*") && !preview.contains("Title"), "{preview}");
    assert_eq!(caret(&app, NOTES), (60, 0));
    let target = app.capture();
    app.present(target.tab.unwrap(), crate::tui::document::Presentation::Diff);
    assert_eq!(app.check(Cmd::GoToLine, &target), Err("Go to line moves in the file's text; this shows Diff".into()));
}

/// Go to line and language 4: the language chip and Set language… list
/// the syntaxes with Auto detect; the choice highlights the file.
#[test]
fn the_language_chip_sets_a_files_language_and_auto_detect_returns_it() {
    use crate::tui::docview::tests::{app as documents, opened, settle};
    use crate::tui::goto::{Chip, SET_LANGUAGE};
    const PATH: &str = "/s/atlas/build.zzz";
    let key = ("alpha".to_string(), PATH.to_string());
    let mut app = documents();
    opened(&mut app, PATH, "fn main() {}\n");
    let facts = app.document_facts(&key, crate::tui::document::Presentation::Source);
    assert_eq!(facts[0].1, "Plain Text");
    redraw(&mut app);
    let chip = chip_rect(&app, Chip::Language);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), chip.x, chip.y);
    assert_eq!(picker_title(&app).as_deref(), Some(SET_LANGUAGE));
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { unreachable!() };
    let labels = picker.labels();
    assert_eq!(labels[0], "Auto detect");
    assert!(labels.contains(&"Rust") && labels.contains(&"Python"), "{labels:?}");
    assert!(picker.current().unwrap().detail.ends_with("current"), "Auto detect is in use");
    let rust = labels.iter().position(|label| *label == "Rust").unwrap();
    if let Some(Overlay::Picker(picker, _)) = app.overlay_mut() {
        picker.select(rust);
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.documents().language(&key), Some("Rust"));
    settle(&mut app);
    assert_eq!(app.document_facts(&key, crate::tui::document::Presentation::Source)[0].1, "Rust");
    assert_eq!(app.hint(&key), "Rust", "Source and Diff highlight it as Rust");

    // Set language… again: Rust is current; Auto detect returns to the name.
    let target = app.capture();
    app.invoke(Cmd::SetLanguage, target);
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the picker") };
    assert_eq!(picker.current().map(|choice| choice.label.as_str()), Some("Rust"));
    if let Some(Overlay::Picker(picker, _)) = app.overlay_mut() {
        picker.select(0);
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.documents().language(&key), None);
    assert_eq!(app.document_facts(&key, crate::tui::document::Presentation::Source)[0].1, "Plain Text");
}

/// Spec acceptance 1: a file's language set and files opened, the client
/// state saved and loaded into a new App, both kept.
#[test]
fn a_files_language_and_the_recent_files_are_kept_across_a_restart() {
    use crate::tui::docview::tests::{app as documents, open, opened};
    let mut app = documents();
    app.nav.activate("alpha", &id("p1"));
    opened(&mut app, "/s/atlas/a.txt", "alpha\n");
    let a = ("alpha".to_string(), "/s/atlas/a.txt".to_string());
    app.choose_language(a.clone(), Some("Rust".into()));
    open(&mut app, "/s/atlas/docs/b.txt", "p1");
    open(&mut app, "/s/atlas/c.txt", "p1");
    open(&mut app, "/s/notes/elsewhere.txt", "p2");

    let text = crate::tui::persist::to_text(&app.state()).unwrap();
    let state: crate::tui::persist::State = toml::from_str(&text).unwrap();
    let mut again = documents();
    again.configure(Layouts::built_in(), Some(state));
    assert_eq!(again.documents().language(&a), Some("Rust"));
    assert_eq!(
        again.documents().recent_files("alpha", "p1"),
        ["/s/atlas/c.txt", "/s/atlas/docs/b.txt", "/s/atlas/a.txt"]
    );

    // Find file with nothing typed lists them first, newest first.
    again.nav.activate("alpha", &id("p1"));
    let target = again.capture();
    again.invoke(Cmd::FindFile, target);
    let Some(Overlay::Picker(picker, _)) = again.overlay() else { panic!("Find file") };
    assert_eq!(picker.labels()[..3], ["c.txt", "docs/b.txt", "a.txt"], "{:?}", picker.labels());
    assert!(!picker.labels().contains(&"elsewhere.txt"), "another project's files are its own");
    assert_eq!(picker.current().unwrap().detail, "file · recent");
    // `:` first in Find file goes to a line.
    typed(&mut again, ":5");
    assert_eq!(picker_title(&again).as_deref(), Some(crate::tui::goto::GO_TO_LINE));
}

/// A Find in files hit in atlas's root `r1`.
fn text_hit(path: &str, line: u32, column: u32, text: &str) -> scryne_protocol::methods::TextHit {
    scryne_protocol::methods::TextHit {
        file: scryne_protocol::types::Location {
            workspace_id: id("w1"),
            root_id: id("r1"),
            segments: path.split('/').map(scryne_protocol::types::Name::utf8).collect(),
        },
        line,
        column,
        text: text.into(),
    }
}

/// The search job the effects start.
fn search_job(effects: &[Effect]) -> crate::tui::jobs::Job {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::File(job) if matches!(job.work, crate::tui::jobs::Work::Search { .. }) => Some((**job).clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no search in {effects:?}"))
}

fn search_news(app: &mut App, job: u64, news: crate::tui::jobs::News) {
    app.apply(crate::tui::model::Message { workspace: 0, generation: 0, update: Update::Job { id: job, news } });
}

/// Find in files 1 to 4 (plan Phase 07; questions 04, 3): the dialog's
/// query, `Aa`, globs and scope become `search.text`'s; hits fill the
/// project's tab in batches; Enter opens a hit at its line and byte
/// column, keeping the tab; from the tab the dialog refines the same
/// query; a new search cancels one running and its late hits are dropped;
/// Escape cancels; a search stopped at its limit says so and counts.
#[test]
fn find_in_files_fills_its_projects_tab_in_batches_opens_hits_and_refines_from_it() {
    use crate::tui::docview::tests::{app as documents, bytes, draw, reads, settle};
    use crate::tui::infiles::LIMIT;
    use crate::tui::jobs::{News, Searched, Work};
    let mut app = documents();
    let refused = app.check(Cmd::FindInFiles, &app.capture());
    assert_eq!(refused, Err("activate a project first: Find in files searches the active project's folders".into()));
    app.nav.activate("alpha", &id("p1"));
    let target = app.capture();
    app.invoke(Cmd::FindInFiles, target);
    assert!(matches!(app.overlay(), Some(Overlay::FindInFiles(_))), "{:?}", app.overlay().map(Overlay::name));
    let all = draw(&mut app);
    assert!(all.contains("Project atlas's folders, in workspace alpha") && all.contains("[ ] Aa Match case"), "{all}");
    typed(&mut app, "needle");
    // A click on `Aa` turns it on; Alt+C off and on again.
    let case = hit_rect(&app, |hit| *hit == Hit::Picker(3));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), case.x + 8, case.y);
    let Some(Overlay::FindInFiles(dialog)) = app.overlay() else { panic!("the dialog") };
    assert!(dialog.query.case);
    keys(&mut app, "alt+c");
    keys(&mut app, "alt+c");
    assert!(draw(&mut app).contains("[x] Aa Match case"));
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "*.txt, docs/**");
    let effects = press(&mut app, KeyCode::Enter);
    let job = search_job(&effects);
    let Work::Search { workspace: 0, search } = &job.work else { unreachable!() };
    assert_eq!(
        (search.project.as_ref(), search.query.as_str(), search.case_sensitive, search.regex),
        (Some(&id("p1")), "needle", true, false)
    );
    assert_eq!(
        (search.include.clone(), search.exclude.len(), search.max),
        (vec!["*.txt".into(), "docs/**".into()], 0, LIMIT)
    );
    let results = Resource::Results { workspace: "alpha".into(), project: "p1".into() };
    assert_eq!(app.focused_resource(), Some(&results), "its tab shows");
    let all = draw(&mut app);
    assert!(
        all.contains("Find in files") && all.contains("Searching atlas for “needle”… 0 results in 0 files"),
        "{all}"
    );

    // Hits arrive in batches, each under its file.
    search_news(&mut app, job.id, News::Hits(vec![text_hit("todo.txt", 3, 3, "a needle here")]));
    let all = draw(&mut app);
    assert!(all.contains("todo.txt  atlas") && all.contains("    3: a needle here"), "{all}");
    assert!(all.contains("1 result in 1 file"), "{all}");
    search_news(
        &mut app,
        job.id,
        News::Hits(vec![text_hit("docs/b.txt", 12, 1, "needle"), text_hit("docs/b.txt", 20, 5, "    needle")]),
    );
    search_news(&mut app, job.id, News::Searched(Searched::Complete));
    let all = draw(&mut app);
    assert!(all.contains("docs/b.txt  atlas") && all.contains("   20: needle"), "{all}");
    assert!(all.contains("3 results in 2 files for “needle” in atlas"), "{all}");
    assert_eq!(app.notice(), Some("Find in files: 3 results in 2 files for “needle” in atlas"));

    // Enter on a hit opens its file at the hit's line and byte column,
    // once read; the results tab stays.
    press(&mut app, KeyCode::Down);
    let effects = press(&mut app, KeyCode::Enter);
    assert!(only_persist(&effects), "{effects:?}");
    let file = Resource::File { workspace: "alpha".into(), path: "/s/atlas/todo.txt".into() };
    assert_eq!(app.focused_resource(), Some(&file));
    let effects = settle(&mut app);
    let [(request, ..)] = reads(&effects)[..] else { panic!("{effects:?}") };
    bytes(&mut app, request, "one\ntwo\na needle here\n", "rev1");
    settle(&mut app);
    assert_eq!(caret(&app, "/s/atlas/todo.txt"), (2, 2));
    let tab = app.panels.find(&results).expect("the results tab is kept");

    // From the tab, Find in files refines the same query.
    let group = group_of(&app, &results).unwrap();
    app.set_focus(Point { group, tab: Some(tab) });
    let target = app.capture();
    assert_eq!(target.item, Item::File { workspace: "alpha".into(), path: "/s/atlas/todo.txt".into() });
    app.invoke(Cmd::FindInFiles, target);
    let Some(Overlay::FindInFiles(dialog)) = app.overlay() else { panic!("the dialog") };
    assert_eq!(
        (dialog.query.text.as_str(), dialog.query.case, dialog.query.include.as_str()),
        ("needle", true, "*.txt, docs/**")
    );
    typed(&mut app, "s");
    let second = search_job(&press(&mut app, KeyCode::Enter));
    assert_eq!(app.panels.find(&results), Some(tab), "one tab per project");
    assert!(draw(&mut app).contains("Searching atlas for “needles”… 0 results"), "the old results gave way");

    // Another search while it runs cancels it; its late hits are dropped.
    let target = app.capture();
    app.invoke(Cmd::FindInFiles, target);
    keys(&mut app, "alt+w");
    let third = search_job(&press(&mut app, KeyCode::Enter));
    assert!(second.cancel.cancelled(), "the search it replaced is cancelled");
    let Work::Search { search, .. } = &third.work else { unreachable!() };
    assert_eq!(search.project, None, "the workspace's every root");
    search_news(&mut app, second.id, News::Hits(vec![text_hit("todo.txt", 3, 3, "a needles here")]));
    assert_eq!(app.searches().get("alpha", "p1").unwrap().count, 0);
    assert!(draw(&mut app).contains("Searching every folder of alpha for “needles”"));

    // Escape in the tab cancels it.
    press(&mut app, KeyCode::Esc);
    assert!(third.cancel.cancelled());
    assert!(draw(&mut app).contains("Cancelling… 0 results in 0 files"));
    search_news(&mut app, third.id, News::Searched(Searched::Cancelled));
    assert!(draw(&mut app).contains("Cancelled after 0 results in 0 files"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.focused_resource(), Some(&results), "Escape after the end cancels nothing");

    // A search stopped at its limit says so, and how many it found.
    let target = app.capture();
    app.invoke(Cmd::FindInFiles, target);
    let fourth = search_job(&press(&mut app, KeyCode::Enter));
    search_news(
        &mut app,
        fourth.id,
        News::Hits(vec![text_hit("todo.txt", 1, 1, "needles"), text_hit("todo.txt", 2, 1, "needles")]),
    );
    search_news(&mut app, fourth.id, News::Searched(Searched::Limit));
    let all = draw(&mut app);
    assert!(
        all.contains("Stopped at the result limit: 2 results in 1 file; refine the search to see the rest"),
        "{all}"
    );

    // Closing the tab forgets its results.
    app.close_tab(tab);
    assert!(app.searches().get("alpha", "p1").is_none());
}

/// Find in files 6 from a result (plan Phase 07): a right-click on a hit
/// selects it and opens its menu, with Open and Reveal in Files; Reveal
/// in Files selects the file in its project's Files, the folders above
/// it expanded, and focuses Projects; Open opens it at the hit.
#[test]
fn a_find_in_files_results_menu_reveals_its_file_in_files_and_opens_it_at_the_hit() {
    use crate::tui::docview::tests::{app as documents, draw};
    use crate::tui::jobs::{News, Searched};
    let mut app = documents();
    app.nav.activate("alpha", &id("p1"));
    let target = app.capture();
    app.invoke(Cmd::FindInFiles, target);
    typed(&mut app, "deep");
    let job = search_job(&press(&mut app, KeyCode::Enter));
    search_news(&mut app, job.id, News::Hits(vec![text_hit("a/b/c/deep.md", 4, 1, "deep")]));
    search_news(&mut app, job.id, News::Searched(Searched::Complete));
    draw(&mut app);
    let row = hit_rect(&app, |hit| matches!(hit, Hit::Result { row: 1, .. }));
    let tip = Hit::Result { group: String::new(), tab: 0, row: 1 };
    assert!(tip.hovers() && tip.is_row());
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), row.x + 3, row.y);
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no context menu") };
    assert_eq!(menu.commands(), [Cmd::Open, Cmd::OpenToSide, Cmd::CopyPath, Cmd::RevealInFiles]);
    let target = menu.target.clone();
    assert_eq!(target.item, Item::File { workspace: "alpha".into(), path: "/s/atlas/a/b/c/deep.md".into() });
    app.close_overlay();

    app.nav.expanded_folders.clear();
    app.invoke(Cmd::RevealInFiles, target.clone());
    let segments: Vec<String> = ["a", "b", "c", "deep.md"].map(str::to_string).to_vec();
    assert_eq!(app.nav.selected, Some(Key::File("alpha".into(), id("p1"), id("r1"), segments.clone())));
    assert!(app.nav.expanded_folders.contains(&("alpha".into(), id("p1"), id("r1"), segments[..3].to_vec())));
    assert_eq!(app.focused_resource(), Some(&Resource::Projects));

    // Open from the menu opens it at its hit.
    app.invoke(Cmd::Open, target);
    let file = Resource::File { workspace: "alpha".into(), path: "/s/atlas/a/b/c/deep.md".into() };
    assert_eq!(app.focused_resource(), Some(&file));
}

// 020 Phase 08: scratches.

use crate::tui::commands::Kind;
use crate::tui::document::State;

/// A scratch's key in alpha: its project and name.
fn scratch(project: &str, name: &str) -> DocKey {
    ("alpha".into(), crate::tui::document::scratch_path(project, name))
}

fn scratch_tab(app: &App, key: &DocKey) -> Option<u64> {
    app.panels.find(&Resource::File { workspace: key.0.clone(), path: key.1.clone() })
}

/// Closes a tab as Close does, asking first where it would.
fn close(app: &mut App, tab: u64) {
    let group = app.panels.tab(tab).unwrap().group.clone();
    let target = app.tab_target(tab, group);
    app.invoke(Cmd::CloseView, target);
}

/// The first cell of `needle` in a one-row `rect`.
fn cell_of(buf: &ratatui::buffer::Buffer, rect: Rect, needle: &str) -> (u16, u16) {
    let chars: Vec<String> = needle.chars().map(String::from).collect();
    (rect.x..rect.right())
        .find(|&x| {
            chars.iter().enumerate().all(|(index, c)| {
                let x = u16::try_from(index).map_or(u16::MAX, |index| x.saturating_add(index));
                x < rect.right() && buf[(x, rect.y)].symbol() == c
            })
        })
        .map_or_else(|| panic!("{needle} is not in {rect:?}"), |x| (x, rect.y))
}

/// New file and scratches 2 and 3: Ctrl+N opens `Scratch-N` in the active
/// project, the first N unused, sending nothing; closing its tab asks
/// nothing and hides it, listed in its project's Scratch group after its
/// Shells and before Files, from which it opens again; Quit names no
/// scratch even when this run keeps no drafts.
#[test]
fn new_scratch_takes_the_next_number_closes_without_asking_and_reopens_from_its_scratch_group() {
    let mut app = app();
    // Only client state is saved: nothing goes to the host.
    let local = |effects: Vec<Effect>| effects.iter().all(|effect| *effect == Effect::Persist);
    assert!(local(keys(&mut app, "ctrl+n")));
    assert_eq!(app.notice(), Some("New scratch: activate a project first; a scratch belongs to a project"));
    app.nav.activate("alpha", &id("p1"));
    assert!(local(keys(&mut app, "ctrl+n")), "nothing goes to the host");
    let first = scratch("p1", "Scratch-1");
    let doc = &app.docs()[&first];
    assert_eq!((doc.state, doc.text().map(|text| &**text)), (State::Editing, Some("")));
    let tab = scratch_tab(&app, &first).unwrap();
    assert_eq!(app.point().tab, Some(tab), "focused at once");
    let found = app.panels.tab(tab).unwrap();
    assert_eq!((found.role, found.temporary), (crate::tui::layout::Role::Scratch, false));
    assert_eq!(app.tab_label(found), "Scratch-1");
    typed(&mut app, "Agenda");
    assert_eq!(app.docs()[&first].text().map(|text| text.to_string()), Some("Agenda".into()));
    assert!(!app.modified(&first), "no modified mark: it closes without asking");
    // No path; New file, agent or shell here start in its project.
    let target = app.tab_target(tab, app.panels.tab(tab).unwrap().group.clone());
    assert_eq!(app.check(Cmd::CopyPath, &target), Err("a scratch has no file yet, so no path".into()));
    let place = app.place_of(&target).expect("its project's place");
    assert_eq!((place.workspace.as_str(), place.project), ("alpha", Some(id("p1"))));

    keys(&mut app, "ctrl+n");
    assert!(app.docs().contains_key(&scratch("p1", "Scratch-2")));
    close(&mut app, tab);
    assert!(app.overlay().is_none(), "closing a scratch asks nothing");
    shown(&mut app);
    assert!(scratch_tab(&app, &first).is_none() && app.docs().contains_key(&first), "hidden, not gone");
    keys(&mut app, "ctrl+n");
    assert!(app.docs().contains_key(&scratch("p1", "Scratch-3")), "1 and 2 are taken");

    let rows = screen(&mut app, 160, 40);
    let at = |text: &str| rows.iter().position(|row| row.contains(text)).unwrap_or_else(|| panic!("{text}"));
    let label = at("SCRATCH");
    assert!(at("build shell") < label && label < at("FILES"), "{}", rows.join("\n"));
    assert!(rows[label + 1].contains("Scratch-1  Agenda"), "{}", rows[label + 1]);
    assert!(rows[label + 2].contains("Scratch-2") && rows[label + 3].contains("Scratch-3"));

    app.focus_group("projects");
    app.nav.select(Key::Scratch("alpha".into(), id("p1"), "Scratch-1".into()));
    press(&mut app, KeyCode::Enter);
    let tab = scratch_tab(&app, &first).expect("opened again");
    assert_eq!(app.point().tab, Some(tab));
    assert_eq!(app.docs()[&first].text().map(|text| text.to_string()), Some("Agenda".into()));

    assert_eq!(app.quit(), vec![Effect::Quit], "no question names a scratch");
    assert!(app.overlay().is_none());
}

/// The Values table's Scratch tab and Scratch group: the tab's name in
/// italic on its `tab.*` role; a row's name on `text`, its first line on
/// `text.muted`.
#[test]
fn a_scratch_tab_is_italic_and_its_row_shows_its_name_then_its_first_line_muted() {
    use ratatui::style::Modifier;
    let (mut app, _) = drawn(GlyphSet::Unicode, "documents");
    app.nav.activate("alpha", &id("p1"));
    keys(&mut app, "ctrl+n");
    typed(&mut app, "First line");
    let tab = scratch_tab(&app, &scratch("p1", "Scratch-1")).unwrap();
    let buf = redraw(&mut app);
    let styles = app.styles().clone();
    let strip = hit_rect(&app, |hit| matches!(hit, Hit::Tab { tab: found, .. } if *found == tab));
    let name = &buf[cell_of(&buf, strip, "Scratch-1")];
    assert!(name.modifier.contains(Modifier::ITALIC), "{name:?}");
    assert_eq!(name.fg, styles.of(Paint::TabActive).fg.unwrap());
    let row = nav_row(&app, &Key::Scratch("alpha".into(), id("p1"), "Scratch-1".into()));
    assert_eq!(buf[cell_of(&buf, row, "Scratch-1")].fg, styles.of(Paint::Text).fg.unwrap());
    assert_eq!(buf[cell_of(&buf, row, "First line")].fg, styles.of(Paint::TextMuted).fg.unwrap());
}

/// A scratch's input destination on the status line names its project, as
/// its breadcrumb does, not `no project` (020 Phase 12, from the
/// walkthrough).
#[test]
fn a_scratchs_input_destination_names_its_project() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    keys(&mut app, "ctrl+n");
    let project = app.project_label("alpha", &id("p1"));
    let rows = screen(&mut app, 200, 40).join("\n");
    assert!(rows.contains(&format!("document Scratch-1 · {project} · alpha (type to edit")), "{rows}");
    assert!(!rows.contains("no project"), "{rows}");
}

/// New file and scratches 4: Discard scratch… from its tab's menu or its
/// row's asks once, naming it and its line count; Cancel keeps it,
/// Discard deletes it and its group goes with its last scratch.
#[test]
fn discard_scratch_asks_once_naming_it_and_its_lines_then_deletes_it() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    keys(&mut app, "ctrl+n");
    typed(&mut app, "one");
    press(&mut app, KeyCode::Enter);
    typed(&mut app, "two");
    press(&mut app, KeyCode::Enter);
    typed(&mut app, "three");
    let key = scratch("p1", "Scratch-1");
    let tab = scratch_tab(&app, &key).unwrap();
    let target = app.tab_target(tab, app.panels.tab(tab).unwrap().group.clone());
    assert!(crate::tui::commands::context(Kind::Tab, &target.item).concat().contains(&Cmd::DiscardScratch));
    app.invoke(Cmd::DiscardScratch, target);
    let Some(Overlay::Ask(ask)) = app.overlay() else { panic!("no question") };
    assert_eq!(ask.title, "Discard scratch?");
    assert_eq!(
        ask.lines,
        ["Scratch-1 in atlas has 3 lines.", "Discarding deletes it for good: it has no file, and no copy is kept."]
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.docs().contains_key(&key) && scratch_tab(&app, &key).is_some(), "Cancel keeps it");

    close(&mut app, tab);
    screen(&mut app, 160, 40);
    let row = Key::Scratch("alpha".into(), id("p1"), "Scratch-1".into());
    let rect = nav_row(&app, &row);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), rect.x + 2, rect.y);
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no context menu") };
    assert_eq!((menu.kind, menu.commands()), (Some(Kind::Scratch), vec![Cmd::Open, Cmd::DiscardScratch]));
    assert_eq!(app.breadcrumb(&menu.target), "alpha › atlas › Scratch-1");
    let target = menu.target.clone();
    press(&mut app, KeyCode::Esc);
    app.invoke(Cmd::DiscardScratch, target);
    assert!(matches!(app.overlay(), Some(Overlay::Ask(ask)) if ask.lines[0] == "Scratch-1 in atlas has 3 lines."));
    press(&mut app, KeyCode::Char('d'));
    assert!(!app.docs().contains_key(&key) && scratch_tab(&app, &key).is_none(), "gone for good");
    assert_eq!(app.notice(), Some("Discarded Scratch-1"));
    assert!(!shown(&mut app).contains("SCRATCH"), "no group without a scratch");
    assert_eq!(
        app.check(Cmd::DiscardScratch, &Target::none()),
        Err("select a scratch first: its row in a project's Scratch group, or its tab".into())
    );
}

/// New file and scratches 3: Find file lists the active project's
/// scratches by name and opens a hidden one.
#[test]
fn find_file_matches_the_active_projects_scratch_names_and_opens_a_hidden_one() {
    let mut app = app();
    app.nav.activate("alpha", &id("p1"));
    keys(&mut app, "ctrl+n");
    typed(&mut app, "kept");
    let key = scratch("p1", "Scratch-1");
    let tab = scratch_tab(&app, &key).unwrap();
    close(&mut app, tab);
    app.invoke(Cmd::FindFile, Target::none());
    typed(&mut app, "scratch");
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no finder") };
    let current = picker.current().unwrap();
    assert_eq!((current.label.as_str(), current.detail.as_str()), ("Scratch-1", "scratch"));
    press(&mut app, KeyCode::Enter);
    assert!(scratch_tab(&app, &key).is_some(), "opened");
    assert_eq!(app.docs()[&key].text().map(|text| text.to_string()), Some("kept".into()));
}

/// 022, from 018 Phase 11: notices raised before the first frame (a glyph
/// override's fallback, settings ignored, the keyboard notice) show one
/// after another, the next at the next key, instead of the last replacing
/// the rest; About lists them.
#[test]
fn two_startup_notices_are_each_shown() {
    let overrides = BTreeMap::from([("nothing".to_string(), "x".to_string())]);
    let mut app = App::new(workspaces(), GlyphSet::Unicode, overrides, false, false);
    app.configure(Layouts::built_in(), None);
    app.startup_notice("settings ignored: bad");
    app.startup_notice("client state ignored: bad");
    let glyph = "glyph override \"nothing\" names no glyph";
    assert_eq!(app.notice(), Some(glyph));
    assert!(shown(&mut app).contains(glyph), "{}", shown(&mut app));
    keys(&mut app, "down");
    assert_eq!(app.notice(), Some("settings ignored: bad"), "the next at the next key");
    keys(&mut app, "esc");
    assert_eq!(app.notice(), Some("client state ignored: bad"), "Esc dismisses one, and the next shows");
    keys(&mut app, "esc");
    assert_eq!(app.notice(), None);
    assert_eq!(app.startup_notices(), [glyph, "settings ignored: bad", "client state ignored: bad"]);
    // A key with a notice of its own keeps the next one waiting.
    app.startup_notice("one");
    app.startup_notice("two");
    app.focus_group("terminals");
    app.open_item(&Item::Session { workspace: "alpha".into(), project: Some(id("p1")), session: id("s2") });
    keys(&mut app, "x");
    assert_eq!(app.notice(), Some("It is not running here, so keys are not sent to it"));
    keys(&mut app, "down");
    assert_eq!(app.notice(), Some("two"));
}

/// Spec 022, Starting the daemon 3: a worker that started the local daemon
/// says so in the status line, after a startup notice still showing or
/// waiting rather than in its place, and over any other notice.
#[test]
fn the_status_line_says_when_the_local_daemon_was_started() {
    let started = |app: &mut App| app.apply(Message { workspace: 0, generation: 0, update: Update::Started });
    let mut app = app();
    started(&mut app);
    assert_eq!(app.notice(), Some(STARTED));
    assert!(shown(&mut app).contains("Started scryned on this machine"), "{}", shown(&mut app));
    keys(&mut app, "esc");
    app.notify("an earlier notice");
    started(&mut app);
    assert_eq!(app.notice(), Some(STARTED), "it replaces an ordinary notice");
    keys(&mut app, "esc");

    app.startup_notice("settings ignored: bad");
    started(&mut app);
    assert_eq!(app.notice(), Some("settings ignored: bad"), "the startup notice stays");
    keys(&mut app, "down");
    assert_eq!(app.notice(), Some(STARTED), "then it shows at the next key");
    assert_eq!(app.startup_notices(), ["settings ignored: bad"], "it is not a startup notice");
}

/// Spec 022, Terminal checks 2: without the keyboard protocol the notice
/// is raised once per terminal program, which the client state keeps once
/// it is shown; with the protocol, or not asked, never.
#[test]
fn the_keyboard_notice_is_raised_once_per_terminal_program() {
    use crate::tui::probe::Keyboard;
    let mut app = app();
    for keyboard in [Keyboard::NotAsked, Keyboard::Present] {
        app.set_keyboard(keyboard);
        app.tell_keyboard("xterm-256color");
        assert_eq!(app.notice(), None, "{keyboard:?}");
    }
    app.set_keyboard(Keyboard::Missing);
    app.tell_keyboard("xterm-256color");
    let notice = crate::tui::keyboard::notice();
    assert_eq!(app.notice(), Some(notice.as_str()));
    assert_eq!(app.state().told_terminals, ["xterm-256color"]);
    assert!(keys(&mut app, "esc").contains(&Effect::Persist), "recorded in the client state");

    let start = |state: &crate::tui::persist::State, program: &str| {
        let mut again = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, false);
        again.configure(Layouts::built_in(), Some(state.clone()));
        again.set_keyboard(Keyboard::Missing);
        again.tell_keyboard(program);
        again
    };
    let state = app.state();
    assert_eq!(start(&state, "xterm-256color").notice(), None, "told already");
    let other = start(&state, "Apple_Terminal");
    assert_eq!(other.notice(), Some(notice.as_str()), "another terminal program");
    assert_eq!(other.state().told_terminals, ["xterm-256color", "Apple_Terminal"]);
    // Raised behind another startup notice, it is recorded only once shown.
    let mut waiting = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, false);
    waiting.startup_notice("settings ignored: bad");
    waiting.set_keyboard(Keyboard::Missing);
    waiting.tell_keyboard("foot");
    assert!(waiting.state().told_terminals.is_empty(), "not shown yet");
    keys(&mut waiting, "esc");
    assert_eq!(waiting.notice(), Some(notice.as_str()));
    assert_eq!(waiting.state().told_terminals, ["foot"]);
}

/// 022 questions 03, 9 (Phase 13): the status line shows the keyboard
/// notice's short form, whole at 120 columns beside the Layout button and
/// the keycaps: the keys, and About, which lists their alternatives, as
/// Keyboard shortcuts does.
#[test]
fn the_keyboard_notice_fits_the_status_line_at_120_columns() {
    use crate::tui::probe::Keyboard;
    let short = "This terminal cannot send Ctrl+Shift+P/Z/F or Shift+Enter · see About";
    let mut app = app();
    app.set_keyboard(Keyboard::Missing);
    app.tell_keyboard("xterm-256color");
    assert_eq!(app.notice(), Some(short));
    let drawn = text(&drawn_at_120(&mut app));
    assert!(drawn.iter().any(|row| row.contains(short)), "{}", drawn.join("\n"));
}
