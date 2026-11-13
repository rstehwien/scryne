//! Spec 009 R5.3–R5.4: inspecting streaming output. The scrollbar thumb is
//! dragged by the pointer through retained output, ahead of selection and
//! of the program's mouse reports; Clear Terminal, chosen from the tab
//! group's menu, empties one running session's screen and scrollback.

use std::time::Duration;

use alacritty_terminal::{
    grid::Dimensions as _,
    index::{Column, Line, Point as GridPoint, Side},
    selection::{Selection, SelectionType},
    term::TermMode,
};
use anyhow::Context as _;
use gpui_kit::component::dock::DockPlacement;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{
    AppContext, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, point, px,
};
use scryne::{
    config::Profile,
    panels::terminal::TerminalPanel,
    sessions::{TerminalSession, launch::SessionProfile},
};
use serde_json::json;

use crate::{
    harness::{Trial, bash_norc, center, last_id},
    layout,
};

const AREA: &str = "terminal";

pub fn inspect(t: &mut Trial) -> anyhow::Result<()> {
    let root = t.root.clone();
    // An agent's session in the center and a shell in Utilities.
    let mut spec = bash_norc("inspect-agent", &root, Some("$ "), &[]);
    spec.profile =
        Some(SessionProfile { name: "agent".into(), profile: Profile { agent: true, ..Profile::default() } });
    let (agent_key, agent_panel) = t.new_terminal(spec, DockPlacement::Center)?;
    let agent = t.terminal_session(&agent_key)?;
    t.set_dock(DockPlacement::Bottom, true);
    let (shell_key, _) = t.new_terminal(bash_norc("inspect-shell", &root, Some("$ "), &[]), DockPlacement::Bottom)?;
    let shell = t.terminal_session(&shell_key)?;
    t.wait_text(&agent, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.wait_text(&shell, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));

    let result = drag(t, &agent_key, &agent_panel, &agent, &shell_key, &shell)
        .and_then(|()| clear(t, &agent_key, &agent, &shell_key, &shell));
    for (key, session) in [(&agent_key, &agent), (&shell_key, &shell)] {
        t.write(session, "\x03exit\r");
        close(t, key);
    }
    result
}

/// (history, display offset, selection) of a session's terminal.
fn view(t: &mut Trial, s: &Entity<TerminalSession>) -> (usize, usize, bool) {
    t.h.cx.read_entity(s, |s, _| {
        let term = s.term().lock();
        (term.grid().history_size(), term.grid().display_offset(), term.selection.is_some())
    })
}

/// The lines the view shows, wherever it is scrolled to.
fn viewport(t: &mut Trial, s: &Entity<TerminalSession>) -> String {
    t.h.cx.read_entity(s, |s, _| {
        let term = s.term().lock();
        let grid = term.grid();
        let top = -scryne::convert::line(grid.display_offset());
        let end = GridPoint::new(Line(top + scryne::convert::line(term.screen_lines()) - 1), grid.last_column());
        term.bounds_to_string(GridPoint::new(Line(top), Column(0)), end)
    })
}

fn dragging(t: &mut Trial, p: &Entity<TerminalPanel>) -> bool {
    t.h.cx.read_entity(p, |p, _| p.dragging_scrollbar())
}

fn press(t: &mut Trial, at: Point<Pixels>) {
    let m = Modifiers::default();
    t.mouse(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: m }));
    t.mouse(PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: m,
        click_count: 1,
        first_mouse: false,
    }));
    t.settle(30);
}

fn move_to(t: &mut Trial, at: Point<Pixels>) {
    let m = Modifiers::default();
    t.mouse(PlatformInput::MouseMove(MouseMoveEvent {
        position: at,
        pressed_button: Some(MouseButton::Left),
        modifiers: m,
    }));
    t.settle(30);
}

fn release(t: &mut Trial, at: Point<Pixels>) {
    let m = Modifiers::default();
    t.mouse(PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: m,
        click_count: 1,
    }));
    t.settle(30);
}

fn wheel(t: &mut Trial, at: Point<Pixels>, lines: f32) {
    let delta = ScrollDelta::Lines(point(0., lines));
    t.mouse(PlatformInput::Scroll(ScrollEvent { position: at, delta, ..Default::default() }));
    t.settle(30);
}

