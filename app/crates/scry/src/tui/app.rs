//! The TUI's model, update and view: workspaces, the navigator, the
//! attention panel and overlays. Keys and connection updates change it;
//! [`App::render`] draws it. Whatever needs I/O comes back as an [`Effect`]
//! for the event loop, so everything here is testable with a `TestBackend`.
//!
//! The keys are Phase 01's few, shown in the status line; the command
//! registry, palette and menus replace them in Phase 02.

use std::collections::BTreeMap;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};
use serde_json::Value;

use super::about::{self, Stats};
use super::attention::{self, Panel};
use super::glyphs::{GlyphSet, Glyphs, sample};
use super::model::{Link, Message, Workspace, field};
use super::navigator::{Key, Look, Navigator};

/// Which panel takes keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Navigator,
    Attention,
}

/// A dialog over the panels; it owns the keys while open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    About,
    /// The glyph check, `first` on first start, with the highlighted set.
    GlyphCheck {
        choice: usize,
        first: bool,
    },
}

/// What the event loop does for the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Quit,
    /// Retry one workspace now, or every one.
    Reconnect(Option<usize>),
    /// Record the chosen glyph set in the client settings.
    SaveGlyphs(GlyphSet),
}

pub struct App {
    pub workspaces: Vec<Workspace>,
    pub nav: Navigator,
    pub panel: Panel,
    pub pane: Pane,
    pub glyphs: Glyphs,
    overrides: BTreeMap<String, String>,
    pub overlay: Option<Overlay>,
    pub stats: Stats,
    pub color: bool,
    pub now: Instant,
    /// A warning for the status line, such as a settings problem.
    pub notice: Option<String>,
    /// The navigator's content width at the last draw.
    width: usize,
}

const STATUS: &str =
    "↑↓ move · →/Enter open · ← back · Tab panel · f Focus mode · r reconnect · a About · g glyphs · q quit";

