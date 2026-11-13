//! Shared driving helpers for the automated trial: the check log, settle-based
//! waiting, keystrokes, pointer events, and workspace accessors.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, anyhow};
use gpui_kit::component::dock::DockPlacement;
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, PromptResponse, Render, Window, div, point, px, size,
};
use scryne::{
    headless::Headless,
    panels::{FilePanel, PanelKind, TerminalPanel},
    sessions::{ShellSpec, TerminalSession},
    workspace::{PanelEntity, PanelInfo, Workspace},
};
use serde_json::{Value, json};

pub const WINDOW: (f32, f32) = (1440., 900.);

#[derive(Clone, Debug)]
pub struct Check {
    pub id: String,
    pub area: String,
    pub description: String,
    /// `None` = blocked (could not be measured).
    pub pass: Option<bool>,
    pub evidence: Value,
    pub screenshot: Option<String>,
}

impl Check {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "id": self.id,
            "area": self.area,
            "description": self.description,
            "pass": self.pass,
            "evidence": self.evidence,
        });
        if let Some(s) = &self.screenshot {
            v["screenshot"] = json!(s);
        }
        v
    }
}

/// State carried from one section to the next (like the Electron trial's
/// shared page state).
#[derive(Default)]
pub struct Shared {
    pub agent_key: String,
    pub doc_key: String,
    pub doc_path: PathBuf,
    /// key -> (session id, pid) of the default terminals at baseline.
    pub baseline_terms: BTreeMap<String, (u64, Option<u32>)>,
    pub doc_cursor: usize,
    pub doc_text: String,
}

pub struct Trial {
    pub h: Headless,
    pub w: AnyWindowHandle,
    pub ws: Entity<Workspace>,
    pub root: PathBuf,
    pub out: PathBuf,
    pub checks: Vec<Check>,
    pub metrics: serde_json::Map<String, Value>,
    pub shared: Shared,
}

impl Trial {
    /// Open the full default workspace on `root` and time its first frame.
    pub fn start(root: PathBuf, out: PathBuf) -> anyhow::Result<(Self, Duration, Duration)> {
        let started = Instant::now();
        let mut h = Headless::new();
        let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::default();
        let handle = h.open(size(px(WINDOW.0), px(WINDOW.1)), {
            let cell = cell.clone();
            let root = root.clone();
            move |window, cx| {
                let ws = cx.new(|cx| Workspace::with_layout_path(root, None, window, cx));
                *cell.borrow_mut() = Some(ws.clone());
                ws
            }
        })?;
        let w: AnyWindowHandle = handle.into();
        h.cx.run_until_parked();
        // capture_screenshot draws a frame: this is the first rendered frame.
        let _ = h.cx.update_window(w, |_, window, _| window.refresh());
        h.cx.run_until_parked();
        let _img = h.cx.capture_screenshot(w)?;
        let first_frame = started.elapsed();
        let ws = cell.borrow().clone().context("workspace not built")?;
        let t = Self {
            h,
            w,
            ws,
            root,
            out,
            checks: Vec::new(),
            metrics: serde_json::Map::default(),
            shared: Shared::default(),
        };
        Ok((t, first_frame, started.elapsed()))
    }

    /// Lay out the panels the checks drive: [`scryne::fixture::layout`].
    pub fn fixture_layout(&mut self) -> anyhow::Result<()> {
        let (ws, root) = (self.ws.clone(), self.root.clone());
        self.h.update(self.w, |window, cx| scryne::fixture::layout(&ws, &root, window, cx))??;
        self.settle(300);
        Ok(())
    }

    // MARK: check log

    pub fn check(&mut self, id: &str, area: &str, description: &str, pass: Option<bool>, evidence: Value) {
        self.check_shot(id, area, description, pass, evidence, None);
    }

    pub fn check_shot(
        &mut self,
        id: &str,
        area: &str,
        description: &str,
        pass: Option<bool>,
        evidence: Value,
        screenshot: Option<String>,
    ) {
        let tag = match pass {
            Some(true) => "PASS   ",
            Some(false) => "FAIL   ",
            None => "BLOCKED",
        };
        println!("{tag} {id}: {description}\n        {}", short(&evidence));
        self.checks.push(Check {
            id: id.into(),
            area: area.into(),
            description: description.into(),
            pass,
            evidence,
            screenshot,
        });
    }

