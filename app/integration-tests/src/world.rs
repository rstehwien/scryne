//! A temporary world: a daemon's directories, a client's directories and a
//! work directory under the temporary directory, and the environment every
//! program a test starts gets. Nothing in a world touches the user's own
//! daemon, client directories, credential store or Trash: its daemons,
//! in this process or not, use a folder in the world as their Trash.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use scryne_protocol::descriptor::Descriptor;
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::credentials::Store;
use scryned::paths::Paths;
use scryned::{daemon, ops, platform};

use crate::process::{Spawned, output_within};
use crate::programs;

static WORLDS: AtomicUsize = AtomicUsize::new(0);

/// The settings a world's daemons start with unless a test writes its
/// own: the Shell launch profile, and profile detection off, so no program
/// of the developer's is ever listed. A test that writes settings keeps
/// detection off too, unless it is a detection test with `env.PATH` a
/// folder of fixtures.
pub const SETTINGS: &str = "profileDetection.enabled = false\n\n[profiles.shell]\nname = \"Shell\"\nkind = \"shell\"\n";

/// How long one `scry` command may run before its test fails: far past the
/// slowest a CI runner takes, so only a hang reaches it.
pub const SCRY_LIMIT: Duration = Duration::from_secs(120);

/// The client state file `scry tui` reads and writes.
const CLIENT_STATE: &str = "tui-state.toml";

/// Marks the terminal program of a daemon's terminal, `scryne`, as told
/// that it lacks the kitty keyboard protocol (spec 022, Terminal checks 2).
/// A daemon's terminal answers no keyboard query, so without the mark every
/// `scry tui` a test runs would show the keyboard notice on its first
/// screen. The client directory is made as `scry` makes it: this user's
/// alone.
fn mark_told(client: &std::path::Path) {
    platform::private_dir(client).unwrap();
    std::fs::write(client.join(CLIENT_STATE), "told_terminals = [\"scryne\"]\n").unwrap();
}

/// Separate daemon and client directories for one test, removed when
/// dropped.
pub struct World {
    pub root: PathBuf,
    pub paths: Paths,
    pub client: PathBuf,
    /// `root/work`, created and canonical.
    pub work: PathBuf,
    /// Set for every program the world starts, after its own variables.
    pub env: Vec<(String, OsString)>,
}

