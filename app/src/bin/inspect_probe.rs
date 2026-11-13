//! `inspect-probe SCRATCH SHOTS`: spec 009 Phase 06's native check of
//! project launch and terminal inspection, in one real X11 window on scratch
//! state only (set `SCRYNE_CONFIG` and `SCRYNE_STATE_DIR`; the settings name
//! a stub `claude` agent that only prints). Projects are made of folders
//! under SCRATCH.
//!
//! Checks: in focus mode New project's project is current as its first
//! session starts; claude in a project of one folder starts there unasked,
//! two folders ask; the scrollbar thumb is dragged by pointer events through
//! a streaming agent's output, staying put while scrolled up and following at
//! the bottom; Clear Terminal empties it while the loop keeps printing.
//!
//! With `$PROBE_SHOT` set (a script taking OUT and the window title), steps
//! save screenshots to SHOTS. Prints `PASS`/`FAIL` per check; exits 0 only
//! if all pass. How it looks and feels is a human check.

use std::{path::PathBuf, process::Command, time::Duration};

use alacritty_terminal::{
    grid::Dimensions as _,
    index::{Column, Line, Point as GridPoint},
};
use gpui_kit::{
    AppContext, AsyncWindowContext, Bounds, Context, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, WeakEntity, Window, WindowBounds, WindowOptions, point, px, size,
};
use scryne::{
    Workspace,
    panels::{PanelKind, tab::TabFilter, terminal::TerminalPanel},
    picker::PickerTarget,
    sessions::{Sessions, TerminalSession},
    workspace::PanelEntity,
};

const TITLE: &str = "Scryne inspect probe";

struct Probe {
    ws: WeakEntity<Workspace>,
    shots: PathBuf,
    failed: usize,
}

impl Probe {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) {
        println!("{} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        self.failed += usize::from(!ok);
    }

    async fn wait(&self, ms: u64, cx: &mut AsyncWindowContext) {
        cx.background_executor().timer(Duration::from_millis(ms)).await;
    }

    async fn shot(&self, name: &str, cx: &mut AsyncWindowContext) {
        let Some(command) = std::env::var_os("PROBE_SHOT") else { return };
        let out = self.shots.join(format!("{name}.png"));
        self.wait(400, cx).await;
        let done = cx
            .background_executor()
            .spawn(async move { Command::new("python3").arg(command).arg(&out).arg(TITLE).output() })
            .await;
        match done {
            Ok(out) if out.status.success() => {}
            Ok(out) => eprintln!("inspect-probe: screenshot {name}: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Err(err) => eprintln!("inspect-probe: screenshot {name}: {err}"),
        }
    }

    fn ws<R>(
        &self,
        cx: &mut AsyncWindowContext,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> Option<R> {
        self.ws.update_in(cx, f).ok()
    }

    fn input(&self, cx: &mut AsyncWindowContext, event: PlatformInput) {
        _ = cx.update(|window, cx| window.dispatch_event(event, cx));
    }
}

/// This process's CPU time so far, in clock ticks.
fn cpu_ticks() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let fields: Vec<&str> = stat.rsplit(')').next().unwrap_or_default().split_whitespace().collect();
    fields.get(11).and_then(|f| f.parse::<u64>().ok()).unwrap_or(0)
        + fields.get(12).and_then(|f| f.parse::<u64>().ok()).unwrap_or(0)
}

/// Percent of one core used over the next `ms`.
async fn cpu_over(p: &Probe, ms: u64, cx: &mut AsyncWindowContext) -> u64 {
    let before = cpu_ticks();
    p.wait(ms, cx).await;
    (cpu_ticks() - before) * 10 * 100 / ms
}

/// (history, offset, selection) of a session's terminal.
fn view(s: &Entity<TerminalSession>, cx: &mut AsyncWindowContext) -> (usize, usize, bool) {
    cx.update(|_, cx| {
        let term = s.read(cx).term().lock();
        (term.grid().history_size(), term.grid().display_offset(), term.selection.is_some())
    })
    .unwrap_or_default()
}

fn viewport(s: &Entity<TerminalSession>, cx: &mut AsyncWindowContext) -> String {
    cx.update(|_, cx| {
        let term = s.read(cx).term().lock();
        let top = -scryne::convert::line(term.grid().display_offset());
        let end = GridPoint::new(Line(top + scryne::convert::line(term.screen_lines()) - 1), term.grid().last_column());
        term.bounds_to_string(GridPoint::new(Line(top), Column(0)), end)
    })
    .unwrap_or_default()
}

fn sessions_in(project: u64, cx: &mut AsyncWindowContext) -> Vec<(Entity<TerminalSession>, Option<PathBuf>)> {
    cx.update(|_, cx| {
        Sessions::global(cx)
            .read(cx)
            .all()
            .into_iter()
            .filter(|s| s.read(cx).spec.project == Some(project))
            .map(|s| {
                let cwd = s.read(cx).spec.cwd.clone();
                (s, cwd)
            })
            .collect()
    })
    .unwrap_or_default()
}

fn panel_of(p: &Probe, s: &Entity<TerminalSession>, cx: &mut AsyncWindowContext) -> Option<Entity<TerminalPanel>> {
    let id = cx.update(|_, cx| s.read(cx).id).ok()?;
    p.ws(cx, |ws, _, cx| {
        ws.panels(cx).into_iter().find_map(|info| match info.entity {
            PanelEntity::Terminal(panel) if panel.read(cx).session().read(cx).id == id => Some(panel),
            _ => None,
        })
    })?
}

fn mouse(p: &Probe, cx: &mut AsyncWindowContext, at: Point<Pixels>, kind: u8) {
    let m = Modifiers::default();
    let event = match kind {
        0 => PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: m,
            click_count: 1,
            first_mouse: false,
        }),
        1 => PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers: m,
        }),
        _ => PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: m,
            click_count: 1,
        }),
    };
    p.input(cx, event);
}