/// The thumb now, from the panel's last frame.
fn thumb(t: &mut Trial, p: &Entity<TerminalPanel>, s: &Entity<TerminalSession>) -> Option<Bounds<Pixels>> {
    let track = t.h.cx.read_entity(p, |p, _| p.scroll_track())?;
    let (history, offset, _) = view(t, s);
    (history > 0).then(|| track.thumb(history, offset))
}

/// The highest `tick N` in a session's text.
fn last_tick(t: &mut Trial, s: &Entity<TerminalSession>, word: &str) -> Option<u64> {
    let text = t.text(s);
    text.lines().filter_map(|line| line.trim().strip_prefix(word)?.trim().parse().ok()).max()
}

fn drag(
    t: &mut Trial,
    key: &str,
    panel: &Entity<TerminalPanel>,
    s: &Entity<TerminalSession>,
    other_key: &str,
    other: &Entity<TerminalSession>,
) -> anyhow::Result<()> {
    t.focus_key(key);
    t.write(s, "seq 1 2000\r");
    t.wait_text(s, Duration::from_secs(10), |x| x.contains("\n2000"));
    // The program asks for mouse reports, and `cat -v` would show any.
    t.write(s, "printf '\\033[?1000h\\033[?1006h'; cat -v\r");
    let s2 = s.clone();
    let mouse = t
        .wait_until(Duration::from_secs(5), move |t| {
            t.h.cx.read_entity(&s2, |s, _| s.mode().intersects(TermMode::MOUSE_MODE))
        })
        .is_some();
    t.settle(100);
    let track = t.h.cx.read_entity(panel, |p, _| p.scroll_track()).context("the scrollbar")?;
    let (history, _, _) = view(t, s);
    let at_bottom = thumb(t, panel, s).context("a thumb at the live bottom")?;
    let x = at_bottom.center().x;

    press(t, at_bottom.center());
    let grabbed = dragging(t, panel) && view(t, s).1 == 0;
    move_to(t, point(x, track.bounds.top() - px(40.)));
    let (_, top_offset, top_sel) = view(t, s);
    let oldest = viewport(t, s);
    move_to(t, point(x, track.bounds.center().y));
    let (_, mid_offset, mid_sel) = view(t, s);
    release(t, point(x, track.bounds.center().y));
    let released = !dragging(t, panel);
    t.settle(200);
    let reported = t.text(s).contains("[<");
    let selected = top_sel || mid_sel || view(t, s).2;
    let shot = t.shot("terminal-scrollbar-drag");
    t.check_shot(
        "term.scrollbar-drag",
        AREA,
        "In an agent's session whose program asks for mouse reports, the thumb (shown at the live bottom) is grabbed and dragged to the oldest line and the middle, without selecting text or sending the program a report, and lets go on release",
        Some(mouse && grabbed && top_offset == history && oldest.contains("seq 1 2000") && mid_offset > 0 && mid_offset < history && released && !reported && !selected),
        json!({"mouse_mode": mouse, "history": history, "grabbed_at_bottom": grabbed, "offset_at_top": top_offset, "oldest_line_shown": oldest.lines().next(),
               "offset_mid": mid_offset, "released": released, "mouse_report_sent": reported, "selection": selected}),
        shot,
    );

    // Streaming: a scrolled-up view stays put; the bottom follows again.
    t.write(s, "\x03");
    t.settle(200);
    t.write(s, "printf '\\033[?1000l\\033[?1006l'; i=0; while :; do echo tick $i; i=$((i+1)); sleep 0.1; done\r");
    t.wait_text(s, Duration::from_secs(10), |x| x.contains("tick 40"));
    let thumb_now = thumb(t, panel, s).context("a thumb while streaming")?;
    press(t, thumb_now.center());
    move_to(t, point(x, track.bounds.center().y));
    release(t, point(x, track.bounds.center().y));
    let (_, o1, _) = view(t, s);
    let v1 = viewport(t, s);
    t.settle(600);
    let (_, o2, _) = view(t, s);
    let v2 = viewport(t, s);
    let anchored = o1 > 0 && o2 > o1 && v1 == v2;
    let thumb_now = thumb(t, panel, s).context("a thumb while scrolled up")?;
    press(t, thumb_now.center());
    move_to(t, point(x, track.bounds.bottom() + px(40.)));
    release(t, point(x, track.bounds.bottom() + px(40.)));
    let before = last_tick(t, s, "tick").unwrap_or(0);
    t.settle(400);
    let after = last_tick(t, s, "tick").unwrap_or(0);
    let (_, o3, _) = view(t, s);
    let follows = o3 == 0 && after > before && viewport(t, s).contains(&format!("tick {after}"));

    // The wheel still scrolls, back and down to the bottom.
    let grid = t.h.cx.read_entity(panel, |p, _| p.cell_center(3, 3)).context("a cell")?;
    wheel(t, grid, 5.);
    let wheel_up = view(t, s).1 >= 5;
    wheel(t, grid, -100_000.);
    let wheel_down = view(t, s).1 == 0;

    // A drag ends with the focus, or when its release went elsewhere.
    let thumb_now = thumb(t, panel, s).context("a thumb")?;
    press(t, thumb_now.center());
    let began = dragging(t, panel);
    t.focus_key(other_key);
    let held = view(t, s).1;
    move_to(t, point(x, track.bounds.top()));
    let blurred = !dragging(t, panel) && view(t, s).1 == held;
    release(t, point(x, track.bounds.top()));
    t.focus_key(key);
    let thumb_now = thumb(t, panel, s).context("a thumb")?;
    press(t, thumb_now.center());
    let m = Modifiers::default();
    t.mouse(PlatformInput::MouseMove(MouseMoveEvent {
        position: point(x, track.bounds.top()),
        pressed_button: None,
        modifiers: m,
    }));
    t.settle(30);
    let missed_release = !dragging(t, panel);

    // After a resize the thumb still reaches the oldest line.
    t.set_dock(DockPlacement::Bottom, false);
    t.settle(150);
    let resized = t.h.cx.read_entity(panel, |p, _| p.scroll_track()).context("the scrollbar")?;
    let thumb_now = thumb(t, panel, s).context("a thumb")?;
    press(t, thumb_now.center());
    move_to(t, point(x, resized.bounds.top() - px(40.)));
    let (history_now, offset_now, _) = view(t, s);
    release(t, point(x, resized.bounds.top()));
    let after_resize = resized.bounds.size.height != track.bounds.size.height && offset_now == history_now;
    t.set_dock(DockPlacement::Bottom, true);
    wheel(t, grid, -100_000.);
    t.write(s, "\x03");

    // With no scrollback, a press on the strip is not a drag.
    t.write(other, "clear\r");
    t.settle(200);
    let other_panel = t.terminal_panel(other_key)?;
    let (other_history, _, _) = view(t, other);
    let strip = t.h.cx.read_entity(&other_panel, |p, _| p.scroll_track()).map(|track| track.hit());
    let empty = match strip {
        Some(strip) if other_history == 0 => {
            press(t, strip.center());
            let drag = dragging(t, &other_panel);
            release(t, strip.center());
            !drag
        }
        _ => false,
    };
    t.check(
        "term.scrollbar-follow",
        AREA,
        "While output streams, a view dragged up stays on the same lines and dragging to the bottom follows output again; the wheel still scrolls; a drag ends on focus loss and on a release seen elsewhere; after a resize the thumb reaches the oldest line; with no scrollback a press is not a drag",
        Some(anchored && follows && wheel_up && wheel_down && began && blurred && missed_release && after_resize && empty),
        json!({"offset_held_up": [o1, o2], "same_lines_shown": v1 == v2, "follows_at_bottom": follows, "ticks": [before, after],
               "wheel_up": wheel_up, "wheel_down": wheel_down, "drag_began": began, "released_on_blur": blurred,
               "released_without_button": missed_release, "after_resize": after_resize, "no_history_no_drag": empty}),
    );
    Ok(())
}

