//! PASTE: short clone-path pastes into the shell and the editor, and a
//! 2000-line paste into both.

use std::time::{Duration, Instant};

use gpui_kit::AppContext as _;
use gpui_kit::component::dock::DockPlacement;
use scryne::panels::file::FileMode;
use serde_json::json;

use crate::harness::{Trial, bash_norc, ms};

const CLONE: &str = "git@github.com:example/repo.git";

pub fn paste(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let root = t.root.clone();
    let (tkey, _) = t.new_terminal(bash_norc("paste", &root, Some("$ "), &[]), DockPlacement::Center)?;
    t.focus_key(&tkey);
    let s = t.terminal_session(&tkey)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));

    // --- 50 rapid pastes through the panel's Paste action (ctrl-shift-v).
    let file = t.out.join("paste-terminal.txt");
    let _ = std::fs::remove_file(&file);
    t.write(&s, &format!("cat > '{}'\n", file.display()));
    t.settle(300);
    t.clipboard(&format!("{CLONE}\n"));
    let start = Instant::now();
    let mut worst = Duration::ZERO;
    for _ in 0..50 {
        let it = Instant::now();
        t.key("ctrl-shift-v")?;
        worst = worst.max(it.elapsed());
    }
    let dispatch = start.elapsed();
    t.settle(500);
    t.write(&s, "\x04");
    t.settle(200);
    t.write(&s, &format!("echo PASTED=$(grep -cx '{CLONE}' '{}')\n", file.display()));
    let got = t.wait_text(&s, Duration::from_secs(5), |x| x.lines().any(|l| parse_eq(l, "PASTED=").is_some()));
    let count =
        parse_eq(t.text(&s).lines().rev().find(|l| parse_eq(l, "PASTED=").is_some()).unwrap_or_default(), "PASTED=");
    let file_lines = std::fs::read_to_string(&file).map(|f| f.lines().filter(|l| *l == CLONE).count()).ok();
    t.check(
        "paste.terminal-short",
        "paste",
        "50 rapid paste actions (ctrl-shift-v, clipboard = short clone path) into `cat > file` in the shell: all 50 arrive intact",
        Some(got.is_some() && count == Some(50)),
        json!({"grep_count": count, "file_lines": file_lines, "dispatch_50_ms": ms(dispatch), "slowest_paste_dispatch_ms": ms(worst)}),
    );

    // --- Editor: 50 pastes 16 ms apart, then 50 back-to-back.
    let scratch = t.out.join("scratch");
    std::fs::create_dir_all(&scratch)?;
    let md = scratch.join("paste-editor.md");
    std::fs::write(&md, "# Paste trial\n\n")?;
    t.focus_key(&agent);
    let (ekey, epanel) = t.open_file(&md)?;
    t.app(|window, cx| epanel.update(cx, |p, cx| p.set_mode(FileMode::Source, window, cx)));
    t.focus_key(&ekey);
    t.settle(150);
    t.key("ctrl-end")?;
    let doc = t.h.cx.read_entity(&epanel, |p, _| p.document().cloned().expect("a document"));
    let count_in_doc = |t: &mut Trial| t.h.cx.read_entity(&doc, |d, cx| d.text(cx).matches(CLONE).count());
    t.clipboard(&format!("{CLONE}\n"));
    for _ in 0..50 {
        t.key("ctrl-v")?;
        t.settle(16);
    }
    let spaced = count_in_doc(t);
    t.check(
        "paste.editor-short",
        "paste",
        "50 short clone-path pastes (ctrl-v) into the Source editor, 16 ms apart",
        Some(spaced == 50),
        json!({"arrived": spaced}),
    );
    let start = Instant::now();
    for _ in 0..50 {
        t.key("ctrl-v")?;
    }
    let burst_ms = ms(start.elapsed());
    t.settle(100);
    let burst = count_in_doc(t) - spaced;
    t.check(
        "paste.editor-burst",
        "paste",
        "50 short pastes into the Source editor back-to-back (no settle between keystrokes; Electron/Monaco landed 1/20 at ~1 ms)",
        Some(burst == 50),
        json!({"arrived": burst, "dispatch_50_ms": burst_ms,
               "note": "each keystroke is dispatched and handled synchronously on the UI thread (run_until_parked between), so 'back-to-back' means no settle/redraw between pastes"}),
    );

    // --- 2000-line paste into the editor and into `wc -l`.
    let big = (1..=2000).map(|i| format!("L2K-{i:04}\n")).collect::<Vec<_>>().concat();
    t.clipboard(&big);
    t.key("ctrl-end")?;
    let start = Instant::now();
    t.key("ctrl-v")?;
    t.settle(1);
    let editor_ms = ms(start.elapsed());
    let editor_lines = t.h.cx.read_entity(&doc, |d, cx| d.text(cx).lines().filter(|l| l.starts_with("L2K-")).count());
    let eshot = t.shot("paste-editor-2000");

    t.focus_key(&tkey);
    t.write(&s, "clear; wc -l\n");
    t.settle(300);
    let start = Instant::now();
    t.key("ctrl-shift-v")?;
    t.settle(200);
    t.write(&s, "\x04");
    let wc = t.wait_text(&s, Duration::from_secs(20), |x| x.lines().any(|l| l.trim() == "2000"));
    let wc_ms = ms(start.elapsed());
    let tshot = t.shot("paste-terminal-wc");
    t.check_shot(
        "paste.large",
        "paste",
        "2000-line paste into the Source editor (2000 lines arrive) and into `wc -l` in the terminal (prints 2000)",
        Some(editor_lines == 2000 && wc.is_some()),
        json!({"editor_lines": editor_lines, "editor_paste_ms": editor_ms, "wc_printed_2000": wc.is_some(),
               "wc_ms": wc_ms, "editor_screenshot": eshot}),
        tshot,
    );
    Ok(())
}

fn parse_eq(line: &str, prefix: &str) -> Option<usize> {
    line.trim().strip_prefix(prefix).and_then(|r| r.parse().ok())
}
