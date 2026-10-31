//! Dev check for terminal sessions and the terminal panel.
//!
//! `cargo run --features trial --example dev_terminal` starts real bash
//! sessions, drives a TerminalPanel inside a DockArea headlessly (typing
//! through the window's key dispatch, mouse selection, resize, theme switch),
//! asserts session invariants (output, attention for bell / watch pattern /
//! exit, no PTY resize on degenerate sizes, a 300k-line flood keeps the UI
//! loop responsive), and saves screenshots to trial-output/dev/terminal-*.png.
//!
//! The root view stands in for the workspace: it has the "Workspace" key
//! context and binds ctrl-w / ctrl-k / ctrl-b / ctrl-q there, so the run
//! proves those keys still reach the shell from a focused terminal.

use std::time::{Duration, Instant};

use anyhow::{Context as _, ensure};
use gpui_kit::component::{
    Theme, ThemeMode,
    dock::{BasePanel as _, DockArea, DockLayout, DockSkin, PanelInfo, panel_handle},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scryne::{
    attention::{Attention, AttentionKind},
    headless::Headless,
    panels::TerminalPanel,
    sessions::{Sessions, ShellSpec, TerminalSession},
};

const OUT: &str = "trial-output/dev";

gpui_kit::actions!(dev_terminal, [WsClose, WsPicker, WsExplorer, WsQuit]);

/// Root view whose width can be changed, to simulate resizing the panel.
/// Stands in for the workspace: "Workspace" key context with bindings for the
/// keys the real workspace uses, recording which of them fired.
struct Frame {
    dock: Entity<DockArea>,
    width: Option<Pixels>,
    focus: FocusHandle,
    hits: Vec<&'static str>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(|f, _: &WsClose, _, _| f.hits.push("close")))
            .on_action(cx.listener(|f, _: &WsPicker, _, _| f.hits.push("picker")))
            .on_action(cx.listener(|f, _: &WsExplorer, _, _| f.hits.push("explorer")))
            .on_action(cx.listener(|f, _: &WsQuit, _, _| f.hits.push("quit")))
            .child(
                div()
                    .h_full()
                    .when_some(self.width, |d, w| d.w(w))
                    .when(self.width.is_none(), |d| d.flex_1())
                    .child(self.dock.clone()),
            )
    }
}