/// Make the projects of folders under `scratch` and run the checks; false
/// when a step could not go on.
async fn run(p: &mut Probe, scratch: PathBuf, cx: &mut AsyncWindowContext) -> bool {
    p.wait(1500, cx).await;
    let dir = |name: &str| {
        let dir = scratch.join(name);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        dir.canonicalize().expect("a scratch folder")
    };
    let (x_dir, new_dir, one, m1, m2) = (dir("x"), dir("new"), dir("one"), dir("multi-1"), dir("multi-2"));

    // R5.1: focus mode, X current; New project's project is current at once.
    let x = p
        .ws(cx, |ws, window, cx| ws.create_project("probe-x", vec![x_dir.clone()], Some("shell"), window, cx))
        .unwrap_or_default();
    p.ws(cx, |ws, _, cx| {
        if !ws.focus_state().on {
            ws.toggle_focus_mode(cx);
        }
    });
    p.wait(600, cx).await;
    let new = p.ws(cx, |ws, window, cx| {
        let id = ws.create_project("probe-new", vec![new_dir.clone()], Some("shell"), window, cx);
        (id, ws.focus_state().current)
    });
    p.wait(800, cx).await;
    let (new, current) = new.unwrap_or_default();
    let shown = |s: &Entity<TerminalSession>, cx: &mut AsyncWindowContext| {
        cx.update(|_, cx| TabFilter::shows(&s.read(cx).key(), cx)).unwrap_or(false)
    };
    let new_sessions = sessions_in(new, cx);
    let x_sessions = sessions_in(x, cx);
    let new_shown = new_sessions.first().is_some_and(|(s, _)| shown(s, cx));
    let x_hidden = x_sessions.first().is_some_and(|(s, _)| !shown(s, cx));
    p.shot("1-new-project-current", cx).await;
    p.check(
        "new-project-current",
        current == Some(new) && new_shown && x_hidden,
        format!("current {current:?} = {new}, new shown {new_shown}, X hidden {x_hidden}"),
    );
    p.ws(cx, |ws, _, cx| ws.toggle_focus_mode(cx));

    // R5.2: claude in a project of one folder starts there unasked.
    let picker = p.ws(cx, |ws, _, _| ws.picker().clone());
    let Some(picker) = picker else { return false };
    let new_session = async |p: &mut Probe, project: u64, cx: &mut AsyncWindowContext| {
        p.ws(cx, |ws, window, cx| {
            if let Some(info) = ws.panels(cx).into_iter().find(|i| i.kind == PanelKind::Explorer) {
                ws.focus_key(&info.key, window, cx);
                if let PanelEntity::Explorer(e) = info.entity {
                    e.update(cx, |e, cx| e.select_project(project, cx));
                }
            }
            ws.new_session(window, cx);
        });
        p.wait(500, cx).await;
    };
    let one_id = p
        .ws(cx, |ws, window, cx| ws.create_project("probe-one", vec![one.clone()], None, window, cx))
        .unwrap_or_default();
    let multi =
        p.ws(cx, |ws, window, cx| ws.create_project("probe-multi", vec![m1, m2], None, window, cx)).unwrap_or_default();
    new_session(p, one_id, cx).await;
    let rows: Vec<String> =
        cx.update(|_, cx| picker.read(cx).entries().iter().map(|e| e.label.to_string()).collect()).unwrap_or_default();
    p.shot("2-new-session-one-folder", cx).await;
    let claude = cx
        .update(|_, cx| {
            picker.read(cx).entries().iter().position(|e| e.target == PickerTarget::Profile("claude".into()))
        })
        .ok()
        .flatten();
    if let Some(ix) = claude {
        _ = cx.update(|window, cx| picker.update(cx, |p, cx| p.confirm(ix, window, cx)));
    }
    p.wait(800, cx).await;
    let closed = cx.update(|_, cx| !picker.read(cx).is_open()).unwrap_or(false);
    let started = sessions_in(one_id, cx);
    let quick = closed && started.len() == 1 && started[0].1.as_deref() == Some(one.as_path());
    p.check(
        "single-folder-agent",
        quick,
        format!(
            "rows {rows:?}; picker closed {closed}; sessions {:?}",
            started.iter().map(|s| &s.1).collect::<Vec<_>>()
        ),
    );
    new_session(p, multi, cx).await;
    let claude = cx
        .update(|_, cx| {
            picker.read(cx).entries().iter().position(|e| e.target == PickerTarget::Profile("claude".into()))
        })
        .ok()
        .flatten();
    if let Some(ix) = claude {
        _ = cx.update(|window, cx| picker.update(cx, |p, cx| p.confirm(ix, window, cx)));
    }
    p.wait(500, cx).await;
    let step = cx.update(|_, cx| picker.read(cx).new_session_step().map(|s| s.map(str::to_string))).ok().flatten();
    p.shot("3-two-folders-ask", cx).await;
    p.check(
        "two-folders-ask",
        step == Some(Some("claude".into())) && sessions_in(multi, cx).is_empty(),
        format!("step {step:?}"),
    );
    _ = cx.update(|window, cx| picker.update(cx, |p, cx| p.close(window, cx)));

    // R5.3: drag the thumb of the streaming stub agent.
    let Some((agent, _)) = started.into_iter().next() else { return false };
    let Some(panel) = panel_of(p, &agent, cx) else { return false };
    let key = cx.update(|_, cx| agent.read(cx).key().to_string()).unwrap_or_default();
    p.ws(cx, |ws, window, cx| ws.focus_key(&key, window, cx));
    _ = cx.update(|_, cx| {
        agent.read(cx).write(b"seq 1 3000; i=0; while :; do echo tick $i; i=$((i+1)); sleep 0.02; done\r");
    });
    p.wait(2500, cx).await;
    let track = cx.update(|_, cx| panel.read(cx).scroll_track()).ok().flatten();
    let Some(track) = track else {
        p.check("scrollbar-drag", false, "no scrollbar");
        return false;
    };
    let (history, offset, _) = view(&agent, cx);
    let thumb = track.thumb(history, offset);
    let x = thumb.center().x;
    mouse(p, cx, thumb.center(), 0);
    p.wait(100, cx).await;
    mouse(p, cx, point(x, track.bounds.top() - px(30.)), 1);
    p.wait(100, cx).await;
    let (h_top, o_top, _) = view(&agent, cx);
    let oldest = viewport(&agent, cx);
    mouse(p, cx, point(x, track.bounds.center().y), 1);
    p.wait(100, cx).await;
    p.shot("4-scrollbar-dragging", cx).await;
    mouse(p, cx, point(x, track.bounds.center().y), 2);
    let (_, o1, sel1) = view(&agent, cx);
    let v1 = viewport(&agent, cx);
    let up_cpu = cpu_over(p, 2000, cx).await;
    let (_, o2, sel2) = view(&agent, cx);
    let held = o2 > o1 && viewport(&agent, cx) == v1;
    p.shot("5-scrolled-up-while-streaming", cx).await;
    let (history, offset, _) = view(&agent, cx);
    let thumb = track.thumb(history, offset);
    mouse(p, cx, thumb.center(), 0);
    mouse(p, cx, point(x, track.bounds.bottom() + px(30.)), 1);
    mouse(p, cx, point(x, track.bounds.bottom() + px(30.)), 2);
    let bottom_cpu = cpu_over(p, 2000, cx).await;
    println!("INFO cpu while streaming 50 lines/s: scrolled up {up_cpu}%, at the bottom {bottom_cpu}% of one core");
    let (_, o3, _) = view(&agent, cx);
    let dragging = cx.update(|_, cx| panel.read(cx).dragging_scrollbar()).unwrap_or(true);
    p.check(
        "scrollbar-drag",
        o_top == h_top && oldest.contains("seq 1 3000") && o1 > 0 && held && o3 == 0 && !sel1 && !sel2 && !dragging,
        format!(
            "top {o_top}/{h_top}, middle {o1} -> {o2} held {held}, bottom {o3}, selection {}, released {}",
            sel1 || sel2,
            !dragging
        ),
    );

    // R5.4: Clear Terminal while the loop prints.
    let pid = cx.update(|_, cx| agent.read(cx).pid()).ok().flatten();
    _ = cx.update(|_, cx| panel.update(cx, |panel, cx| panel.clear(cx)));
    p.wait(50, cx).await;
    let (h_after, o_after, _) = view(&agent, cx);
    p.wait(700, cx).await;
    let text = cx.update(|_, cx| agent.read(cx).text_snapshot()).unwrap_or_default();
    let no_seq = !text.lines().any(|l| l.trim() == "2999") && !text.contains("seq 1 3000");
    let ticking = text.lines().filter(|l| l.starts_with("tick")).count() > 5;
    let alive = cx.update(|_, cx| agent.read(cx).is_alive() && agent.read(cx).pid() == pid).unwrap_or(false);
    p.shot("6-cleared", cx).await;
    p.check(
        "clear-terminal",
        h_after < 3 && o_after == 0 && no_seq && ticking && alive,
        format!("history {h_after}, offset {o_after}, old gone {no_seq}, new ticks {ticking}, same process {alive}"),
    );
    _ = cx.update(|_, cx| agent.read(cx).write(b"\x03"));
    p.wait(200, cx).await;
    true
}