    /// Run one group of checks; an error or a panic is recorded as a failed
    /// `<name>.aborted` check and the trial continues.
    pub fn section(&mut self, name: &str, area: &str, f: impl FnOnce(&mut Trial) -> anyhow::Result<()>) {
        println!("== {name}");
        let started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| f(self)));
        let error = match result {
            Ok(Ok(())) => None,
            Ok(Err(err)) => Some(format!("{err:#}")),
            Err(panic) => Some(
                panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                    .map_or_else(|| "panic".into(), |s| format!("panic: {s}")),
            ),
        };
        if let Some(error) = error {
            self.check(
                &format!("{name}.aborted"),
                area,
                &format!("Section {name} ran to completion"),
                Some(false),
                json!({ "error": error }),
            );
        }
        self.metrics.insert(
            format!("section_ms.{name}"),
            json!(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)),
        );
    }

    // MARK: time

    pub fn settle(&mut self, ms: u64) {
        self.h.settle(self.w, Duration::from_millis(ms));
    }

    /// Settle in short steps until `pred` holds; returns the time it took.
    pub fn wait_until(&mut self, max: Duration, mut pred: impl FnMut(&mut Trial) -> bool) -> Option<Duration> {
        let start = Instant::now();
        loop {
            if pred(self) {
                return Some(start.elapsed());
            }
            if start.elapsed() > max {
                return None;
            }
            self.h.settle(self.w, Duration::from_millis(15));
        }
    }

    // MARK: workspace access

    pub fn read<R>(&mut self, f: impl FnOnce(&Workspace, &App) -> R) -> R {
        let ws = self.ws.clone();
        self.h.update(self.w, |_, cx| f(ws.read(cx), cx)).expect("window update")
    }

    pub fn with_ws<R>(&mut self, f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R) -> R {
        let ws = self.ws.clone();
        self.h.update(self.w, |window, cx| ws.update(cx, |ws, cx| f(ws, window, cx))).expect("window update")
    }

    pub fn app<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.h.update(self.w, f).expect("window update")
    }

    pub fn panels(&mut self) -> Vec<PanelInfo> {
        let ws = self.ws.clone();
        self.app(|_, cx| ws.read(cx).panels(cx))
    }

    pub fn panel(&mut self, key: &str) -> Option<PanelInfo> {
        self.panels().into_iter().find(|p| p.key.as_ref() == key)
    }

    pub fn panel_by_label(&mut self, label: &str) -> Option<PanelInfo> {
        self.panels().into_iter().find(|p| p.label.as_ref() == label)
    }

    pub fn focused_key(&mut self) -> Option<String> {
        let ws = self.ws.clone();
        self.app(|window, cx| ws.read(cx).focused_panel(window, cx).map(|p| p.key.to_string()))
    }

    pub fn dock_open(&mut self, placement: DockPlacement) -> bool {
        let ws = self.ws.clone();
        self.app(|_, cx| ws.read(cx).is_dock_open(placement, cx))
    }

    pub fn set_dock(&mut self, placement: DockPlacement, open: bool) {
        if self.dock_open(placement) != open {
            self.with_ws(|ws, window, cx| ws.toggle_dock(placement, window, cx));
        }
        self.settle(60);
    }

    pub fn focus_key(&mut self, key: &str) -> bool {
        let ok = self.with_ws(|ws, window, cx| ws.focus_key(key, window, cx));
        self.settle(60);
        ok
    }

    /// key -> entity id of every panel (a changed id = the panel was rebuilt).
    pub fn entity_ids(&mut self) -> BTreeMap<String, u64> {
        self.panels().into_iter().map(|p| (p.key.to_string(), eid(&p.entity))).collect()
    }

    pub fn terminal_session(&mut self, key: &str) -> anyhow::Result<Entity<TerminalSession>> {
        let info = self.panel(key).with_context(|| format!("no panel {key}"))?;
        match info.entity {
            PanelEntity::Terminal(p) => Ok(self.h.cx.read_entity(&p, |p, _| p.session().clone())),
            _ => Err(anyhow!("{key} is not a terminal")),
        }
    }

    pub fn terminal_panel(&mut self, key: &str) -> anyhow::Result<Entity<TerminalPanel>> {
        match self.panel(key).with_context(|| format!("no panel {key}"))?.entity {
            PanelEntity::Terminal(p) => Ok(p),
            _ => Err(anyhow!("{key} is not a terminal")),
        }
    }

    pub fn file_panel(&mut self, key: &str) -> anyhow::Result<Entity<FilePanel>> {
        match self.panel(key).with_context(|| format!("no panel {key}"))?.entity {
            PanelEntity::File(p) => Ok(p),
            _ => Err(anyhow!("{key} is not a file panel")),
        }
    }

    /// (session id, pid, alive) of a terminal session.
    pub fn sess_info(&mut self, s: &Entity<TerminalSession>) -> (u64, Option<u32>, bool) {
        self.h.cx.read_entity(s, |s, _| (s.id, s.pid(), s.is_alive()))
    }

    pub fn text(&mut self, s: &Entity<TerminalSession>) -> String {
        self.h.cx.read_entity(s, |s, _| s.text_snapshot())
    }

    pub fn screen(&mut self, s: &Entity<TerminalSession>) -> String {
        self.h.cx.read_entity(s, |s, _| s.screen_text())
    }

    pub fn write(&mut self, s: &Entity<TerminalSession>, text: &str) {
        self.h.cx.read_entity(s, |s, _| s.write(text.as_bytes()));
    }

    pub fn wait_text(
        &mut self,
        s: &Entity<TerminalSession>,
        max: Duration,
        pred: impl Fn(&str) -> bool,
    ) -> Option<Duration> {
        let s = s.clone();
        self.wait_until(max, move |t| pred(&t.text(&s)))
    }

    pub fn new_terminal(
        &mut self,
        spec: ShellSpec,
        placement: DockPlacement,
    ) -> anyhow::Result<(String, Entity<TerminalPanel>)> {
        let panel = self.with_ws(|ws, window, cx| ws.try_new_terminal(spec, placement, window, cx))?;
        let key = self.h.cx.read_entity(&panel, |p, cx| p.session().read(cx).key().to_string());
        Ok((key, panel))
    }

    pub fn open_file(&mut self, path: &Path) -> anyhow::Result<(String, Entity<FilePanel>)> {
        let p = path.to_path_buf();
        let panel = self
            .with_ws(|ws, window, cx| ws.open_file(&p, window, cx))
            .with_context(|| format!("open {}", path.display()))?;
        let key = format!("file:{}", self.h.cx.read_entity(&panel, |p, _| p.path().display().to_string()));
        Ok((key, panel))
    }

    pub fn file_count(&mut self) -> usize {
        self.panels().iter().filter(|p| p.kind == PanelKind::File).count()
    }

    // MARK: input

    pub fn key(&mut self, keystroke: &str) -> anyhow::Result<()> {
        let keystroke: &'static str = Box::leak(keystroke.to_string().into_boxed_str());
        let ks = Keystroke::parse(keystroke).map_err(|e| anyhow!("bad keystroke {keystroke:?}: {e:?}"))?;
        self.h.update(self.w, |window, cx| {
            window.dispatch_keystroke(ks, cx);
        })
    }

    /// Type text one keystroke per character (letters, digits, space, enter).
    pub fn type_text(&mut self, text: &str) -> anyhow::Result<()> {
        for ch in text.chars() {
            let key = match ch {
                ' ' => "space".to_string(),
                '\n' => "enter".to_string(),
                c => c.to_string(),
            };
            self.key(&key)?;
        }
        Ok(())
    }

    pub fn mouse(&mut self, event: PlatformInput) {
        self.app(|window, cx| {
            window.dispatch_event(event, cx);
        });
    }

    pub fn click(&mut self, position: Point<Pixels>) {
        self.clicks(position, 1);
    }

    /// The last click of a `count`-click (2 is a double-click).
    pub fn clicks(&mut self, position: Point<Pixels>, count: usize) {
        let m = Modifiers::default();
        self.mouse(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: m }));
        self.mouse(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: m,
            click_count: count,
            first_mouse: false,
        }));
        self.mouse(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: m,
            click_count: count,
        }));
    }

    pub fn elements(&mut self) -> Vec<ElementSnapshot> {
        self.app(|window, _| window.elements())
    }

    pub fn clipboard(&mut self, text: &str) {
        let text = text.to_string();
        self.app(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
    }

    // MARK: output

    /// Save a screenshot as `<out>/<name>.png`; returns the file name.
    pub fn shot(&mut self, name: &str) -> Option<String> {
        self.settle(30);
        let file = format!("{name}.png");
        match self.h.screenshot(self.w, self.out.join(&file)) {
            Ok(()) => Some(file),
            Err(err) => {
                eprintln!("screenshot {name} failed: {err:#}");
                None
            }
        }
    }
}

