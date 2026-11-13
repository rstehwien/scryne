//! `media-probe PROJECT SHOTS`: spec 009 Phase 05's native check of video
//! and audio in the Browser Preview. It opens the real workspace in one X11
//! window (use a scratch `SCRYNE_CONFIG`, `SCRYNE_STATE_DIR` and
//! `SCRYNE_OPENER`) and makes a project of PROJECT, whose `media` folder
//! `scripts/media-probe.sh` fills: the three decoding fixtures, a corrupt
//! file, one with unknown codecs and a large video.
//!
//! Each file is opened as Projects opens it; what the player page's media
//! element reports (asked by evaluating a script from Scryne) is checked:
//! paused with controls on opening, playing (muted), seeking, pausing;
//! decode failures as the panel's error; pausing on every hide and staying
//! paused on reveal, reload and restore; a deleted or replaced file; the
//! memory, processes and file handles of a large file and of repeated use
//! (20 closes of the panel leave no page, process or descriptor behind);
//! a saved page's own `<video>` and `<audio>` (`media-page.html`) playing
//! and seeking; and a terminal echoing while video plays.
//!
//! With `$PROBE_SHOT` set (a command taking OUT and the window title),
//! steps save screenshots to SHOTS. Prints one `PASS`/`FAIL`/`INFO` line
//! per check and exits 0 only if all pass. Whether it looked and sounded
//! right is a human check.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::component::dock::DockPlacement;
use gpui_kit::{
    App, AppContext, AsyncWindowContext, Bounds, Context, Entity, Result, WeakEntity, Window, WindowBounds,
    WindowOptions, px, size,
};
use scryne::{
    Workspace,
    panels::{
        BROWSER_KEY, BrowserPanel,
        browser::{LoadState, local},
    },
    sessions::{Sessions, ShellSpec},
};
use serde_json::Value;

const TITLE: &str = "Scryne media probe";

/// What the player page's media element says, as JSON.
const QUERY: &str = "(function () { var m = document.getElementById('media'); if (!m) return null; \
    return { tag: m.tagName, paused: m.paused, t: m.currentTime, d: m.duration, rs: m.readyState, w: m.videoWidth || 0, \
    h: m.videoHeight || 0, controls: m.controls, autoplay: m.autoplay, preload: m.preload, err: m.error ? m.error.code : 0, \
    seeking: m.seeking, muted: m.muted, fit: getComputedStyle(m).objectFit, play: window.probePlay || null }; })()";

/// Plays the media muted: the owner is at this machine.
const PLAY: &str = "(function () { var m = document.getElementById('media'); m.muted = true; window.probePlay = 'pending'; \
    m.play().then(function () { window.probePlay = 'ok'; }, function (e) { window.probePlay = String(e); }); return true; })()";

struct Probe {
    ws: WeakEntity<Workspace>,
    shots: PathBuf,
    failed: usize,
    total: usize,
}

/// One answer of [`QUERY`].
#[derive(Clone, Debug, Default)]
struct State {
    json: Value,
}

impl State {
    fn f(&self, key: &str) -> f64 {
        self.json.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
    }
    fn b(&self, key: &str) -> bool {
        self.json.get(key).and_then(Value::as_bool).unwrap_or(false)
    }
    fn s(&self, key: &str) -> String {
        self.json.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
    }
    fn paused(&self) -> bool {
        self.b("paused")
    }
    fn t(&self) -> f64 {
        self.f("t")
    }
    fn short(&self) -> String {
        format!(
            "{} paused={} t={:.2} d={:.2} rs={} {}x{} err={} fit={} play={}",
            self.s("tag"),
            self.paused(),
            self.t(),
            self.f("d"),
            self.f("rs"),
            self.f("w"),
            self.f("h"),
            self.f("err"),
            self.s("fit"),
            self.json.get("play").cloned().unwrap_or(Value::Null)
        )
    }
}