fn bash_spec(title: &str, watch: &[&str]) -> ShellSpec {
    ShellSpec {
        title: title.to_string().into(),
        program: Some("bash".into()),
        args: vec!["--norc".into(), "--noprofile".into()],
        cwd: Some("/".into()),
        env: vec![("PS1".into(), "$ ".into()), ("HISTFILE".into(), "/dev/null".into())],
        watch: watch.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn main() -> anyhow::Result<()> {
    let mut h = Headless::new();
    let size = size(px(1100.), px(700.));
    // Registered after every trial binding: at equal depth they would win,
    // so only the terminal context being deeper keeps these keys in the shell.
    h.cx.update(|cx| {
        cx.bind_keys([
            KeyBinding::new("ctrl-w", WsClose, Some("Workspace")),
            KeyBinding::new("ctrl-k", WsPicker, Some("Workspace")),
            KeyBinding::new("ctrl-b", WsExplorer, Some("Workspace")),
            KeyBinding::new("ctrl-q", WsQuit, Some("Workspace")),
        ])
    });

    let mut built = None;
    let window = h.open(size, |window, cx| {
        Theme::change(ThemeMode::Dark, Some(window), cx);
        let (dock, _skin) = DockSkin::dock_area("dev-terminal", Some(1), window, cx);
        let session = Sessions::spawn(bash_spec("shell", &[]), cx).expect("spawn bash");
        let panel = TerminalPanel::new(session.clone(), window, cx);
        let layout = DockLayout::tabs().panel_view(panel_handle(panel.clone()), cx);
        dock.update(cx, |d, cx| d.set_center(layout, window, cx));
        let focus = panel.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let frame = cx.new(|cx| Frame { dock: dock.clone(), width: None, focus: cx.focus_handle(), hits: Vec::new() });
        built = Some((dock, frame.clone(), session, panel));
        frame
    })?;
    let (dock, frame, session, panel) = built.context("window build did not run")?;
    let w: AnyWindowHandle = window.into();

    // --- Prompt, then typing through the panel's key handling.
    ensure!(wait_for(&mut h, w, &session, |t| t.ends_with("$"), 5), "bash prompt appears");
    let key = h.cx.read_entity(&session, |s, _| s.key());
    let panel_key = h.cx.read_entity(&panel, |p, _| scryne::panels::ScrynePanel::key(p));
    ensure!(key == panel_key, "panel key {panel_key} == session key {key}");
    type_text(&mut h, w, "echo typed-$((40+2))")?;
    h.key(w, "enter")?;
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("typed-42"), 5), "typed command ran");
    // Ctrl-C reaches the shell (not Kit's Root copy binding): an interrupted
    // line shows ^C and a fresh prompt.
    type_text(&mut h, w, "sleep 30")?;
    h.key(w, "ctrl-c")?;
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("sleep 30^C"), 5), "ctrl-c interrupts");
    // Tab completion reaches the shell instead of moving focus.
    type_text(&mut h, w, "echo /us")?;
    h.key(w, "tab")?;
    h.key(w, "enter")?;
    ensure!(wait_for(&mut h, w, &session, |t| t.lines().any(|l| l.trim() == "/usr/"), 5), "tab completes");
    let focused = h.update(w, |window, cx| panel.read(cx).focus_handle(cx).is_focused(window))?;
    ensure!(focused, "panel keeps focus after tab");

    // --- Workspace shortcuts stay with the shell while the terminal has focus.
    let line_is = |want: &'static str| move |t: &str| t.lines().any(|l| l.trim() == want);
    type_text(&mut h, w, "echo wkeep wgone")?;
    h.key(w, "ctrl-w")?;
    h.key(w, "enter")?;
    ensure!(wait_for(&mut h, w, &session, line_is("wkeep"), 5), "ctrl-w deletes a word in bash");
    type_text(&mut h, w, "echo kkeep kgone")?;
    for _ in 0..5 {
        h.key(w, "left")?;
    }
    h.key(w, "ctrl-k")?;
    h.key(w, "enter")?;
    ensure!(wait_for(&mut h, w, &session, line_is("kkeep"), 5), "ctrl-k kills to end of line");
    type_text(&mut h, w, "echo xac")?;
    h.key(w, "ctrl-b")?;
    type_text(&mut h, w, "b")?;
    h.key(w, "enter")?;
    ensure!(wait_for(&mut h, w, &session, line_is("xabc"), 5), "ctrl-b moves back a character");
    // The raw bytes, with the tty's own handling (werase, kill, XON) off.
    write(&mut h, &session, "clear; stty -icanon -isig -ixon -iexten; od -An -tx1 -N4; stty sane\n");
    h.settle(w, Duration::from_millis(300));
    for key in ["ctrl-w", "ctrl-k", "ctrl-b", "ctrl-q"] {
        h.key(w, key)?;
    }
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("17 0b 02 11"), 5), "PTY receives 0x17 0x0b 0x02 0x11");
    let hits = h.cx.read_entity(&frame, |f, _| f.hits.clone());
    ensure!(hits.is_empty(), "no Workspace binding fired from the terminal: {hits:?}");
    // Outside the terminal the same keys reach the Workspace bindings.
    h.update(w, |window, cx| {
        let focus = frame.read(cx).focus.clone();
        window.focus(&focus, cx)
    })?;
    for key in ["ctrl-w", "ctrl-k", "ctrl-b", "ctrl-q"] {
        h.key(w, key)?;
    }
    let hits = h.cx.read_entity(&frame, |f, _| f.hits.clone());
    ensure!(hits == ["close", "picker", "explorer", "quit"], "Workspace bindings fire elsewhere: {hits:?}");
    h.update(w, |window, cx| window.focus(&panel.read(cx).focus_handle(cx), cx))?;
    println!("workspace keys: shell got ^W ^K ^B ^Q; outside the terminal they fired {hits:?}");

    // --- Attention while the window is in the background: focus alone does
    // not clear it; activating the window with the terminal focused does.
    let attention_of = |h: &mut Headless, key: &SharedString| {
        h.update(w, |_, cx| Attention::global(cx).read(cx).get(key).map(|e| e.kind)).ok().flatten()
    };
    ensure!(!h.update(w, |window, _| window.is_window_active())?, "headless window starts inactive");
    write(&mut h, &session, "printf '\\a'\n");
    ensure!(wait_attention(&mut h, w, &key, AttentionKind::Bell), "bell in a focused terminal of an inactive window");
    h.settle(w, Duration::from_millis(200));
    ensure!(attention_of(&mut h, &key) == Some(AttentionKind::Bell), "attention kept while the window is inactive");
    h.update(w, |window, _| window.activate_window())?;
    h.settle(w, Duration::from_millis(100));
    ensure!(h.update(w, |window, _| window.is_window_active())?, "window activated");
    ensure!(attention_of(&mut h, &key).is_none(), "activating the window clears the focused terminal's attention");
    write(&mut h, &session, "printf '\\a'\n");
    h.settle(w, Duration::from_millis(300));
    ensure!(attention_of(&mut h, &key).is_none(), "bell while focused in the active window is moot");

    // --- Colors, attributes, wide chars, ls --color.
    write(&mut h, &session, "clear\n");
    write(
        &mut h,
        &session,
        concat!(
            "printf '\\e[1;31mred\\e[0m \\e[42mgreen-bg\\e[0m \\e[38;5;208m256\\e[0m \\e[38;2;100;200;255mtruecolor\\e[0m\\n'\n",
            "printf '\\e[1mbold\\e[0m \\e[3mitalic\\e[0m \\e[2mdim\\e[0m \\e[4munderline\\e[0m \\e[9mstrike\\e[0m \\e[7minverse\\e[0m \\e[4:3mcurly\\e[0m\\n'\n",
            "for i in 0 1 2 3 4 5 6 7; do printf '\\e[3%dm\\u2588\\u2588 \\e[9%dm\\u2588\\u2588\\e[0m ' $i $i; done; echo\n",
            "printf 'wide: \\u5bbd\\u5b57\\u7b26 | emoji: \\U1F980 \\U1F600 | check: \\u2713 | box: \\u250c\\u2500\\u2510\\n'\n",
            "printf '\\u256d\\u2500\\u2500 agent \\u2500\\u2500\\u256e \\u250f\\u2501\\u2501\\u2513 \\u2554\\u2550\\u2550\\u2557 \\u2581\\u2582\\u2583\\u2584\\u2585\\u2586\\u2587\\u2588 \\u2591\\u2592\\u2593\\n\\u2502 > hi      \\u2502 \\u2503  \\u2503 \\u2551  \\u2551 \\u2596\\u2597\\u2598\\u2599\\u259a\\u259b\\u259c\\u259d\\u259e\\u259f\\n\\u2570\\u2500\\u2500\\u2500\\u2500\\u2500\\u2500\\u2500\\u2500\\u2500\\u2500\\u2500\\u256f \\u2517\\u2501\\u2501\\u251b \\u255a\\u2550\\u2550\\u255d \\u251c\\u253c\\u2524\\n'\n",
            "ls --color=always /\n",
        ),
    );
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("truecolor") && t.contains("usr"), 5), "color output");
    ensure!(h.cx.read_entity(&session, |s, _| s.text_snapshot()).contains("宽字符"), "wide chars in snapshot");
    h.settle(w, Duration::from_millis(200));
    shot(&mut h, w, "terminal-colors")?;

    // --- Mouse selection (drag across two rows) and copy.
    let (a, b) = h.cx.read_entity(&panel, |p, _| (p.cell_center(0, 0), p.cell_center(1, 7)));
    // Press on the left half of the first cell so the `$` is included.
    let (a, b) = (a.context("layout")? - point(px(3.), px(0.)), b.context("layout")?);
    h.update(w, |window, cx| {
        let m = Modifiers::default();
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: a,
                modifiers: m,
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: b,
                pressed_button: Some(MouseButton::Left),
                modifiers: m,
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: b,
                modifiers: m,
                click_count: 1,
            }),
            cx,
        );
    })?;
    let selected = h.cx.read_entity(&panel, |p, cx| p.selected_text(cx)).unwrap_or_default();
    println!("selection: {selected:?}");
    ensure!(
        selected.starts_with("$ printf") || selected.starts_with("$ clear"),
        "selection starts at the first row: {selected:?}"
    );
    h.key(w, "ctrl-shift-c")?;
    let clip = h.update(w, |_, cx| cx.read_from_clipboard().and_then(|c| c.text()))?;
    ensure!(clip.as_deref() == Some(selected.as_str()), "ctrl-shift-c copies the selection");
    h.settle(w, Duration::from_millis(50));
    shot(&mut h, w, "terminal-selection")?;
    // Paste (bracketed paste is on in bash 5.1+ readline).
    h.update(w, |_, cx| cx.write_to_clipboard(ClipboardItem::new_string("echo pasted-$((6*7))".into())))?;
    h.key(w, "ctrl-shift-v")?;
    h.key(w, "enter")?;
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("pasted-42"), 5), "paste ran");

    // --- Light theme.
    h.update(w, |window, cx| Theme::change(ThemeMode::Light, Some(window), cx))?;
    write(
        &mut h,
        &session,
        "clear; printf '\\e[1;31mred\\e[0m \\e[32mgreen\\e[0m \\e[33myellow\\e[0m \\e[34mblue\\e[0m \\e[35mmagenta\\e[0m \\e[36mcyan\\e[0m \\e[37mwhite\\e[0m \\e[90mbright-black\\e[0m\\n'; ls --color=always /\n",
    );
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("bright-black") && t.contains("usr"), 5), "light output");
    h.settle(w, Duration::from_millis(150));
    shot(&mut h, w, "terminal-light")?;
    h.update(w, |window, cx| Theme::change(ThemeMode::Dark, Some(window), cx))?;

    // --- Flood: the UI loop must keep turning while 300k lines stream in.
    write(&mut h, &session, "clear; yes | head -n 300000; echo FLOOD_$((1+1))\n");
    let start = Instant::now();
    let (mut frames, mut worst) = (0u32, Duration::ZERO);
    loop {
        let t = Instant::now();
        h.settle(w, Duration::from_millis(16));
        worst = worst.max(t.elapsed());
        frames += 1;
        if h.cx.read_entity(&session, |s, _| s.screen_text()).contains("FLOOD_2") {
            break;
        }
        ensure!(start.elapsed() < Duration::from_secs(60), "flood finished within 60s");
    }
    let took = start.elapsed();
    println!("flood: 300000 lines in {took:?}, {frames} UI iterations, slowest iteration {worst:?}");
    ensure!(worst < Duration::from_millis(250), "UI iteration stayed under 250ms during flood (worst {worst:?})");
    let snapshot = h.cx.read_entity(&session, |s, _| s.text_snapshot());
    let lines = snapshot.lines().count();
    println!("snapshot after flood: {lines} lines (scrollback cap 10000 + screen)");
    ensure!(lines <= 10_100, "scrollback is capped");
    shot(&mut h, w, "terminal-flood")?;

    // A bigger flood (about 16 MB): throughput and UI responsiveness.
    write(&mut h, &session, "clear; seq 1 2000000; echo BIG_$((1+1))\n");
    let start = Instant::now();
    let (mut frames, mut worst) = (0u32, Duration::ZERO);
    while !h.cx.read_entity(&session, |s, _| s.screen_text()).contains("BIG_2") {
        let t = Instant::now();
        h.settle(w, Duration::from_millis(16));
        worst = worst.max(t.elapsed());
        frames += 1;
        ensure!(start.elapsed() < Duration::from_secs(120), "big flood finished within 120s");
    }
    println!("big flood: seq 1..2000000 in {:?}, {frames} UI iterations, slowest {worst:?}", start.elapsed());
    ensure!(worst < Duration::from_millis(250), "UI iteration stayed under 250ms during big flood (worst {worst:?})");

    // --- Scrollback: wheel up shows history and the scroll thumb.
    let center = h.cx.read_entity(&panel, |p, _| p.cell_center(5, 10)).context("layout")?;
    h.update(w, |window, cx| {
        window.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: center,
                delta: ScrollDelta::Lines(point(0., 30.)),
                ..Default::default()
            }),
            cx,
        );
    })?;
    h.settle(w, Duration::from_millis(50));
    let offset = h.cx.read_entity(&session, |s, _| s.term().lock().grid().display_offset());
    ensure!(offset > 0, "wheel scrolls into history (offset {offset})");
    shot(&mut h, w, "terminal-scrollback")?;
    h.key(w, "space")?; // any key snaps back to the live screen
    h.key(w, "backspace")?;
    h.settle(w, Duration::from_millis(50));
    let offset = h.cx.read_entity(&session, |s, _| s.term().lock().grid().display_offset());
    ensure!(offset == 0, "typing snaps to bottom");

    // --- Resize: narrower panel reflows; tiny sizes are ignored.
    write(&mut h, &session, "clear; seq 1 5; echo cols=$(tput cols) rows=$(tput lines)\n");
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("cols="), 5), "tput ran");
    let before = h.cx.read_entity(&session, |s, _| s.grid_size());
    frame.update(&mut h.cx, |f, cx| {
        f.width = Some(px(560.));
        cx.notify();
    });
    h.settle(w, Duration::from_millis(200));
    let after = h.cx.read_entity(&session, |s, _| s.grid_size());
    ensure!(after.0 < before.0 && after.1 == before.1, "narrower panel: {before:?} -> {after:?}");
    write(&mut h, &session, "echo now cols=$(tput cols)\n");
    let expect = format!("now cols={}", after.0);
    ensure!(wait_for(&mut h, w, &session, move |t| t.contains(&expect), 5), "shell sees the new width");
    shot(&mut h, w, "terminal-resized")?;
    frame.update(&mut h.cx, |f, cx| {
        f.width = Some(px(40.));
        cx.notify();
    });
    h.settle(w, Duration::from_millis(100));
    // The dock keeps a minimum panel width, so this is a real (narrow) size.
    let narrow = h.cx.read_entity(&session, |s, _| s.grid_size());
    println!("40px frame -> grid {narrow:?}");
    ensure!(narrow == after || narrow.0 >= 8, "narrow sizes stay usable: {narrow:?}");
    // Degenerate grids (hidden / collapsing panels) never reach the PTY.
    let resized = session.update(&mut h.cx, |s, _| s.resize(3, 1, 8, 17) || s.resize(0, 0, 8, 17));
    ensure!(!resized && h.cx.read_entity(&session, |s, _| s.grid_size()) == narrow, "degenerate resize ignored");
    frame.update(&mut h.cx, |f, cx| {
        f.width = None;
        cx.notify();
    });
    h.settle(w, Duration::from_millis(100));

    // --- Full-screen TUIs.
    write(&mut h, &session, "vi /etc/os-release\n");
    h.settle(w, Duration::from_millis(900));
    let alt = h.cx.read_entity(&session, |s, _| s.mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN));
    shot(&mut h, w, "terminal-vi")?;
    type_text(&mut h, w, ":q!")?;
    h.key(w, "enter")?;
    println!("vi used the alternate screen: {alt}");
    write(&mut h, &session, "top -d 0.5\n");
    h.settle(w, Duration::from_millis(1500));
    shot(&mut h, w, "terminal-top")?;
    h.key(w, "q")?;
    write(&mut h, &session, "less /etc/services\n");
    h.settle(w, Duration::from_millis(600));
    shot(&mut h, w, "terminal-less")?;
    h.key(w, "q")?;
    write(&mut h, &session, "clear; echo back-$((2*2))\n");
    ensure!(wait_for(&mut h, w, &session, |t| t.contains("back-4"), 5), "shell usable after TUIs");

    // --- A second session with no panel: attention raised while hidden.
    let other = h.update(w, |_, cx| Sessions::spawn(bash_spec("agent", &["NEEDS_INPUT"]), cx))??;
    let other_key = h.cx.read_entity(&other, |s, _| s.key());
    ensure!(wait_for(&mut h, w, &other, |t| t.ends_with("$"), 5), "second prompt");
    write(&mut h, &other, "printf '\\a'\n");
    ensure!(wait_attention(&mut h, w, &other_key, AttentionKind::Bell), "bell raises attention");
    write(&mut h, &other, "printf 'Agent NEEDS_%s now\\n' INPUT\n");
    ensure!(wait_attention(&mut h, w, &other_key, AttentionKind::NeedsInput), "watch pattern raises NeedsInput");
    let detail = h.update(w, |_, cx| Attention::global(cx).read(cx).get(&other_key).map(|e| e.detail.clone()))?;
    println!("watch detail: {detail:?}");

    // A prompt without a trailing newline raises once output pauses.
    let clear = |h: &mut Headless, key: &SharedString| {
        let key = key.clone();
        h.update(w, move |_, cx| Attention::global(cx).update(cx, |a, cx| a.clear(&key, cx)))
    };
    let entry = |h: &mut Headless, key: &SharedString| {
        h.update(w, |_, cx| Attention::global(cx).read(cx).get(key).cloned()).ok().flatten()
    };
    clear(&mut h, &other_key)?;
    write(&mut h, &other, "printf 'Proceed NEEDS_%s? ' INPUT; read answer\n");
    ensure!(wait_attention(&mut h, w, &other_key, AttentionKind::NeedsInput), "partial-line prompt raises NeedsInput");
    let detail = entry(&mut h, &other_key).map(|e| e.detail);
    println!("partial prompt detail: {detail:?}");
    ensure!(detail.as_deref() == Some("Proceed NEEDS_INPUT?"), "detail is the prompt: {detail:?}");
    // Answering completes that line; it does not raise again.
    clear(&mut h, &other_key)?;
    write(&mut h, &other, "y\n");
    ensure!(wait_for(&mut h, w, &other, |t| t.ends_with("$"), 5), "read returned");
    h.settle(w, Duration::from_millis(200));
    ensure!(entry(&mut h, &other_key).is_none(), "the answered prompt line does not raise again");
    // The shell's echo of a typed command containing the pattern is ignored.
    write(&mut h, &other, "true NEEDS_INPUT\n");
    ensure!(wait_for(&mut h, w, &other, |t| t.ends_with("true NEEDS_INPUT\n$"), 5), "typed command ran");
    h.settle(w, Duration::from_millis(200));
    ensure!(entry(&mut h, &other_key).is_none(), "echo of a typed command does not raise");

    // Floods of bells and matching lines are coalesced: a handful of raises.
    let seq = |h: &mut Headless| entry(h, &other_key).map_or(0, |e| e.seq);
    write(&mut h, &other, "printf '\\a'\n");
    ensure!(wait_attention(&mut h, w, &other_key, AttentionKind::Bell), "bell before the flood");
    let before = seq(&mut h);
    write(&mut h, &other, "for i in $(seq 20000); do printf '\\a'; done; echo BELLS_$((1+1))\n");
    ensure!(wait_for(&mut h, w, &other, |t| t.contains("BELLS_2"), 30), "bell flood finished");
    h.settle(w, Duration::from_millis(100));
    let bells = seq(&mut h) - before;
    let before = seq(&mut h);
    write(&mut h, &other, "yes NEEDS_INPUT | head -n 50000; echo LINES_$((1+1))\n");
    ensure!(wait_for(&mut h, w, &other, |t| t.contains("LINES_2"), 30), "watch flood finished");
    h.settle(w, Duration::from_millis(100));
    let matches = seq(&mut h) - before;
    println!("coalescing: 20000 bells -> {bells} raises, 50000 matching lines -> {matches} raises");
    ensure!(bells >= 1 && bells < 500, "bell flood coalesced ({bells} raises)");
    ensure!(matches >= 1 && matches < 2_000, "watch flood coalesced ({matches} raises)");

    // Color queries are answered before any panel paints the session, and
    // follow the theme while it stays hidden.
    let colors = h.update(w, |_, cx| Sessions::spawn(bash_spec("colors", &[]), cx))??;
    ensure!(wait_for(&mut h, w, &colors, |t| t.ends_with("$"), 5), "colors prompt");
    // Prints `<marker>=rgb:rrrr/gggg/bbbb.` (or `<marker>=.` without a reply).
    let background = |h: &mut Headless, marker: &'static str| -> anyhow::Result<String> {
        let query = format!(
            "clear; stty -echo; printf '\\e]11;?\\a'; IFS= read -r -s -d $'\\a' -t 2 r; stty echo; echo \"{marker}=${{r#*;}}.\"\n"
        );
        write(h, &colors, &query);
        let prefix = format!("{marker}=");
        let done = wait_for(h, w, &colors, |t| t.lines().any(|l| l.starts_with(&prefix)), 5);
        ensure!(done, "color query ran");
        let text = h.cx.read_entity(&colors, |s, _| s.text_snapshot());
        let line = text.lines().find_map(|l| l.strip_prefix(&prefix)).unwrap_or_default();
        Ok(line.trim_end_matches('.').to_string())
    };
    let dark_bg = background(&mut h, "Q1")?;
    h.update(w, |window, cx| Theme::change(ThemeMode::Light, Some(window), cx))?;
    let light_bg = background(&mut h, "Q2")?;
    h.update(w, |window, cx| Theme::change(ThemeMode::Dark, Some(window), cx))?;
    println!("OSC 11 from a never-painted session: dark {dark_bg:?}, light {light_bg:?}");
    ensure!(dark_bg.starts_with("rgb:") && light_bg.starts_with("rgb:"), "OSC 11 answered before first paint");
    ensure!(dark_bg != light_bg, "the answer follows the theme");

    // Add its panel as a background tab: the tab shows the dot.
    let other_panel = h.update(w, |window, cx| {
        let p = TerminalPanel::new(other.clone(), window, cx);
        let layout =
            DockLayout::tabs().panel_view(panel_handle(panel.clone()), cx).panel_view(panel_handle(p.clone()), cx);
        dock.update(cx, |d, cx| d.set_center(layout, window, cx));
        window.focus(&panel.read(cx).focus_handle(cx), cx);
        p
    })?;
    h.settle(w, Duration::from_millis(200));
    shot(&mut h, w, "terminal-attention-tab")?;

    // Exit status: banner + Exited attention.
    write(&mut h, &other, "exit 3\n");
    ensure!(wait_attention(&mut h, w, &other_key, AttentionKind::Exited), "exit raises Exited");
    let exit = h.cx.read_entity(&other, |s, _| (s.exit_info(), s.is_alive()));
    println!("exit: {exit:?}");
    ensure!(exit.0.map(|e| e.code) == Some(Some(3)) && !exit.1, "exit status 3 recorded");

    // dump / restore: reattaches to the same live session.
    let info = h.cx.read_entity(&panel, |p, cx| p.dump(cx).info);
    let PanelInfo::Panel(json) = info else { anyhow::bail!("dump is not panel info") };
    println!("dump: {json}");
    let restored = h.update(w, |window, cx| TerminalPanel::restore(&json, window, cx))?.context("restore")?;
    let same = h.cx.read_entity(&restored, |p, _| p.session().clone()) == session;
    ensure!(same, "restore reattaches to the live session");

    // Show the exited session's panel alone: set_active clears its attention.
    h.update(w, |window, cx| {
        let layout = DockLayout::tabs().panel_view(panel_handle(other_panel.clone()), cx);
        dock.update(cx, |d, cx| d.set_center(layout, window, cx));
        other_panel.update(cx, |p, cx| gpui_kit::component::dock::BasePanel::set_active(p, true, window, cx));
    })?;
    h.settle(w, Duration::from_millis(200));
    let cleared = h.update(w, |_, cx| Attention::global(cx).read(cx).get(&other_key).is_none())?;
    ensure!(cleared, "showing the panel clears its attention");
    shot(&mut h, w, "terminal-exited")?;

    // Restore after "restart": an unknown id spawns a fresh session under it.
    let fresh = serde_json::json!({ "session": 99, "title": "restored", "program": "bash", "args": ["--norc", "--noprofile"], "cwd": "/" });
    let p99 = h.update(w, |window, cx| TerminalPanel::restore(&fresh, window, cx))?.context("restore new")?;
    let s99 = h.cx.read_entity(&p99, |p, _| p.session().clone());
    ensure!(h.cx.read_entity(&s99, |s, _| s.id == 99 && s.is_alive()), "fresh session under the stored id");

    // Close sessions: processes are stopped.
    let pid = h.cx.read_entity(&s99, |s, _| s.pid()).context("pid")?;
    h.update(w, |_, cx| Sessions::close(99, cx))?;
    h.settle(w, Duration::from_millis(300));
    let gone = !std::path::Path::new(&format!("/proc/{pid}")).exists()
        || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.contains(") Z"));
    println!("closed session pid {pid} gone: {gone}");
    ensure!(gone, "close stops the process");

    println!("dev_terminal: all checks passed");
    Ok(())
}

