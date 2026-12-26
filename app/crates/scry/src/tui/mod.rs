//! `scry tui`: the Ratatui terminal UI of the [TUI design](../../../../docs/tui-design.md)
//! on live workspaces, first built in spec 014.
//!
//! Module map. Each phase of plan 014 adds modules beside these; none of
//! them does I/O except `link` and this one, the connection worker's
//! `attachments`, `fetch` (reads, watches, diffs, listings, name searches)
//! and `save`, `host`, `render`'s job runner, `recovery`'s store of
//! drafts in the client state directory, `workspaces`' login job, and
//! `projects`' and `sessions`' calls, which the worker makes.
//!
//! | Module | Holds | Phase |
//! | --- | --- | --- |
//! | `mod` (here) | Settings, profiles and dialers; the terminal; the event loop; `--snapshot`; handing the terminal to `ssh` for Reconnect; whether this machine can serve a workspace; the keyboard flags pushed after the startup query; saving the image check's answer | 01, 021/11, 022/02, 022/04, 022/08 |
//! | [`link`] | One connection worker per profile: connect, sync, follow, reconnect; `daemon.settings` and the settings file; `ssh` in `BatchMode` and a worker's generation; starting the local daemon at the first attempt and Reconnect; `profile.detect` and what appeared and went | 01, 021/01, 021/05, 021/10, 021/11, 022/08, 022/09 |
//! | [`model`] | Per-workspace state: link, daemon, last rows, changed files, projects' folders and sessions; another protocol version, daemon settings, no desktop, listed folders, a session's started name, a worker's generation, folders to list again; the local daemon started, profiles detected | 01, 018/01, 018/05, 018/07, 021/01, 021/06, 021/08–12, 022/08, 022/09 |
//! | [`summary`] | Counts and adaptive summary layout; a session's need glyph and word, shared with Attention | 01, 021/12 |
//! | [`glyphs`] | The glyph table (status marks and chrome icons, the Layout button's and restore marks), sets, overrides, widths | 01, 017/06, 019/02 |
//! | [`config`] | `tui.toml`: the glyph set and overrides, the theme and role overrides, documents and their line numbers, the keyboard's two flags; saves change only their own key, `inline-graphics` too | 01, 017/05, 017/16, 020/06, 022/02, 022/04 |
//! | [`navigator`] | The Projects navigator: bands, project rows, the Agents and Shells groups, Files with its filter bar, empty states; disclosure, Focus mode, selection, Reveal in Files, the Scratch group, drawing; a band's version, settings and `ssh` notes; a badge per need; unwatched folders; Connect to this machine when `scryned` is installed | 01, 018/01, 018/05, 018/06, 018/09, 019/03, 020/05, 020/08, 021/01, 021/10–12, 022/08 |
//! | [`attention`] | The global attention panel; Go to attention's first item needing input | 01, 019/03, 021/12 |
//! | [`about`] | About and the event loop's measurements; each daemon's protocol state and Git; the keyboard and the startup notices | 01, 021/01, 021/05, 022/03 |
//! | [`app`] | The model: focus, keys, mouse, opening, moving and splitting panels; Join, Maximize, closed areas, Close others, middle-click close, right-click focusing first, clicks and the wheel in lists; a list's own notice, cleared as it closes; selecting by drag, double and triple click and Shift+click in documents and terminal views; the copy route's outcome; a refused resize's note; asking before opening a program; Reconnect asking `ssh`; the startup query's keyboard answer; startup notices one after another; the image check's question and About's Turn on images; the local daemon started, said after the first Glyph check, a lost tab's failure after it | 01, 02, 019/01, 019/03, 019/05, 019/06, 019/10, 020/01–09, 021/06, 021/07, 021/11, 022/02, 022/03, 022/04, 022/08, 022/13 |
//! | [`screen`] | Drawing groups, tabs, views, the status line with the Layout button and a list's row text and hints, the restore mark, overlays; mouse hits; notices giving way to a list's row; the find bar's place, Find in files' results, scratch tabs, the terminal selection and history cursor; Keyboard shortcuts' part on the keyboard protocol; the Glyph check's picture and About's Images line | 02, 019/02, 019/04, 019/10, 020/04, 020/07–10, 022/03, 022/04 |
//! | [`layout`] | Named TOML layouts: validation, geometry, compact collapse, resizing, routing; Join, Maximize, closed areas per project | 02, 019/01 |
//! | [`panels`] | Tabs of one view each, remembered placement, Focus-mode visibility | 02, 020/07 |
//! | [`commands`] | The command registry: IDs, labels, keys, bindings, targets; the Layout menu; context menus by target kind and their More…; Edit's clipboard commands, Search, Save as… and Discard scratch…; Copy settings entry, Edit workspace settings…, Detect profiles | 02, 019/02, 019/03, 019/06, 020/02–09, 021/09, 021/10, 022/09 |
//! | [`actions`] | Target capture and revalidation, breadcrumbs (an open file under its project), command handlers, pickers; context kinds, the Layout menu, More…, Go to tab; Find file's recent files first; profile pickers and Open and Show on every workspace; Glyph check asking both questions again; Detect profiles | 02, 019/02, 019/03, 019/06, 019/07, 019/10, 020/02–09, 021/06, 021/09, 021/10, 022/04, 022/09 |
//! | [`palette`], [`menus`] | Fuzzy pickers; the Ctrl+K menu and context menus: label-and-key rows, separators, More… | 02, 019/04, 019/06, 021/09 |
//! | [`persist`] | Client state in `tui-state.toml`, with removed workspaces, expansion, filters, Show hidden files and closed areas per project; files' languages and each project's recent files; the terminal programs told about the keyboard | 02, 018/04, 018/05, 018/06, 019/01, 020/06, 022/03 |
//! | [`terminal`], [`attachments`] | Terminal panels from screen rows, their selection and the history view's cursor; a worker's attachments, input and control; resize admission; `host.open`, settings reads and saves; Detect profiles | 03, 020/04, 021/06, 021/07, 021/10, 021/11, 022/09 |
//! | [`host`], [`places`] | The clipboard boundary, the copy route by where `scry tui` runs, Paste, and `host.open` asked of a workspace's daemon; files and folders, relative paths, profiles, where an agent or shell runs | 03, 019/07, 020/02, 021/06, 021/09 |
//! | [`document`], [`docview`] | Documents: identity, refresh timing, source mapping; opening, Temporary tabs, views; Preview's and Diff's cursor and selection through the text shown, the gutter; a workspace's daemon settings as a document; whether pictures are drawn; formats, binary files with no Source, folds, the daemon's archive listings and previews asked for and drawn | 04, 020/01, 020/03, 020/05–09, 021/10, 022/04, 023/03–06 |
//! | [`markdown`], [`highlight`], [`render`], [`pixels`] | Markdown with source ranges; highlighting; bounded render jobs, data files, tables and archive trees among them; pixel sizes; the image check's picture | 04, 020/06, 022/04, 023/04–06 |
//! | [`fallback`] | The one-line fallback: its reasons, cut to fit, its buttons | 023/03 |
//! | [`data`], [`table`] | JSON, YAML and TOML formatted with fold markers, and parse errors placed; CSV and TSV as a table of the first 1000 rows and the notice past them | 023/04, 023/05 |
//! | [`archive`], [`media`] | An archive's entries as a tree with size and date columns; a PDF's, video's or audio file's picture rows, pixel size and details | 023/06 |
//! | [`fetch`] | A worker's file reads, watches and Git diffs; a folder's subfolders on the host; the Files tree's folder watches; archive listings and previews from the daemon | 04, 020/09, 021/08, 021/12, 023/06 |
//! | [`change`] | What changed between two versions of a text, and where a place in it is now | 024/04 |
//! | [`buffer`], [`editing`] | The shared edit buffer and undo, selections and word motion; Source and Preview edits, Cut, Copy and Paste, comments, Review, close guards, closing several tabs; indentation; saving daemon settings; the no-profile dialog's Detect profiles | 05, 019/03, 020/01–03, 020/05, 020/06, 021/10, 022/09 |
//! | [`find`] | A document view's find bar: the query, case and regular expressions, matches in the text shown, Replace and Replace all | 020/05 |
//! | [`goto`] | Go to line, the palette's `:` mode, and Set language, kept per file; the presentation row's position and language chip | 020/06 |
//! | [`infiles`] | Find in files: the dialog, the search job's hits in a project's results tab, opening a hit at its line and column | 020/07 |
//! | [`save`] | A worker's light saves and daemon settings saves, the pending-operation store, lookups after reconnecting | 05, 021/10 |
//! | [`scripted`] | Labeled scripted dialogs for what Scry does not do yet; never any effect | 05, 020/09 |
//! | [`browse`] | Folder listings for the navigator's Files, Git status and the more-entries row; the Changed and name filters; Find file's name matches; watching expanded folders | 07, 018/05, 018/06, 020/09, 021/08, 021/12 |
//! | [`newfile`] | New file here: the name prompt, the folder check, the new file's draft | 07, 020/09 |
//! | [`jobs`], [`location`], [`entries`] | File operations and Find in files' search off the connection workers; the location browser and its name step; the file commands' dialogs and news, a moved document taking its new project | 016/04, 019/01, 020/07, 020/09, 021/01, 021/11 |
//! | [`saveas`] | Save as…: the location browser to a name, the save, the document becoming the new file; a name in use, for New file too, offering Replace or another name | 020/09 |
//! | [`recovery`] | The recovery store of drafts: records, checkpoints, restore, the lock; a closed scratch's record kept hidden; a settings draft | 016/05, 020/02, 020/08, 020/09, 021/10 |
//! | [`scratch`] | Scratches: New scratch, hidden when closed, the navigator's Scratch groups, Discard scratch… | 020/08 |
//! | [`style`] | Style roles; built-in and user themes, role overrides, session colours; `NO_COLOR`; the image check's picture colours; the only module that names a colour | 017/02, 017/04, 017/05, 022/04 |
//! | [`theming`] | Theme…: previewing, restoring and keeping a theme | 017/05 |
//! | [`icons`] | File-type icons by name and extension, adapted from Fresh | 017/06 |
//! | [`chrome`] | Title rows, dividers with the focused group's heavy edges, keycaps, session footers, drop zones and insert marks; fitting text, `...` and `>` in `ascii` | 017/07, 019/04, 019/10 |
//! | [`tabstrip`] | Which tabs fit a strip, its scrolling and `‹` `›` caps, revealing a chosen tab | 017/09, 019/03 |
//! | [`scrollbar`] | Scrollbars: thumb size and place, track paging, thumb dragging, drawing | 017/11, 017/12 |
//! | [`workspaces`] | Add workspace… and Connect to this machine: the dialog, the login job and its news; Rename, Remove, Forget and revoke…, Edit workspace settings…; Show again's next generation, Reconnect asking; a workspace command refused while not connected | 018/02, 018/03, 018/04, 021/10, 021/11, 022/09 |
//! | [`probe`] | The startup query: graphics, then the kitty keyboard protocol, within one deadline | 022/02 |
//! | [`keyboard`] | The keyboard notice once per terminal program, short enough for the status line; About's Keyboard line and Keyboard shortcuts' part on the protocol, with alternatives from the bindings | 022/03, 022/13 |
//! | [`suspend`] | Handing the terminal to `ssh`: the input thread's gate, leaving and taking back the terminal's modes; an upper-case letter's Shift restored under `REPORT_ALTERNATE_KEYS` | 018/03, 022/02 |
//! | [`projects`] | New project…, Add folder…, Rename, Remove and Remove from project: the dialog, its path field's completion, the question; the worker's calls; completing a path anywhere on the host | 018/07, 021/08 |
//! | [`sessions`] | An agent's or shell's Rename, Move to project…, End, Resume and Remove: what each state offers, the prompt, the question; the worker's calls; how to add a missing launch profile; settings then detected profiles, Copy settings entry, the no-profile dialog's Edit workspace settings… and Detect profiles; Detect profiles' status line | 018/08, 019/07, 020/02, 021/09, 021/10, 022/09 |
//!
//! Connection workers run as tasks and send [`model::Update`]s over a
//! channel; key input arrives from its own thread. The loop applies what
//! arrived, then draws, so drawing never waits on a daemon. After each draw
//! [`app::App::reconcile`] brings terminal attachments in line with the
//! views and documents with their files; workers carry terminal and file
//! I/O, [`render::Runner`] renders off the input path, and [`host::Host`]
//! alone touches the clipboard; opening and showing files is asked of the
//! workspace's daemon (`host.open`), this machine's too. Terminal graphics and
//! the keyboard protocol are asked about once ([`probe`]), before the event
//! loop reads any input.

