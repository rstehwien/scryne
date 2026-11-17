//! Automated headless trial: Scryne's integration suite.
//!
//! Expected failures (3 checks):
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

#[path = "trial/browser.rs"]
mod browser;
#[path = "trial/changes.rs"]
mod changes;
#[path = "trial/files.rs"]
mod files;
#[path = "trial/harness.rs"]
mod harness;
#[path = "trial/inbox.rs"]
mod inbox;
#[path = "trial/indicators.rs"]
mod indicators;
#[path = "trial/inspect.rs"]
mod inspect;
#[path = "trial/layout.rs"]
mod layout;
#[path = "trial/paste.rs"]
mod paste;
#[path = "trial/profiles.rs"]
mod profiles;
#[path = "trial/projects.rs"]
mod projects;
#[path = "trial/reports.rs"]
mod reports;
#[path = "trial/repos.rs"]
mod repos;
#[path = "trial/restart.rs"]
mod restart;
#[path = "trial/resume.rs"]
mod resume;
#[path = "trial/scryned.rs"]
mod scryned;
#[path = "trial/sessions.rs"]
mod sessions;
#[path = "trial/settings.rs"]
mod settings;
#[path = "trial/tabs.rs"]
mod tabs;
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
use harness::{Trial, ms, ms_opt, rss_kb};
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
    build_scryned()?;
    let mut runs = Vec::new();
    let mut results = Vec::new();
    for n in 1..=2 {
        let file = out.join(format!("results-run{n}.json"));
        let _ = std::fs::remove_file(&file);
        let started = Instant::now();
        // Each run has a scryned of its own, which its sessions run on.
        let (run_dir, state_dir) = (out.join(format!("run-{n}")), out.join(format!("state-{n}")));
        for dir in [&run_dir, &state_dir] {
            if dir.exists() {
                std::fs::remove_dir_all(dir)?;
            }
        }
        let status = Command::new(&exe)
            .args(["--single", &n.to_string()])
            .env("SCRYNE_RUNTIME_DIR", &run_dir)
            .env("SCRYNE_STATE_DIR", &state_dir)
            .status()?;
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
        let p2 = o2.iter().find(|(i, _)| *i == id).map_or(Value::Null, |(_, p)| p.clone());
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

/// Builds the `scryned` beside this binary, which the trial's sessions run
/// on, when cargo runs the trial.
fn build_scryned() -> anyhow::Result<()> {
    let Some(cargo) = std::env::var_os("CARGO") else { return Ok(()) };
    let mut build = Command::new(cargo);
    build.args(["build", "-q", "-p", "scryned"]).current_dir(env!("CARGO_MANIFEST_DIR"));
    if !cfg!(debug_assertions) {
        build.arg("--release");
    }
    anyhow::ensure!(build.status()?.success(), "building scryned failed");
    Ok(())
}

/// Stops the run's own scryned, ending what its sessions still run.
fn stop_scryned() {
    use scryne_protocol::{ClientInfo, Request, Role};
    let identity = scryne_client::Identity::new(
        ClientInfo { name: "trial".into(), version: "0".into() },
        uuid::Uuid::new_v4(),
        Role::Cli,
    );
    let socket = scryne_transport::socket_path(&scryne_transport::runtime_dir(), scryne_protocol::PROTOCOL.level());
    let wait = std::time::Duration::from_secs(5);
    match scryne_transport::Link::connect(&socket, identity, wait) {
        Ok(mut link) => {
            if let Err(err) = link.request(Request::DaemonStop { confirm: true, sessions: None }, wait) {
                eprintln!("trial: stopping scryned failed: {err}");
            }
        }
        Err(err) => eprintln!("trial: cannot reach scryned to stop it: {err}"),
    }
}

fn summary(checks: &[Value]) -> Value {
    let count = |want: Value| checks.iter().filter(|c| c["pass"] == want).count();
    json!({"passed": count(json!(true)), "failed": count(json!(false)), "blocked": count(Value::Null), "total": checks.len()})
}

/// Runs the section unless `TRIAL_ONLY` names a different one: a prefix of
/// section names, for running a single group while developing it.
fn section(t: &mut Trial, name: &str, area: &str, f: impl FnOnce(&mut Trial) -> anyhow::Result<()>) {
    match std::env::var("TRIAL_ONLY") {
        Ok(only) if !name.starts_with(&only) && name != "tree.startup" => {}
        _ => t.section(name, area, f),
    }
}

fn run_single(n: usize) -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::var_os("SCRYNE_RUNTIME_DIR").is_some(),
        "SCRYNE_RUNTIME_DIR is unset: run the trial without --single, which gives each run a scryned of its own"
    );
    let result = run_checks(n);
    stop_scryned();
    result
}

fn run_checks(n: usize) -> anyhow::Result<()> {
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

    let gpu = t.app(|window, _| {
        window.gpu_specs().map(|g| format!("{} / {} {}", g.device_name, g.driver_name, g.driver_info))
    });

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

    section(&mut t, "tree.startup", "tree", tree::startup);
    let rss_setup = rss_kb();
    t.metrics.insert("rss_kb_after_setup".into(), json!(rss_setup));

    section(&mut t, "layout.baseline", "layout", layout::baseline);
    section(&mut t, "layout.lifecycle", "layout", layout::lifecycle);
    section(&mut t, "layout.drag", "layout", layout::pointer_drag);
    section(&mut t, "layout.rebuild", "layout", layout::rebuild);
    section(&mut t, "attention", "attention", workspace::attention);
    section(&mut t, "tabs", "tabs", workspace::crowded);
    section(&mut t, "terminal.flood", "terminal", terminal::flood);
    section(&mut t, "terminal.redraw", "terminal", |t| {
        terminal::resize_redraw(t);
        Ok(())
    });
    section(&mut t, "terminal.inspect", "terminal", inspect::inspect);
    section(&mut t, "paste", "paste", paste::paste);
    section(&mut t, "tree", "tree", tree::tree);
    section(&mut t, "files", "files", files::files);
    section(&mut t, "diff", "files", files::diff_context);
    section(&mut t, "keys", "keys", workspace::terminal_keys);
    section(&mut t, "attention.partial", "attention", terminal::partial_prompt);
    section(&mut t, "settings", "settings", settings::reload);
    section(&mut t, "profiles", "profiles", profiles::profiles);
    section(&mut t, "projects", "projects", projects::projects);
    section(&mut t, "repos", "repos", repos::repos);
    section(&mut t, "changes", "changes", changes::changes);
    section(&mut t, "sessions.new", "sessions", sessions::new_session);
    section(&mut t, "sessions.resume", "restore", resume::resume);
    section(&mut t, "reports", "attention", reports::reports);
    section(&mut t, "inbox", "inbox", inbox::inbox);
    section(&mut t, "inbox.indicators", "indicators", indicators::indicators);
    section(&mut t, "tabs.close", "tabs", tabs::tabs);
    section(&mut t, "browser", "browser", browser::browser_section);
    section(&mut t, "scryned", "scryned", scryned::scryned);

    let rss_end = rss_kb();
    t.check(
        "perf.memory",
        "perf",
        "Process VmRSS after setup and after the flood (whole trial process: GPUI, renderer, 4+ PTY readers; debug build)",
        Some(true),
        json!({"rss_kb_process_start": rss_start, "rss_kb_after_setup": rss_setup,
               "rss_kb_after_flood": t.metrics.get("rss_kb_after_flood"), "rss_kb_before_restart": rss_end}),
    );
    section(&mut t, "restore.restart", "restore", restart::restart);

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
    let rustc = Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let cpu = std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|s| {
        s.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string())
    });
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
