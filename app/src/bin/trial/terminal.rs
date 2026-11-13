//! TERMINAL: output flood while typing, resize redraw with a real login shell.

use std::time::{Duration, Instant};

use anyhow::Context as _;
use gpui_kit::AppContext as _;
use gpui_kit::component::dock::DockPlacement;
use scryne::{
    panels::file::FileMode,
    sessions::{Sessions, ShellSpec, status::Status},
    workspace::MoveTarget,
};
use serde_json::json;

use crate::{
    harness::{Trial, WINDOW, bash_norc, ms, ms_opt, rss_kb},
    layout::parent_split,
};

pub fn flood(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (doc_key, doc_panel) = t.open_file(&t.root.join("docs/tables.md"))?;
    t.app(|window, cx| doc_panel.update(cx, |p, cx| p.set_mode(FileMode::Source, window, cx)));

    let root = t.root.clone();
    let (fkey, _) = t.new_terminal(bash_norc("flood", &root, Some("$ "), &[]), DockPlacement::Bottom)?;
    let fs = t.terminal_session(&fkey)?;
    t.settle(300);
    let prompt = t.wait_text(&fs, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.set_dock(DockPlacement::Bottom, false);
    t.focus_key(&doc_key);
    t.settle(150);
    t.key("ctrl-end")?;
    t.key("enter")?;
    let doc = t.h.cx.read_entity(&doc_panel, |p, _| p.document().cloned().expect("a document"));
    let rss_before = rss_kb();

    // Baseline: the same keystroke + 16 ms settle loop with no flood running.
    let mut base_gaps = Vec::new();
    for c in "klmnopqrst".repeat(5).chars() {
        let it = Instant::now();
        t.key(&c.to_string())?;
        t.settle(16);
        base_gaps.push(it.elapsed());
    }
    base_gaps.sort();
    let base_median = base_gaps.get(base_gaps.len() / 2).copied().unwrap_or_default();
    let base_worst = base_gaps.last().copied().unwrap_or_default();
    t.key("enter")?;

    let typed: String = "abcdefghij".repeat(20);
    let chars: Vec<String> = typed.chars().map(|c| c.to_string()).collect();
    t.write(&fs, "seq 1 300000; yes | head -n 300000; echo FLOOD_$((1+1))\n");
    let start = Instant::now();
    let (mut worst, mut iterations, mut done_at, mut typed_n) = (Duration::ZERO, 0u32, None, 0usize);
    let mut gaps = Vec::new();
    loop {
        let it = Instant::now();
        if typed_n < chars.len() {
            t.key(&chars[typed_n])?;
            typed_n += 1;
        }
        t.settle(16);
        let gap = it.elapsed();
        gaps.push(gap);
        worst = worst.max(gap);
        iterations += 1;
        if done_at.is_none() && t.screen(&fs).contains("FLOOD_2") {
            done_at = Some(start.elapsed());
        }
        if (done_at.is_some() && typed_n == chars.len()) || start.elapsed() > Duration::from_secs(120) {
            break;
        }
    }
    let total = start.elapsed();
    t.settle(200);
    let text = t.h.cx.read_entity(&doc, |d, cx| d.text(cx));
    let arrived = text.contains(&typed);
    let tail: String = text.trim_end().chars().rev().take(200).collect::<String>().chars().rev().collect();
    let arrived_count = tail.chars().zip(typed.chars()).filter(|(a, b)| a == b).count();
    gaps.sort();
    let median = gaps.get(gaps.len() / 2).copied().unwrap_or_default();
    let rss_after = rss_kb();
    t.metrics.insert("rss_kb_after_flood".into(), json!(rss_after));
    let shot = t.shot("flood-typing");
    let flood_lines = t.text(&fs).lines().count();
    t.check_shot(
        "flood.typing",
        "terminal",
        "Typing 200 chars into a Markdown Source editor while a terminal in collapsed Utilities prints seq 1 300000 + yes|head -n 300000",
        Some(done_at.is_some() && arrived && typed_n == 200),
        json!({
            "flood_complete_ms": ms_opt(done_at), "loop_total_ms": ms(total), "prompt_ms": ms_opt(prompt),
            "typed": typed_n, "all_200_arrived_in_order": arrived, "matching_tail_chars": arrived_count,
            "settle_iterations": iterations,
            "longest_gap_between_settle_iterations_ms": ms(worst), "median_gap_ms": ms(median),
            "baseline_no_flood_50_chars": {"median_gap_ms": ms(base_median), "longest_gap_ms": ms(base_worst)},
            "gap_note": "coarse UI-thread responsiveness: wall time of one keystroke dispatch + a 16 ms settle (run_until_parked + redraw) in a headless debug build; not frame timing",
            "terminal_snapshot_lines_after": flood_lines,
            "rss_kb_before": rss_before, "rss_kb_after": rss_after,
        }),
        shot,
    );
    t.set_dock(DockPlacement::Bottom, true);
    t.focus_key(&fkey);
    t.settle(200);
    t.shot("flood-terminal");
    t.set_dock(DockPlacement::Bottom, false);
    Ok(())
}

/// Print 30 markers, then make the terminal's group narrow/wide several
/// times, and check every marker is still in the terminal's text.
fn redraw_case(t: &mut Trial, id: &str, label: &str, spec: ShellSpec) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let program = spec.resolved_program();
    let args = spec.args.clone();
    let (key, panel) = t.new_terminal(spec, DockPlacement::Center)?;
    let mv =
        t.with_ws(|ws, window, cx| ws.move_panel_to(&key, MoveTarget::SplitRightOf(agent.clone().into()), window, cx));
    t.focus_key(&key);
    let s = t.terminal_session(&key)?;
    let prompt_ms = t.wait_text(&s, Duration::from_secs(10), |x| !x.trim().is_empty());
    t.settle(1200); // let a login rc finish
    let prompt_line = t.screen(&s).lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().to_string();
    let cols0 = t.h.cx.read_entity(&s, |s, _| s.grid_size());
    t.write(&s, "for i in $(seq 1 30); do echo REDRAW-$i; done\n");
    let printed = t.wait_text(&s, Duration::from_secs(10), |x| x.lines().any(|l| l.trim() == "REDRAW-30"));
    t.settle(300);

    let group = t.panel(&key).context("redraw panel")?.group;
    let (split, ix, n, sizes0) = parent_split(t, DockPlacement::Center, group).context("parent split")?;
    let left = if t.dock_open(DockPlacement::Left) {
        t.read(|ws, cx| ws.dock_area().read(cx).dock_size(DockPlacement::Left)).map_or(0., f32::from)
    } else {
        0.
    };
    let total = WINDOW.0 - left;
    let mut cols_seq = vec![json!(cols0.0)];
    for (step, width) in [340., 900., 340., 900., 340.].into_iter().enumerate() {
        let others = (total - width) / (n.max(2) - 1) as f32;
        let sizes: Vec<_> = (0..n).map(|i| gpui_kit::px(if i == ix { width } else { others })).collect();
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |a, cx| a.set_split_sizes(split, sizes, window, cx));
        });
        t.settle(400);
        let c = t.h.cx.read_entity(&s, |s, _| s.grid_size());
        cols_seq.push(json!({"step": step, "width_px": width, "cols": c.0, "rows": c.1}));
    }
    t.settle(1000);
    let text = t.text(&s);
    let missing: Vec<usize> = (1..=30).filter(|i| !text.lines().any(|l| l.trim() == format!("REDRAW-{i}"))).collect();
    let screen = t.screen(&s);
    let lines: Vec<&str> = screen.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail: Vec<&str> = lines[lines.len().saturating_sub(8)..].to_vec();
    let shot = t.shot(&format!("term-resize-redraw-{label}"));
    t.check_shot(
        &format!("term.resize-redraw-{label}"),
        "terminal",
        &format!("{id}: 30 marker lines survive narrow/wide/narrow/wide/narrow resizes of the terminal's group (Electron finding: wrapped-prompt redraw erased output)"),
        Some(printed.is_some() && missing.is_empty()),
        json!({
            "program": program, "args": args, "moved_to_split": mv, "prompt_ms": ms_opt(prompt_ms),
            "prompt_line": prompt_line, "prompt_len": prompt_line.chars().count(),
            "split_children": n, "initial_sizes": sizes0, "grid_sequence": cols_seq,
            "markers_missing": missing, "markers_present": 30 - missing.len(),
            "screen_tail": tail,
            "note": "byte-exact restore N/A: no byte-log replay, sessions persist in-process",
        }),
        shot,
    );
    // Clean up: drop the panel and stop the shell.
    let (sid, _, _) = t.sess_info(&s);
    let ws = t.ws.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        area.update(cx, |a, cx| a.remove_panel(panel.clone(), window, cx));
        Sessions::close(sid, cx);
    });
    t.settle(100);
    Ok(())
}

