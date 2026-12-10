//! Review captures: named scripts in `captures/` that drive `scry tui` in
//! the [`Sandbox`] and capture its screen between steps, rendered as HTML
//! into one review page. `captures/README.md` describes the format.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::html::{self, Entry};
use crate::keys::{Button, Key, Pointer};
use crate::sandbox::Sandbox;
use crate::shot::Shot;
use crate::terminal::Tty;

/// The terminal's size when a script names none.
pub const SIZE: (u16, u16) = (120, 32);

/// A parsed capture script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    /// The file's name without `.capture`.
    pub name: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// As the first step, the size `scry tui` starts at; later, a resize.
    Size(u16, u16),
    Keys(Vec<Key>),
    Type(String),
    Click(Target),
    RightClick(Target),
    Hover(Target),
    /// The left button pressed at the first target and moved to the second,
    /// still held.
    Drag(Target, Target),
    /// The held button released where the drag ended.
    Drop,
    Wait(String),
    /// Once a draft holding the text is in the recovery store, `scry tui`
    /// is killed as a crash would and started again at the size it had.
    Restart(String),
    Capture(String),
}

/// A cell on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `(col, row)`, 0-based.
    Cell(u16, u16),
    /// Where the text first starts, moved by `(cols, rows)`.
    Text(String, (i32, i32)),
}

impl Script {
    /// The names of the captures it takes, in order.
    pub fn captures(&self) -> impl Iterator<Item = &str> {
        self.steps.iter().filter_map(|step| match step {
            Step::Capture(name) => Some(name.as_str()),
            _ => None,
        })
    }
}

/// Whether `name` may name a script or a capture, and so a file.
fn named(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Parses the script `name`; an error names the line.
pub fn parse(name: &str, source: &str) -> Result<Script, String> {
    if !named(name) {
        return Err(format!("a script's name is lowercase letters, digits and hyphens: {name}"));
    }
    let mut script = Script { name: name.to_string(), steps: Vec::new() };
    let mut held = false;
    for (index, line) in source.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let step = step(line, &mut held, &script).map_err(|why| format!("{name} line {}: {why}", index + 1))?;
        script.steps.push(step);
    }
    if script.captures().next().is_none() {
        return Err(format!("{name}: no capture"));
    }
    Ok(script)
}

/// One line's step; `held` says whether a drag holds the button.
fn step(line: &str, held: &mut bool, script: &Script) -> Result<Step, String> {
    let (word, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(word, rest)| (word, rest.trim()));
    match word {
        "size" => size(rest),
        "key" => {
            let keys = rest.split_whitespace().map(key).collect::<Result<Vec<_>, _>>()?;
            if keys.is_empty() { Err("key needs at least one key".into()) } else { Ok(Step::Keys(keys)) }
        }
        "type" => Ok(Step::Type(only_text(rest)?)),
        "wait" => Ok(Step::Wait(only_text(rest)?)),
        "restart" => Ok(Step::Restart(only_text(rest)?)),
        "click" => Ok(Step::Click(only_target(rest)?)),
        "right-click" => Ok(Step::RightClick(only_target(rest)?)),
        "hover" => Ok(Step::Hover(only_target(rest)?)),
        "drag" => {
            if *held {
                return Err("a drag is already held".into());
            }
            let (from, rest) = target(rest)?;
            let to = rest
                .strip_prefix("to")
                .filter(|rest| rest.starts_with(char::is_whitespace))
                .ok_or("drag FROM to TO")?;
            let to = only_target(to.trim())?;
            *held = true;
            Ok(Step::Drag(from, to))
        }
        "drop" if !rest.is_empty() => Err("drop takes nothing".into()),
        "drop" if !*held => Err("drop with no drag held".into()),
        "drop" => {
            *held = false;
            Ok(Step::Drop)
        }
        "capture" if !named(rest) => Err(format!("a capture's name is lowercase letters, digits and hyphens: {rest}")),
        "capture" if script.captures().any(|taken| taken == rest) => Err(format!("a second capture named {rest}")),
        "capture" => Ok(Step::Capture(rest.to_string())),
        _ => Err(format!("unknown step {word:?}")),
    }
}

fn size(rest: &str) -> Result<Step, String> {
    let sizes: Vec<u16> = rest.split_whitespace().filter_map(|n| n.parse().ok()).filter(|&n| n > 0).collect();
    match (rest.split_whitespace().count(), sizes.as_slice()) {
        (2, &[cols, rows]) => Ok(Step::Size(cols, rows)),
        _ => Err("size COLS ROWS, each 1 to 65535".into()),
    }
}