pub mod about;
pub mod actions;
pub mod app;
pub mod archive;
pub mod attachments;
pub mod attention;
pub mod browse;
pub mod buffer;
pub mod change;
pub mod chrome;
pub mod commands;
pub mod config;
pub mod data;
pub mod document;
pub mod docview;
pub mod editing;
pub mod entries;
pub mod fallback;
pub mod fetch;
pub mod find;
pub mod glyphs;
pub mod goto;
pub mod highlight;
pub mod host;
pub mod icons;
pub mod infiles;
pub mod jobs;
pub mod keyboard;
pub mod layout;
pub mod link;
pub mod location;
pub mod markdown;
pub mod media;
pub mod menus;
pub mod model;
pub mod navigator;
pub mod newfile;
pub mod palette;
pub mod panels;
pub mod persist;
pub mod pixels;
pub mod places;
pub mod probe;
pub mod projects;
pub mod recovery;
pub mod render;
pub mod save;
pub mod saveas;
pub mod scratch;
pub mod screen;
pub mod scripted;
pub mod scrollbar;
pub mod sessions;
pub mod style;
pub mod summary;
pub mod suspend;
pub mod table;
pub mod tabstrip;
pub mod terminal;
pub mod theming;
pub mod workspaces;
pub mod wrap;

use std::io::{Write, stdout};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyCode, KeyEvent,
    KeyModifiers, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_client::connection::Config;
