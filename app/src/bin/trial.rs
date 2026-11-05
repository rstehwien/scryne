//! Automated headless trial: Scryne's integration suite.
//!
//! Expected failures (3 of 107):
//! - `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`: bash
//!   redraws a wrapped prompt over earlier output when narrowed. That is shell
//!   behavior, found in the Electron trial as well.
//! - `restore.restart-dirty-doc`: unsaved edits are not persisted across a
//!   restart.
//!
//! Removed checks: `folders.open-two`, `folders.close-keeps-terminal`,
//! `folders.open-recent` and `folders.no-nesting`, with the folder list that
//! projects replaced (spec 003; see `projects.*`).
//!
//! `cargo run -q --features trial --bin trial` runs the whole trial twice,
//! each run in its own process (`trial --single N`), and writes
//! `trial-output/results.json` plus `results-run1.json` / `results-run2.json`
//! and the screenshots named by check. Check ids follow the Electron trial
//! (`prototypes/flexlayout-trial/scripts/run-trial.mjs`) where they compare.
//!
//! Everything runs headless (GPUI test platform + wgpu headless renderer) in a
//! debug build: timings are coarse and labelled as such.

#[path = "trial/files.rs"]
mod files;
#[path = "trial/harness.rs"]
mod harness;
#[path = "trial/layout.rs"]
mod layout;
#[path = "trial/paste.rs"]
mod paste;
#[path = "trial/profiles.rs"]
mod profiles;
#[path = "trial/projects.rs"]
mod projects;
#[path = "trial/repos.rs"]
mod repos;
#[path = "trial/restart.rs"]
mod restart;
#[path = "trial/resume.rs"]
mod resume;
#[path = "trial/sessions.rs"]
mod sessions;
#[path = "trial/settings.rs"]
mod settings;
#[path = "trial/terminal.rs"]
mod terminal;
#[path = "trial/tree.rs"]
mod tree;
#[path = "trial/workspace.rs"]
mod workspace;

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use anyhow::Context as _;
use harness::*;
use serde_json::{Value, json};

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("trial-output")
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(ix) = args.iter().position(|a| a == "--single") {
        let n: usize = args.get(ix + 1).and_then(|s| s.parse().ok()).unwrap_or(1);
        let code = match run_single(n) {
            Ok(()) => 0,
            Err(err) => {
                eprintln!("trial run {n} failed: {err:#}");
                2
            }
        };
        // Exit without running destructors: live PTY sessions and the GPUI
        // apps are torn down by the OS (children get SIGHUP).
        std::process::exit(code);
    }
    orchestrate()
}

/// Run the trial twice in separate processes and merge the results.
fn orchestrate() -> anyhow::Result<()> {
    let out = out_dir();
    std::fs::create_dir_all(&out)?;
    let exe = std::env::current_exe()?;
    let mut runs = Vec::new();
    let mut results = Vec::new();
    for n in 1..=2 {
        let file = out.join(format!("results-run{n}.json"));
        let _ = std::fs::remove_file(&file);
        let started = Instant::now();
        let status = Command::new(&exe).args(["--single", &n.to_string()]).status()?;
        let secs = started.elapsed().as_secs_f64();
        let result: Option<Value> = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str(&s).ok());
        runs.push(json!({
            "run": n, "exit_code": status.code(), "wall_s": (secs * 10.0).round() / 10.0,
            "summary": result.as_ref().map(|r| r["summary"].clone()),
            "results_file": format!("results-run{n}.json"),
        }));
        results.push(result);
    }
    let base = results[0].clone().or_else(|| results[1].clone()).context("no run produced results")?;
    let outcomes = |r: &Option<Value>| -> Vec<(String, Value)> {
        r.as_ref()
            .and_then(|r| r["checks"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|c| (c["id"].as_str().unwrap_or_default().to_string(), c["pass"].clone()))
            .collect()
    };
    let o1 = outcomes(&results[0]);
    let o2 = outcomes(&results[1]);
    let mut flakes = Vec::new();
    for (id, p1) in &o1 {
        let p2 = o2.iter().find(|(i, _)| i == id).map(|(_, p)| p.clone());
        if p2.as_ref() != Some(p1) {
            flakes.push(json!({"id": id, "run1": p1, "run2": p2}));
        }
    }
    for (id, p2) in &o2 {
        if !o1.iter().any(|(i, _)| i == id) {
            flakes.push(json!({"id": id, "run1": null, "run2": p2}));
        }
    }
    let mut checks = base["checks"].as_array().cloned().unwrap_or_default();
    for c in &mut checks {
        let id = c["id"].as_str().unwrap_or_default().to_string();
        let p2 = o2.iter().find(|(i, _)| *i == id).map(|(_, p)| p.clone()).unwrap_or(Value::Null);
        c["pass_run2"] = p2;
    }
    let mut merged = json!({
        "trial": "Scryne headless trial (automated)",
        "environment": base["environment"],
        "runs": runs,
        "identical_outcomes": flakes.is_empty(),
        "flakes": flakes,
        "metrics_run1": results[0].as_ref().map(|r| r["metrics"].clone()),
        "metrics_run2": results[1].as_ref().map(|r| r["metrics"].clone()),
        "checks": checks,
    });
    merged["summary"] = summary(merged["checks"].as_array().unwrap());
    std::fs::write(out.join("results.json"), serde_json::to_string_pretty(&merged)?)?;
    println!("\nresults: {}", out.join("results.json").display());
    println!("summary (run 1): {}", merged["summary"]);
    println!("identical outcomes across runs: {}", merged["identical_outcomes"]);
    Ok(())
}