impl World {
    pub fn new() -> Self {
        let n = WORLDS.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("scryne-it-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("work")).unwrap();
        let work = std::fs::canonicalize(root.join("work")).unwrap();
        let state = root.join("daemon");
        let paths = Paths {
            settings: root.join("settings.toml"),
            runtime: state.join("run"),
            state,
            test_trash: Some(root.join("trash")),
            test_version: None,
            test_program_version: None,
            test_opener: Some(root.join("opener.jsonl")),
            test_no_desktop: false,
            test_hide_tools: Vec::new(),
            test_reads: None,
        };
        std::fs::write(&paths.settings, SETTINGS).unwrap();
        let client = root.join("client");
        mark_told(&client);
        Self { client, root, paths, work, env: Vec::new() }
    }

    /// Clears the client state, as on a first start: `scry tui` in a
    /// daemon's terminal shows the keyboard notice again.
    pub fn fresh_client_state(&self) {
        std::fs::remove_file(self.client.join(CLIENT_STATE)).unwrap();
    }

    /// The folder this world's daemons use as their Trash: never the
    /// user's.
    pub fn trash(&self) -> &std::path::Path {
        self.paths.test_trash.as_deref().expect("a world's daemons have a test Trash")
    }

    /// The file where this world's daemons record each `host.open`
    /// request, as JSON lines, in place of opening anything on the
    /// developer's desktop.
    pub fn opener_record(&self) -> &std::path::Path {
        self.paths.test_opener.as_deref().expect("a world's daemons have a test opener")
    }

    /// The `host.open` requests this world's daemons recorded, in order.
    pub fn opened(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.opener_record())
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).expect("a recorded request is JSON"))
            .collect()
    }

    /// A token secret issued straight into the daemon's credential store.
    pub fn mint(&self) -> String {
        let mut store = Store::open(&self.paths.state, 64).unwrap();
        let now = Time::from_unix_millis(ops::system_clock()());
        store.issue(scryned::server::new_id(), "test", CredentialSource::Cli, now, scryned::server::random32()).unwrap()
    }

    /// This world's directories and environment, with piped standard
    /// streams. `scry` never starts a daemon of its own: `SCRYNED_BIN` names
    /// no program.
    pub fn env(&self, command: &mut Command) {
        command
            .envs(self.variables())
            .env_remove("SCRYNED_RUNTIME_DIR")
            .env_remove("SCRYNE_SESSION_ID")
            .env_remove("SCRY_SSH")
            .env_remove("VISUAL")
            .env_remove("EDITOR")
            .envs(self.env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    }

    /// The variables this world sets for a program, before its own `env`:
    /// its directories, its Trash, its opener's record file, the file
    /// credential store, and a `SCRYNED_BIN` that names no program.
    pub fn variables(&self) -> Vec<(&'static str, OsString)> {
        vec![
            ("HOME", self.root.clone().into()),
            ("SCRYNED_STATE_DIR", self.paths.state.clone().into()),
            ("SCRYNED_CONFIG", self.paths.settings.clone().into()),
            ("SCRYNED_TEST_TRASH_DIR", self.trash().into()),
            ("SCRYNED_TEST_OPENER", self.opener_record().into()),
            ("SCRYNE_CLIENT_DIR", self.client.clone().into()),
            ("SCRYNE_CREDENTIAL_STORE", "file".into()),
            ("SCRYNED_BIN", self.root.join("no-such-scryned").into()),
        ]
    }

    /// `scry` with this world's directories.
    pub fn command(&self, args: &[&str]) -> Command {
        self.command_with(args, &[])
    }

    /// `scry` with this world's directories, and `env` on top.
    pub fn command_with(&self, args: &[&str], env: &[(&str, &OsStr)]) -> Command {
        let mut command = Command::new(programs::scry());
        command.args(args);
        self.env(&mut command);
        command.envs(env.iter().copied());
        command
    }

    /// `scry` started with this world's directories, killed if the test
    /// drops it running.
    pub fn spawn(&self, args: &[&str]) -> Spawned {
        self.spawn_with(args, &[])
    }

    /// `scry` started with this world's directories and `env` on top,
    /// killed if the test drops it running.
    pub fn spawn_with(&self, args: &[&str], env: &[(&str, &OsStr)]) -> Spawned {
        Spawned::new(self.command_with(args, env).spawn().unwrap())
    }

    /// `scry`'s output, given `stdin`. It fails the test past
    /// [`SCRY_LIMIT`].
    pub fn scry(&self, args: &[&str], stdin: &str) -> Output {
        self.scry_with(args, stdin, &[])
    }

    /// `scry`'s output, given `stdin` and `env` on top. It fails the test
    /// past [`SCRY_LIMIT`].
    pub fn scry_with(&self, args: &[&str], stdin: &str, env: &[(&str, &OsStr)]) -> Output {
        self.run(args, stdin, env).unwrap_or_else(|overran| panic!("{overran}"))
    }

    /// `scry`'s output, or why it has none: it ran past [`SCRY_LIMIT`].
    fn run(&self, args: &[&str], stdin: &str, env: &[(&str, &OsStr)]) -> Result<Output, String> {
        output_within(&mut self.command_with(args, env), stdin.as_bytes(), SCRY_LIMIT)
    }

    /// `scry`'s output, which must be a success.
    pub fn scry_ok(&self, args: &[&str], stdin: &str) -> Output {
        let output = self.scry(args, stdin);
        assert!(output.status.success(), "scry {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        output
    }

    /// `scry login` with a minted token.
    pub fn login(&self) {
        let secret = self.mint();
        let login = self.scry(&["login"], &format!("{secret}\n"));
        assert!(login.status.success(), "{}", String::from_utf8_lossy(&login.stderr));
    }

    pub fn descriptor(&self) -> Descriptor {
        daemon::read_descriptor(&self.paths).unwrap()
    }

    pub fn write_descriptor(&self, descriptor: &Descriptor) {
        platform::write_private(&self.paths.descriptor(), &serde_json::to_vec(descriptor).unwrap()).unwrap();
    }

    /// The client's connection profiles, as written.
    pub fn profiles(&self) -> String {
        std::fs::read_to_string(self.client.join("profiles.json")).unwrap_or_default()
    }

    /// `scry daemon inspect` as name and value pairs.
    pub fn inspect(&self) -> Vec<(String, String)> {
        let inspected = self.scry(&["daemon", "inspect"], "");
        assert!(inspected.status.success(), "{}", String::from_utf8_lossy(&inspected.stderr));
        String::from_utf8_lossy(&inspected.stdout)
            .lines()
            .map(|line| {
                let (name, value) = line.split_once('\t').unwrap();
                (name.to_string(), value.to_string())
            })
            .collect()
    }

    /// The daemon's revision, from `scry daemon inspect`.
    pub fn revision(&self) -> String {
        self.inspect().into_iter().find(|(name, _)| name == "revision").unwrap().1
    }

    /// The state column of `scry ls` for `session`, or empty.
    pub fn state_of(&self, session: &str) -> String {
        let listed = self.scry(&["ls"], "");
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        let line = listed.lines().find(|line| line.starts_with(session)).unwrap_or_default();
        line.split('\t').nth(2).unwrap_or_default().to_string()
    }

    /// `scry daemon stop` at the revision `scry daemon inspect` gives, for a
    /// daemon with no sessions running; whether it stopped.
    /// It never panics, so a guard's `drop` can call it.
    pub fn stop(&self) -> bool {
        let Ok(inspected) = self.run(&["daemon", "inspect"], "", &[]) else { return false };
        let inspected = String::from_utf8_lossy(&inspected.stdout).into_owned();
        let Some(revision) = inspected.lines().find_map(|line| line.strip_prefix("revision\t")) else {
            return false;
        };
        self.run(&["daemon", "stop", "--rev", revision], "", &[]).is_ok_and(|stopped| stopped.status.success())
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