pub fn resize_redraw(t: &mut Trial) -> anyhow::Result<()> {
    let root = t.root.clone();
    let login = ShellSpec {
        title: "redraw-login".into(),
        program: None,
        args: Vec::new(),
        cwd: Some(root.clone()),
        ..Default::default()
    };
    // ShellSpec with program None runs `$SHELL -l` with the user's rc files.
    if let Err(e) = redraw_case(t, "Login shell ($SHELL -l, user's rc)", "login", login) {
        t.check(
            "term.resize-redraw-login",
            "terminal",
            "Login shell resize redraw",
            Some(false),
            json!({"error": format!("{e:#}")}),
        );
    }
    let norc = bash_norc("redraw-norc", &root, None, &[]);
    if let Err(e) = redraw_case(t, "bash --norc (default PS1)", "norc", norc) {
        t.check(
            "term.resize-redraw-norc",
            "terminal",
            "bash --norc resize redraw",
            Some(false),
            json!({"error": format!("{e:#}")}),
        );
    }
    // Diagnostic: no user rc, but a 70-column prompt like the login shell's.
    // Isolates "prompt wider than the narrow grid" from anything in ~/.bashrc.
    const LONG_PS1: &str = "trial@host:~/src/scryne/prototypes/gpui-trial/trial-output/fixture-xx$ ";
    let long = bash_norc("redraw-norc-longprompt", &root, Some(LONG_PS1), &[]);
    if let Err(e) = redraw_case(t, "bash --norc with a 71-char PS1 (diagnostic)", "norc-longprompt", long) {
        t.check(
            "term.resize-redraw-norc-longprompt",
            "terminal",
            "bash --norc long-prompt resize redraw",
            Some(false),
            json!({"error": format!("{e:#}")}),
        );
    }
    Ok(())
}

