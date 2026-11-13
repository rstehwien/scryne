//! The settings file Scryne writes on the first run, when there is none,
//! from `assets/starter-settings.jsonc`.
//!
//! The template brackets each agent profile with `//@agent NAME` and
//! `//@end` lines. The starter file keeps a block only when the login
//! shell finds NAME on its PATH, and drops the marker lines.

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, Write as _},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const TEMPLATE: &str = include_str!("../../assets/starter-settings.jsonc");
const AGENT_MARKER: &str = "//@agent ";
const END_MARKER: &str = "//@end";

/// Which programs are installed. A trait so tests can fake PATH.
pub trait FindPrograms {
    /// The members of `names` that are installed.
    fn find(&self, names: &[&str]) -> Vec<String>;
}

/// Finds nothing: a starter file with only the `terminal` profile, written
/// without starting a shell.
pub struct NoPrograms;

impl FindPrograms for NoPrograms {
    fn find(&self, _: &[&str]) -> Vec<String> {
        Vec::new()
    }
}

/// `$SHELL -l -i -c 'command -v NAME; …'`: a login and interactive shell, so
/// PATH entries made in rc files count even when Scryne was started from a
/// desktop launcher.
pub struct LoginShell {
    pub shell: OsString,
    /// Before the script, which is the last argument.
    pub args: Vec<OsString>,
    /// Added to the shell's environment.
    pub env: Vec<(OsString, OsString)>,
    /// After this, the shell is killed and nothing counts as found.
    pub timeout: Duration,
}

impl LoginShell {
    pub fn from_env() -> Self {
        Self {
            shell: crate::platform::login_shell().into(),
            args: crate::platform::PROBE_ARGS.map(OsString::from).to_vec(),
            env: Vec::new(),
            timeout: Duration::from_secs(5),
        }
    }

    /// Run `script` and return what it printed. Output goes to a file rather
    /// than a pipe: no reader thread is needed, and a background process
    /// that the rc files leave behind cannot keep the read open.
    fn run(&self, script: &str) -> io::Result<String> {
        static RUNS: AtomicUsize = AtomicUsize::new(0);
        let out_path = std::env::temp_dir().join(format!(
            "scryne-find-programs-{}-{}",
            std::process::id(),
            RUNS.fetch_add(1, Ordering::Relaxed)
        ));
        let out = OpenOptions::new().write(true).create_new(true).open(&out_path)?;
        let result = self.run_into(script, out).and_then(|()| std::fs::read_to_string(&out_path));
        _ = std::fs::remove_file(&out_path);
        result
    }