fn write(h: &mut Headless, session: &Entity<TerminalSession>, text: &str) {
    h.cx.read_entity(session, |s, _| s.write(text.as_bytes()));
}

fn wait_for(
    h: &mut Headless,
    w: AnyWindowHandle,
    session: &Entity<TerminalSession>,
    pred: impl Fn(&str) -> bool,
    secs: u64,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        h.settle(w, Duration::from_millis(30));
        if pred(&h.cx.read_entity(session, |s, _| s.text_snapshot())) {
            return true;
        }
    }
    eprintln!("timed out; screen:\n{}", h.cx.read_entity(session, |s, _| s.screen_text()));
    false
}

fn wait_attention(h: &mut Headless, w: AnyWindowHandle, key: &SharedString, kind: AttentionKind) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        h.settle(w, Duration::from_millis(30));
        let got = h.update(w, |_, cx| Attention::global(cx).read(cx).get(key).map(|e| e.kind)).ok().flatten();
        if got == Some(kind) {
            return true;
        }
    }
    false
}

fn shot(h: &mut Headless, window: AnyWindowHandle, name: &str) -> anyhow::Result<()> {
    let path = format!("{OUT}/{name}.png");
    h.screenshot(window, &path)?;
    println!("saved {path}");
    Ok(())
}

/// Type `text` through the window's key dispatch, one keystroke per character.
fn type_text(h: &mut Headless, window: AnyWindowHandle, text: &'static str) -> anyhow::Result<()> {
    for (ix, ch) in text.char_indices() {
        let key: &'static str = match ch {
            ' ' => "space",
            _ => &text[ix..ix + ch.len_utf8()],
        };
        h.key(window, key)?;
    }
    h.settle(window, Duration::from_millis(20));
    Ok(())
}
