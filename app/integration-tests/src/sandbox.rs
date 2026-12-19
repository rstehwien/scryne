//! The TUI sandbox as tests build it, from the same fixtures as
//! `scripts/tui-sandbox.sh`: workspaces `alpha` (the local route; projects
//! `atlas`, a Git repository, and `notes`, a folder) and `beta` (a pinned WSS
//! route; project `beacon`, which also holds `fixtures/beacon`), each a
//! `scryned serve` with a Shell launch profile (alpha also the fixture
//! agent's when asked), and the client profiles for both in alpha's client
//! directory.
//! A third daemon, the host, runs `scry tui` in a terminal session.

use std::path::Path;
use std::time::{Duration, Instant};

use scryned::settings::to_toml;

use crate::terminal::{Launch, Tty};
use crate::{ChildDaemon, World, fixtures, git, programs};

/// Both workspaces and the host; the daemons stop when it is dropped.
pub struct Sandbox {
    /// Alpha's, beta's and the host's, in that order ([`Sandbox::empty`]
    /// has no alpha's). Dropped first, so each daemon stops before its
    /// directories go.
    pub daemons: Vec<ChildDaemon>,
    /// The local workspace, whose client directory `scry tui` uses.
    pub alpha: World,
    pub beta: World,
    /// Hosts the terminal session `scry tui` runs in.
    pub host: World,
}

/// A daemon's settings: a loopback listener and one Shell launch profile,
/// profile detection off.
fn settings() -> String {
    to_toml(&serde_json::json!({"profileDetection": {"enabled": false},
        "profiles": {"shell": {"name": "Shell", "kind": "shell", "icon": "shell"}}}))
}

impl Sandbox {
    pub fn new() -> Self {
        Self::build(Profiles::Shell)
    }

    /// [`Sandbox::new`] whose alpha also offers the fixture agent's launch
    /// profile, Fixture agent, as `scripts/tui-sandbox.sh` does: it works,
    /// asks `Continue? [y/n]` and waits for the answer. Resumed, it runs
    /// again and its resume rule answers `resumed`.
    pub fn with_agent() -> Self {
        Self::build(Profiles::Agent)
    }

    /// [`Sandbox::with_agent`] whose alpha also offers Fixture shell: the
    /// fixture agent's program in a launch profile not marked as an agent.
    pub fn with_agent_and_its_twin() -> Self {
        Self::build(Profiles::Twin)
    }

    /// [`Sandbox::with_agent`] whose beta offers Fixture agent too, beside
    /// its Shell: an agent started in beacon.
    pub fn with_agent_in_beta() -> Self {
        Self::build(Profiles::AgentInBeta)
    }

    /// [`Sandbox::with_agent`] whose alpha offers Fixture agent alone: its
    /// settings list no shell launch profile, so New shell here has none.
    pub fn without_a_shell() -> Self {
        Self::build(Profiles::NoShell)
    }

    /// [`Sandbox::new`] whose alpha lists no settings profile and detects
    /// its agents and shells: the only folder on its login `PATH` holds an
    /// empty executable file named `claude`, so Claude Code is detected
    /// there and no program of the developer's is.
    pub fn with_detected_agent() -> Self {
        Self::build(Profiles::Detected)
    }

    /// The program alpha detects as Claude Code in
    /// [`Sandbox::with_detected_agent`].
    pub fn detected_agent(&self) -> std::path::PathBuf {
        self.alpha.root.join("bin").join(if cfg!(windows) { "claude.exe" } else { "claude" })
    }