use scryne_protocol::methods::ClientKind;
use scryne_protocol::types::Id;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use self::app::{App, Effect};
use self::config::Settings;
use self::docview::DocSettings;
use self::glyphs::GlyphSet;
use self::host::Host;
use self::layout::Layouts;
use self::link::{Command, Dialer};
use self::model::{Link, Message, Update, Workspace};
use self::probe::Keyboard;
use self::render::{Done, Runner};
use crate::profiles::{Profile, Profiles, Route};
use crate::run::{self, Context, failed};
use crate::secrets;

/// How `scry tui` runs.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Print one screen of this size as text and exit, instead of running.
    pub snapshot: Option<(u16, u16)>,
    /// Keys pressed before the snapshot is taken.
    pub keys: Vec<KeyEvent>,
    /// The longest a snapshot waits for the workspaces to settle.
    pub wait: Duration,
    /// A glyph set for this run only.
    pub glyphs: Option<GlyphSet>,
}

/// `WIDTHxHEIGHT`, as `--snapshot` takes it.
pub fn parse_size(text: &str) -> Result<(u16, u16), String> {
    let invalid = || format!("{text} is not WIDTHxHEIGHT, such as 100x30");
    let (width, height) = text.split_once('x').ok_or_else(invalid)?;
    let width: u16 = width.parse().map_err(|_| invalid())?;
    let height: u16 = height.parse().map_err(|_| invalid())?;
    if width == 0 || height == 0 {
        return Err(invalid());
    }
    Ok((width, height))
}

/// Comma-separated key names, as `--keys` takes them: `up`, `down`, `left`,
/// `right`, `enter`, `tab`, `backtab`, `esc`, `backspace`, `space`,
/// `comma`, `pageup`, `pagedown`, `home`, `end`, `f1` to `f12`, or one
/// character, each after any of `ctrl+`, `shift+` and `alt+`, such as
/// `ctrl+k,w,r`.
pub fn parse_keys(text: &str) -> Result<Vec<KeyEvent>, String> {
    text.split(',')
        .filter(|name| !name.is_empty())
        .map(|whole| {
            let mut modifiers = KeyModifiers::NONE;
            let mut name = whole;
            loop {
                if let Some(rest) = name.strip_prefix("ctrl+") {
                    modifiers |= KeyModifiers::CONTROL;
                    name = rest;
                } else if let Some(rest) = name.strip_prefix("shift+") {
                    modifiers |= KeyModifiers::SHIFT;
                    name = rest;
                } else if let Some(rest) = name.strip_prefix("alt+") {
                    modifiers |= KeyModifiers::ALT;
                    name = rest;
                } else {
                    break;
                }
            }
            let code = match name {
                "up" => KeyCode::Up,
                "down" => KeyCode::Down,
                "left" => KeyCode::Left,
                "right" => KeyCode::Right,
                "enter" => KeyCode::Enter,
                "tab" if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
                "tab" => KeyCode::Tab,
                "backtab" => KeyCode::BackTab,
                "esc" => KeyCode::Esc,
                "backspace" => KeyCode::Backspace,
                "space" => KeyCode::Char(' '),
                "comma" => KeyCode::Char(','),
                "pageup" => KeyCode::PageUp,
                "pagedown" => KeyCode::PageDown,
                "home" => KeyCode::Home,
                "end" => KeyCode::End,
                _ => {
                    let function =
                        name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n));
                    let mut chars = name.chars();
                    match (function, chars.next(), chars.next()) {
                        (Some(n), ..) => KeyCode::F(n),
                        (None, Some(c), None) => KeyCode::Char(c),
                        _ => return Err(format!("{whole} is not a key name")),
                    }
                }
            };
            Ok(KeyEvent::new(code, modifiers))
        })
        .collect()
}

/// The session configuration the TUI connects with: the profile's token,
/// this installation, and a native client.
fn session_config(profiles: &mut Profiles, workspace_id: Id, secret: String) -> Config {
    let mut config = run::config(profiles, workspace_id, secret);
    config.client.kind = ClientKind::Native;
    config.client.name = "scry tui".into();
    config
}

/// A workspace and a dialer for every connection profile, by name.
pub fn dialers(context: &Context, profiles: &mut Profiles) -> run::Result<(Vec<Workspace>, Vec<Dialer>)> {
    let installation = profiles.installation_id.is_none();
    let store = secrets::open(&context.client.state);
    let mut workspaces = Vec::new();
    let mut dialers = Vec::new();
    let all: Vec<_> = profiles.profiles.iter().map(|(name, profile)| (name.clone(), profile.clone())).collect();
    for (name, profile) in all {
        let secret = match store.get(&name) {
            Ok(Some(secret)) => Ok(secret),
            Ok(None) => Err(format!("no token stored for {name}; run `scry login {name}`")),
            Err(error) => Err(format!("the credential store: {error}")),
        };
        let (workspace, dialer) = dial(context, profiles, name, profile, secret);
        workspaces.push(workspace);
        dialers.push(dialer);
    }
    if installation && let Some(id) = profiles.installation_id.clone() {
        Profiles::update(&context.client.config, |stored| {
            stored.installation_id.get_or_insert(id);
        })
        .map_err(failed)?;
    }
    Ok((workspaces, dialers))
}

/// The workspace and dialer of one connection profile, with its secret
/// or why there is none.
fn dial(
    context: &Context,
    profiles: &mut Profiles,
    name: String,
    profile: Profile,
    secret: Result<String, String>,
) -> (Workspace, Dialer) {
    let config = secret.map(|secret| session_config(profiles, profile.workspace_id.clone(), secret));
    let workspace = Workspace::new(&name, profile.workspace_id.clone(), profile.route == Route::Local)
        .with_address(profile.route.clone());
    let pending = Some(context.client.state.clone());
    (workspace, Dialer { name, profile, config, daemon: context.daemon.clone(), pending, starts: true })
}

/// Starts a worker per dialer; returns their command senders and the
/// channel their updates arrive on.
pub fn connect(dialers: Vec<Dialer>) -> (Vec<UnboundedSender<Command>>, UnboundedReceiver<Message>) {
    let (commands, _, received) = start(dialers);
    (commands, received)
}

/// Starts a connection worker for each workspace, and the file operations'
/// starter, whose news arrives with the workers' updates.
pub fn start(dialers: Vec<Dialer>) -> (Vec<UnboundedSender<Command>>, jobs::Jobs, UnboundedReceiver<Message>) {
    let (commands, jobs, _, received) = launch(dialers, &[]);
    (commands, jobs, received)
}

/// [`start`], with the sender a worker added later reports on. A workspace
/// at an index `hidden` marks, removed from the navigator, gets no worker:
/// its sender is closed.
fn launch(
    dialers: Vec<Dialer>,
    hidden: &[bool],
) -> (Vec<UnboundedSender<Command>>, jobs::Jobs, UnboundedSender<Message>, UnboundedReceiver<Message>) {
    let (updates, received) = unbounded_channel();
    let jobs = jobs::Jobs::new(&dialers, updates.clone());
    let commands = dialers
        .into_iter()
        .enumerate()
        .map(|(index, dialer)| {
            if hidden.get(index).copied().unwrap_or(false) {
                closed()
            } else {
                link::spawn(index, 0, dialer, updates.clone())
            }
        })
        .collect();
    (commands, jobs, updates, received)
}