/// A key's name: one character, a named key, `F1` to `F12`, `Ctrl+` a
/// letter or one of `@[\]^_`, or `Alt+` a character.
fn key(token: &str) -> Result<Key, String> {
    let one = |text: &str| {
        let mut chars = text.chars();
        chars.next().filter(|_| chars.next().is_none())
    };
    let key = if let Some(rest) = token.strip_prefix("Ctrl+") {
        one(rest)
            .filter(|c| c.is_ascii_alphabetic() || "@[\\]^_".contains(*c))
            .map(|c| Key::Ctrl(c.to_ascii_lowercase()))
    } else if let Some(rest) = token.strip_prefix("Alt+") {
        one(rest).map(Key::Alt)
    } else {
        match token {
            "Space" => Some(Key::Char(' ')),
            "Enter" => Some(Key::Enter),
            "Esc" => Some(Key::Esc),
            "Tab" => Some(Key::Tab),
            "BackTab" => Some(Key::BackTab),
            "Backspace" => Some(Key::Backspace),
            "Delete" => Some(Key::Delete),
            "Up" => Some(Key::Up),
            "Down" => Some(Key::Down),
            "Left" => Some(Key::Left),
            "Right" => Some(Key::Right),
            "Home" => Some(Key::Home),
            "End" => Some(Key::End),
            "PageUp" => Some(Key::PageUp),
            "PageDown" => Some(Key::PageDown),
            _ => token
                .strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|n| (1..=12).contains(n))
                .map(Key::F)
                .or_else(|| one(token).map(Key::Char)),
        }
    };
    key.ok_or_else(|| format!("no key {token:?}"))
}

/// Text in double quotes at the start of `rest`, and what follows it.
fn quoted(rest: &str) -> Result<(String, &str), String> {
    rest.strip_prefix('"')
        .and_then(|inner| inner.split_once('"'))
        .map(|(text, after)| (text.to_string(), after.trim()))
        .ok_or_else(|| format!("text goes in double quotes: {rest}"))
}

fn only_text(rest: &str) -> Result<String, String> {
    match quoted(rest)? {
        (text, "") => Ok(text),
        (_, after) => Err(format!("nothing may follow the text: {after}")),
    }
}

/// `col,row`, either signed.
fn pair(token: &str) -> Option<(i32, i32)> {
    let (col, row) = token.split_once(',')?;
    Some((col.parse().ok()?, row.parse().ok()?))
}

/// The first word of `rest`.
fn first(rest: &str) -> &str {
    rest.split_whitespace().next().unwrap_or_default()
}

/// The target at the start of `rest`, and what follows it.
fn target(rest: &str) -> Result<(Target, &str), String> {
    if rest.is_empty() {
        return Err("no target".into());
    }
    if rest.starts_with('"') {
        let (text, after) = quoted(rest)?;
        let token = first(after);
        if token.is_empty() || token == "to" {
            return Ok((Target::Text(text, (0, 0)), after));
        }
        let offset = pair(token).ok_or_else(|| format!("no offset {token:?}"))?;
        return Ok((Target::Text(text, offset), after[token.len()..].trim()));
    }
    let token = first(rest);
    let cell = |n: i32| u16::try_from(n).ok();
    let (col, row) = pair(token)
        .and_then(|(col, row)| Some((cell(col)?, cell(row)?)))
        .ok_or_else(|| format!("no target {token:?}"))?;
    Ok((Target::Cell(col, row), rest[token.len()..].trim()))
}

fn only_target(rest: &str) -> Result<Target, String> {
    match target(rest)? {
        (target, "") => Ok(target),
        (_, after) => Err(format!("nothing may follow the target: {after}")),
    }
}

/// The directory of capture scripts.
pub fn directory() -> PathBuf {
    crate::programs::crate_dir().join("captures")
}