impl Probe {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) {
        println!("{}\t{name}\t{detail}", if ok { "PASS" } else { "FAIL" });
        self.total += 1;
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
            Ok(out) => eprintln!("media-probe: screenshot {name}: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Err(err) => eprintln!("media-probe: screenshot {name}: {err}"),
        }
    }

    fn ws<R>(
        &self,
        cx: &mut AsyncWindowContext,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> Option<R> {
        self.ws.update_in(cx, f).ok()
    }

    fn browser(&self, cx: &mut AsyncWindowContext) -> Option<Entity<BrowserPanel>> {
        self.ws(cx, |ws, _, cx| ws.browser(cx)).flatten()
    }

    fn read<R>(&self, cx: &mut AsyncWindowContext, f: impl FnOnce(&BrowserPanel, &App) -> R) -> Option<R> {
        let browser = self.browser(cx)?;
        cx.update(|_, cx| f(browser.read(cx), cx)).ok()
    }

    fn loads(&self, cx: &mut AsyncWindowContext) -> usize {
        self.read(cx, |b, _| b.loads()).unwrap_or(0)
    }

    fn state(&self, cx: &mut AsyncWindowContext) -> LoadState {
        self.read(cx, |b, _| b.state().clone()).unwrap_or(LoadState::Blank)
    }

    /// Open `path` as Projects does, and wait for its page to start loading
    /// (so later queries reach it, not the page it replaces).
    async fn open(&self, path: &Path, cx: &mut AsyncWindowContext) -> bool {
        let loads = if self.browser(cx).is_some() { self.loads(cx) } else { 0 };
        let opened = self.ws(cx, |ws, window, cx| ws.open_any_file(path, window, cx).is_some()).unwrap_or(false);
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.loads(cx) <= loads && Instant::now() < deadline {
            self.wait(50, cx).await;
        }
        while self.state(cx) == LoadState::Loading && Instant::now() < deadline {
            self.wait(50, cx).await;
        }
        opened
    }

    fn reload(&self, cx: &mut AsyncWindowContext) {
        if let Some(browser) = self.browser(cx) {
            _ = cx.update(|_, cx| browser.update(cx, |b, cx| b.reload(cx)));
        }
    }

    /// Run `script` in the page and wait up to three seconds for its result.
    async fn eval(&self, script: &str, cx: &mut AsyncWindowContext) -> Option<Value> {
        let browser = self.browser(cx)?;
        let (tx, rx) = async_channel::bounded(1);
        let sent = cx.update(|_, cx| browser.update(cx, |b, _| b.evaluate(script, Some(tx)))).unwrap_or(false);
        if !sent {
            return None;
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(result) = rx.try_recv() {
                return serde_json::from_str(&result).ok();
            }
            self.wait(30, cx).await;
        }
        None
    }

    async fn media(&self, cx: &mut AsyncWindowContext) -> State {
        State { json: self.eval(QUERY, cx).await.unwrap_or(Value::Null) }
    }

    /// Wait up to `secs` for the media to satisfy `ok`, or for the panel to fail.
    async fn until(&self, secs: u64, ok: impl Fn(&State) -> bool, cx: &mut AsyncWindowContext) -> State {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let state = self.media(cx).await;
            if ok(&state) || matches!(self.state(cx), LoadState::Failed(_)) || Instant::now() > deadline {
                return state;
            }
            self.wait(150, cx).await;
        }
    }

    async fn metadata(&self, cx: &mut AsyncWindowContext) -> State {
        self.until(20, |s| s.f("rs") >= 1.0 || s.f("err") > 0.0, cx).await
    }

    /// Play muted until past `at` seconds.
    async fn play_past(&self, at: f64, cx: &mut AsyncWindowContext) -> State {
        self.eval(PLAY, cx).await;
        self.until(15, move |s| !s.paused() && s.t() > at, cx).await
    }

    async fn seek(&self, to: f64, cx: &mut AsyncWindowContext) -> State {
        self.eval(&format!("document.getElementById('media').currentTime = {to}; true"), cx).await;
        self.until(15, move |s| !s.b("seeking") && (s.t() - to).abs() < 0.6, cx).await
    }

    async fn pause(&self, cx: &mut AsyncWindowContext) -> State {
        self.eval("document.getElementById('media').pause(); true", cx).await;
        self.until(5, |s| s.paused(), cx).await
    }

    /// Wait up to `secs` for the panel to show an error.
    async fn failed(&self, secs: u64, cx: &mut AsyncWindowContext) -> Option<String> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            if let LoadState::Failed(message) = self.state(cx) {
                return Some(message);
            }
            if Instant::now() > deadline {
                return None;
            }
            self.wait(150, cx).await;
        }
    }
}

/// `field` of `/proc/PID/status`, in kB.
fn status_kb(pid: &str, field: &str) -> u64 {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| {
                    line.strip_prefix(field)?
                        .strip_prefix(':')
                        .map(|rest| rest.trim().trim_end_matches(" kB").trim().parse().ok())
                })
                .flatten()
        })
        .unwrap_or(0)
}

/// This process's descendants: (pid, name).
fn descendants() -> Vec<(String, String)> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let pid = entry.file_name().to_string_lossy().to_string();
        if !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) else { continue };
        let field = |name: &str| {
            status.lines().find_map(|l| l.strip_prefix(name).map(|v| v.trim().to_string())).unwrap_or_default()
        };
        all.push((pid, field("PPid:"), field("Name:")));
    }
    let mut found: Vec<(String, String)> = Vec::new();
    let mut parents = vec![std::process::id().to_string()];
    while let Some(parent) = parents.pop() {
        for (pid, ppid, name) in &all {
            if *ppid == parent {
                found.push((pid.clone(), name.clone()));
                parents.push(pid.clone());
            }
        }
    }
    found
}

