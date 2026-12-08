//! The programs the suite runs: the built `scry` and `scryned`, and the
//! host's own tools found on `PATH`.
//!
//! `cargo test` gives `CARGO_BIN_EXE_*` only to a package's own tests, so the
//! suite builds `scry` and `scryned` itself, once per test process, with the
//! `cargo` running the tests and into the same target directory, before the
//! first program starts. `SCRYNE_TEST_BIN` names a directory of built ones to
//! run instead, as on a machine without a Rust toolchain.
//!
//! The files the suite reads (fixtures, capture scripts, platform scripts,
//! the Node clients) come from the checkout the suite was built in, or from
//! the directory `SCRYNE_TEST_ROOT` names, laid out like the repository, as
//! in the CI test bundle.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// The variable naming a directory whose `scry` and `scryned` the suite runs.
pub const BIN_VARIABLE: &str = "SCRYNE_TEST_BIN";

/// The variable naming a directory laid out like the repository, whose
/// files the suite reads instead of the checkout's.
pub const ROOT_VARIABLE: &str = "SCRYNE_TEST_ROOT";

/// The WebAssembly client core's file name.
const WASM: &str = "scryne_client.wasm";

static BIN: OnceLock<PathBuf> = OnceLock::new();
static CORE: OnceLock<PathBuf> = OnceLock::new();

/// The directory holding the `scry` and `scryned` the suite runs.
pub fn bin_dir() -> &'static Path {
    BIN.get_or_init(|| match std::env::var_os(BIN_VARIABLE).filter(|dir| !dir.is_empty()) {
        Some(dir) => given(Path::new(&dir)).unwrap_or_else(|why| panic!("{why}")),
        None => build(),
    })
}

/// The `scry` the suite runs.
pub fn scry() -> PathBuf {
    bin_dir().join(executable("scry"))
}

/// The `scryned` the suite runs.
pub fn scryned() -> PathBuf {
    bin_dir().join(executable("scryned"))
}

/// The WebAssembly client core (`scryne-client` built for
/// `wasm32-unknown-unknown`): `scryne_client.wasm` in `SCRYNE_TEST_BIN`'s
/// directory when it holds one, otherwise built once per test process with
/// the `cargo` running the tests, in the tests' profile.
pub fn wasm() -> &'static Path {
    CORE.get_or_init(|| {
        let searched = std::env::var_os(BIN_VARIABLE).filter(|dir| !dir.is_empty()).map(|_| bin_dir());
        match searched.map(|dir| dir.join(WASM)).filter(|core| core.is_file()) {
            Some(core) => core,
            None => build_wasm(searched),
        }
    })
}

/// The Scryne repository: `SCRYNE_TEST_ROOT`, or the checkout this crate is
/// in.
pub fn repo_root() -> PathBuf {
    root(std::env::var_os(ROOT_VARIABLE))
}

/// The repository `given` names, made absolute, or the checkout.
fn root(given: Option<OsString>) -> PathBuf {
    match given.filter(|dir| !dir.is_empty()) {
        Some(dir) => std::path::absolute(&dir)
            .unwrap_or_else(|error| panic!("{ROOT_VARIABLE} {}: {error}", Path::new(&dir).display())),
        None => workspace().parent().expect("the workspace is in the repository").to_path_buf(),
    }
}

/// This crate's directory in the repository: its fixtures, capture scripts
/// and platform scripts.
pub fn crate_dir() -> PathBuf {
    repo_root().join("app").join("integration-tests")
}

/// The TUI fixtures: the repository, projects and fixture agent the tests and
/// `scripts/tui-sandbox` share.
pub fn fixtures() -> PathBuf {
    crate_dir().join("fixtures")
}

/// A program on `PATH`, or at one of `also`.
pub fn find(program: &str, also: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .flat_map(|dir| [dir.join(program), dir.join(executable(program))])
        .chain(also.iter().map(PathBuf::from))
        .find(|candidate| candidate.is_file())
}

/// The Cargo workspace this crate is a member of.
fn workspace() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the crate is in the workspace")
}