/// The scripts' names, in the order the review page shows them: by name.
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory())
        .expect("the capture scripts' directory")
        .map(|entry| entry.expect("a capture script").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "capture"))
        .map(|path| path.file_stem().expect("a script's name").to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The script `name`, parsed; panics when it is missing or wrong.
pub fn load(name: &str) -> Script {
    let path = directory().join(format!("{name}.capture"));
    let source = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    parse(name, &source).unwrap_or_else(|why| panic!("{why}"))
}

/// A capture a run took.
pub struct Taken {
    pub name: String,
    pub shot: Shot,
}

/// How long the screen must stay the same before a capture, and the most a
/// capture waits for that.
const QUIET: Duration = Duration::from_millis(300);
const SETTLE: Duration = Duration::from_secs(5);

/// Runs `script` against a new sandbox: `scry tui` with the Unicode glyph
/// set, once its first screen shows both workspaces.
pub fn run(script: &Script) -> Vec<Taken> {
    let ((cols, rows), steps) = match script.steps.split_first() {
        Some((Step::Size(cols, rows), rest)) => ((*cols, *rows), rest),
        _ => (SIZE, script.steps.as_slice()),
    };
    let sandbox = Sandbox::new();
    let mut size = (cols, rows);
    let mut tty = sandbox.started(cols, rows);
    let mut held = None;
    let mut taken = Vec::new();
    for step in steps {
        match step {
            Step::Size(cols, rows) => {
                size = (*cols, *rows);
                tty.resize(*cols, *rows);
            }
            Step::Keys(keys) => tty.keys(keys),
            Step::Type(text) => tty.type_text(text),
            Step::Click(target) => tty.click(at(&tty, target)),
            Step::RightClick(target) => tty.right_click(at(&tty, target)),
            Step::Hover(target) => tty.hover(at(&tty, target)),
            Step::Drag(from, to) => {
                let (from, to) = (at(&tty, from), at(&tty, to));
                tty.pointer(Pointer::Press(Button::Left), from);
                tty.pointer(Pointer::Drag(Button::Left), midway(from, to));
                tty.pointer(Pointer::Drag(Button::Left), to);
                held = Some(to);
            }
            Step::Drop => {
                tty.pointer(Pointer::Release(Button::Left), held.take().expect("the parser checks a drag is held"));
            }
            Step::Wait(text) => drop(tty.wait_for(text)),
            Step::Restart(text) => {
                sandbox.wait_for_draft(text);
                sandbox.crash(&tty);
                tty = sandbox.started(size.0, size.1);
            }
            Step::Capture(name) => taken.push(Taken { name: name.clone(), shot: settled(&tty) }),
        }
    }
    taken
}

/// The cell `target` names now, waiting for its text.
fn at(tty: &Tty, target: &Target) -> (u16, u16) {
    match target {
        Target::Cell(col, row) => (*col, *row),
        Target::Text(text, (cols, rows)) => {
            let (col, row) = tty.wait_for(text).locate(text);
            let moved = |at: u16, by: i32| {
                u16::try_from(i32::from(at) + by)
                    .unwrap_or_else(|_| panic!("{text:?} moved by {cols},{rows} is off the screen"))
            };
            (moved(col, *cols), moved(row, *rows))
        }
    }
}

/// The cell halfway from `from` to `to`.
fn midway(from: (u16, u16), to: (u16, u16)) -> (u16, u16) {
    (u16::midpoint(from.0, to.0), u16::midpoint(from.1, to.1))
}

/// The screen once it has stayed the same for [`QUIET`], or after
/// [`SETTLE`] if it keeps changing.
fn settled(tty: &Tty) -> Shot {
    let deadline = Instant::now() + SETTLE;
    let mut last = tty.shot();
    let mut since = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let now = tty.shot();
        if now != last {
            last = now;
            since = Instant::now();
        }
        if since.elapsed() >= QUIET || Instant::now() >= deadline {
            return last;
        }
    }
}

/// Where `SCRYNE_CAPTURES` says to write captures: an absolute path, or
/// one relative to this crate's directory, where `cargo test` runs tests.
pub fn output() -> Option<PathBuf> {
    let dir = std::env::var_os("SCRYNE_CAPTURES").filter(|dir| !dir.is_empty())?;
    Some(std::env::current_dir().expect("the test's working directory").join(dir))
}

/// A capture's file in the output directory.
fn file(script: &str, capture: &str) -> String {
    format!("{script}.{capture}.html")
}

/// Tests write in turn, so each index sees every capture written before it.
static WRITING: Mutex<()> = Mutex::new(());

