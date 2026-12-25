//! Spec 022's Install end to end: `scripts/install.sh` on Linux and macOS,
//! `scripts/install.ps1` in Windows PowerShell on Windows. Each runs with
//! `--bin` (`-Bin`) and the suite's built programs, so nothing is built,
//! into a temporary prefix, with the world's temporary HOME and directories
//! and a `PATH` without the prefix. Nothing here touches the developer's
//! own `~/.local/bin`, `PATH`, daemon or installed programs.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

use scryne_integration_tests::require::skip;
use scryne_integration_tests::{ChildDaemon, World, bin_dir, err, find, out, repo_root, serve, settings};
use scryne_protocol::types::VERSION;
use scryned::daemon;

/// The shell an install script runs in, or `None`, the test skipped, on a
/// host without it.
fn shell(test: &str) -> Option<PathBuf> {
    let (name, shell) =
        if cfg!(windows) { ("powershell", find("powershell", &[])) } else { ("bash", find("bash", &[])) };
    if shell.is_none() {
        skip(test, name, &format!("no {name} on this host"));
    }
    shell
}

/// The install script for this host, run into `prefix` from the suite's
/// built programs, with `world`'s directories and `env` on top.
fn install(shell: &Path, world: &World, prefix: &Path, env: &[(&str, &OsStr)]) -> Output {
    install_only(shell, world, (prefix, bin_dir()), None, env)
}

/// [`install`] from the programs in `bin`, of the one program `only` when
/// it names one.
fn install_only(
    shell: &Path,
    world: &World,
    (prefix, bin): (&Path, &Path),
    only: Option<&str>,
    env: &[(&str, &OsStr)],
) -> Output {
    let mut command = Command::new(shell);
    let scripts = repo_root().join("scripts");
    if cfg!(windows) {
        command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]);
        command.arg(scripts.join("install.ps1")).arg("-Prefix").arg(prefix).arg("-Bin").arg(bin);
    } else {
        command.arg(scripts.join("install.sh")).arg("--prefix").arg(prefix).arg("--bin").arg(bin);
    }
    if let Some(only) = only {
        command.args([if cfg!(windows) { "-Only" } else { "--only" }, only]);
    }
    world.env(&mut command);
    command.envs(env.iter().copied());
    command.output().unwrap()
}

/// [`install`], which must succeed; what it printed.
fn installed(shell: &Path, world: &World, prefix: &Path, env: &[(&str, &OsStr)]) -> String {
    let output = install(shell, world, prefix, env);
    assert!(output.status.success(), "the install failed:\n{}{}", out(&output), err(&output));
    out(&output)
}

/// The file names in `dir`, sorted.
fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// A program's file name on this host.
fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// `program` in `prefix` with `args` and `world`'s directories, which must
/// succeed; what it printed.
fn run_installed(world: &World, prefix: &Path, program: &str, args: &[&str]) -> String {
    let mut command = Command::new(prefix.join(exe(program)));
    world.env(&mut command);
    let output = command.args(args).output().unwrap();
    assert!(output.status.success(), "{program} {args:?}:\n{}{}", out(&output), err(&output));
    out(&output)
}