pub fn eid(e: &PanelEntity) -> u64 {
    match e {
        PanelEntity::Terminal(p) => p.entity_id().as_u64(),
        PanelEntity::File(p) => p.entity_id().as_u64(),
        PanelEntity::Image(p) => p.entity_id().as_u64(),
        PanelEntity::Asset(p) => p.entity_id().as_u64(),
        PanelEntity::Explorer(p) => p.entity_id().as_u64(),
        PanelEntity::Inbox(p) => p.entity_id().as_u64(),
        PanelEntity::Browser(p) => p.entity_id().as_u64(),
    }
}

pub fn bash_norc(title: &str, cwd: &Path, prompt: Option<&str>, watch: &[&str]) -> ShellSpec {
    let mut env = vec![("HISTFILE".to_string(), "/dev/null".to_string())];
    if let Some(p) = prompt {
        env.push(("PS1".into(), p.into()));
    }
    ShellSpec {
        title: title.to_string().into(),
        program: Some("bash".into()),
        args: vec!["--norc".into(), "--noprofile".into()],
        cwd: Some(cwd.to_path_buf()),
        env,
        watch: watch.iter().map(|s| scryne::config::WatchRule::new(*s)).collect(),
        ..Default::default()
    }
}

pub fn rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
}

pub fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10000.0).round() / 10.0
}