impl App {
    pub fn new(
        workspaces: Vec<Workspace>,
        set: GlyphSet,
        overrides: BTreeMap<String, String>,
        glyph_check: bool,
    ) -> Self {
        let (glyphs, warnings) = Glyphs::new(set, &overrides);
        let index = GlyphSet::ALL.iter().position(|candidate| *candidate == set).unwrap_or(0);
        Self {
            workspaces,
            nav: Navigator::default(),
            panel: Panel::default(),
            pane: Pane::Navigator,
            glyphs,
            overrides,
            overlay: glyph_check.then_some(Overlay::GlyphCheck { choice: index, first: true }),
            stats: Stats::default(),
            color: std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty()),
            now: Instant::now(),
            notice: (!warnings.is_empty()).then(|| warnings.join("; ")),
            width: 40,
        }
    }

    /// Applies one connection update.
    pub fn apply(&mut self, message: Message) {
        if let Some(workspace) = self.workspaces.get_mut(message.workspace) {
            workspace.apply(message.update, self.now);
        }
    }

    pub fn set_glyphs(&mut self, set: GlyphSet) {
        let (glyphs, warnings) = Glyphs::new(set, &self.overrides);
        self.glyphs = glyphs;
        if !warnings.is_empty() {
            self.notice = Some(warnings.join("; "));
        }
    }

    fn look(&self) -> Look<'_> {
        Look { glyphs: &self.glyphs, color: self.color, now: self.now }
    }

    fn selected_workspace(&self) -> Option<usize> {
        let name = match self.pane {
            Pane::Navigator => self.nav.selected.as_ref().and_then(Key::workspace).map(str::to_string),
            Pane::Attention => {
                let items = attention::items(&self.workspaces);
                return self.panel.current(&items).map(|item| item.workspace);
            }
        }?;
        self.workspaces.iter().position(|workspace| workspace.name == name)
    }

    /// Handles a key; what needs I/O comes back as effects.
    pub fn key(&mut self, key: KeyEvent) -> Vec<Effect> {
        if key.kind == KeyEventKind::Release {
            return Vec::new();
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('q') {
            return vec![Effect::Quit];
        }
        if let Some(overlay) = self.overlay {
            return self.overlay_key(overlay, key);
        }
        match key.code {
            KeyCode::Char('q') => return vec![Effect::Quit],
            KeyCode::Tab | KeyCode::BackTab => {
                self.pane = if self.pane == Pane::Navigator { Pane::Attention } else { Pane::Navigator };
            }
            KeyCode::Char('f') => self.nav.toggle_focus_mode(),
            KeyCode::Char('r') => return vec![Effect::Reconnect(self.selected_workspace())],
            KeyCode::Char('a') => self.overlay = Some(Overlay::About),
            KeyCode::Char('g') => {
                let choice = GlyphSet::ALL.iter().position(|set| *set == self.glyphs.set()).unwrap_or(0);
                self.overlay = Some(Overlay::GlyphCheck { choice, first: false });
            }
            _ if self.pane == Pane::Navigator => self.navigator_key(key.code),
            _ => self.attention_key(key.code),
        }
        Vec::new()
    }

    fn overlay_key(&mut self, overlay: Overlay, key: KeyEvent) -> Vec<Effect> {
        match overlay {
            Overlay::About => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('a' | 'q')) {
                    self.overlay = None;
                }
                Vec::new()
            }
            Overlay::GlyphCheck { choice, first } => {
                let last = GlyphSet::ALL.len() - 1;
                let choice = match key.code {
                    KeyCode::Up | KeyCode::Char('k') => choice.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => (choice + 1).min(last),
                    KeyCode::Char(c @ '1'..='3') => usize::from(u8::try_from(c).expect("an ASCII digit") - b'1'),
                    KeyCode::Enter => {
                        let set = GlyphSet::ALL[choice];
                        self.set_glyphs(set);
                        self.overlay = None;
                        return vec![Effect::SaveGlyphs(set)];
                    }
                    KeyCode::Esc => {
                        self.overlay = None;
                        // Answering the first check, even by keeping the default, records it.
                        return if first { vec![Effect::SaveGlyphs(self.glyphs.set())] } else { Vec::new() };
                    }
                    _ => choice,
                };
                self.overlay = Some(Overlay::GlyphCheck { choice, first });
                Vec::new()
            }
        }
    }

    fn navigator_key(&mut self, code: KeyCode) {
        let entries = self.nav.entries(&self.workspaces, self.look(), self.width);
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.nav.step(&entries, -1),
            KeyCode::Down | KeyCode::Char('j') => self.nav.step(&entries, 1),
            KeyCode::PageUp => self.nav.step(&entries, -10),
            KeyCode::PageDown => self.nav.step(&entries, 10),
            KeyCode::Home => self.nav.step(&entries, isize::MIN),
            KeyCode::End => self.nav.step(&entries, isize::MAX),
            KeyCode::Right | KeyCode::Char('l') => self.nav.expand(),
            KeyCode::Left | KeyCode::Char('h') => self.nav.collapse(),
            KeyCode::Enter => self.nav.enter(),
            _ => {}
        }
    }

    fn attention_key(&mut self, code: KeyCode) {
        let items = attention::items(&self.workspaces);
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.panel.step(&items, -1),
            KeyCode::Down | KeyCode::Char('j') => self.panel.step(&items, 1),
            KeyCode::Enter => {
                if let Some(item) = self.panel.current(&items) {
                    self.nav.reveal(&self.workspaces[item.workspace], &item.session);
                    self.pane = Pane::Navigator;
                }
            }
            _ => {}
        }
    }

    /// Draws everything into the frame.
    pub fn render(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let buf = frame.buffer_mut();
        self.draw(area, buf);
    }

    /// Draws into a buffer: the panels, the status line and any overlay.
    pub fn draw(&mut self, area: Rect, buf: &mut Buffer) {
        if area.width < 20 || area.height < 6 {
            Paragraph::new("Terminal too small").render_into(area, buf);
            return;
        }
        let [main, status] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
        let items = attention::items(&self.workspaces);
        let lines: Vec<Line<'static>> =
            items.iter().map(|item| attention::line(&self.workspaces, item, &self.glyphs, self.color)).collect();
        let attention_height = u16::try_from(lines.len().clamp(1, 8)).unwrap_or(8) + 2;
        let (navigator, attention, details) = if area.width < 70 {
            let [navigator, attention] =
                Layout::vertical([Constraint::Min(3), Constraint::Length(attention_height)]).areas(main);
            (navigator, attention, None)
        } else {
            let left = (area.width * 2 / 5).max(34);
            let [navigator, right] = Layout::horizontal([Constraint::Length(left), Constraint::Min(1)]).areas(main);
            let [attention, details] =
                Layout::vertical([Constraint::Length(attention_height), Constraint::Min(1)]).areas(right);
            (navigator, attention, Some(details))
        };
        let focused =
            |pane: Pane| if self.pane == pane { Style::new().bold() } else { Style::new().add_modifier(Modifier::DIM) };
        let title = |name: &str, pane: Pane| if self.pane == pane { format!("▶ {name}") } else { name.to_string() };

        let mode = if self.nav.focus_mode { "Focus mode" } else { "Focus mode off" };
        let block = Block::bordered()
            .title(title("Projects", Pane::Navigator))
            .title(Line::from(mode).right_aligned())
            .border_style(focused(Pane::Navigator));
        let inner = block.inner(navigator);
        block.render_into(navigator, buf);
        self.width = usize::from(inner.width.saturating_sub(1));
        let entries = self.nav.entries(&self.workspaces, self.look(), self.width);
        self.nav.render(&entries, inner, buf, self.pane == Pane::Navigator);

        let block = Block::bordered()
            .title(title("Attention", Pane::Attention))
            .title(Line::from(format!("{}", items.len())).right_aligned())
            .border_style(focused(Pane::Attention));
        let inner = block.inner(attention);
        block.render_into(attention, buf);
        self.panel.render(&lines, &items, inner, buf, self.pane == Pane::Attention);

        if let Some(details) = details {
            let block = Block::bordered().title("Details").border_style(Style::new().add_modifier(Modifier::DIM));
            let inner = block.inner(details);
            block.render_into(details, buf);
            Paragraph::new(self.details()).wrap(Wrap { trim: false }).render_into(inner, buf);
        }

        let destination = match self.overlay {
            Some(Overlay::About) => "About",
            Some(Overlay::GlyphCheck { .. }) => "Glyph check",
            None if self.pane == Pane::Navigator => "Projects navigator",
            None => "Attention",
        };
        let mut text = format!("Input → {destination} · {STATUS}");
        if let Some(notice) = &self.notice {
            text = format!("{notice} · {text}");
        }
        buf.set_stringn(
            status.x,
            status.y,
            text,
            usize::from(status.width),
            Style::new().add_modifier(Modifier::REVERSED),
        );

        match self.overlay {
            Some(Overlay::About) => {
                let lines = about::lines(&self.workspaces, &self.glyphs, &self.stats);
                overlay(area, buf, "About", lines);
            }
            Some(Overlay::GlyphCheck { choice, first }) => {
                overlay(area, buf, "Glyph check", glyph_check(choice, first));
            }
            None => {}
        }
    }

    /// What the details panel says about the selected row.
    fn details(&self) -> Vec<Line<'static>> {
        let dim = Style::new().add_modifier(Modifier::DIM);
        let mut lines = Vec::new();
        let selected = self.nav.selected.clone();
        let workspace =
            selected.as_ref().and_then(Key::workspace).and_then(|name| self.workspaces.iter().find(|w| w.name == name));
        match (&selected, workspace) {
            (Some(Key::Workspace(_)), Some(workspace)) => {
                lines.push(Line::from(format!("Workspace {}", workspace.name)).style(Style::new().bold()));
                lines.push(Line::from(format!("ID {}", workspace.workspace_id.as_str())));
                lines.push(Line::from(if workspace.local { "Local route" } else { "Remote route" }));
                let state = match &workspace.link {
                    Link::Connected => "Connected".to_string(),
                    Link::Connecting => "Connecting".to_string(),
                    Link::Refused(reason) => format!("Refused: {reason}"),
                    Link::Disconnected { reason, .. } => format!("Disconnected: {reason}"),
                };
                lines.push(Line::from(state));
                if let Some(daemon) = &workspace.daemon {
                    lines.push(Line::from(format!("scryned {}", daemon.version)));
                }
            }
            (Some(Key::Project(_, project)), Some(workspace)) => {
                lines.push(
                    Line::from(format!("Project {}", workspace.project_name(project))).style(Style::new().bold()),
                );
                let active = self.nav.is_active(&workspace.name, project);
                lines.push(Line::from(if active { "Active project" } else { "Enter activates this project" }));
                for root in workspace.roots_of(project) {
                    lines.push(Line::from(field(root, "displayPath").unwrap_or_default().to_string()));
                }
            }
            (Some(Key::Session(_, _, session)), Some(workspace)) => {
                if let Some(row) = workspace.row("session", session) {
                    lines.push(Line::from(workspace.session_label(row)).style(Style::new().bold()));
                    lines.push(Line::from(format!(
                        "{} · {}",
                        session.as_str(),
                        field(row, "state").unwrap_or_default()
                    )));
                    let argv = row.value.get("argv").and_then(Value::as_array).cloned().unwrap_or_default();
                    let argv: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
                    lines.push(Line::styled(argv.join(" "), dim));
                }
                if let Some(attention) = workspace.attention(session) {
                    let status = field(attention, "status").unwrap_or_default();
                    let message = field(attention, "message").unwrap_or_default();
                    lines.push(Line::from(format!("{status}: {message}")));
                }
                lines.push(Line::styled("Terminal panels arrive in Phase 03.", dim));
            }
            _ => {}
        }
        if lines.is_empty() {
            lines.push(Line::styled("Documents and terminals open here in later prototype phases.", dim));
        }
        lines
    }
}