/// A sender no worker reads: what a stopped workspace's commands go to.
fn closed() -> UnboundedSender<Command> {
    unbounded_channel().0
}

/// `scry tui`.
pub async fn run(context: &Context, options: Options) -> run::Result<()> {
    let path = Settings::path(&context.client.config);
    let (settings, mut notices) = match Settings::load(&path) {
        Ok(settings) => (settings, Vec::new()),
        Err(error) => (Settings::default(), vec![format!("settings ignored: {error}")]),
    };
    let (layouts, notice) = Layouts::load(&context.client.config);
    notices.extend(notice);
    let state_path = persist::path(&context.client.state);
    let state = match persist::load(&state_path) {
        Ok(state) => state,
        Err(error) => {
            notices.push(format!("client state ignored: {error}"));
            None
        }
    };
    let mut profiles = Profiles::load(&context.client.config).map_err(|error| failed(format!("profiles: {error}")))?;
    let (workspaces, dialers) = dialers(context, &mut profiles)?;
    let set = options.glyphs.unwrap_or_else(|| settings.glyph_set());
    let check = settings.glyph_check_due() && options.glyphs.is_none() && options.snapshot.is_none();
    let mut app = App::new(workspaces, set, settings.glyph_overrides.clone(), check, style::color_from_env());
    app.configure(layouts, state);
    let truecolor = style::truecolor_from_env();
    let themes = style::Catalogue::load(&context.client.config.join("themes"), settings.theme_roles.clone());
    let (theme, notice) = themes.pick(settings.theme.as_deref(), truecolor);
    notices.extend(notice);
    app.set_theme(theme);
    app.set_themes(themes);
    let documents = &settings.documents;
    app.set_documents(DocSettings {
        temporary_tabs: documents.temporary_tabs,
        graphics: documents.inline_graphics,
        truecolor,
        timings: documents.timings(),
        line_numbers: documents.line_numbers,
        word_wrap: documents.word_wrap,
    });
    for notice in notices {
        app.startup_notice(notice);
    }
    // Drafts the last run kept open again, before anything connects; a
    // snapshot restores them too but writes nothing.
    let opened = recovery::Store::open(&context.client.state, recovery::BUDGET);
    app.open_recovery(opened, options.snapshot.is_none());
    let hidden: Vec<bool> = app.workspaces().iter().map(|workspace| workspace.hidden).collect();
    let (commands, jobs, sender, updates) = launch(dialers.clone(), &hidden);
    let (runner, rendered) = Runner::new(render::Limits::default());
    let (news, heard) = unbounded_channel();
    let adding = Adding {
        context: Context { client: context.client.clone(), daemon: context.daemon.clone(), profile: None },
        updates: sender,
        news,
        probing: Arc::new(AtomicBool::new(false)),
    };
    let mut loops = Loops { commands, dialers, runner: &runner, jobs: Some(jobs), adding: Some(adding), asking: None };
    if let Some((width, height)) = options.snapshot {
        if app.wants_local_daemon() {
            let paths = context.daemon.clone();
            let answers = tokio::task::spawn_blocking(move || this_machine_serves(&paths)).await;
            app.set_local_daemon(answers.unwrap_or(false));
        }
        return snapshot(app, updates, rendered, &loops, &options, width, height).await;
    }
    let paths = Paths { settings: path, state: state_path };
    let inputs = (updates, rendered, heard);
    interactive(app, inputs, &mut loops, &paths, settings.keyboard.disambiguate).await
}

/// Whether to push the keyboard flags: the setting, when the startup query
/// found the protocol. Windows asks nothing ([`probe`]), so never there.
fn disambiguates(setting: bool, keyboard: Keyboard) -> bool {
    setting && keyboard == Keyboard::Present
}

/// The kitty keyboard protocol's `DISAMBIGUATE_ESCAPE_CODES` with
/// `REPORT_ALTERNATE_KEYS`, so Alt+Shift with punctuation arrives with its
/// shifted key (spec 022, Terminal checks 3). Pushed once the alternate
/// screen is entered and popped before it is left: the two screens keep
/// separate flag stacks, so the other order would leave the user's shell
/// with the flags set. Pushed only when the startup query ([`probe`])
/// found the protocol. Popped at most once, by the normal exit or the
/// panic hook, whichever comes first.
pub struct KeyboardFlags {
    pushed: AtomicBool,
}

/// The session's flags, which the panic hook pops.
static KEYBOARD: KeyboardFlags = KeyboardFlags::new();

impl KeyboardFlags {
    pub const fn new() -> Self {
        Self { pushed: AtomicBool::new(false) }
    }

    /// Writes the push; it counts as pushed once written.
    pub fn push(&self, out: &mut impl Write) {
        let flags = PushKeyboardEnhancementFlags(
            KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS,
        );
        if let Ok(bytes) = write_ansi(out, &flags) {
            self.pushed.store(true, Ordering::SeqCst);
            logged(&bytes);
        }
    }

    /// Writes the pop if the push was written and not popped yet; true
    /// when it did.
    pub fn pop(&self, out: &mut impl Write) -> bool {
        let pushed = self.pushed.swap(false, Ordering::SeqCst);
        if pushed && let Ok(bytes) = write_ansi(out, &PopKeyboardEnhancementFlags) {
            logged(&bytes);
        }
        pushed
    }
}

/// The test seam `SCRY_TEST_TERMINAL_LOG`: names a file each keyboard push
/// and pop is also appended to, since a daemon's terminal keeps no kitty
/// keyboard flags for a test to read back. Unset or empty, nothing is
/// logged.
fn logged(bytes: &[u8]) {
    let Some(path) = std::env::var_os("SCRY_TEST_TERMINAL_LOG").filter(|path| !path.is_empty()) else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(bytes);
    }
}

impl Default for KeyboardFlags {
    fn default() -> Self {
        Self::new()
    }
}

/// A crossterm command's escape sequence, written and flushed whatever the
/// platform (crossterm's own `execute!` takes the console API on Windows);
/// the bytes written.
fn write_ansi(out: &mut impl Write, command: &impl crossterm::Command) -> std::io::Result<Vec<u8>> {
    let mut text = String::new();
    command.write_ansi(&mut text).map_err(std::io::Error::other)?;
    out.write_all(text.as_bytes())?;
    out.flush()?;
    Ok(text.into_bytes())
}

/// Ends the input modes the session set: mouse capture, bracketed paste
/// and the keyboard flags, if pushed.
fn release_input(keyboard: &KeyboardFlags, out: &mut impl Write) {
    let _ = crossterm::execute!(out, DisableMouseCapture, DisableBracketedPaste);
    let _ = keyboard.pop(out);
}