fn clear(
    t: &mut Trial,
    agent_key: &str,
    agent: &Entity<TerminalSession>,
    key: &str,
    s: &Entity<TerminalSession>,
) -> anyhow::Result<()> {
    // A server-like producer in the Utilities shell.
    t.focus_key(key);
    t.write(s, "i=0; while :; do echo mark $i; i=$((i+1)); sleep 0.1; done\r");
    t.wait_text(s, Duration::from_secs(15), |x| x.contains("mark 60"));
    let pid = t.sess_info(s).1;
    let agent_text = t.text(agent);
    // A selection, and a view scrolled up, both go.
    t.h.cx.read_entity(s, |s, _| {
        let mut term = s.term().lock();
        term.scroll_display(alacritty_terminal::grid::Scroll::Delta(10));
        term.selection = Some(Selection::new(SelectionType::Simple, GridPoint::new(Line(-3), Column(0)), Side::Left));
    });
    let (history_before, _, _) = view(t, s);

    // Clear Terminal from the tab group's menu.
    let panel = t.terminal_panel(key)?;
    let anchor = t.h.cx.read_entity(&panel, |p, _| p.cell_center(1, 1)).context("a cell")?;
    let group = layout::group_element_at(t, anchor).context("the shell's group")?;
    let menu = t
        .elements()
        .into_iter()
        .find(|e| last_id(e) == "Name(\"menu\")" && e.path().starts_with(group.path()))
        .context("the group's menu button")?;
    t.click(center(menu.bounds()));
    t.settle(150);
    let item = t.app(|window, _| window.find_all_by_label("Clear Terminal")).into_iter().next();
    let shot_menu = t.shot("terminal-clear-menu");
    let cleared_at = last_tick(t, s, "mark").unwrap_or(0);
    if let Some(item) = &item {
        t.click(center(item.bounds()));
    }
    t.settle(50);
    let (history_after, offset_after, selection_after) = view(t, s);
    let first_after = t.text(s).lines().filter_map(|l| l.trim().strip_prefix("mark")?.trim().parse::<u64>().ok()).min();
    // Older lines cannot be scrolled back to; newer ones keep coming.
    let grid = t.h.cx.read_entity(&panel, |p, _| p.cell_center(1, 1)).context("a cell")?;
    wheel(t, grid, 1000.);
    let scrolled_back = viewport(t, s);
    wheel(t, grid, -100_000.);
    let s2 = s.clone();
    let newer = t
        .wait_until(Duration::from_secs(5), move |t| last_tick(t, &s2, "mark").is_some_and(|n| n > cleared_at + 10))
        .is_some();
    let old_gone = first_after.is_none_or(|n| n + 3 >= cleared_at)
        && !t.text(s).lines().any(|l| {
            l.trim().strip_prefix("mark").and_then(|n| n.trim().parse::<u64>().ok()).is_some_and(|n| n + 3 < cleared_at)
        })
        && !scrolled_back.contains(&format!("mark {}\n", cleared_at.saturating_sub(20)));
    let same_process = t.sess_info(s).1 == pid && t.sess_info(s).2;
    let shot = t.shot("terminal-cleared");
    let agent_unchanged = t.text(agent) == agent_text;
    t.write(s, "\x03");

    // Nothing is sent: `cat` echoes any input; afterwards it still answers.
    t.write(s, "cat\r");
    t.settle(200);
    t.write(s, "hello\r");
    t.wait_text(s, Duration::from_secs(5), |x| x.matches("hello").count() >= 2);
    t.app(|_, cx| panel.update(cx, |p, cx| p.clear(cx)));
    t.settle(400);
    let silent = !t.text(s).contains("hello") && !t.text(s).contains('^');
    t.write(s, "after\r");
    let answered = t.wait_text(s, Duration::from_secs(5), |x| x.matches("after").count() >= 2).is_some();
    t.write(s, "\x04");
    let _ = agent_key;
    t.check_shot(
        "term.clear-terminal",
        AREA,
        "Clear Terminal from the tab group's menu, while a loop prints a marker every 100 ms, empties the screen, scrollback and selection and returns to the live bottom; earlier markers cannot be scrolled back to, later ones appear from the same process, and another session is unchanged; clearing `cat` sends it nothing and it still answers",
        Some(item.is_some() && history_before > 0 && history_after < 5 && offset_after == 0 && !selection_after && old_gone && newer && same_process && agent_unchanged && silent && answered),
        json!({"menu_item_found": item.is_some(), "menu_screenshot": shot_menu, "history_before": history_before, "history_after": history_after,
               "offset_after": offset_after, "selection_after": selection_after, "cleared_at_mark": cleared_at, "first_mark_after": first_after,
               "older_marks_gone": old_gone, "newer_marks": newer, "same_process": same_process, "other_session_unchanged": agent_unchanged,
               "cat_got_nothing": silent, "cat_answers_after": answered}),
        shot,
    );
    Ok(())
}

/// Close a tab as its close button does; the session ends by itself.
fn close(t: &mut Trial, key: &str) {
    let Ok(panel) = t.terminal_panel(key) else { return };
    let ws = t.ws.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
    });
    t.settle(100);
}