    /// Puts an empty executable file `name` (`name.exe` on Windows) in the
    /// folder alpha's login `PATH` names in [`Sandbox::with_detected_agent`],
    /// as an agent installed after its daemon started; returns its path.
    pub fn install_detected(&self, name: &str) -> std::path::PathBuf {
        let program = self.alpha.root.join("bin").join(if cfg!(windows) { format!("{name}.exe") } else { name.into() });
        std::fs::write(&program, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        program
    }

    /// [`Sandbox::with_agent`] whose alpha also detects its agents and
    /// shells, as [`Sandbox::with_detected_agent`] does: its settings list
    /// Shell and Fixture agent, and Claude Code is detected at
    /// [`Sandbox::detected_agent`].
    pub fn with_agent_and_detection() -> Self {
        Self::build(Profiles::AgentDetected)
    }

    /// [`Sandbox::new`] whose beta daemon then claims protocol `version`
    /// (`SCRYNED_TEST_PROTOCOL_VERSION`), as a daemon of another release
    /// would: it is started again with the claim, and alpha's connection
    /// profile for beta follows it to its new port.
    pub fn with_beta_speaking(version: &str) -> Self {
        let mut sandbox = Self::new();
        sandbox.restart_with("beta", &[("SCRYNED_TEST_PROTOCOL_VERSION", version)]);
        sandbox
    }

    /// Stops `workspace`'s daemon, `alpha` or `beta`, and starts it again
    /// with `env` set over its world's variables; alpha's connection
    /// profile for beta follows beta to its new port. Logins, roots and
    /// projects made before stay.
    pub fn restart_with(&mut self, workspace: &str, env: &[(&str, &str)]) {
        let index = match workspace {
            "alpha" => 0,
            "beta" => 1,
            _ => panic!("only alpha's or beta's daemon restarts, not {workspace:?}"),
        };
        let world = if index == 0 { &mut self.alpha } else { &mut self.beta };
        let before = world.descriptor().url;
        drop(self.daemons.remove(index));
        world.env.extend(env.iter().map(|(name, value)| ((*name).to_string(), (*value).into())));
        self.daemons.insert(index, ChildDaemon::serve(world));
        if index == 1 {
            let after = self.beta.descriptor().url;
            let path = self.alpha.client.join("profiles.json");
            let profiles = std::fs::read_to_string(&path).unwrap();
            assert!(profiles.contains(&before), "beta's profile names its URL: {profiles}");
            std::fs::write(&path, profiles.replace(&before, &after)).unwrap();
        }
    }

    /// Stops `workspace`'s daemon, `alpha` or `beta`, and waits for its
    /// descriptor to go; it stays stopped unless something starts it.
    pub fn stop_daemon(&mut self, workspace: &str) {
        let (index, world) = match workspace {
            "alpha" => (0, &self.alpha),
            "beta" => (1, &self.beta),
            _ => panic!("only alpha's or beta's daemon stops, not {workspace:?}"),
        };
        self.daemons[index].stop();
        // A daemon killed on Windows leaves its descriptor; none answers it.
        let deadline = Instant::now() + Duration::from_secs(10);
        while scryned::daemon::answering(&world.paths).is_some() {
            assert!(Instant::now() < deadline, "{workspace}'s daemon still answers");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// The settings file of `workspace`'s daemon, `alpha` or `beta`.
    pub fn daemon_settings(&self, workspace: &str) -> &Path {
        match workspace {
            "alpha" => &self.alpha.paths.settings,
            "beta" => &self.beta.paths.settings,
            _ => panic!("only alpha and beta have daemon settings, not {workspace:?}"),
        }
    }

    /// Appends `line` to `workspace`'s daemon settings file, replacing the
    /// file whole (written beside it, then renamed over it), so the daemon's
    /// watch never reads it half written.
    pub fn append_daemon_setting(&self, workspace: &str, line: &str) {
        let path = self.daemon_settings(workspace);
        let text = appended(&std::fs::read_to_string(path).unwrap_or_default(), line);
        let beside = path.with_extension("toml.new");
        std::fs::write(&beside, text).unwrap();
        std::fs::rename(&beside, path).unwrap();
    }

    /// A sandbox with no connection profiles, projects or roots, for the
    /// empty states: beta's and the host's daemons run, alpha's does not.
    /// Alpha's daemon directories and Shell launch profile are ready for
    /// `scry tui` to start it ([`Sandbox::started_empty`]); a test that
    /// does stops it.
    pub fn empty() -> Self {
        let (mut alpha, mut beta, mut host) = (World::new(), World::new(), World::new());
        for world in [&mut alpha, &mut beta, &mut host] {
            if cfg!(unix) {
                world.env.push(("SHELL".into(), "/bin/sh".into()));
            }
        }
        for world in [&alpha, &beta] {
            std::fs::write(&world.paths.settings, settings()).unwrap();
        }
        let daemons = vec![ChildDaemon::serve(&beta), ChildDaemon::serve(&host)];
        Self { daemons, alpha, beta, host }
    }

    /// `scry tui` at `cols` by `rows` with the Unicode glyph set and
    /// alpha's directories, which may start alpha's daemon (`SCRYNED_BIN`
    /// names the built `scryned`), once its empty state is drawn.
    pub fn started_empty(&self, cols: u16, rows: u16, env: &[(&str, &str)]) -> Tty {
        self.started_empty_with(cols, rows, "unicode", env)
    }

    /// [`Sandbox::started_empty`] with the glyph set `glyphs`.
    pub fn started_empty_with(&self, cols: u16, rows: u16, glyphs: &str, env: &[(&str, &str)]) -> Tty {
        let scryned = programs::scryned().to_string_lossy().into_owned();
        let mut all = vec![("SCRYNED_BIN", scryned.as_str())];
        all.extend_from_slice(env);
        let tty = self.tui_with(cols, rows, &["--glyphs", glyphs], &all);
        tty.wait_for("No workspaces.");
        tty
    }

    fn build(profiles: Profiles) -> Self {
        let (mut alpha, mut beta, mut host) = (World::new(), World::new(), World::new());
        for world in [&mut alpha, &mut beta, &mut host] {
            // The daemons' shell, whatever the developer's own is: one that
            // reads no startup file from the world's home and asks nothing.
            if cfg!(unix) {
                world.env.push(("SHELL".into(), "/bin/sh".into()));
            }
        }
        for world in [&alpha, &beta] {
            std::fs::write(&world.paths.settings, settings()).unwrap();
        }
        if profiles == Profiles::Detected {
            std::fs::write(&alpha.paths.settings, detecting(&alpha)).unwrap();
        } else if profiles != Profiles::Shell {
            std::fs::write(&alpha.paths.settings, with_agent(&alpha, profiles)).unwrap();
        }
        if profiles == Profiles::AgentInBeta {
            std::fs::write(&beta.paths.settings, with_agent(&beta, profiles)).unwrap();
        }
        let daemons = vec![ChildDaemon::serve(&alpha), ChildDaemon::serve(&beta), ChildDaemon::serve(&host)];

        let atlas = repository(&alpha.work, "atlas");
        let notes = alpha.work.join("notes");
        copy(&fixtures().join("notes"), &notes);
        let beacon = repository(&beta.work, "beacon");

        alpha.scry_ok(&["login", "alpha"], &format!("{}\n", alpha.mint()));
        let descriptor = beta.descriptor();
        let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
        let workspace = serde_json::to_value(&descriptor.workspace_id).unwrap();
        let login = [
            "login",
            "beta",
            "--url",
            &descriptor.url,
            "--workspace",
            workspace.as_str().unwrap(),
            "--pin",
            &format!("sha256:{}", pin.as_str().unwrap()),
        ];
        alpha.scry_ok(&login, &format!("{}\n", beta.mint()));
        alpha.scry_ok(&["use", "alpha"], "");

        project(&alpha, "alpha", "atlas", &atlas);
        project(&alpha, "alpha", "notes", &notes);
        project(&alpha, "beta", "beacon", &beacon);
        Self { daemons, alpha, beta, host }
    }

    /// `scry tui` with `args` at `cols` by `rows`, in a shell's session of
    /// the host daemon, with alpha's directories: it sees both workspaces.
    /// Quitting it leaves the shell, which takes input.
    pub fn tui(&self, cols: u16, rows: u16, args: &[&str]) -> Tty {
        self.tui_with(cols, rows, args, &[])
    }

    /// [`Sandbox::tui`] with `env` set last, over the sandbox's own
    /// settings, such as `STY` for a run inside GNU screen. `NO_COLOR`,
    /// `COLORTERM`, `TMUX`, `STY`, `DISPLAY` and `WAYLAND_DISPLAY` are
    /// empty, and `SSH_CONNECTION` set, unless `env` says otherwise: as
    /// over SSH, `scry tui` has no clipboard of its own, so no test reaches
    /// the developer's clipboard on any system (020 questions 04, 1).
    pub fn tui_with(&self, cols: u16, rows: u16, args: &[&str], env_on_top: &[(&str, &str)]) -> Tty {
        let mut all = vec!["tui"];
        all.extend_from_slice(args);
        self.scry_in_tty(cols, rows, &all, env_on_top)
    }

    /// `scry` with `args`, the command included or not, as
    /// [`Sandbox::tui_with`] runs `scry tui`: in a shell's session of the
    /// host daemon, its standard streams the session's terminal.
    pub fn scry_in_tty(&self, cols: u16, rows: u16, args: &[&str], env_on_top: &[(&str, &str)]) -> Tty {
        let scry = programs::scry().to_string_lossy().into_owned();
        let mut argv: Vec<String> = if cfg!(windows) {
            ["cmd.exe", "/d", "/k", &scry].map(str::to_string).to_vec()
        } else {
            ["/bin/sh", "-c", "\"$0\" \"$@\"; exec /bin/sh", &scry].map(str::to_string).to_vec()
        };
        argv.extend(args.iter().map(|arg| (*arg).to_string()));
        let mut env: Vec<(String, String)> = self
            .alpha
            .variables()
            .into_iter()
            .map(|(name, value)| (name.to_string(), value.to_string_lossy().into_owned()))
            .collect();
        // Colours on, no truecolor claimed, and no multiplexer, whatever the
        // developer's own environment or the host daemon's sessions say.
        env.extend(["NO_COLOR", "COLORTERM", "TMUX", "STY"].map(|name| (name.to_string(), String::new())));
        // No clipboard: run as over SSH, with no display to reach.
        env.extend(["DISPLAY", "WAYLAND_DISPLAY"].map(|name| (name.to_string(), String::new())));
        env.push(("SSH_CONNECTION".into(), "127.0.0.1 50000 127.0.0.1 22".into()));
        env.extend(env_on_top.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())));
        Tty::start(&self.host, Launch { argv, env, cwd: self.host.work.clone(), cols, rows })
    }

    /// [`Sandbox::tui`] with the Unicode glyph set, once its first screen,
    /// the Projects navigator with both workspaces, is drawn.
    pub fn started(&self, cols: u16, rows: u16) -> Tty {
        self.started_with(cols, rows, "unicode", &[])
    }

    /// [`Sandbox::started`] with the glyph set `glyphs` and `env` as
    /// [`Sandbox::tui_with`] takes it.
    pub fn started_with(&self, cols: u16, rows: u16, glyphs: &str, env: &[(&str, &str)]) -> Tty {
        self.started_showing(cols, rows, &["--glyphs", glyphs], env, &["atlas", "notes", "beacon"])
    }

    /// [`Sandbox::tui_with`] with `args`, drawn once every one of `shown`
    /// is on the screen: a workspace whose daemon cannot be used shows its
    /// band and no project.
    pub fn started_showing(&self, cols: u16, rows: u16, args: &[&str], env: &[(&str, &str)], shown: &[&str]) -> Tty {
        let tty = self.tui_with(cols, rows, args, env);
        tty.wait_until(&format!("{} on the first screen", shown.join(", ")), |shot| {
            shown.iter().all(|name| shot.contains(name))
        });
        tty
    }

    /// Sets `theme` in alpha's client `tui.toml`, which `scry tui` reads,
    /// keeping the file's other keys. `theme` is lowercase letters, digits
    /// and hyphens, as capture scripts name themes.
    pub fn write_theme(&self, theme: &str) {
        assert!(
            theme.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "a theme's name is lowercase letters, digits and hyphens: {theme}"
        );
        let path = self.alpha.client.join("tui.toml");
        let rest = std::fs::read_to_string(&path).unwrap_or_default();
        let kept: Vec<&str> = rest
            .lines()
            .filter(|line| !["theme ", "theme="].iter().any(|key| line.trim_start().starts_with(key)))
            .collect();
        // A top-level key goes before any table.
        let text = format!("theme = \"{theme}\"\n{}", kept.join("\n"));
        std::fs::create_dir_all(&self.alpha.client).unwrap();
        std::fs::write(&path, text).unwrap();
    }

    /// Appends `line` to alpha's client `tui.toml`, which `scry tui` reads
    /// when it starts, on a line of its own after the file's others.
    pub fn append_setting(&self, line: &str) {
        let path = self.alpha.client.join("tui.toml");
        let text = appended(&std::fs::read_to_string(&path).unwrap_or_default(), line);
        std::fs::create_dir_all(&self.alpha.client).unwrap();
        std::fs::write(&path, text).unwrap();
    }
}

/// `text` with `line` after its last line, ending in a line break.
pub fn appended(text: &str, line: &str) -> String {
    let mut text = text.to_string();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(line);
    text.push('\n');
    text
}

impl Sandbox {
    /// The record files of alpha's client recovery store, where `scry tui`
    /// keeps its drafts.
    pub fn draft_records(&self) -> Vec<std::path::PathBuf> {
        let records = self.alpha.client.join("recovery").join("records");
        let Ok(entries) = std::fs::read_dir(records) else { return Vec::new() };
        entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "record"))
            .collect()
    }

    /// Waits up to 30 s for a draft holding `text` to be committed to the
    /// recovery store.
    pub fn wait_for_draft(&self, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let holds = self.draft_records().iter().any(|path| {
                std::fs::read(path).is_ok_and(|bytes| bytes.windows(text.len()).any(|window| window == text.as_bytes()))
            });
            if holds {
                return;
            }
            assert!(Instant::now() < deadline, "no draft holding {text:?} was committed");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Kills `scry tui` at once, as a crash would, giving it no chance to
    /// write anything: its terminal session ends by force (`SIGKILL` to its
    /// process group on Unix, its job object terminated on Windows).
    pub fn crash(&self, tty: &Tty) {
        if self.host.profiles().is_empty() {
            self.host.login();
        }
        let listed = crate::out(&self.host.scry_ok(&["ls"], ""));
        let line = listed.lines().find(|line| line.starts_with(tty.session_id.as_str()));
        let revision = line.and_then(|line| line.split('\t').nth(1)).expect("the session is listed").to_string();
        self.host.scry_ok(&["end", &tty.session_id, "--rev", &revision, "--force"], "");
        let deadline = Instant::now() + Duration::from_secs(30);
        while !tty.exited() {
            assert!(Instant::now() < deadline, "scry tui did not end");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Default for Sandbox {
    fn default() -> Self {
        Self::new()
    }
}

/// Which launch profiles alpha's daemon offers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Profiles {
    /// Shell alone.
    Shell,
    /// Shell and Fixture agent.
    Agent,
    /// Shell, Fixture agent and Fixture shell, its program unmarked.
    Twin,
    /// Fixture agent alone.
    NoShell,
    /// Shell and Fixture agent, in beta's settings too.
    AgentInBeta,
    /// No settings profile in alpha's settings, and detection on.
    Detected,
    /// Shell and Fixture agent, and detection on.
    AgentDetected,
}

/// Settings with no launch profile and detection on, whose login `PATH` is
/// the world's `bin` holding an empty executable `claude`, and whose login
/// shell is a name not there, so no shell of the developer's is listed.
fn detecting(world: &World) -> String {
    let bin = detected_bin(world);
    let shell = bin.join("no-login-shell");
    to_toml(&serde_json::json!({"env": {"PATH": plain(&bin), "SHELL": plain(&shell)}}))
}

/// The world's `bin`, made holding an empty executable `claude`: the only
/// folder a detecting daemon's login `PATH` names.
fn detected_bin(world: &World) -> std::path::PathBuf {
    let bin = world.root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let program = bin.join(if cfg!(windows) { "claude.exe" } else { "claude" });
    std::fs::write(&program, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    bin
}

/// Settings with the Shell profile and the fixture agent's, its script
/// written into the world's root; with [`Profiles::Twin`], also Fixture
/// shell, the same program in a profile not marked as an agent; with
/// [`Profiles::NoShell`], the fixture agent's alone; with
/// [`Profiles::AgentDetected`], detection on as in [`detecting`].
fn with_agent(world: &World, profiles: Profiles) -> String {
    let (script, program): (&str, &[&str]) = if cfg!(windows) {
        (
            include_str!("../fixtures/fixture-agent.ps1"),
            &["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"],
        )
    } else {
        (include_str!("../fixtures/fixture-agent.sh"), &["/bin/sh"])
    };
    let path = world.root.join(if cfg!(windows) { "fixture-agent.ps1" } else { "fixture-agent.sh" });
    std::fs::write(&path, script).unwrap();
    let mut program: Vec<String> = program.iter().map(|word| (*word).to_string()).collect();
    program.push(plain(&path).to_string());
    let shell = serde_json::json!({"name": "Shell", "kind": "shell", "icon": "shell"});
    // Its resume rule types `resumed`, which the restarted script takes as
    // the answer to its question and echoes.
    let agent = serde_json::json!({"name": "Fixture agent", "kind": "program", "program": program, "agent": true,
        "restore": "resume", "resumeFallback": "resumed", "icon": "agent"});
    let mut listed = serde_json::json!({"shell": shell, "fixture-agent": agent});
    match profiles {
        Profiles::Twin => {
            listed["fixture-shell"] =
                serde_json::json!({"name": "Fixture shell", "kind": "program", "program": program});
        }
        Profiles::NoShell => {
            listed.as_object_mut().expect("an object").remove("shell");
        }
        Profiles::Shell | Profiles::Agent | Profiles::AgentInBeta | Profiles::Detected | Profiles::AgentDetected => {}
    }
    if profiles == Profiles::AgentDetected {
        return to_toml(&serde_json::json!({"env": {"PATH": plain(&detected_bin(world))}, "profiles": listed}));
    }
    to_toml(&serde_json::json!({"profileDetection": {"enabled": false}, "profiles": listed}))
}

/// Registers `dir` as a root on the profile's daemon and makes a project of
/// it.
fn project(client: &World, connection: &str, name: &str, dir: &Path) {
    let scry = |args: &[&str]| {
        let mut all = vec!["--connection", connection];
        all.extend_from_slice(args);
        crate::out(&client.scry_ok(&all, ""))
    };
    let root = scry(&["root", "add", plain(dir)]);
    let root = root.split('\t').next().unwrap().trim().to_string();
    scry(&["git", "discover", &root]);
    scry(&["project", "add", name, "--root", &root]);
}

/// The fixture repository at `work/name`, as the sandbox makes it, with
/// the files of `fixtures/<name>` when there is such a folder (beacon's
/// `release.zip`): committed and pushed, then an unpushed commit, a staged
/// change, an unstaged change and an untracked file.
fn repository(work: &Path, name: &str) -> std::path::PathBuf {
    let repo = work.join(name);
    copy(&fixtures().join("repo"), &repo);
    let own = fixtures().join(name);
    if own.is_dir() {
        copy(&own, &repo);
    }
    git(work, &["init", "-q", "--bare", &format!("{name}-remote.git")]);
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "Fixture documents"]);
    let remote = work.join(format!("{name}-remote.git"));
    git(&repo, &["remote", "add", "origin", plain(&remote)]);
    git(&repo, &["push", "-q", "-u", "origin", "main"]);
    std::fs::write(repo.join("CHANGELOG.md"), "# Changelog\n\n- Unpushed: the sandbox fixtures.\n").unwrap();
    git(&repo, &["add", "CHANGELOG.md"]);
    git(&repo, &["commit", "-q", "-m", "Add a changelog (unpushed)"]);
    append(&repo.join("docs").join("design.md"), "\n- [ ] A staged task\n");
    git(&repo, &["add", "docs/design.md"]);
    append(&repo.join("README.md"), "\nAn unstaged line.\n");
    std::fs::write(repo.join("TODO.md"), "# To do\n\nUntracked.\n").unwrap();
    repo
}

/// `path` without the `\\?\` prefix Windows canonical paths carry, which
/// neither the daemon's roots nor Git's remotes take.
fn plain(path: &Path) -> &str {
    path.to_str().unwrap().trim_start_matches(r"\\?\")
}

fn append(path: &Path, text: &str) {
    let mut contents = std::fs::read(path).unwrap();
    contents.extend_from_slice(text.as_bytes());
    std::fs::write(path, contents).unwrap();
}

/// Copies the directory `from` to `to`, recursively.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}