/// Ends the input modes on a panic, before Ratatui's own hook leaves the
/// alternate screen: a mouse still captured would write to the shell.
fn release_input_on_panic() {
    let restore = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        release_input(&KEYBOARD, &mut stdout());
        restore(info);
    }));
}

/// Where effects go: the connection workers, the render runner, file
/// operations and logins.
struct Loops<'a> {
    /// Each workspace's connection worker, by the workspace's index; a
    /// closed sender for a workspace removed from the navigator.
    commands: Vec<UnboundedSender<Command>>,
    /// How each workspace's worker reaches it, to start one again.
    dialers: Vec<Dialer>,
    runner: &'a Runner,
    /// File operations; a snapshot or scripted run starts none.
    jobs: Option<jobs::Jobs>,
    /// Logins and the workers they add; a test's loops have none.
    adding: Option<Adding>,
    /// A workspace whose Reconnect hands `ssh` the terminal, for the event
    /// loop to carry out once the effects are performed.
    asking: Option<usize>,
}

/// What adds a workspace while `scry tui` runs: the directories a login
/// stores into and dials with, where a new worker reports, and where
/// logins and the local daemon's check report.
struct Adding {
    context: Context,
    updates: UnboundedSender<Message>,
    news: UnboundedSender<workspaces::News>,
    /// A check whether a daemon on this machine answers is under way.
    probing: Arc<AtomicBool>,
}

impl Loops<'_> {
    /// Runs a login as a task of its own; its news comes back on the
    /// logins' channel.
    fn log_in(&self, app: &mut App, login: workspaces::Login) {
        let Some(adding) = &self.adding else {
            app.login_failed(login.request, "this run adds no workspace".into());
            return;
        };
        let (client, daemon, news) =
            (adding.context.client.clone(), adding.context.daemon.clone(), adding.news.clone());
        tokio::spawn(async move {
            let _ = news.send(workspaces::log_in(client, daemon, login).await);
        });
    }

    /// Asks, off the event loop, whether this machine can serve a
    /// workspace ([`this_machine_serves`]), unless a check is under way.
    fn probe(&self) {
        let Some(adding) = &self.adding else { return };
        if adding.probing.swap(true, Ordering::SeqCst) {
            return;
        }
        let (paths, news, probing) = (adding.context.daemon.clone(), adding.news.clone(), adding.probing.clone());
        tokio::task::spawn_blocking(move || {
            let answers = this_machine_serves(&paths);
            probing.store(false, Ordering::SeqCst);
            let _ = news.send(workspaces::News::Local(answers));
        });
    }

    /// Stops a workspace's worker: dropping its sender ends it, closing its
    /// connection.
    fn stop(&mut self, index: usize) {
        if let Some(sender) = self.commands.get_mut(index) {
            *sender = closed();
        }
    }

    /// Starts a stopped workspace's worker again at its index, of the
    /// workspace's new `generation`: the old worker's last messages, still
    /// on their way, carry the one before and are dropped.
    fn resume(&mut self, index: usize, generation: u64) {
        let (Some(adding), Some(dialer)) = (&self.adding, self.dialers.get(index)) else { return };
        let sender = link::spawn(index, generation, dialer.clone(), adding.updates.clone());
        if let Some(slot) = self.commands.get_mut(index) {
            *slot = sender;
        }
        if let Some(jobs) = &mut self.jobs {
            jobs.shown(index, generation);
        }
    }

    /// Renames a workspace's profile and its token's key on this machine,
    /// then in the model and the dialers.
    fn rename(&mut self, app: &mut App, index: usize, from: &str, to: &str) {
        let Some(adding) = &self.adding else {
            app.rename_failed(from, "this run renames nothing");
            return;
        };
        let client = &adding.context.client;
        let store = secrets::open(&client.state);
        if let Err(error) = run::rename_profile(&client.config, store.as_ref(), from, to) {
            app.rename_failed(from, &error.to_string());
            return;
        }
        app.workspace_renamed(from, to);
        if let Some(dialer) = self.dialers.get_mut(index) {
            to.clone_into(&mut dialer.name);
        }
        if let Some(jobs) = &mut self.jobs {
            jobs.rename(index, to);
        }
    }

    /// Deletes a forgotten workspace's profile and token on this machine
    /// and stops its worker.
    fn forget(&mut self, app: &mut App, index: usize, name: &str) {
        self.stop(index);
        let Some(adding) = &self.adding else { return };
        let client = &adding.context.client;
        let store = secrets::open(&client.state);
        if let Err(error) = run::forget_profile(&client.config, store.as_ref(), name) {
            app.forget_failed(name, &error.to_string());
        }
    }

    /// A login's or the check's news: a stored workspace gets its worker,
    /// at the next index, and joins the model at the same one.
    fn heard(&mut self, app: &mut App, news: workspaces::News) {
        match news {
            workspaces::News::Added { request, name, profile, secret } => {
                let Some(adding) = &self.adding else { return };
                let mut profiles = Profiles::load(&adding.context.client.config).unwrap_or_default();
                let (workspace, dialer) = dial(&adding.context, &mut profiles, name, profile, Ok(secret));
                let index = self.commands.len();
                self.commands.push(link::spawn(index, 0, dialer.clone(), adding.updates.clone()));
                self.dialers.push(dialer.clone());
                if let Some(jobs) = &mut self.jobs {
                    jobs.add(dialer);
                }
                app.workspace_added(request, workspace);
            }
            workspaces::News::Failed { request, message } => app.login_failed(request, message),
            // The event loop runs it in the terminal ([`suspended`]); a
            // run with no terminal says why it failed.
            workspaces::News::Asks { login, message } => app.login_failed(login.request, message),
            workspaces::News::Local(answers) => app.set_local_daemon(answers),
        }
    }
}

/// Whether the empty state offers Connect to this machine: a daemon here
/// answers, or the `scryned` it would start is there (022 questions 03,
/// 5), so the first `scry` after an install reaches this machine in one
/// step.
fn this_machine_serves(paths: &scryned::paths::Paths) -> bool {
    scryned::daemon::answering(paths).is_some() || run::scryned_exe().is_ok_and(|exe| exe.is_file())
}

/// Every workspace has connected and synchronized, or failed; a removed
/// one connects not at all.
fn settled(app: &App) -> bool {
    app.workspaces().iter().filter(|workspace| !workspace.hidden).all(|workspace| match workspace.link {
        Link::Connecting => false,
        Link::Connected => workspace.live(),
        Link::Refused(_) | Link::Incompatible { .. } | Link::Asks(_) | Link::Disconnected { .. } => true,
    })
}