/// The glyph check: a sample row in each set, the highlighted one marked.
fn glyph_check(choice: usize, first: bool) -> Vec<Line<'static>> {
    let mut lines =
        vec![Line::from("Pick the row whose marks each fill one cell, with the bars in line."), Line::from("")];
    for (index, set) in GlyphSet::ALL.iter().enumerate() {
        let caret = if index == choice { "›" } else { " " };
        let text = format!("{caret} {} {:<8} {}", index + 1, set.name(), sample(*set));
        let style = if index == choice { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new() };
        lines.push(Line::styled(text, style));
    }
    lines.push(Line::from(""));
    lines.push(Line::styled(
        "nerd needs a Nerd Font Mono font. Use ascii if your terminal draws ambiguous-width characters double-wide.",
        Style::new().add_modifier(Modifier::DIM),
    ));
    let escape = if first { "Esc keeps nerd" } else { "Esc cancels" };
    lines.push(Line::from(format!("↑↓ or 1–3 choose · Enter use · {escape} · g reopens this")));
    lines
}

/// A centred dialog with `lines`, clearing what is under it.
fn overlay(area: Rect, buf: &mut Buffer, title: &str, lines: Vec<Line<'static>>) {
    let width = area.width.saturating_sub(4).min(100);
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX).saturating_add(2).min(area.height.saturating_sub(2));
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    Clear.render_into(rect, buf);
    let block = Block::bordered().title(title.to_string());
    let inner = block.inner(rect);
    block.render_into(rect, buf);
    Paragraph::new(lines).wrap(Wrap { trim: false }).render_into(inner, buf);
}