/// Each `WebKit` process among [`descendants`]: name, state, resident MB.
fn webkit_detail() -> Vec<String> {
    descendants()
        .into_iter()
        .filter(|(_, name)| name.starts_with("WebKit"))
        .map(|(pid, name)| {
            let state = std::fs::read_to_string(format!("/proc/{pid}/status"))
                .ok()
                .and_then(|s| {
                    s.lines().find_map(|l| l.strip_prefix("State:").map(|v| v.trim().chars().next().unwrap_or('?')))
                })
                .unwrap_or('?');
            format!("{name}:{state}:{}MB", status_kb(&pid, "VmRSS") / 1024)
        })
        .collect()
}

/// The `WebKit` processes among [`descendants`], with their resident kB.
fn webkit() -> Vec<(String, u64)> {
    descendants()
        .into_iter()
        .filter(|(_, name)| name.starts_with("WebKit"))
        .map(|(pid, name)| (name, status_kb(&pid, "VmRSS")))
        .collect()
}

/// Open descriptors of `pid`, and how many lead to files under `under`.
fn fds(pid: &str, under: &Path) -> (usize, usize) {
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { return (0, 0) };
    let links: Vec<PathBuf> = entries.flatten().filter_map(|e| std::fs::read_link(e.path()).ok()).collect();
    (links.len(), links.iter().filter(|l| l.starts_with(under)).count())
}

/// This process's descriptors by kind (socket, pipe, `anon_inode`:…, file).
fn fd_kinds() -> std::collections::BTreeMap<String, usize> {
    let mut kinds = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir("/proc/self/fd").into_iter().flatten().flatten() {
        let Ok(link) = std::fs::read_link(entry.path()) else { continue };
        let link = link.to_string_lossy().to_string();
        let kind = match link.split_once('[') {
            Some((kind, _)) => kind.trim_end_matches(':').to_string(),
            None if link.starts_with("/dev/") || link.starts_with("anon_inode") => link,
            // Files by name, without numbers: `/memfd:… (deleted)` and the like.
            None => link.chars().filter(|c| !c.is_ascii_digit()).collect(),
        };
        *kinds.entry(kind).or_default() += 1;
    }
    kinds
}

/// Descriptors to files under `under` in this process and its `WebKit` processes.
fn media_fds(under: &Path) -> usize {
    let me = std::process::id().to_string();
    fds(&me, under).1 + descendants().iter().map(|(pid, _)| fds(pid, under).1).sum::<usize>()
}

/// Reset this process's peak resident size.
fn reset_peak() {
    _ = std::fs::write("/proc/self/clear_refs", "5");
}

fn me(field: &str) -> u64 {
    status_kb("self", field)
}

/// Milliseconds for `line` typed into a `cat` session to come back.
async fn echo_ms(
    p: &Probe,
    session: &Entity<scryne::sessions::TerminalSession>,
    line: &str,
    cx: &mut AsyncWindowContext,
) -> f64 {
    let started = Instant::now();
    _ = cx.update(|_, cx| session.read(cx).write(format!("{line}\n").as_bytes()));
    let deadline = started + Duration::from_secs(5);
    loop {
        let seen = cx.update(|_, cx| session.read(cx).text_snapshot().contains(line)).unwrap_or(false);
        if seen || Instant::now() > deadline {
            return started.elapsed().as_secs_f64() * 1000.0;
        }
        p.wait(5, cx).await;
    }
}

async fn echo_samples(
    p: &Probe,
    session: &Entity<scryne::sessions::TerminalSession>,
    tag: &str,
    cx: &mut AsyncWindowContext,
) -> (f64, f64) {
    let mut times = Vec::new();
    for ix in 0..15 {
        times.push(echo_ms(p, session, &format!("probe-{tag}-{ix}"), cx).await);
        p.wait(60, cx).await;
    }
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], times[times.len() - 1])
}