fn summary(checks: &[Value]) -> Value {
    let count = |want: Value| checks.iter().filter(|c| c["pass"] == want).count();
    json!({"passed": count(json!(true)), "failed": count(json!(false)), "blocked": count(Value::Null), "total": checks.len()})
}

fn run_single(n: usize) -> anyhow::Result<()> {
    let out = out_dir();
    std::fs::create_dir_all(&out)?;
    let run_started = Instant::now();
    let fixture_started = Instant::now();
    let fixture = scryne::fixture::make_fixture(&out.join("fixture"))?;
    let fixture_ms = ms(fixture_started.elapsed());
    let rss_start = rss_kb();

    let (mut t, first_frame, _) = Trial::start(fixture.root.clone(), out.clone())?;
    t.fixture_layout()?;
    t.metrics.insert("fixture_ms".into(), json!(fixture_ms));
    t.metrics.insert("fixture_files".into(), json!(fixture.files));
    t.metrics.insert("rss_kb_process_start".into(), json!(rss_start));

    let gpu = t.app(|window, _| window.gpu_specs().map(|g| format!("{} / {} {}", g.device_name, g.driver_name, g.driver_info)));

    // PERF: first frame of the full default workspace, then terminals ready.
    let agent_prompt = {
        let agent = t.panel_by_label("agent").map(|p| p.key.to_string());
        match agent.and_then(|k| t.terminal_session(&k).ok()) {
            Some(s) => t.wait_text(&s, std::time::Duration::from_secs(10), |x| !x.trim().is_empty()),
            None => None,
        }
    };
    let shot = t.shot("perf-first-frame");
    t.check_shot(
        "perf.first-frame",
        "perf",
        "Time to first rendered frame of the full default workspace on the fixture (headless debug build; coarse)",
        Some(true),
        json!({"first_frame_ms": ms(first_frame), "agent_prompt_after_first_frame_ms": ms_opt(agent_prompt),
               "note": "measured from Headless::new to the first captured frame: app init, the default workspace and its one PTY, explorer folder listed (async), first draw; the fixture's agent, tunnel and logs terminals start after it"}),
        shot,
    );

    t.section("tree.startup", "tree", tree::startup);
    let rss_setup = rss_kb();
    t.metrics.insert("rss_kb_after_setup".into(), json!(rss_setup));

    t.section("layout.baseline", "layout", layout::baseline);
    t.section("layout.lifecycle", "layout", layout::lifecycle);
    t.section("layout.drag", "layout", layout::pointer_drag);
    t.section("layout.rebuild", "layout", layout::rebuild);
    t.section("attention", "attention", workspace::attention);
    t.section("tabs", "tabs", workspace::crowded);
    t.section("terminal.flood", "terminal", terminal::flood);
    t.section("terminal.redraw", "terminal", terminal::resize_redraw);
    t.section("paste", "paste", paste::paste);
    t.section("tree", "tree", tree::tree);
    t.section("files", "files", files::files);
    t.section("diff", "files", files::diff_context);
    t.section("keys", "keys", workspace::terminal_keys);
    t.section("attention.partial", "attention", terminal::partial_prompt);
    t.section("settings", "settings", settings::reload);
    t.section("profiles", "profiles", profiles::profiles);
    t.section("projects", "projects", projects::projects);
    t.section("repos", "repos", repos::repos);
    t.section("sessions.new", "sessions", sessions::new_session);
    t.section("sessions.resume", "restore", resume::resume);

    let rss_end = rss_kb();
    t.check(
        "perf.memory",
        "perf",
        "Process VmRSS after setup and after the flood (whole trial process: GPUI, renderer, 4+ PTY readers; debug build)",
        Some(true),
        json!({"rss_kb_process_start": rss_start, "rss_kb_after_setup": rss_setup,
               "rss_kb_after_flood": t.metrics.get("rss_kb_after_flood"), "rss_kb_before_restart": rss_end}),
    );
    t.section("restore.restart", "restore", restart::restart);

    let checks: Vec<Value> = t.checks.iter().map(|c| c.to_json()).collect();
    let result = json!({
        "run": n,
        "environment": environment(gpu),
        "duration_s": (run_started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        "metrics": t.metrics,
        "checks": checks,
        "summary": summary(&checks),
    });
    std::fs::write(out.join(format!("results-run{n}.json")), serde_json::to_string_pretty(&result)?)?;
    println!("run {n}: {}", result["summary"]);
    Ok(())
}

fn environment(gpu: Option<String>) -> Value {
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("PRETTY_NAME=")).map(|l| l[12..].trim_matches('"').to_string()));
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|s| s.trim().to_string());
    let rustc = Command::new("rustc").arg("--version").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string()));
    let lock = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock")).unwrap_or_default();
    let version = |name: &str| -> Option<String> {
        let marker = format!("name = \"{name}\"\n");
        let at = lock.find(&marker)? + marker.len();
        lock[at..].lines().next()?.strip_prefix("version = ").map(|v| v.trim_matches('"').to_string())
    };
    json!({
        "os": os, "kernel": kernel, "rustc": rustc, "cpu": cpu,
        "gpu_adapter": gpu.unwrap_or_else(|| "not obtainable: the headless test window reports no GpuSpecs (wgpu logs the adapter via `log`, no logger installed)".into()),
        "build": "debug (cargo run, dev profile), headless: GPUI test platform + wgpu headless renderer",
        "shell": std::env::var("SHELL").ok(),
        "versions": {
            "gpui-kit": version("gpui-kit"), "gpui-pre": version("gpui-pre"),
            "alacritty_terminal": version("alacritty_terminal"),
            "gpui-component": version("gpui-component"), "gpui-base": version("gpui-base"),
        },
    })
}