/// A watch pattern matches a prompt that ends without a newline (the shell
/// waits in `read` right after it) in a terminal inside collapsed Utilities.
pub fn partial_prompt(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let root = t.root.clone();
    let (key, _) = t.new_terminal(bash_norc("prompt", &root, Some("$ "), &["^Password: *$"]), DockPlacement::Bottom)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.set_dock(DockPlacement::Bottom, false);
    t.focus_key(&agent);
    // %s keeps the command's echo from containing the prompt text.
    t.write(&s, "printf 'Pass%s: ' word; read answer\n");
    let k = key.clone();
    let raised = t.wait_until(Duration::from_secs(5), move |t| {
        t.panel(&k).is_some_and(|info| info.attention.is_some_and(|entry| entry.status == Status::NeedsInput))
    });
    let status = t.panel(&key).and_then(|info| info.attention).map(|entry| entry.status.label());
    let hidden = t.read(|ws, cx| ws.hidden_attention(DockPlacement::Bottom, cx));
    let screen = t.screen(&s);
    let last = screen.lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().to_string();
    t.check(
        "attn.partial-line-prompt",
        "attention",
        "Watch pattern ^Password: *$ raises NeedsInput for a prompt without a trailing newline (printf 'Password: '; read) in a terminal in collapsed Utilities",
        Some(raised.is_some() && hidden >= 1),
        json!({"attn_ms": ms_opt(raised), "status": status, "hidden_attention_utilities": hidden, "last_screen_line": last}),
    );
    t.write(&s, "x\n");
    t.settle(100);
    crate::workspace::close_terminal(t, &key)
}