/// `--snapshot`: waits for the workspaces to settle and their updates to
/// go quiet, presses the keys, and prints one screen as text. Pictures
/// draw as half blocks.
async fn snapshot(
    mut app: App,
    mut updates: UnboundedReceiver<Message>,
    mut rendered: UnboundedReceiver<Done>,
    loops: &Loops<'_>,
    options: &Options,
    width: u16,
    height: u16,
) -> run::Result<()> {
    let deadline = tokio::time::Instant::now() + options.wait;
    while !settled(&app) {
        match tokio::time::timeout_at(deadline, updates.recv()).await {
            Ok(Some(message)) => app.apply(message),
            _ => break,
        }
    }
    // Changed-file reads follow a snapshot; wait for a quiet moment.
    while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(500), updates.recv()).await {
        app.apply(message);
        if tokio::time::Instant::now() > deadline {
            break;
        }
    }
    let mut terminal = Terminal::new(TestBackend::new(width, height)).map_err(failed)?;
    app.set_now(Instant::now());
    // The first draw lays the navigator out at this width for the keys.
    terminal.draw(|frame| app.render(frame)).map_err(failed)?;
    let mut effects = app.reconcile();
    for key in &options.keys {
        let pressed = app.key(*key);
        if pressed.contains(&Effect::Quit) {
            break;
        }
        effects.extend(pressed);
        terminal.draw(|frame| app.render(frame)).map_err(failed)?;
        effects.extend(app.reconcile());
    }
    // Sessions start, screens and documents arrive after the keys: keep
    // attaching, reading and rendering as the event loop does until every
    // one has arrived or failed, then until output goes quiet.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let waiting = |app: &App| {
        !app.creating().is_empty()
            || app.terms().values().any(|term| term.replica.is_none() && term.attach == terminal::Attach::Requested)
            || app.waiting_on_documents()
            || app.waiting_on_files()
    };
    let mut asked = false;
    loop {
        for effect in std::mem::take(&mut effects) {
            match effect {
                Effect::Link(index, command) => {
                    asked = true;
                    if let Some(sender) = loops.commands.get(index) {
                        let _ = sender.send(command);
                    }
                }
                Effect::Render(job) => {
                    asked = true;
                    loops.runner.submit(*job);
                }
                // A snapshot never touches the clipboard or the desktop.
                Effect::Host(action) => eprintln!("scry: a snapshot does not {}", host::describe(&action)),
                Effect::File(_) => eprintln!("scry: a snapshot changes no files"),
                Effect::AddWorkspace(_) => eprintln!("scry: a snapshot adds no workspace"),
                Effect::RenameWorkspace { .. }
                | Effect::HideWorkspace(_)
                | Effect::ShowWorkspace(_)
                | Effect::ForgetWorkspace { .. } => {
                    eprintln!("scry: a snapshot changes no workspace");
                }
                _ => {}
            }
        }
        if !asked {
            break;
        }
        let quiet = if waiting(&app) { deadline } else { tokio::time::Instant::now() + Duration::from_millis(300) };
        let quiet = quiet.min(deadline);
        tokio::select! {
            message = tokio::time::timeout_at(quiet, updates.recv()) => match message {
                Ok(Some(message)) => app.apply(message),
                _ => break,
            },
            done = tokio::time::timeout_at(quiet, rendered.recv()) => match done {
                Ok(Some(done)) => app.rendered(done),
                _ => break,
            },
        }
        app.set_now(Instant::now());
        terminal.draw(|frame| app.render(frame)).map_err(failed)?;
        effects = app.reconcile();
    }
    terminal.draw(|frame| app.render(frame)).map_err(failed)?;
    for line in app::text(terminal.backend().buffer()) {
        println!("{line}");
    }
    Ok(())
}

/// Where the interactive TUI writes: the settings file and the client state.
struct Paths {
    settings: PathBuf,
    state: PathBuf,
}

async fn interactive(
    mut app: App,
    (updates, rendered, news): (
        UnboundedReceiver<Message>,
        UnboundedReceiver<Done>,
        UnboundedReceiver<workspaces::News>,
    ),
    loops: &mut Loops<'_>,
    paths: &Paths,
    disambiguate: bool,
) -> run::Result<()> {
    let terminal = ratatui::try_init().map_err(|error| failed(format!("the terminal: {error}")))?;
    // Before any input is read: the terminal's answers come on stdin.
    let probed = probe::probe(app.documents().settings().graphics);
    if let Some(graphics) = probed.graphics {
        app.set_graphics(graphics);
    }
    app.set_keyboard(probed.keyboard);
    app.tell_keyboard(&keyboard::terminal_program(|name| std::env::var(name).ok()));
    // After Ratatui's hook is installed, so this one runs first.
    release_input_on_panic();
    if disambiguates(disambiguate, app.keyboard()) {
        KEYBOARD.push(&mut stdout());
    }
    let _ = crossterm::execute!(stdout(), EnableBracketedPaste, EnableMouseCapture);
    let (keys, input) = unbounded_channel();
    // Reading blocks, so it has a thread of its own; it ends with the
    // process. Its gate closes while `ssh` has the terminal.
    let gate = Arc::new(suspend::Gate::default());
    let reading = gate.clone();
    let reader = std::thread::Builder::new()
        .name("scry-tui-input".into())
        .spawn(move || suspend::read_input(&reading, &keys, suspend::terminal_event));
    let result = match reader {
        Ok(_) => event_loop(app, terminal, Inputs { input, updates, rendered, news, gate }, loops, paths).await,
        Err(error) => Err(failed(error)),
    };
    release_input(&KEYBOARD, &mut stdout());
    ratatui::restore();
    result
}

/// Carries out effects; true when the TUI should quit.
fn perform(app: &mut App, effects: Vec<Effect>, loops: &mut Loops<'_>, paths: &Paths, host: &mut Host) -> bool {
    for effect in effects {
        let commands = &loops.commands;
        match effect {
            Effect::Link(index, command) => {
                if let Some(sender) = commands.get(index) {
                    let _ = sender.send(command);
                }
            }
            Effect::RenameWorkspace { index, from, to } => {
                loops.rename(app, index, &from, &to);
                save_state(app, paths);
            }
            Effect::HideWorkspace(index) => loops.stop(index),
            Effect::ShowWorkspace(index) => {
                let generation = app.workspaces().get(index).map_or(0, |workspace| workspace.generation);
                loops.resume(index, generation);
            }
            Effect::ForgetWorkspace { index, name } => loops.forget(app, index, &name),
            Effect::Render(job) => loops.runner.submit(*job),
            Effect::File(job) => {
                if let Some(jobs) = &loops.jobs {
                    jobs.start(*job);
                }
            }
            Effect::AddWorkspace(login) => loops.log_in(app, *login),
            Effect::Host(action) => {
                let outcome = host.perform(&action, &mut stdout());
                app.hosted(outcome);
            }
            Effect::Quit => {
                // Every draft's last text, before the process ends.
                app.checkpoint(true);
                save_state(app, paths);
                return true;
            }
            Effect::Reconnect(Some(index)) => {
                if let Some(sender) = commands.get(index) {
                    let _ = sender.send(Command::Reconnect);
                }
            }
            Effect::Reconnect(None) => {
                for sender in commands {
                    let _ = sender.send(Command::Reconnect);
                }
            }
            // The event loop suspends `scry tui` for it ([`reconnect_asking`]).
            Effect::ReconnectAsking(index) => loops.asking = Some(index),
            Effect::SaveGlyphs(set) => {
                if let Err(error) = config::save_glyphs(&paths.settings, set) {
                    app.notify(format!("the glyph set was not saved: {error}"));
                }
            }
            Effect::SaveInlineGraphics(on) => {
                if let Err(error) = config::save_inline_graphics(&paths.settings, on) {
                    app.notify(format!("the inline images setting was not saved: {error}"));
                }
            }
            Effect::SaveTheme(name) => {
                if let Err(error) = config::save_theme(&paths.settings, &name) {
                    app.notify(format!("the theme was not saved: {error}"));
                }
            }
            Effect::Persist => save_state(app, paths),
        }
    }
    false
}