/// Renders widgets into a buffer area.
trait RenderInto {
    fn render_into(self, area: Rect, buf: &mut Buffer);
}

impl<W: ratatui::widgets::Widget> RenderInto for W {
    fn render_into(self, area: Rect, buf: &mut Buffer) {
        self.render(area, buf);
    }
}

/// A buffer's text, row by row, wide characters counted once.
pub fn text(buf: &Buffer) -> Vec<String> {
    let area = buf.area;
    (area.top()..area.bottom())
        .map(|y| {
            let mut row = String::new();
            let mut skip = 0;
            for x in area.left()..area.right() {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let symbol = buf[(x, y)].symbol();
                skip = super::glyphs::width(symbol).saturating_sub(1);
                row.push_str(symbol);
            }
            row.trim_end().to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crossterm::event::KeyEvent;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::super::model::Update;
    use super::super::model::fixtures::*;
    use super::*;

    fn app() -> App {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                session("s1", Some("p1"), "running", "fixture agent"),
                attention("s1", "needsInput", true, true),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let beta = Workspace::new("beta", id("w2"), false);
        let mut app = App::new(vec![alpha, beta], GlyphSet::Unicode, BTreeMap::new(), false);
        app.color = false;
        app
    }

    fn press(app: &mut App, code: KeyCode) -> Vec<Effect> {
        app.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn screen(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        text(terminal.backend().buffer())
    }

    #[test]
    fn the_screen_shows_both_workspaces_attention_and_the_input_destination() {
        let mut app = app();
        let screen = screen(&mut app, 100, 12);
        let all = screen.join("\n");
        assert!(screen[0].starts_with("┌▶ Projects") && screen[0].contains("Focus mode"), "{all}");
        assert!(all.contains("│›▾ alpha"), "{all}");
        assert!(all.contains("▸ atlas   1 needs input"), "{all}");
        assert!(all.contains("▾ beta  Connecting…"), "{all}");
        assert!(all.contains("? alpha · atlas · fixture agent  needsInput message"), "{all}");
        assert!(screen[11].starts_with("Input → Projects navigator"), "{all}");
    }

    #[test]
    fn opening_an_attention_item_activates_its_project_and_reveals_it() {
        let mut app = app();
        assert_eq!(press(&mut app, KeyCode::Tab), Vec::new());
        assert_eq!(app.pane, Pane::Attention);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.nav.active, None, "highlighting activates nothing");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.nav.active, Some(("alpha".into(), id("p1"))));
        assert_eq!(app.nav.selected, Some(Key::Session("alpha".into(), id("p1"), id("s1"))));
        assert_eq!(app.pane, Pane::Navigator);
        let all = screen(&mut app, 100, 14).join("\n");
        assert!(all.contains("│›      ◆ fixture agent   needs input"), "{all}");
    }

    #[test]
    fn keys_ask_for_reconnects_quit_and_the_glyph_check() {
        let mut app = app();
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        assert_eq!(press(&mut app, KeyCode::Char('r')), [Effect::Reconnect(Some(1))]);
        press(&mut app, KeyCode::Char('g'));
        assert_eq!(app.overlay, Some(Overlay::GlyphCheck { choice: 1, first: false }));
        assert_eq!(press(&mut app, KeyCode::Char('3')), Vec::new());
        assert_eq!(press(&mut app, KeyCode::Enter), [Effect::SaveGlyphs(GlyphSet::Ascii)]);
        assert_eq!(app.glyphs.set(), GlyphSet::Ascii);
        assert_eq!(press(&mut app, KeyCode::Char('q')), [Effect::Quit]);
    }

    #[test]
    fn the_first_start_glyph_check_is_recorded_even_when_kept() {
        let mut app = App::new(Vec::new(), GlyphSet::Nerd, BTreeMap::new(), true);
        let shown = screen(&mut app, 120, 16).join("\n");
        assert!(shown.contains("Glyph check") && shown.contains("2 unicode  |±|?|✗|●|◇|↻|◌|⊘|◆|❯|▸|·|"), "{shown}");
        assert_eq!(press(&mut app, KeyCode::Esc), [Effect::SaveGlyphs(GlyphSet::Nerd)]);
        assert!(screen(&mut app, 120, 16).join("\n").contains("No workspaces."));
    }

    #[test]
    fn a_narrow_terminal_stacks_the_panels() {
        let mut app = app();
        let shown = screen(&mut app, 40, 16);
        assert!(shown.iter().any(|row| row.starts_with("┌Attention")), "{shown:?}");
        assert_eq!(screen(&mut app, 10, 3)[0], "Terminal t");
    }
}