/// Writes `taken`'s captures of `script` to `dir`, each as its HTML
/// fragment, and `index.html` again: every script's captures in order,
/// those this directory has.
pub fn write(dir: &Path, script: &Script, taken: &[Taken]) {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    std::fs::create_dir_all(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    for Taken { name, shot } in taken {
        let path = dir.join(file(&script.name, name));
        std::fs::write(&path, html::fragment(shot)).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    }
    let scripts: Vec<Script> = names().iter().map(|name| load(name)).collect();
    let shown: Vec<(&str, &str, Option<String>)> = scripts
        .iter()
        .flat_map(|script| script.captures().map(move |capture| (script.name.as_str(), capture)))
        .map(|(script, capture)| (script, capture, std::fs::read_to_string(dir.join(file(script, capture))).ok()))
        .collect();
    let entries: Vec<Entry> = shown
        .iter()
        .map(|(script, capture, fragment)| Entry { script, capture, fragment: fragment.as_deref() })
        .collect();
    let index = dir.join("index.html");
    std::fs::write(&index, html::page(&entries)).unwrap_or_else(|error| panic!("{}: {error}", index.display()));
}

/// The test of the script `name`: it parses, every step and capture runs,
/// and with `SCRYNE_CAPTURES` set its captures are written.
pub fn check(name: &str) {
    let script = load(name);
    let taken = run(&script);
    if let Some(dir) = output() {
        write(&dir, &script, &taken);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str, offset: (i32, i32)) -> Target {
        Target::Text(text.into(), offset)
    }

    #[test]
    fn a_script_lists_its_steps_and_captures() {
        let source = r#"
# The palette over the first screen.
size 100 30
wait "▸ atlas   3 files"
key Ctrl+P Down Enter Esc ? Space F5 Alt+x BackTab
type "layout "
click "F1 Palette"
right-click "atlas" +2,-1
hover 4,7
restart "Typed"
drag "README.md ━" to "Agents is empty." +4,6
capture tab-drag
drop
size 70 20
capture after-the-drop
"#;
        let script = parse("09-tab-drag", source).unwrap();
        assert_eq!(script.name, "09-tab-drag");
        assert_eq!(
            script.steps,
            [
                Step::Size(100, 30),
                Step::Wait("▸ atlas   3 files".into()),
                Step::Keys(vec![
                    Key::Ctrl('p'),
                    Key::Down,
                    Key::Enter,
                    Key::Esc,
                    Key::Char('?'),
                    Key::Char(' '),
                    Key::F(5),
                    Key::Alt('x'),
                    Key::BackTab,
                ]),
                Step::Type("layout ".into()),
                Step::Click(text("F1 Palette", (0, 0))),
                Step::RightClick(text("atlas", (2, -1))),
                Step::Hover(Target::Cell(4, 7)),
                Step::Restart("Typed".into()),
                Step::Drag(text("README.md ━", (0, 0)), text("Agents is empty.", (4, 6))),
                Step::Capture("tab-drag".into()),
                Step::Drop,
                Step::Size(70, 20),
                Step::Capture("after-the-drop".into()),
            ]
        );
    }

    #[test]
    fn mistakes_are_refused_naming_the_line() {
        let refused = |source: &str| parse("bad", &format!("capture start\n{source}")).unwrap_err();
        for (source, said) in [
            ("jump 1,2", "bad line 2: unknown step \"jump\""),
            ("key Ctrl+", "bad line 2: no key \"Ctrl+\""),
            ("key Shift+x", "bad line 2: no key \"Shift+x\""),
            ("key F13", "bad line 2: no key \"F13\""),
            ("key", "bad line 2: key needs at least one key"),
            ("wait atlas", "bad line 2: text goes in double quotes: atlas"),
            ("wait \"atlas", "bad line 2: text goes in double quotes: \"atlas"),
            ("type \"a\" b", "bad line 2: nothing may follow the text: b"),
            ("click", "bad line 2: no target"),
            ("click 3", "bad line 2: no target \"3\""),
            ("click \"a\" +1", "bad line 2: no offset \"+1\""),
            ("click 1,2 3,4", "bad line 2: nothing may follow the target: 3,4"),
            ("drag 1,2 3,4", "bad line 2: drag FROM to TO"),
            ("drop", "bad line 2: drop with no drag held"),
            ("drag 1,2 to 3,4\ndrag 1,2 to 3,4", "bad line 3: a drag is already held"),
            ("size 0 5", "bad line 2: size COLS ROWS, each 1 to 65535"),
            ("size 80", "bad line 2: size COLS ROWS, each 1 to 65535"),
            ("drop now", "bad line 2: drop takes nothing"),
            ("restart", "bad line 2: text goes in double quotes: "),
            ("capture Start", "bad line 2: a capture's name is lowercase letters, digits and hyphens: Start"),
            ("capture start", "bad line 2: a second capture named start"),
        ] {
            assert_eq!(refused(source), said, "{source}");
        }
        assert_eq!(parse("bad", "key Enter\n").unwrap_err(), "bad: no capture");
        assert_eq!(
            parse("Bad name", "capture x").unwrap_err(),
            "a script's name is lowercase letters, digits and hyphens: Bad name"
        );
    }
}