fn save_state(app: &mut App, paths: &Paths) {
    if let Err(error) = persist::save(&paths.state, &app.state()) {
        app.notify(format!("the client state was not saved: {error}"));
    }
}

/// What the event loop waits on.
struct Inputs {
    input: UnboundedReceiver<Event>,
    updates: UnboundedReceiver<Message>,
    rendered: UnboundedReceiver<Done>,
    /// Logins' news, and whether a daemon on this machine answers.
    news: UnboundedReceiver<workspaces::News>,
    /// The input thread's, closed while another program has the terminal.
    gate: Arc<suspend::Gate>,
}

/// An SSH login's `ssh` that must ask, run in the terminal: input stops,
/// the terminal leaves `scry tui`'s modes, `ssh` runs with it as standard
/// input and error, and however `ssh` ends, Ctrl+C included, the modes
/// come back and the whole screen is drawn again. The login goes on as a
/// job with what `ssh` fetched, or its dialog says why it failed.
async fn suspended(
    app: &mut App,
    terminal: &mut ratatui::DefaultTerminal,
    gate: &suspend::Gate,
    mouse: bool,
    loops: &Loops<'_>,
    login: workspaces::Login,
) -> run::Result<()> {
    let request = login.request;
    let mut out = stdout();
    let left = suspend::leave(gate, &KEYBOARD, mouse, &mut out);
    let _ = out.write_all(workspaces::handing_over(&login).as_bytes()).and_then(|()| out.flush());
    // Ctrl+C at a prompt interrupts `ssh`; `scry tui`, in the same
    // process group, keeps running.
    let interrupts = interrupts();
    let asked = workspaces::ask(login).await;
    drop(interrupts);
    suspend::enter(gate, &KEYBOARD, &left, &mut out);
    terminal.clear().map_err(failed)?;
    match asked {
        Ok(login) => loops.log_in(app, login),
        Err(message) => app.login_failed(request, message),
    }
    Ok(())
}

/// Reconnect of a workspace whose `ssh` in `BatchMode` needs an answer,
/// run in the terminal as [`suspended`] runs a login's: input stops, the
/// terminal leaves `scry tui`'s modes, and the worker connects with `ssh`
/// free to ask there. `ssh` asks only while it connects, so `scry tui`
/// takes the terminal back as soon as the worker has connected or failed,
/// applying its updates meanwhile, and draws the whole screen again.
async fn reconnect_asking(
    app: &mut App,
    terminal: &mut ratatui::DefaultTerminal,
    inputs: (&suspend::Gate, &mut UnboundedReceiver<Message>),
    mouse: bool,
    loops: &Loops<'_>,
    index: usize,
) -> run::Result<()> {
    let (gate, updates) = inputs;
    let (Some(sender), Some(dialer), Some(workspace)) =
        (loops.commands.get(index), loops.dialers.get(index), app.workspaces().get(index))
    else {
        return Ok(());
    };
    let generation = workspace.generation;
    let handing = workspaces::reconnecting(&dialer.name, &dialer.profile.route);
    let mut out = stdout();
    let left = suspend::leave(gate, &KEYBOARD, mouse, &mut out);
    let _ = out.write_all(handing.as_bytes()).and_then(|()| out.flush());
    let interrupts = interrupts();
    if sender.send(Command::ReconnectAsking).is_ok() {
        while let Some(message) = updates.recv().await {
            let ours = message.workspace == index && message.generation == generation;
            let done = ours
                && match &message.update {
                    Update::Daemon(_) => true,
                    Update::Link(link) => *link != Link::Connecting,
                    _ => false,
                };
            app.apply(message);
            if done {
                break;
            }
        }
    }
    drop(interrupts);
    suspend::enter(gate, &KEYBOARD, &left, &mut out);
    terminal.clear().map_err(failed)?;
    Ok(())
}

/// Takes Ctrl+C's signal from its default, ending the process, while it
/// lives. On Unix the handler stays installed after, which an interactive
/// `scry tui`, reading Ctrl+C as a key in raw mode, does not notice.
#[cfg(unix)]
fn interrupts() -> Option<tokio::signal::unix::Signal> {
    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).ok()
}

#[cfg(windows)]
fn interrupts() -> Option<tokio::signal::windows::CtrlC> {
    tokio::signal::windows::ctrl_c().ok()
}