fn executable(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// `dir` made absolute, once it holds both programs.
fn given(dir: &Path) -> Result<PathBuf, String> {
    let dir = std::path::absolute(dir).map_err(|error| format!("{BIN_VARIABLE} {}: {error}", dir.display()))?;
    for program in ["scry", "scryned"] {
        let program = executable(program);
        if !dir.join(&program).is_file() {
            return Err(format!("{BIN_VARIABLE} names {}, which holds no {program}", dir.display()));
        }
    }
    Ok(dir)
}

/// The `cargo build` arguments for the profile the test executable at `test`
/// was built with. Cargo puts it at `<target>/<profile>/deps/<name>`, or, from
/// Rust 1.100, at `<target>/<profile>/build/<package>/<hash>/out/<name>`.
fn profile_args(test: &Path) -> Vec<String> {
    let profile = test
        .ancestors()
        .find(|dir| matches!(dir.file_name().and_then(|name| name.to_str()), Some("deps" | "build")))
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|name| name.to_str());
    match profile {
        None | Some("debug") => Vec::new(),
        Some("release") => vec!["--release".into()],
        Some(other) => vec!["--profile".into(), other.into()],
    }
}

/// The directory of the `scry` executable named in `cargo build`'s JSON
/// messages.
fn built_dir(messages: &str) -> Option<PathBuf> {
    messages.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()).find_map(|message| {
        let artifact = message["reason"] == "compiler-artifact" && message["target"]["name"] == "scry";
        let executable = message["executable"].as_str().filter(|_| artifact)?;
        Path::new(executable).parent().map(Path::to_path_buf)
    })
}

/// The `.wasm` file of the `scryne_client` artifact named in `cargo
/// build`'s JSON messages.
fn built_wasm(messages: &str) -> Option<PathBuf> {
    messages.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()).find_map(|message| {
        let artifact = message["reason"] == "compiler-artifact" && message["target"]["name"] == "scryne_client";
        let files = message["filenames"].as_array().filter(|_| artifact)?;
        files
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(PathBuf::from)
            .find(|file| file.extension() == Some("wasm".as_ref()))
    })
}

/// `cargo build` with `args`, by the `cargo` running the tests, in the
/// tests' profile: its JSON messages, or a panic saying `what` failed and,
/// when cargo cannot run, what to do instead (`instead`).
fn cargo_build(args: &[&str], what: &str, instead: &str) -> String {
    let cargo: OsString = std::env::var_os("CARGO")
        .or_else(|| option_env!("CARGO").map(OsString::from))
        .unwrap_or_else(|| "cargo".into());
    let test = std::env::current_exe().expect("the test executable's path");
    let built = Command::new(&cargo)
        .current_dir(workspace())
        .args(["build", "--quiet", "--message-format=json-render-diagnostics"])
        .args(args)
        .args(profile_args(&test))
        .output()
        .unwrap_or_else(|error| panic!("cannot run {} to build {what}: {error}; {instead}", cargo.display()));
    let messages = String::from_utf8_lossy(&built.stdout).into_owned();
    assert!(
        built.status.success(),
        "building {what} failed; set {BIN_VARIABLE} to run built ones\n{}{messages}",
        String::from_utf8_lossy(&built.stderr)
    );
    messages
}

/// Builds `scry` and `scryned` with the `cargo` running the tests.
fn build() -> PathBuf {
    let instead = format!("set {BIN_VARIABLE} to a directory holding built ones");
    let messages = cargo_build(&["--bins", "-p", "scry", "-p", "scryned"], "scry and scryned", &instead);
    let dir = built_dir(&messages).unwrap_or_else(|| panic!("cargo build named no scry executable:\n{messages}"));
    given(&dir).unwrap_or_else(|why| panic!("{why}"))
}

/// Builds the WebAssembly client core with the `cargo` running the tests,
/// once `searched` (`SCRYNE_TEST_BIN`'s directory, when it is set) has been
/// found to hold none.
fn build_wasm(searched: Option<&Path>) -> PathBuf {
    let args = ["-p", "scryne-client", "--target", "wasm32-unknown-unknown"];
    let messages = cargo_build(&args, WASM, &no_core(searched));
    built_wasm(&messages).unwrap_or_else(|| panic!("cargo build named no {WASM}:\n{messages}"))
}