/// Play the saved page's own video and audio muted, seek them, and pause:
/// whether all of that worked, and what the elements said.
async fn page_media(p: &Probe, cx: &mut AsyncWindowContext) -> (bool, String) {
    const STATE: &str = "(function () { return ['video', 'audio'].map(function (id) { var m = document.getElementById(id); \
        return m ? { id: id, rs: m.readyState, t: m.currentTime, d: m.duration, paused: m.paused, err: m.error ? m.error.code : 0, \
        seeking: m.seeking, play: (window.probePlays || {})[id] || null } : null; }); })()";
    let ok = |value: &Option<Value>, test: &dyn Fn(&Value) -> bool| {
        value.as_ref().and_then(Value::as_array).is_some_and(|all| all.len() == 2 && all.iter().all(test))
    };
    let wait_for = async |test: &dyn Fn(&Value) -> bool, cx: &mut AsyncWindowContext| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let state = p.eval(STATE, cx).await;
            if ok(&state, test) || Instant::now() > deadline {
                return state;
            }
            p.wait(150, cx).await;
        }
    };
    let f = |m: &Value, key: &str| m.get(key).and_then(Value::as_f64).unwrap_or(-1.0);
    let b = |m: &Value, key: &str| m.get(key).and_then(Value::as_bool).unwrap_or(false);
    let loaded = wait_for(&|m| f(m, "rs") >= 1.0 && b(m, "paused"), cx).await;
    p.eval(
        "(function () { window.probePlays = {}; ['video', 'audio'].forEach(function (id) { var m = document.getElementById(id); \
         m.muted = true; m.play().then(function () { window.probePlays[id] = 'ok'; }, function (e) { window.probePlays[id] = String(e); }); }); \
         return true; })()",
        cx,
    )
    .await;
    let playing = wait_for(&|m| !b(m, "paused") && f(m, "t") > 0.5, cx).await;
    p.eval("(function () { ['video', 'audio'].forEach(function (id) { document.getElementById(id).currentTime = 2.0; }); return true; })()", cx).await;
    let seeked = wait_for(&|m| !b(m, "seeking") && f(m, "t") >= 1.9, cx).await;
    p.eval("(function () { ['video', 'audio'].forEach(function (id) { document.getElementById(id).pause(); }); return true; })()", cx).await;
    let paused = wait_for(&|m| b(m, "paused"), cx).await;
    let passed = ok(&loaded, &|m| f(m, "rs") >= 1.0 && b(m, "paused") && f(m, "err") == 0.0)
        && ok(&playing, &|m| !b(m, "paused") && f(m, "t") > 0.5)
        && ok(&seeked, &|m| f(m, "t") >= 1.9)
        && ok(&paused, &|m| b(m, "paused"));
    let show = |v: &Option<Value>| v.as_ref().map_or_else(|| "none".into(), Value::to_string);
    (
        passed,
        format!(
            "opened paused: {} | playing: {} | seeked: {} | paused: {}",
            show(&loaded),
            show(&playing),
            show(&seeked),
            show(&paused)
        ),
    )
}