    fn run_into(&self, script: &str, out: File) -> io::Result<()> {
        let mut child = Command::new(&self.shell)
            .args(&self.args)
            .arg(script)
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(Stdio::null())
            .spawn()?;
        let deadline = Instant::now() + self.timeout;
        loop {
            if child.try_wait()?.is_some() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                _ = child.kill();
                _ = child.wait();
                return Err(io::Error::new(io::ErrorKind::TimedOut, "the shell did not finish in time"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl FindPrograms for LoginShell {
    fn find(&self, names: &[&str]) -> Vec<String> {
        // One `command -v` per name: dash's stops at the first name it
        // cannot find. `;` separates commands in sh, bash, zsh and fish.
        let script: Vec<String> = names.iter().map(|name| format!("command -v {name}")).collect();
        match self.run(&script.join("; ")) {
            Ok(output) => found_names(&output, names),
            Err(err) => {
                eprintln!("scryne: cannot look for agents with {}: {err}", self.shell.to_string_lossy());
                Vec::new()
            }
        }
    }
}

/// The members of `names` that `command -v` printed as absolute paths.
/// Anything else it printed (aliases, functions, rc-file noise) is ignored.
pub fn found_names(output: &str, names: &[&str]) -> Vec<String> {
    let found: Vec<&str> = output
        .lines()
        .map(|line| Path::new(line.trim()))
        .filter(|path| path.is_absolute())
        .filter_map(|path| path.file_name()?.to_str())
        .collect();
    names.iter().filter(|name| found.contains(name)).map(|name| name.to_string()).collect()
}

/// The agent names the template has profiles for, in template order.
pub fn template_agents() -> Vec<&'static str> {
    agents_in(TEMPLATE)
}

fn agents_in(template: &str) -> Vec<&str> {
    template.lines().filter_map(|line| line.trim().strip_prefix(AGENT_MARKER)).map(str::trim).collect()
}

/// The starter file's text, with the agent profiles in `found`.
pub fn starter_text(found: &[String]) -> String {
    render(TEMPLATE, found)
}

fn render(template: &str, found: &[String]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut keep = true;
    for line in template.split_inclusive('\n') {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix(AGENT_MARKER) {
            keep = found.iter().any(|found| found == name.trim());
        } else if trimmed == END_MARKER {
            keep = true;
        } else if keep {
            out.push_str(line);
        }
    }
    out
}

/// Write the starter file to `file` unless something is already there.
/// Returns whether it wrote the file.
pub fn write_starter(file: &Path, finder: &dyn FindPrograms) -> io::Result<bool> {
    if file.exists() {
        return Ok(false);
    }
    let text = starter_text(&finder.find(&template_agents()));
    if let Some(dir) = file.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    match OpenOptions::new().write(true).create_new(true).open(file) {
        Ok(mut out) => out.write_all(text.as_bytes()).map(|()| true),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    use super::{FindPrograms, LoginShell, found_names, starter_text, template_agents, write_starter};
    use crate::config::{ProfileKind, Settings, parse};

    fn parsed(text: &str) -> Settings {
        parse(text, Path::new("starter"), &|_| None).unwrap_or_else(|err| panic!("{err}"))
    }

    fn names(found: &[&str]) -> Vec<String> {
        found.iter().map(|s| s.to_string()).collect()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryne-starter-test-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct Fake(Vec<&'static str>);
    impl FindPrograms for Fake {
        fn find(&self, names: &[&str]) -> Vec<String> {
            names.iter().filter(|name| self.0.contains(name)).map(|name| name.to_string()).collect()
        }
    }

    #[test]
    fn template_lists_the_agents_in_order() {
        assert_eq!(template_agents(), ["claude", "codex", "copilot", "pi", "agy"]);
    }

    #[test]
    fn no_agents_leaves_only_the_terminal() {
        let text = starter_text(&[]);
        assert!(!text.contains("//@"), "{text}");
        let s = parsed(&text);
        assert_eq!(s.profiles.keys().collect::<Vec<_>>(), ["terminal"]);
        assert_eq!(s.profiles["terminal"].kind(), ProfileKind::Terminal);
        assert_eq!(s.terminal.shift_enter, "\x1b\r");
    }

    #[test]
    fn found_agents_follow_the_template_order() {
        let s = parsed(&starter_text(&names(&["pi", "claude"])));
        assert_eq!(s.profiles.keys().collect::<Vec<_>>(), ["terminal", "claude", "pi"]);
        assert_eq!(s.profiles["claude"].kind(), ProfileKind::Agent);
    }

    #[test]
    fn every_agent_profile_is_valid() {
        let s = parsed(&starter_text(&names(&template_agents())));
        assert_eq!(s.profiles.len(), 6);
        for (name, profile) in s.profiles.iter().skip(1) {
            assert_eq!(profile.kind(), ProfileKind::Agent, "{name}");
        }
    }

    #[test]
    fn only_absolute_paths_count() {
        let output = "\
Welcome from .bashrc!
/home/u/.local/bin/claude
alias codex='codex --yolo'
pi
  /usr/bin/agy
/usr/bin/other
/opt/claude/bin/claude
";
        assert_eq!(found_names(output, &["claude", "codex", "copilot", "pi", "agy"]), ["claude", "agy"]);
    }

    #[cfg(unix)]
    #[test]
    fn login_shell_finds_programs_on_a_fake_path() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = temp_dir("path");
        for name in ["alpha", "gamma"] {
            let file = dir.join(name);
            std::fs::write(&file, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let shell = LoginShell {
            shell: "/bin/sh".into(),
            args: vec!["-c".into()],
            env: vec![("PATH".into(), dir.clone().into_os_string())],
            timeout: Duration::from_secs(5),
        };
        assert_eq!(shell.find(&["alpha", "beta", "gamma"]), ["alpha", "gamma"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_shell_finds_nothing() {
        // `sh -c 'sleep 10' -- SCRIPT`: `--` becomes $0, the script $1, and
        // only `sleep 10` runs.
        let shell = LoginShell {
            shell: "/bin/sh".into(),
            args: ["-c", "sleep 10", "--"].map(OsString::from).to_vec(),
            env: Vec::new(),
            timeout: Duration::from_millis(200),
        };
        let started = Instant::now();
        let found = shell.find(&["sh"]);
        assert!(found.is_empty(), "{found:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn writes_once() {
        let dir = temp_dir("write");
        let file = dir.join("nested/settings.jsonc");
        assert!(write_starter(&file, &Fake(vec!["codex"])).unwrap());
        let s = parsed(&std::fs::read_to_string(&file).unwrap());
        assert_eq!(s.profiles.keys().collect::<Vec<_>>(), ["terminal", "codex"]);

        std::fs::write(&file, "{}").unwrap();
        assert!(!write_starter(&file, &Fake(vec!["claude"])).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