async fn event_loop(
    mut app: App,
    mut terminal: ratatui::DefaultTerminal,
    inputs: Inputs,
    loops: &mut Loops<'_>,
    paths: &Paths,
) -> run::Result<()> {
    let Inputs { mut input, mut updates, mut rendered, mut news, gate } = inputs;
    if app.wants_local_daemon() {
        loops.probe();
    }
    // Every wake redraws: an input event, a batch of updates, finished
    // renderings, the clock that counts down a retry, the Ctrl+K hints or a
    // document refresh coming due. A pointer move that keeps the hovered
    // target is the one exception: it changes nothing drawn.
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut host = Host::detect();
    let mut mouse = true;
    let mut draw = true;
    loop {
        app.set_now(Instant::now());
        // Transitions commit at once, typing within a period.
        app.checkpoint(false);
        if draw {
            let started = Instant::now();
            terminal.draw(|frame| app.render(frame)).map_err(failed)?;
            app.stats_mut().rendered(started.elapsed());
        }
        draw = true;
        let effects = app.reconcile();
        if perform(&mut app, effects, loops, paths, &mut host) {
            return Ok(());
        }
        if let Some(index) = loops.asking.take() {
            Box::pin(reconnect_asking(&mut app, &mut terminal, (&gate, &mut updates), mouse, loops, index)).await?;
            continue;
        }
        // The copy dialog's text is selected with the terminal's own mouse.
        let wanted = !matches!(app.overlay(), Some(app::Overlay::Copy { .. }));
        if wanted != mouse {
            let _ = if wanted {
                crossterm::execute!(stdout(), EnableMouseCapture)
            } else {
                crossterm::execute!(stdout(), DisableMouseCapture)
            };
            mouse = wanted;
        }
        let hints = app.wake_at().map(tokio::time::Instant::from_std);
        tokio::select! {
            event = input.recv() => {
                let Some(event) = event else {
                    app.checkpoint(true);
                    return Ok(());
                };
                app.set_now(Instant::now());
                let effects = match event {
                    Event::Key(key) => app.key(key),
                    Event::Mouse(mouse) => {
                        let effects = app.mouse(mouse);
                        draw = !app.take_quiet();
                        effects
                    }
                    Event::Paste(text) => app.paste(&text),
                    Event::Resize(..) => {
                        app.resized();
                        Vec::new()
                    }
                    _ => Vec::new(),
                };
                if perform(&mut app, effects, loops, paths, &mut host) {
                    return Ok(());
                }
                if let Some(index) = loops.asking.take() {
                    Box::pin(reconnect_asking(&mut app, &mut terminal, (&gate, &mut updates), mouse, loops, index))
                        .await?;
                }
            }
            Some(done) = rendered.recv() => {
                app.set_now(Instant::now());
                app.rendered(done);
                while let Ok(done) = rendered.try_recv() {
                    app.rendered(done);
                }
            }
            () = async { if let Some(at) = hints { tokio::time::sleep_until(at).await } else { std::future::pending().await } } => {}
            Some(message) = updates.recv() => {
                let started = Instant::now();
                app.set_now(started);
                app.apply(message);
                let mut count = 1;
                while let Ok(message) = updates.try_recv() {
                    app.apply(message);
                    count += 1;
                }
                app.stats_mut().applied(count, started.elapsed());
            }
            Some(heard) = news.recv() => {
                app.set_now(Instant::now());
                match heard {
                    workspaces::News::Asks { login, .. } => {
                        Box::pin(suspended(&mut app, &mut terminal, &gate, mouse, loops, *login)).await?;
                    }
                    heard => loops.heard(&mut app, heard),
                }
            }
            _ = tick.tick() => {
                // The empty state's Connect to this machine follows the daemon.
                if app.wants_local_daemon() {
                    loops.probe();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_keys_parse() {
        assert_eq!(parse_size("100x30"), Ok((100, 30)));
        assert!(parse_size("100").is_err() && parse_size("0x3").is_err());
        let keys = parse_keys("down,enter,a,ctrl+k,shift+tab,f6,comma").unwrap();
        assert_eq!(
            keys.iter().map(|key| key.code).collect::<Vec<_>>(),
            [
                KeyCode::Down,
                KeyCode::Enter,
                KeyCode::Char('a'),
                KeyCode::Char('k'),
                KeyCode::BackTab,
                KeyCode::F(6),
                KeyCode::Char(',')
            ]
        );
        assert_eq!(keys[3].modifiers, KeyModifiers::CONTROL);
        assert!(parse_keys("hyper").is_err() && parse_keys("ctrl+").is_err());
    }

    /// Windows sets these modes through its console API, not bytes.
    #[cfg(unix)]
    #[test]
    fn a_panic_ends_the_mouse_and_paste_modes_with_or_without_keyboard_flags() {
        for pushed in [false, true] {
            let flags = KeyboardFlags::new();
            if pushed {
                flags.push(&mut Vec::new());
            }
            let mut out = Vec::new();
            release_input(&flags, &mut out);
            let text = String::from_utf8(out).unwrap();
            for mode in ["1000", "1002", "1003", "1006", "2004"] {
                assert!(text.contains(&format!("\x1b[?{mode}l")), "{mode} off: {text:?}");
            }
            assert_eq!(text.contains("\x1b[<1u"), pushed, "{text:?}");
        }
    }

    /// The push, of `DISAMBIGUATE_ESCAPE_CODES` and `REPORT_ALTERNATE_KEYS`
    /// (1 + 4), is written once the alternate screen is entered and the pop
    /// before it is left, once, even when the panic hook pops as well; with
    /// the setting off, or without the protocol, nothing is pushed.
    #[test]
    fn the_keyboard_push_and_pop_bracket_the_session() {
        let flags = KeyboardFlags::new();
        let mut out = b"\x1b[?1049h".to_vec();
        flags.push(&mut out);
        out.extend_from_slice(b"session");
        flags.pop(&mut out);
        flags.pop(&mut out);
        out.extend_from_slice(b"\x1b[?1049l");
        assert_eq!(String::from_utf8(out).unwrap(), "\x1b[?1049h\x1b[>5usession\x1b[<1u\x1b[?1049l");
        let mut never = Vec::new();
        KeyboardFlags::new().pop(&mut never);
        assert!(never.is_empty(), "nothing pushed, nothing popped");
        let on = Settings::default().keyboard.disambiguate;
        let off = Settings::parse("[keyboard]\ndisambiguate = false").unwrap().keyboard.disambiguate;
        assert!(disambiguates(on, Keyboard::Present));
        assert!(!disambiguates(off, Keyboard::Present), "the setting turns both flags off");
        assert!(!disambiguates(on, Keyboard::Missing) && !disambiguates(on, Keyboard::NotAsked));
    }

    /// Every path through every scripted dialog, its effects carried out
    /// as the event loop would against a temporary client directory:
    /// nothing is written there, neither a destination nor configuration.
    #[test]
    fn scripted_dialogs_write_no_destination_or_configuration_file() {
        let dir = std::env::temp_dir().join(format!("scry-tui-scripted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = Paths { settings: dir.join("settings.toml"), state: dir.join("state.json") };
        let (runner, _done) = Runner::new(render::Limits::default());
        let mut loops = Loops {
            commands: Vec::new(),
            dialers: Vec::new(),
            runner: &runner,
            jobs: None,
            adding: None,
            asking: None,
        };
        let mut host = Host::without_clipboard(host::Terminal::default());
        let mut app = docview::tests::app();
        let mut walked = 0;
        // Each path is a list of choice indexes; a path ends when the script does.
        let mut paths_to_walk: Vec<Vec<usize>> = Vec::new();
        for scenario in scripted::Scenario::ALL {
            let mut queue: Vec<Vec<usize>> = vec![Vec::new()];
            while let Some(path) = queue.pop() {
                let mut script = scripted::Script::new(scenario);
                for &index in &path {
                    let (key, ..) = script.choices()[index];
                    script.choose(key);
                }
                if script.ended.is_some() || path.len() >= 6 {
                    paths_to_walk.push(path);
                } else {
                    queue.extend((0..script.choices().len()).map(|index| [path.clone(), vec![index]].concat()));
                }
            }
            for path in paths_to_walk.drain(..) {
                app.open_overlay(app::Overlay::Scripted(Box::new(scripted::Script::new(scenario))));
                let mut effects = Vec::new();
                for index in path {
                    let Some(app::Overlay::Scripted(script)) = app.overlay() else { break };
                    let (key, ..) = script.choices()[index];
                    let code = match key {
                        '\n' => KeyCode::Enter,
                        '\u{1b}' => KeyCode::Esc,
                        key => KeyCode::Char(key),
                    };
                    effects.extend(app.key(KeyEvent::new(code, KeyModifiers::NONE)));
                }
                assert!(effects.is_empty(), "{scenario:?}: {effects:?}");
                assert!(!perform(&mut app, effects, &mut loops, &paths, &mut host));
                walked += 1;
            }
        }
        assert!(walked > 8, "{walked} paths");
        let written: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().path()).collect();
        assert_eq!(written, Vec::<PathBuf>::new());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