/// What to do when there is no client core to run and cargo cannot build
/// one: put `scryne_client.wasm` where the suite looked for it.
fn no_core(searched: Option<&Path>) -> String {
    match searched {
        Some(dir) => format!("{} holds no {WASM}: put one there ({BIN_VARIABLE} names it)", dir.display()),
        None => format!("set {BIN_VARIABLE} to a directory holding {WASM}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_given_directory_must_hold_both_programs() {
        let dir = std::env::temp_dir().join(format!("scryne-it-programs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(executable("scry")), "").unwrap();
        let missing = given(&dir).unwrap_err();
        assert!(missing.contains("SCRYNE_TEST_BIN") && missing.contains(&executable("scryned")), "{missing}");
        std::fs::write(dir.join(executable("scryned")), "").unwrap();
        let found = given(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found, Ok(dir));
    }

    #[test]
    fn the_build_uses_the_tests_profile() {
        let deps = |profile: &str| Path::new("target").join(profile).join("deps").join("cli-0123");
        let build = |profile: &str| {
            Path::new("target")
                .join(profile)
                .join("build")
                .join("scryne-integration-tests")
                .join("0123")
                .join("out")
                .join("cli-0123")
        };
        for at in [deps, build] {
            assert_eq!(profile_args(&at("debug")), Vec::<String>::new());
            assert_eq!(profile_args(&at("release")), ["--release"]);
            assert_eq!(profile_args(&at("ci")), ["--profile", "ci"]);
        }
    }

    #[test]
    fn the_built_directory_comes_from_the_scry_artifact() {
        let messages = [
            r#"{"reason":"compiler-artifact","target":{"name":"scryned"},"executable":"/t/debug/scryned"}"#,
            r#"{"reason":"compiler-artifact","target":{"name":"scry"},"executable":null}"#,
            "not json",
            r#"{"reason":"compiler-artifact","target":{"name":"scry"},"executable":"/t/debug/scry"}"#,
            r#"{"reason":"build-finished","success":true}"#,
        ]
        .join("\n");
        assert_eq!(built_dir(&messages), Some(PathBuf::from("/t/debug")));
        assert_eq!(built_dir(r#"{"reason":"build-finished","success":true}"#), None);
    }

    #[test]
    fn the_core_is_the_wasm_file_of_the_client_artifact() {
        let messages = [
            r#"{"reason":"compiler-artifact","target":{"name":"scryne_protocol"},"filenames":["/t/w/libscryne_protocol.rlib"]}"#,
            r#"{"reason":"compiler-artifact","target":{"name":"scryne_client"},"filenames":["/t/w/libscryne_client.rlib","/t/w/scryne_client.wasm"]}"#,
        ]
        .join("\n");
        assert_eq!(built_wasm(&messages), Some(PathBuf::from("/t/w/scryne_client.wasm")));
        assert_eq!(built_wasm(&messages[..messages.find('\n').unwrap()]), None);
    }

    #[test]
    fn without_cargo_the_missing_core_and_where_it_was_looked_for_are_named() {
        let dir = std::env::temp_dir().join("scryne-bin");
        let named = no_core(Some(&dir));
        assert!(named.contains("scryne_client.wasm") && named.contains(&dir.display().to_string()), "{named}");
        let unset = no_core(None);
        assert!(unset.contains("scryne_client.wasm") && unset.contains("SCRYNE_TEST_BIN"), "{unset}");
    }

    #[test]
    fn the_root_variable_names_the_repository_or_the_checkout_is_used() {
        let checkout = root(None);
        assert_eq!(checkout.join("app").join("integration-tests"), Path::new(env!("CARGO_MANIFEST_DIR")));
        assert_eq!(root(Some(OsString::new())), checkout, "an empty variable names nothing");
        let bundle = std::env::temp_dir().join("bundle").join("repo");
        assert_eq!(root(Some(bundle.clone().into_os_string())), bundle);
        let relative = root(Some("repo".into()));
        assert_eq!(relative, std::env::current_dir().unwrap().join("repo"), "made absolute");
    }
}