static FAILED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(scratch), Some(shots)) = (args.next(), args.next()) else {
        eprintln!("usage: inspect-probe SCRATCH SHOTS");
        std::process::exit(2);
    };
    for name in ["SCRYNE_CONFIG", "SCRYNE_STATE_DIR"] {
        if std::env::var_os(name).is_none() {
            eprintln!("inspect-probe: set {name} (scratch state only)");
            std::process::exit(2);
        }
    }
    if let Some(message) = scryne::platform::x11_startup_check() {
        eprintln!("{message}");
        std::process::exit(2);
    }
    let scratch = PathBuf::from(scratch);
    let shots = PathBuf::from(shots);
    let config = scryne::config::startup();
    scryne::platform::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        cx.set_global(config);
        scryne::init(cx);
        let options = scryne::platform::window_options(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1400.), px(860.)), cx))),
            app_id: Some("scryne-inspect-probe".into()),
            ..gpui_kit::component::TitleBar::window_options()
        });
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title(TITLE);
            let ws = cx.new(|cx| Workspace::new(None, window, cx));
            let probe = Probe { ws: ws.downgrade(), shots, failed: 0 };
            window
                .spawn(cx, async move |cx| {
                    let mut probe = probe;
                    // A step that cannot go on counts as a failure.
                    let finished = run(&mut probe, scratch, cx).await;
                    FAILED.store(probe.failed + usize::from(!finished), std::sync::atomic::Ordering::SeqCst);
                    _ = cx.update(|_, cx| cx.quit());
                })
                .detach();
            ws
        });
        if let Err(err) = opened {
            eprintln!("inspect-probe: cannot open a window: {err:#}");
            std::process::exit(2);
        }
        cx.activate(true);
    });
    let failed = FAILED.load(std::sync::atomic::Ordering::SeqCst);
    println!(
        "quit: {}",
        if failed == usize::MAX { "before the checks ended".to_string() } else { format!("{failed} failed") }
    );
    std::process::exit(i32::from(failed != 0));
}