/// Spec Install 1 and Acceptance 1: the script installs both programs,
/// prints their versions and the protocol, and says the prefix is not on
/// `PATH`. The installed `scry version` and `scryned version` run. A second
/// install leaves only the two programs, and with the prefix on `PATH` it
/// says nothing about `PATH`.
#[test]
fn an_install_prints_the_versions_and_a_prefix_off_path() {
    let Some(shell) = shell("an_install_prints_the_versions_and_a_prefix_off_path") else { return };
    let world = World::new();
    let prefix = world.root.join("prefix").join("bin");
    let said = installed(&shell, &world, &prefix, &[]);
    assert!(said.contains(&format!("scry 0.1.0 (protocol {VERSION}, build ")), "{said}");
    assert!(said.contains(&format!("scryned 0.4.0 (protocol {VERSION}, build ")), "{said}");
    // The script names the prefix as it resolves it, which on Windows may
    // keep the temporary directory's short name.
    let named = Path::new("prefix").join("bin");
    assert!(said.contains(&format!("{} is not on PATH", named.display())), "{said}");
    assert_eq!(listing(&prefix), [exe("scry"), exe("scryned")]);

    let scry = run_installed(&world, &prefix, "scry", &["version"]);
    assert!(scry.starts_with(&format!("scry\t0.1.0\tprotocol {VERSION}\n")), "{scry}");
    let scryned = run_installed(&world, &prefix, "scryned", &["version"]);
    assert!(scryned.starts_with(&format!("scryned 0.4.0 (protocol {VERSION}, build ")), "{scryned}");

    // The prefix as given, as a user puts it on `PATH`.
    let mut path = vec![prefix.clone()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    let path = std::env::join_paths(path).unwrap();
    let again = installed(&shell, &world, &prefix, &[("PATH", &path)]);
    assert!(!again.contains("not on PATH"), "{again}");
    assert!(again.contains(&format!("scryned 0.4.0 (protocol {VERSION}, build ")), "{again}");
    assert_eq!(listing(&prefix), [exe("scry"), exe("scryned")], "no older copies are kept");
}

/// One program can be installed without the other: only it is needed in
/// `--bin`, only it lands in the prefix, and the other one there stays as
/// it was. A name that is neither program is refused, changing nothing.
#[test]
fn an_install_of_one_program_leaves_the_other_alone() {
    let Some(shell) = shell("an_install_of_one_program_leaves_the_other_alone") else { return };
    let world = World::new();
    for (only, other) in [("scry", "scryned"), ("scryned", "scry")] {
        let bin = world.root.join(format!("{only}-built"));
        std::fs::create_dir(&bin).unwrap();
        std::fs::copy(bin_dir().join(exe(only)), bin.join(exe(only))).unwrap();
        let prefix = world.root.join(format!("{only}-prefix"));
        let output = install_only(&shell, &world, (&prefix, &bin), Some(only), &[]);
        let said = out(&output);
        assert!(output.status.success(), "{said}{}", err(&output));
        assert!(said.contains(&format!("installed {only} in ")), "{said}");
        assert_eq!(listing(&prefix), [exe(only)]);

        std::fs::write(prefix.join(exe(other)), "the other one").unwrap();
        let output = install_only(&shell, &world, (&prefix, &bin), Some(only), &[]);
        assert!(output.status.success(), "{}{}", out(&output), err(&output));
        assert_eq!(std::fs::read(prefix.join(exe(other))).unwrap(), b"the other one", "left as it was");
    }

    let prefix = world.root.join("none");
    let output = install_only(&shell, &world, (&prefix, bin_dir()), Some("scrynet"), &[]);
    assert!(!output.status.success(), "{}", out(&output));
    assert!(!prefix.exists(), "nothing was installed");
}

/// Spec Install 2: a running daemon older than the installed `scryned`, of
/// the same protocol, is named with `scry daemon retire`.
/// `SCRYNED_TEST_VERSION` reaches the installed `scryned` the script runs,
/// and the `scry version` it runs; the daemon in this process stays 0.4.0.
#[test]
fn an_install_names_retire_when_the_running_daemon_is_older() {
    let Some(shell) = shell("an_install_names_retire_when_the_running_daemon_is_older") else { return };
    let world = World::new();
    let _daemon = serve(&world, settings());
    world.login();
    let prefix = world.root.join("prefix");
    let said = installed(&shell, &world, &prefix, &[("SCRYNED_TEST_VERSION", OsStr::new("0.4.9"))]);
    assert!(said.contains(&format!("scryned 0.4.9 (protocol {VERSION}, build ")), "{said}");
    assert!(said.contains("scryned 0.4.9 is installed and the running daemon is 0.4.0"), "{said}");
    assert!(said.contains("`scry daemon retire --rev REV`") && !said.contains("`scry daemon stop"), "{said}");

    let same = installed(&shell, &world, &prefix, &[]);
    assert!(!same.contains("retire"), "the same version names nothing: {same}");
}

/// Spec Install 3: a running daemon of another protocol cannot be reached
/// by the new `scry`, and the script names `scry daemon retire` and
/// `scry daemon stop`.
#[test]
fn an_install_names_retire_and_stop_when_the_daemon_speaks_another_protocol() {
    let Some(shell) = shell("an_install_names_retire_and_stop_when_the_daemon_speaks_another_protocol") else {
        return;
    };
    let mut world = World::new();
    let daemon = serve(&world, settings());
    world.login();
    drop(daemon);
    world.paths.test_version = Some(scryne_protocol::types::Version { major: 0, minor: 2 });
    let _older = serve(&world, settings());
    let prefix = world.root.join("prefix");
    let said = installed(&shell, &world, &prefix, &[]);
    assert!(said.contains(&format!("the running scryned speaks protocol 0.2 and this scry {VERSION}")), "{said}");
    assert!(said.contains("cannot reach it"), "{said}");
    assert!(said.contains("`scry daemon retire --rev REV`") && said.contains("`scry daemon stop --rev REV"), "{said}");
}

/// Spec Install 1 and 2: an install while the installed `scryned` runs
/// succeeds and the daemon keeps answering. On Windows the running
/// `scryned.exe` becomes `scryned.exe.old`, which the next install, once
/// nothing runs it, deletes (022 questions 03, 8).
#[test]
fn a_reinstall_while_the_installed_scryned_runs_keeps_the_daemon() {
    let Some(shell) = shell("a_reinstall_while_the_installed_scryned_runs_keeps_the_daemon") else { return };
    let world = World::new();
    let prefix = world.root.join("prefix");
    installed(&shell, &world, &prefix, &[]);
    let mut running = ChildDaemon::serve_program(&world, &prefix.join(exe("scryned")));
    world.login();

    let said = installed(&shell, &world, &prefix, &[]);
    assert!(running.running(), "the daemon kept running: {}", running.stderr());
    assert!(daemon::answering(&world.paths).is_some(), "the daemon keeps answering");
    world.scry_ok(&["version"], "");
    if cfg!(windows) {
        assert!(said.contains("scryned.exe.old"), "{said}");
        assert_eq!(listing(&prefix), [exe("scry"), exe("scryned"), format!("{}.old", exe("scryned"))]);
    } else {
        assert_eq!(listing(&prefix), [exe("scry"), exe("scryned")]);
    }

    running.kill();
    installed(&shell, &world, &prefix, &[]);
    assert_eq!(listing(&prefix), [exe("scry"), exe("scryned")], "the old copy is gone once nothing runs it");
}

/// A program the test started, killed when the test ends however it ends.
struct Running(Child);

impl Running {
    fn runs(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }

    fn end(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

/// Spec Install 1 (022 questions 03, 8): an install while the installed
/// `scry` runs succeeds and the program keeps running. On Windows the
/// running `scry.exe` becomes `scry.exe.old`; an install while that still
/// runs keeps it, says so and succeeds; the install after it ends deletes
/// it.
#[test]
fn a_reinstall_while_the_installed_scry_runs_keeps_it_running() {
    let Some(shell) = shell("a_reinstall_while_the_installed_scry_runs_keeps_it_running") else { return };
    let world = World::new();
    let prefix = world.root.join("prefix");
    installed(&shell, &world, &prefix, &[]);
    // `scry put` reads standard input to its end before anything else, so
    // it runs while the pipe stays open.
    let mut command = Command::new(prefix.join(exe("scry")));
    world.env(&mut command);
    command.args(["put", "--create", "waiting"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut running = Running(command.spawn().unwrap());

    let said = installed(&shell, &world, &prefix, &[]);
    assert!(running.runs(), "scry kept running");
    let old = format!("{}.old", exe("scry"));
    if cfg!(windows) {
        assert!(said.contains("scry.exe runs, so it is now scry.exe.old"), "{said}");
        assert_eq!(listing(&prefix), [exe("scry"), old.clone(), exe("scryned")]);
        let again = installed(&shell, &world, &prefix, &[]);
        assert!(running.runs(), "scry kept running");
        assert!(again.contains("scry.exe.old still runs; the next install deletes it"), "{again}");
        assert_eq!(listing(&prefix), [exe("scry"), old, exe("scryned")], "kept while it runs");
    } else {
        assert_eq!(listing(&prefix), [exe("scry"), exe("scryned")]);
    }

    running.end();
    installed(&shell, &world, &prefix, &[]);
    assert_eq!(listing(&prefix), [exe("scry"), exe("scryned")], "the old copy is gone once nothing runs it");
}