async fn run(mut p: Probe, project: PathBuf, cx: &mut AsyncWindowContext) {
    p.wait(1500, cx).await;
    let media = project.join("media");
    let pid = std::process::id().to_string();
    let p_id = p.ws(cx, |ws, window, cx| ws.create_project("media-probe", vec![project.clone()], None, window, cx));
    println!("INFO\tenv\tpid={pid} webkit_before={:?} rss_kb={} fds={}", webkit(), me("VmRSS"), fds(&pid, &media).0);
    if !Path::new("/proc/self/status").exists() {
        // macOS: the memory, descriptor and process figures below read 0, so
        // the checks that use them prove nothing about resources there.
        println!(
            "INFO\tresources\tnot measured: no /proc on this OS; check memory and WebKit processes in Activity Monitor"
        );
    }

    // A terminal to type into: `cat` echoes each line back.
    let spec = ShellSpec { program: Some("/bin/cat".into()), cwd: Some(project.clone()), ..Default::default() };
    let session = cx.update(|_, cx| Sessions::spawn(spec, cx)).ok().and_then(Result::ok);
    p.wait(500, cx).await;
    let idle_echo = match &session {
        Some(session) => echo_samples(&p, session, "idle", cx).await,
        None => (f64::NAN, f64::NAN),
    };

    // The decoding fixtures: paused with controls, then play, seek, pause.
    // macOS does not play Matroska (spec 009 R1.3): there it must fail below.
    let mac = cfg!(target_os = "macos");
    let fixtures = [
        ("h264-aac.mp4", "VIDEO", 320.0, 240.0, "media.mp4-h264-aac"),
        ("vp9-opus.mkv", "VIDEO", 320.0, 240.0, "media.mkv-vp9-opus"),
        ("pcm.wav", "AUDIO", 0.0, 0.0, "media.wav-pcm"),
    ];
    for (file, tag, w, h, name) in fixtures
        .into_iter()
        .filter(|f| !(mac && std::path::Path::new(f.0).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"))))
    {
        let path = media.join(file);
        let opened = p.open(&path, cx).await;
        let first = p.metadata(cx).await;
        let url = p.read(cx, |b, _| b.url().map(str::to_string)).flatten().unwrap_or_default();
        p.shot(&format!("{file}-opened"), cx).await;
        let fit = tag == "AUDIO" || first.s("fit") == "contain";
        let paused_open = first.paused()
            && first.t() == 0.0
            && first.b("controls")
            && !first.b("autoplay")
            && first.s("preload") == "metadata";
        let shape = first.s("tag") == tag && (first.f("w") - w).abs() < 0.5 && (first.f("h") - h).abs() < 0.5 && fit;
        let playing = p.play_past(0.4, cx).await;
        let duration = playing.f("d");
        let seeked = p.seek(duration / 2.0, cx).await;
        let paused = p.pause(cx).await;
        p.wait(500, cx).await;
        let held = p.media(cx).await;
        let state = p.state(cx);
        p.check(
            name,
            opened
                && local::player_file(&url).is_some()
                && paused_open
                && shape
                && !playing.paused()
                && playing.t() > 0.4
                && (seeked.t() - duration / 2.0).abs() < 0.6
                && paused.paused()
                && (held.t() - paused.t()).abs() < 0.05
                && state == LoadState::Loaded,
            format!(
                "opened: {} | playing: {} | seeked: {} | paused: {} | state={state:?}",
                first.short(),
                playing.short(),
                seeked.short(),
                held.short()
            ),
        );
    }

    // Decode failures are the panel's error, with Retry and Open externally.
    let mut failures = vec![("corrupt.mp4", "media.corrupt"), ("unknown-codec.mp4", "media.unsupported-encoding")];
    if mac {
        failures.push(("vp9-opus.mkv", "media.mkv-fails-on-macos"));
    }
    for (file, name) in failures {
        p.open(&media.join(file), cx).await;
        let message = p.failed(20, cx).await;
        let state = p.media(cx).await;
        p.shot(&format!("{file}-error"), cx).await;
        p.check(name, message.is_some() && state.paused(), format!("error={message:?} media: {}", state.short()));
    }

    // A large file: playing and seeking read it in bounded ranges.
    let large = media.join("large.mp4");
    let size = std::fs::metadata(&large).map_or(0, |m| m.len());
    let rss_before = me("VmRSS");
    reset_peak();
    let webkit_before: u64 = webkit().iter().map(|(_, kb)| kb).sum();
    p.open(&large, cx).await;
    let first = p.metadata(cx).await;
    let playing = p.play_past(1.0, cx).await;
    p.shot("large-playing", cx).await;
    let open_fds_playing = media_fds(&media);
    let busy_echo = match &session {
        Some(session) => echo_samples(&p, session, "busy", cx).await,
        None => (f64::NAN, f64::NAN),
    };
    let duration = first.f("d");
    let far = p.seek(duration * 0.8, cx).await;
    let after_far = p.play_past(far.t() + 1.0, cx).await;
    let back = p.seek(duration * 0.3, cx).await;
    let peak = me("VmHWM");
    let webkit_playing = webkit();
    let webkit_kb: u64 = webkit_playing.iter().map(|(_, kb)| kb).sum();
    let growth_mb = (peak.saturating_sub(rss_before)) as f64 / 1024.0;
    p.check(
        "media.large-bounded",
        first.f("rs") >= 1.0 && !playing.paused() && (far.t() - duration * 0.8).abs() < 0.6 && !after_far.paused() && (back.t() - duration * 0.3).abs() < 0.6
            && growth_mb < (size as f64 / 1_048_576.0) / 4.0,
        format!(
            "file={:.0} MB d={duration:.1}s | playing: {} | far: {} | back: {} | scryne rss {:.0} MB, peak +{growth_mb:.0} MB | webkit rss {:.0} -> {:.0} MB {webkit_playing:?} | media fds while playing={open_fds_playing}",
            size as f64 / 1_048_576.0,
            playing.short(),
            after_far.short(),
            back.short(),
            rss_before as f64 / 1024.0,
            webkit_before as f64 / 1024.0,
            webkit_kb as f64 / 1024.0,
        ),
    );
    p.check(
        "media.terminal-responsive",
        busy_echo.1 < 250.0 && session.is_some(),
        format!(
            "cat echo ms median/max idle={:.1}/{:.1} while 1080p plays={:.1}/{:.1}",
            idle_echo.0, idle_echo.1, busy_echo.0, busy_echo.1
        ),
    );

    // Hiding pauses at the position; revealing does not play or reload.
    let loads = p.loads(cx);
    p.play_past(back.t() + 0.5, cx).await;
    p.ws(cx, |ws, window, cx| ws.toggle_dock(DockPlacement::Right, window, cx));
    p.wait(700, cx).await;
    let hidden = p.media(cx).await;
    p.wait(1500, cx).await;
    let still = p.media(cx).await;
    p.ws(cx, |ws, window, cx| ws.toggle_dock(DockPlacement::Right, window, cx));
    p.wait(1500, cx).await;
    let revealed = p.media(cx).await;
    let shown = p.read(cx, |b, cx| b.native_visible(cx)).unwrap_or(false);
    p.shot("large-revealed-paused", cx).await;
    let collapse_ok = hidden.paused()
        && still.paused()
        && (still.t() - hidden.t()).abs() < 0.05
        && revealed.paused()
        && (revealed.t() - hidden.t()).abs() < 0.05
        && shown;

    p.play_past(revealed.t() + 0.5, cx).await;
    p.ws(cx, |ws, window, cx| ws.open_picker(window, cx));
    p.wait(700, cx).await;
    let under_picker = p.media(cx).await;
    p.ws(cx, |ws, window, cx| ws.picker().clone().update(cx, |picker, cx| picker.close(window, cx)));
    p.wait(1500, cx).await;
    let after_picker = p.media(cx).await;
    let picker_ok =
        under_picker.paused() && after_picker.paused() && (after_picker.t() - under_picker.t()).abs() < 0.05;

    p.play_past(after_picker.t() + 0.5, cx).await;
    let other = p.ws(cx, |ws, window, cx| ws.create_project("media-other", Vec::new(), None, window, cx));
    let was_on = p.ws(cx, |ws, _, _| ws.focus_state().on).unwrap_or(false);
    if !was_on {
        p.ws(cx, |ws, _, cx| ws.toggle_focus_mode(cx));
    }
    p.ws(cx, |ws, _, cx| ws.set_current_project(other, cx));
    p.wait(700, cx).await;
    let away = p.media(cx).await;
    p.ws(cx, |ws, _, cx| ws.set_current_project(p_id, cx));
    p.wait(1500, cx).await;
    let returned = p.media(cx).await;
    if !was_on {
        p.ws(cx, |ws, _, cx| ws.toggle_focus_mode(cx));
    }
    if let Some(other) = other {
        p.ws(cx, |ws, window, cx| ws.remove_project(other, window, cx));
    }
    let project_ok = away.paused() && returned.paused() && (returned.t() - away.t()).abs() < 0.05;
    let reloads = p.loads(cx) - loads;
    p.check(
        "media.pause-on-hide",
        collapse_ok && picker_ok && project_ok && reloads == 0,
        format!(
            "collapse: hidden {} / later {} / revealed {} shown={shown} | picker: {} / after {} | other project: {} / back {} | loads added={reloads}",
            hidden.short(),
            still.short(),
            revealed.short(),
            under_picker.short(),
            after_picker.short(),
            away.short(),
            returned.short()
        ),
    );

    // Reload and restore come back paused at the start.
    p.play_past(returned.t() + 0.5, cx).await;
    p.reload(cx);
    p.wait(500, cx).await;
    let reloaded = p.metadata(cx).await;
    p.wait(1000, cx).await;
    let reloaded_later = p.media(cx).await;
    let json = p.ws(cx, |ws, _, cx| ws.layout_json(cx)).unwrap_or_default();
    _ = p.ws(cx, |ws, window, cx| ws.load_layout_json(&json, window, cx));
    p.wait(500, cx).await;
    p.ws(cx, |ws, window, cx| ws.focus_key(BROWSER_KEY, window, cx));
    let restored = p.metadata(cx).await;
    p.wait(1000, cx).await;
    let restored_later = p.media(cx).await;
    let file = p.read(cx, |b, _| b.local_file()).flatten();
    p.check(
        "media.reload-restore-paused",
        reloaded.paused()
            && reloaded_later.paused()
            && reloaded_later.t() == 0.0
            && restored_later.paused()
            && restored_later.t() == 0.0
            && restored.f("rs") >= 1.0
            && file.as_ref() == Some(&large)
            && !json.contains(&scryne::panels::browser::stream::origin().unwrap_or_default()),
        format!("reloaded: {} | restored: {} file={file:?}", reloaded_later.short(), restored_later.short()),
    );

    // Deleted, back, replaced by a damaged file.
    let temp = media.join("temp.mp4");
    _ = std::fs::copy(media.join("h264-aac.mp4"), &temp);
    p.open(&temp, cx).await;
    let loaded = p.metadata(cx).await;
    _ = std::fs::remove_file(&temp);
    p.reload(cx);
    let missing = p.failed(10, cx).await;
    p.shot("deleted", cx).await;
    _ = std::fs::copy(media.join("h264-aac.mp4"), &temp);
    p.reload(cx);
    p.wait(500, cx).await;
    let back_again = p.metadata(cx).await;
    let back_state = p.state(cx);
    _ = std::fs::copy(media.join("corrupt.mp4"), &temp);
    p.reload(cx);
    p.wait(300, cx).await;
    let replaced = p.failed(15, cx).await;
    p.check(
        "media.deleted-replaced",
        loaded.f("rs") >= 1.0
            && missing.as_deref().is_some_and(|m| m.starts_with("Missing"))
            && back_again.f("rs") >= 1.0
            && back_state == LoadState::Loaded
            && replaced.is_some(),
        format!(
            "deleted={missing:?} | retried: {} {back_state:?} | replaced by a damaged file={replaced:?}",
            back_again.short()
        ),
    );

    // Deleted while playing: a later range is missing.
    let link = media.join("temp-large.mp4");
    _ = std::fs::hard_link(&large, &link);
    p.open(&link, cx).await;
    let started = p.metadata(cx).await;
    let playing = p.play_past(0.5, cx).await;
    _ = std::fs::remove_file(&link);
    p.seek(started.f("d") * 0.95, cx).await;
    let error = p.failed(15, cx).await;
    let after = p.media(cx).await;
    p.check(
        "media.deleted-while-playing",
        !playing.paused() && error.is_some() && (after.paused() || after.f("err") > 0.0),
        format!("playing: {} | error={error:?} | media: {}", playing.short(), after.short()),
    );

    // A saved page's own <video> and <audio> play (muted) and seek: they
    // come from the same loopback server as the page.
    p.open(&media.join("media-page.html"), cx).await;
    let page_loaded = p.state(cx) == LoadState::Loaded;
    let page_media = page_media(&p, cx).await;
    p.shot("page-media", cx).await;
    p.check("media.page-own-media", page_loaded && page_media.0, format!("loaded={page_loaded} {}", page_media.1));

    // Sound the pause script cannot reach (Web Audio, an Audio object
    // outside the document): the page is muted while hidden, and only then.
    // Gain 0 and a muted element: the probe itself makes no sound.
    let audio_page = media.join("web-audio.html");
    _ = std::fs::write(
        &audio_page,
        "<!doctype html><meta charset=utf-8><title>web audio</title><script>\
         var ctx = new AudioContext(), osc = ctx.createOscillator(), gain = ctx.createGain(); gain.gain.value = 0; \
         osc.connect(gain); gain.connect(ctx.destination); osc.start(); ctx.resume(); \
         var loose = new Audio('pcm.wav'); loose.loop = true; loose.muted = true; loose.play().catch(function () {});\
         </script>\n",
    );
    p.open(&audio_page, cx).await;
    let audio_state = "(function () { return { ctx: ctx.state, loose_paused: loose.paused }; })()";
    p.wait(500, cx).await;
    let before = (p.read(cx, |b, _| b.page_silenced()).unwrap_or(true), p.eval(audio_state, cx).await);
    p.ws(cx, |ws, window, cx| ws.toggle_dock(DockPlacement::Right, window, cx));
    p.wait(700, cx).await;
    let hidden = p.read(cx, |b, cx| (b.page_silenced(), b.native_visible(cx))).unwrap_or((false, true));
    p.ws(cx, |ws, window, cx| ws.toggle_dock(DockPlacement::Right, window, cx));
    p.wait(1000, cx).await;
    let revealed = p.read(cx, |b, cx| (b.page_silenced(), b.native_visible(cx))).unwrap_or((true, false));
    let after = p.eval(audio_state, cx).await;
    _ = std::fs::remove_file(&audio_page);
    p.check(
        "media.hidden-silenced",
        !before.0 && hidden == (true, false) && revealed == (false, true),
        format!("silenced shown={} hidden={hidden:?} revealed={revealed:?} (silenced, visible) | page before {:?} after {after:?}", before.0, before.1),
    );

    // Repeated opening in the open panel: one page, no growth.
    let base = (webkit().len(), fds(&pid, &media).0, me("VmRSS"));
    let mut rows = Vec::new();
    for round in 0..8 {
        let file = ["h264-aac.mp4", "vp9-opus.mkv", "pcm.wav", "large.mp4"][round % 4];
        p.open(&media.join(file), cx).await;
        let state = p.metadata(cx).await;
        if round % 2 == 1 {
            p.play_past(0.3, cx).await;
        }
        rows.push(format!("{file}:rs={}", state.f("rs")));
    }
    p.wait(2000, cx).await;
    let end = (webkit().len(), fds(&pid, &media).0, me("VmRSS"));
    p.check(
        "media.repeated-open",
        end.0 <= base.0 && end.1 <= base.1 + 4 && media_fds(&media) == 0,
        format!(
            "webkit processes {} -> {} | scryne fds {} -> {} | rss {} -> {} MB | media fds={} | {}",
            base.0,
            end.0,
            base.1,
            end.1,
            base.2 / 1024,
            end.2 / 1024,
            media_fds(&media),
            rows.join(", ")
        ),
    );

    // Repeated open and close of the panel (20 times): no page, process or
    // descriptor accumulates. On Linux the closed page is parked and reused.
    let mut rows = Vec::new();
    p.ws(cx, |ws, window, cx| ws.close_tabs(&[BROWSER_KEY.into()], window, cx));
    p.wait(3500, cx).await;
    let base = (webkit().len(), fds(&pid, &media).0, me("VmRSS"));
    let base_kinds = fd_kinds();
    let mut views = Vec::new();
    let mut hidden_closed = true;
    for round in 0..20 {
        let file = ["h264-aac.mp4", "vp9-opus.mkv", "pcm.wav", "media-page.html"][round % 4];
        p.open(&media.join(file), cx).await;
        let page = std::path::Path::new(file).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("html"));
        let state = if page { State::default() } else { p.metadata(cx).await };
        if round % 2 == 1 && !page {
            p.play_past(0.3, cx).await;
        }
        views.push(p.read(cx, |b, _| b.engine_view().map(|v| (v.downgrade(), v.entity_id()))).flatten());
        p.ws(cx, |ws, window, cx| ws.close_tabs(&[BROWSER_KEY.into()], window, cx));
        p.wait(1500, cx).await;
        let parked = scryne::panels::browser::parked_page();
        hidden_closed &= parked.as_ref().is_none_or(|(_, shown, _)| !shown);
        rows.push(format!("{file}:rs={} webkit={} fds={}", state.f("rs"), webkit().len(), fds(&pid, &media).0));
    }
    p.wait(3000, cx).await;
    let end = (webkit().len(), fds(&pid, &media).0, me("VmRSS"));
    let parked = scryne::panels::browser::parked_page().map(|(view, _, _)| view.entity_id());
    // Each closed page is released, or is the one parked page.
    let released =
        views.iter().all(|v| v.as_ref().is_some_and(|(weak, id)| weak.upgrade().is_none() || Some(*id) == parked));
    let pages: std::collections::BTreeSet<_> = views.iter().flatten().map(|(_, id)| *id).collect();
    let held = media_fds(&media);
    let end_kinds = fd_kinds();
    let kinds: Vec<String> = end_kinds
        .iter()
        .filter(|(kind, n)| base_kinds.get(*kind) != Some(*n))
        .map(|(kind, n)| format!("{kind} {}->{n}", base_kinds.get(kind).copied().unwrap_or(0)))
        .collect();
    p.check(
        "media.close-reopen",
        released && hidden_closed && end.0 <= base.0 && end.1 <= base.1 && held == 0 && p.browser(cx).is_none(),
        format!(
            "20 closes: pages released or parked={released} (distinct pages {}) hidden when closed={hidden_closed} | webkit processes {} -> {} {:?} | scryne fds {} -> {} changed {kinds:?} | rss {} -> {} MB | media fds after={held} | {}",
            pages.len(),
            base.0,
            end.0,
            webkit_detail(),
            base.1,
            end.1,
            base.2 / 1024,
            end.2 / 1024,
            rows.join(", ")
        ),
    );

    if let Some(session) = &session {
        let id = cx.update(|_, cx| session.read(cx).id).unwrap_or(0);
        _ = cx.update(|_, cx| Sessions::close(id, cx));
    }
    println!("{} checks, {} failed", p.total, p.failed);
    FAILED.store(p.failed, std::sync::atomic::Ordering::SeqCst);
    _ = cx.update(|_, cx| cx.quit());
}

static FAILED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(project), Some(shots)) = (args.next(), args.next()) else {
        eprintln!("usage: media-probe PROJECT SHOTS");
        std::process::exit(2);
    };
    for name in ["SCRYNE_CONFIG", "SCRYNE_STATE_DIR", "SCRYNE_OPENER"] {
        if std::env::var_os(name).is_none() {
            eprintln!("media-probe: set {name} (scratch state only)");
            std::process::exit(2);
        }
    }
    if let Some(message) = scryne::platform::x11_startup_check() {
        eprintln!("{message}");
        std::process::exit(2);
    }
    let project = PathBuf::from(project).canonicalize().expect("PROJECT exists");
    let config = scryne::config::startup();
    let shots = PathBuf::from(shots);
    scryne::platform::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        cx.set_global(config);
        scryne::init(cx);
        let options = scryne::platform::window_options(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1400.), px(860.)), cx))),
            app_id: Some("scryne-media-probe".into()),
            ..gpui_kit::component::TitleBar::window_options()
        });
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title(TITLE);
            let ws = cx.new(|cx| Workspace::new(None, window, cx));
            let probe = Probe { ws: ws.downgrade(), shots, failed: 0, total: 0 };
            window.spawn(cx, async move |cx| run(probe, project, cx).await).detach();
            ws
        });
        if let Err(err) = opened {
            eprintln!("media-probe: cannot open a window: {err:#}");
            std::process::exit(2);
        }
        cx.activate(true);
    });
    let failed = FAILED.load(std::sync::atomic::Ordering::SeqCst);
    println!(
        "quit: the app returned ({})",
        if failed == usize::MAX { "before the checks ended".to_string() } else { format!("{failed} failed") }
    );
    std::process::exit(i32::from(failed != 0));
}