pub fn ms_opt(d: Option<Duration>) -> Value {
    d.map_or(Value::Null, |d| json!(ms(d)))
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 400 { format!("{}...", &s[..s.floor_char_boundary(400)]) } else { s }
}

pub fn center(b: Bounds<Pixels>) -> Point<Pixels> {
    point(b.origin.x + b.size.width / 2., b.origin.y + b.size.height / 2.)
}

pub fn contains(b: Bounds<Pixels>, p: Point<Pixels>) -> bool {
    p.x >= b.origin.x && p.y >= b.origin.y && p.x < b.origin.x + b.size.width && p.y < b.origin.y + b.size.height
}

pub fn area(b: Bounds<Pixels>) -> f32 {
    f32::from(b.size.width) * f32::from(b.size.height)
}

pub fn last_id(e: &ElementSnapshot) -> String {
    e.path().last().map(|id| format!("{id:?}")).unwrap_or_default()
}

/// A prompt the workspace raised, recorded instead of drawn.
pub struct RecordedPrompt {
    pub message: String,
    pub detail: String,
    focus: FocusHandle,
}

impl Render for RecordedPrompt {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus)
    }
}

impl EventEmitter<PromptResponse> for RecordedPrompt {}

impl Focusable for RecordedPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Record every prompt into `prompts` instead of drawing it, until
/// [`stop_prompt_recording`].
pub fn record_prompts(t: &mut Trial, prompts: Rc<RefCell<Vec<Entity<RecordedPrompt>>>>) {
    t.app(move |_, cx| {
        cx.set_prompt_builder(move |_, message, detail, _, handle, window, cx| {
            let view = cx.new(|cx| RecordedPrompt {
                message: message.to_string(),
                detail: detail.unwrap_or_default().to_string(),
                focus: cx.focus_handle(),
            });
            prompts.borrow_mut().push(view.clone());
            handle.with_view(view, window, cx)
        });
    });
}

/// Answer every recorded prompt not answered yet with answer `ix`.
pub fn answer_prompts(t: &mut Trial, prompts: &Rc<RefCell<Vec<Entity<RecordedPrompt>>>>, ix: usize) {
    let views: Vec<_> = prompts.borrow_mut().drain(..).collect();
    t.app(|_, cx| {
        for view in views {
            view.update(cx, |_, cx| cx.emit(PromptResponse(ix)));
        }
    });
}

/// Draw prompts again.
pub fn stop_prompt_recording(t: &mut Trial) {
    t.app(|_, cx| cx.reset_prompt_builder());
}
