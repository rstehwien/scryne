//! Conformance: the Node clients in `app/node/` against a real `scryned`
//! over a private WSS listener, trusted through a throwaway CA
//! (`NODE_EXTRA_CA_CERTS`).
//!
//! - A04 (Unix): the independent TypeScript light client
//!   (`node/light-client/a04.ts`, which starts `/bin/sh`) runs its scenario,
//!   `scry` runs the same steps, and their observations must agree.
//! - The Node host of the WebAssembly client core (`node/wasm-host.mjs`)
//!   connects, synchronizes, attaches, types, and resolves a save conflict.
//!
//! Both need Node 24 or newer on `PATH`; a host without it skips them, unless
//! `SCRYNE_TEST_REQUIRE` names `node`.

use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use scryne_integration_tests::require::skip;
use scryne_integration_tests::{ChildDaemon, World, code, err, exit_within, find, free_port, out, repo_root, scryned};
use scryned::platform;

/// How long a Node client may take before the test fails.
const NODE_LIMIT: Duration = Duration::from_secs(120);

/// Node 24 or newer from `PATH`, or `None` after saying why `test` skips.
fn node(test: &str) -> Option<PathBuf> {
    let Some(node) = find("node", &[]) else {
        skip(test, "node", "no node on this host");
        return None;
    };
    let version = Command::new(&node).arg("--version").output().map(|output| out(&output)).unwrap_or_default();
    let major = version.trim().trim_start_matches('v').split('.').next().and_then(|major| major.parse::<u32>().ok());
    if major.is_some_and(|major| major >= 24) {
        Some(node)
    } else {
        skip(test, "node", &format!("node {} on this host, not 24 or newer", version.trim()));
        None
    }
}

/// A path as the daemon shows it: without Windows' `\\?\`.
fn shown(path: &Path) -> String {
    path.to_str().unwrap().trim_start_matches(r"\\?\").to_string()
}

/// A throwaway CA, and a certificate it issued for `localhost` and
/// `127.0.0.1` that the daemon's private listener serves; the CA's PEM file.
fn authority(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let ca_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut ca_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params.distinguished_name.push(rcgen::DnType::CommonName, "scryne conformance test CA");
    ca_params.key_usages = vec![rcgen::KeyUsagePurpose::KeyCertSign, rcgen::KeyUsagePurpose::CrlSign];
    let ca = ca_params.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca_params, ca_key);
    let node_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut node_params =
        rcgen::CertificateParams::new(vec!["localhost".to_string(), "127.0.0.1".to_string()]).unwrap();
    node_params.distinguished_name.push(rcgen::DnType::CommonName, "localhost");
    node_params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let node = node_params.signed_by(&node_key, &issuer).unwrap();
    platform::private_dir(dir).unwrap();
    let (chain, key, pem) = (dir.join("node.crt"), dir.join("node.key"), dir.join("ca.pem"));
    std::fs::write(&chain, format!("{}{}", node.pem(), ca.pem())).unwrap();
    platform::write_private(&key, node_key.serialize_pem().as_bytes()).unwrap();
    std::fs::write(&pem, ca.pem()).unwrap();
    (chain, key, pem)
}

/// `scryned serve` with a private WSS listener, `scry` logged in over it as
/// profile `nodes`, and a token file for the Node clients.
struct Nodes {
    world: World,
    url: String,
    workspace: String,
    ca: PathBuf,
    token: PathBuf,
    daemon: Option<ChildDaemon>,
}

impl Nodes {
    fn start() -> Self {
        let world = World::new();
        let (chain, key, ca) = authority(&world.root.join("tls"));
        let port = free_port();
        let settings = serde_json::json!({"listeners": [
            {"address": "127.0.0.1:0"},
            {"address": format!("127.0.0.1:{port}"), "certificateFile": chain, "keyFile": key},
        ], "profileDetection": {"enabled": false}, "profiles": {"shell": {"name": "Shell", "kind": "shell"}}});
        std::fs::write(&world.paths.settings, scryned::settings::to_toml(&settings)).unwrap();
        let daemon = ChildDaemon::serve(&world);
        let url = format!("wss://127.0.0.1:{port}/rpc");
        let workspace = world.descriptor().workspace_id.as_str().to_string();
        let mut nodes = Self { world, url, workspace, ca, token: PathBuf::new(), daemon: Some(daemon) };

        let secret = nodes.mint("scry");
        let login = nodes.world.scry(
            &["login", "nodes", "--url", &nodes.url, "--workspace", &nodes.workspace, "--ca", &shown(&nodes.ca)],
            &format!("{secret}\n"),
        );
        assert_eq!(code(&login), 0, "{}", err(&login));
        nodes.world.scry_ok(&["use", "nodes"], "");
        // In a directory of this user's alone: an elevated Windows token
        // makes a plain new directory the Administrators'.
        let secrets = nodes.world.root.join("secrets");
        platform::private_dir(&secrets).unwrap();
        nodes.token = secrets.join("token");
        platform::write_private(&nodes.token, format!("{}\n", nodes.mint("node")).as_bytes()).unwrap();
        nodes
    }

    /// A secret from `scryned token new`.
    fn mint(&self, label: &str) -> String {
        let mut command = Command::new(scryned());
        command.args(["token", "new", "--label", label]);
        self.world.env(&mut command);
        let minted = command.stdin(Stdio::null()).output().unwrap();
        assert_eq!(code(&minted), 0, "{}", err(&minted));
        out(&minted).trim().lines().last().unwrap().to_string()
    }

    /// A directory `name` under the world, made a root: its path as the
    /// daemon shows it.
    fn root(&self, name: &str) -> PathBuf {
        let dir = self.world.root.join(name);
        platform::private_dir(&dir).unwrap();
        let dir = PathBuf::from(shown(&std::fs::canonicalize(&dir).unwrap()));
        self.world.scry_ok(&["root", "add", &shown(&dir)], "");
        dir
    }

    /// `script` (in `app/node/`) run by `node` with `env` and the daemon's
    /// address, workspace, token and CA; its output must be a success.
    fn run(&self, node: &Path, script: &str, env: &[(&str, &OsStr)]) -> String {
        let logs = self.world.root.join(format!("{}.log", script.replace(['/', '.'], "-")));
        let stdout = logs.with_extension("out");
        let mut command = Command::new(node);
        command.arg(repo_root().join("app").join("node").join(script));
        self.world.env(&mut command);
        command
            .env("NODE_EXTRA_CA_CERTS", &self.ca)
            .env("SCRYNE_URL", &self.url)
            .env("SCRYNE_WORKSPACE", &self.workspace)
            .env("SCRYNE_TOKEN_FILE", &self.token)
            .envs(env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::null())
            .stdout(File::create(&stdout).unwrap())
            .stderr(File::create(&logs).unwrap());
        let mut child = command.spawn().unwrap();
        let exit = exit_within(&mut child, NODE_LIMIT);
        let printed = std::fs::read_to_string(&stdout).unwrap_or_default();
        let logged = std::fs::read_to_string(&logs).unwrap_or_default();
        assert_eq!(exit, Some(0), "node {script} failed\n{printed}\n{logged}");
        printed
    }

    /// Ends every running session and stops the daemon.
    fn stop(&mut self) {
        for line in out(&self.world.scry(&["ls"], "")).lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.get(2) == Some(&"running") {
                let _ = self.world.scry(&["end", fields[0], "--rev", fields[1]], "");
            }
        }
        self.daemon.take();
    }
}

impl Drop for Nodes {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn the_webassembly_core_connects_synchronizes_attaches_types_and_resolves_a_conflict() {
    let test = "the_webassembly_core_connects_synchronizes_attaches_types_and_resolves_a_conflict";
    let Some(node) = node(test) else {
        return;
    };
    let core = scryne_integration_tests::wasm();
    let nodes = Nodes::start();
    let work = nodes.root("wasm");
    let notes = work.join("notes.txt");
    std::fs::write(&notes, "original\n").unwrap();
    #[cfg(unix)]
    let program = ["/bin/sh", "-c", "echo ready; exec cat"];
    // Each line typed is echoed by the console, then printed again.
    #[cfg(windows)]
    let program =
        ["powershell.exe", "-NoLogo", "-NoProfile", "-Command", "'ready'; while ($true) { [Console]::ReadLine() }"];
    let mut args = vec!["new", "--cwd", work.to_str().unwrap(), "--"];
    args.extend(program);
    let created = nodes.world.scry_ok(&args, "");
    let session = out(&created).trim().to_string();
    let pending = nodes.world.root.join("wasm-pending");

    let printed = nodes.run(
        &node,
        "wasm-host.mjs",
        &[
            ("SCRYNE_WASM", core.as_os_str()),
            ("SCRYNE_SESSION", session.as_ref()),
            ("SCRYNE_FILE", notes.as_os_str()),
            ("SCRYNE_PENDING", pending.as_os_str()),
        ],
    );
    for step in ["connect", "sync", "attach", "input", "stat", "conflict", "resolve"] {
        assert!(printed.lines().any(|line| line.starts_with(&format!("ok {step}"))), "no ok {step}:\n{printed}");
    }
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "saved from the wasm core\n");
}

#[cfg(unix)]
mod a04 {
    //! A04: the TypeScript light client and `scry`, the same scenario, the
    //! same observations.

    use std::collections::BTreeMap;
    use std::io::Write;
    use std::process::ChildStdin;
    use std::time::Instant;

    use scryne_integration_tests::{Spawned, Watched};
    use scryne_protocol::types::Digest;
    use serde_json::{Value, json};

    use super::*;

    /// The session's program: a title, a row of attributes, then `cat`.
    const FIXTURE: &str = r"#!/bin/sh
printf '\033]0;a04-fixture\007'
printf 'plain \033[1;31mbold-red\033[0m \033[38;2;10;20;30mrgb\033[0m \346\274\242\345\255\227 end\n'
printf 'line two\n'
exec cat
";
    const NOTES: &str = "first line\nsecond line\n";
    const SAVED: &str = "first line\nsecond line\nthird line\n";

    /// A run of a row: its text, foreground (a palette index, `#rrggbb` or
    /// null) and attribute flags.
    type Run = (String, Value, u64);

    /// The flag each SGR code sets, as the TypeScript client numbers them.
    fn flag(code: u64) -> u64 {
        match code {
            1 => 1,
            2 => 2,
            3 => 4,
            4 => 8,
            21 => 16,
            5 => 32,
            7 => 64,
            8 => 128,
            9 => 256,
            _ => 0,
        }
    }

    /// A piece of `scry`'s output: a CSI sequence (`ESC [`, parameters of
    /// digits, `;` and `?`, a letter) as its parameters and letter, or text.
    enum Piece<'a> {
        Csi(&'a str, char),
        Text(&'a str),
    }

    fn pieces(text: &str) -> Vec<Piece<'_>> {
        let mut pieces = Vec::new();
        let mut start = 0;
        let mut at = 0;
        while let Some(found) = text[at..].find("\x1b[") {
            let begin = at + found;
            let params_end = text[begin + 2..]
                .find(|c: char| !(c.is_ascii_digit() || c == ';' || c == '?'))
                .map_or(text.len(), |n| begin + 2 + n);
            match text[params_end..].chars().next() {
                Some(letter) if letter.is_ascii_alphabetic() => {
                    if start < begin {
                        pieces.push(Piece::Text(&text[start..begin]));
                    }
                    pieces.push(Piece::Csi(&text[begin + 2..params_end], letter));
                    start = params_end + 1;
                    at = start;
                }
                _ => at = begin + 2,
            }
        }
        if start < text.len() {
            pieces.push(Piece::Text(&text[start..]));
        }
        pieces
    }

    /// `text` without its CSI sequences.
    fn plain(text: &str) -> String {
        pieces(text)
            .into_iter()
            .filter_map(|piece| match piece {
                Piece::Text(text) => Some(text),
                Piece::Csi(..) => None,
            })
            .collect()
    }

    /// The runs of one row `scry` drew, from its SGR sequences.
    fn runs_of(segment: &str) -> Vec<Run> {
        let mut runs = Vec::new();
        let (mut fg, mut flags) = (Value::Null, 0);
        for piece in pieces(segment) {
            match piece {
                Piece::Csi(params, 'm') if !params.contains('?') => {
                    let codes: Vec<u64> =
                        params.split(';').filter(|code| !code.is_empty()).map(|code| code.parse().unwrap()).collect();
                    (fg, flags) = (Value::Null, 0);
                    let mut i = 0;
                    while i < codes.len() {
                        match (codes[i], codes.get(i + 1)) {
                            (38, Some(5)) => {
                                fg = json!(codes[i + 2]);
                                i += 3;
                            }
                            (38, Some(2)) => {
                                fg = json!(format!("#{:02x}{:02x}{:02x}", codes[i + 2], codes[i + 3], codes[i + 4]));
                                i += 5;
                            }
                            (code, _) => {
                                flags |= flag(code);
                                i += 1;
                            }
                        }
                    }
                }
                Piece::Text(text) if !text.starts_with('\x1b') => runs.push((text.to_string(), fg.clone(), flags)),
                _ => {}
            }
        }
        runs
    }

    /// The last whole screen `scry attach` drew.
    struct Screen {
        rows: Vec<String>,
        runs0: Vec<Run>,
        cursor: Value,
    }

    /// The row a `ESC [ <row> ; 1 H` at the start of `text` moves to, and
    /// the sequence's length.
    fn row_start(text: &str) -> Option<(usize, usize)> {
        let rest = text.strip_prefix("\x1b[")?;
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let row: usize = rest[..digits].parse().ok()?;
        rest[digits..].starts_with(";1H").then_some((row, 2 + digits + 3))
    }

    fn last_screen(raw: &str) -> Screen {
        let frame = raw.rsplit("\x1b[?25l").next().unwrap_or_default();
        let (body, tail) = frame.split_once("\x1b[0m\x1b[J").unwrap_or((frame, ""));
        let mut rows = BTreeMap::new();
        let starts: Vec<(usize, usize, usize)> = body
            .match_indices("\x1b[")
            .filter_map(|(at, _)| row_start(&body[at..]).map(|(row, length)| (at, row, length)))
            .collect();
        for (n, &(at, row, length)) in starts.iter().enumerate() {
            let end = starts.get(n + 1).map_or(body.len(), |next| next.0);
            rows.insert(row.saturating_sub(1), &body[at + length..end]);
        }
        let mut texts: Vec<String> = rows.values().map(|segment| plain(segment).trim_end().to_string()).collect();
        while texts.last().is_some_and(String::is_empty) {
            texts.pop();
        }
        let cursor = pieces(tail)
            .into_iter()
            .find_map(|piece| match piece {
                Piece::Csi(params, 'H') => {
                    let (row, col) = params.split_once(';')?;
                    let (row, col) = (row.parse::<u64>().ok()?, col.parse::<u64>().ok()?);
                    Some(json!({"row": row.checked_sub(1)?, "col": col.checked_sub(1)?}))
                }
                _ => None,
            })
            .unwrap_or(Value::Null);
        Screen { rows: texts, runs0: runs_of(rows.get(&0).copied().unwrap_or_default()), cursor }
    }

    /// Adjacent runs with the same attributes merged, and trailing blank
    /// runs without attributes dropped.
    fn merged(runs: impl IntoIterator<Item = Run>) -> Vec<Run> {
        let mut out: Vec<Run> = Vec::new();
        for (text, fg, flags) in runs {
            match out.last_mut() {
                Some(last) if last.1 == fg && last.2 == flags => last.0.push_str(&text),
                _ => out.push((text, fg, flags)),
            }
        }
        while out.last().is_some_and(|(text, fg, flags)| text.trim().is_empty() && fg.is_null() && *flags == 0) {
            out.pop();
        }
        out
    }

    /// The TypeScript client's row-0 runs in `scry`'s shape: a blank run is
    /// its count of spaces.
    fn ts_runs(runs: &Value) -> Vec<Run> {
        merged(runs.as_array().into_iter().flatten().map(|run| {
            let text = run["text"].as_str().map_or_else(
                || " ".repeat(run["n"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or_default()),
                str::to_string,
            );
            (text, run["fg"].clone(), run["flags"].as_u64().unwrap_or_default())
        }))
    }

    /// `scry attach` through pipes, as a script would use it.
    struct Attach {
        child: Spawned,
        keys: ChildStdin,
        screen: Watched,
    }

    impl Attach {
        fn new(world: &World, session: &str) -> Self {
            let mut child = world.spawn(&["attach", session]);
            let screen = Watched::new(child.stdout.take().unwrap());
            let keys = child.stdin.take().unwrap();
            Self { child, keys, screen }
        }

        fn wait_for(&self, what: &str, test: impl Fn(&Screen) -> bool) -> Screen {
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                let screen = last_screen(&self.screen.text());
                if test(&screen) {
                    return screen;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("scry attach never showed {what}: {:?}", self.screen.text());
        }

        fn type_text(&mut self, text: &str) {
            self.keys.write_all(text.as_bytes()).unwrap();
            self.keys.flush().unwrap();
        }

        /// Ctrl+]: the exit code and what `scry` said on standard error.
        fn detach(mut self) -> (Option<i32>, String) {
            self.type_text("\x1d");
            let exit = exit_within(&mut self.child, Duration::from_secs(10));
            let mut notices = String::new();
            std::io::Read::read_to_string(&mut self.child.stderr.take().unwrap(), &mut notices).unwrap();
            (exit, notices)
        }
    }

    fn hellos(screen: &Screen) -> usize {
        screen.rows.iter().filter(|row| row.contains("hello")).count()
    }

    /// The same steps through `scry`, as observations shaped like the
    /// TypeScript client's.
    struct ScryObservations {
        version: String,
        workspace: String,
        roots: Vec<String>,
        created: bool,
        screens: Vec<(&'static str, Screen)>,
        detached: Option<i32>,
        notices: String,
        stat: Value,
        read: Value,
        save: Value,
        stale: (i32, String),
        missing: (i32, String),
        end: String,
    }

    fn scry_a04(world: &World, work: &Path) -> ScryObservations {
        let version = out(&world.scry_ok(&["version"], ""));
        // The daemon's line: `scry`'s own names the protocol too.
        let daemon = version.lines().find(|line| line.starts_with("scryned\t")).unwrap_or_default();
        let word_after = |name: &str| {
            let mut words = daemon.split_whitespace();
            words.find(|word| *word == name).and_then(|_| words.next()).unwrap_or_default().to_string()
        };
        let roots = out(&world.scry_ok(&["root", "list"], ""));
        let mut roots: Vec<String> =
            roots.lines().filter_map(|line| line.split('\t').nth(2)).map(str::to_string).collect();
        roots.sort();
        let fixture = work.join("fixture.sh");
        let created =
            world.scry_ok(&["new", "--cwd", work.to_str().unwrap(), "--", "/bin/sh", fixture.to_str().unwrap()], "");
        let session = out(&created).trim().to_string();

        let mut screens = Vec::new();
        let mut attach = Attach::new(world, &session);
        screens.push(("initial", attach.wait_for("line two", |s| s.rows.iter().any(|row| row == "line two"))));
        attach.type_text("hello\r");
        screens.push(("afterInput", attach.wait_for("hello twice", |s| hellos(s) >= 2)));
        let (detached, notices) = attach.detach();

        let notes = work.join("notes.txt");
        let notes_path = notes.to_str().unwrap();
        std::fs::write(&notes, NOTES).unwrap();
        let stat = out(&world.scry_ok(&["stat", notes_path], ""));
        let fields: Vec<&str> = stat.split_whitespace().collect();
        let revision = fields[0].to_string();
        let keys = ["length", "sha256", "kind", "mediaType", "encodingHint", "lineEndings"];
        let stat: serde_json::Map<String, Value> =
            keys.iter().zip(&fields[1..]).map(|(key, value)| ((*key).to_string(), json!(value))).collect();
        let read = world.scry_ok(&["cat", notes_path], "").stdout;
        let read = json!({
            "length": read.len().to_string(),
            "sha256": Digest::of(&read).hex(),
            "text": String::from_utf8(read).unwrap(),
        });
        let saved = out(&world.scry_ok(&["put", notes_path, "--rev", &revision], SAVED));
        let saved: Vec<&str> = saved.split_whitespace().collect();
        let after = out(&world.scry_ok(&["stat", notes_path], ""));
        let after: Vec<&str> = after.split_whitespace().collect();
        let save = json!([saved[1], after[1], after[2]]);
        let stale = world.scry(&["put", notes_path, "--rev", &revision], "stale\n");
        let missing = world.scry(&["stat", work.join("missing.txt").to_str().unwrap()], "");

        let again = Attach::new(world, &session);
        screens.push(("reattached", again.wait_for("hello twice", |s| hellos(s) >= 2)));
        again.detach();
        let line = |listed: &str| {
            listed
                .lines()
                .find(|line| line.starts_with(&session))
                .unwrap()
                .split('\t')
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let listed = line(&out(&world.scry_ok(&["ls"], "")));
        let ended = world.scry(&["end", &session, "--rev", &listed[1]], "");
        assert_eq!(code(&ended), 0, "{}", err(&ended));
        let end = line(&out(&world.scry_ok(&["ls"], "")))[2].clone();

        ScryObservations {
            version: word_after("protocol"),
            workspace: word_after("workspace"),
            roots,
            created: !session.is_empty(),
            screens,
            detached,
            notices: notices.trim().to_string(),
            stat: Value::Object(stat),
            read,
            save,
            stale: (code(&stale), err(&stale)),
            missing: (code(&missing), err(&missing)),
            end,
        }
    }

    /// A value's text: a string as it is, anything else as JSON.
    fn text(value: &Value) -> String {
        value.as_str().map_or_else(|| value.to_string(), str::to_string)
    }

    #[test]
    fn a04_the_typescript_light_client_observes_what_scry_does() {
        let Some(node) = node("a04_the_typescript_light_client_observes_what_scry_does") else {
            return;
        };
        let nodes = Nodes::start();
        let work = nodes.root("a04");
        std::fs::write(work.join("fixture.sh"), FIXTURE).unwrap();
        std::fs::write(work.join("notes.txt"), NOTES).unwrap();
        let observations = nodes.world.root.join("a04-out");
        std::fs::create_dir(&observations).unwrap();
        nodes.run(
            &node,
            "light-client/a04.ts",
            &[("SCRYNE_ROOT", work.as_os_str()), ("A04_OUT", observations.as_os_str())],
        );

        let mut ts = BTreeMap::new();
        let mut failed = Vec::new();
        for line in std::fs::read_to_string(observations.join("observations.jsonl")).unwrap().lines() {
            let observation: Value = serde_json::from_str(line).unwrap();
            let step = text(&observation["step"]);
            if observation.get("failed").is_some() {
                failed.push(line.to_string());
            }
            let key = if step == "screen" || step == "error" {
                let which = observation.get("phase").filter(|phase| !phase.is_null()).unwrap_or(&observation["case"]);
                format!("{step}:{}", text(which))
            } else {
                step
            };
            ts.insert(key, observation);
        }
        assert!(failed.is_empty(), "the TypeScript client's steps failed:\n{}", failed.join("\n"));
        let ts = |key: &str| ts.get(key).cloned().unwrap_or(Value::Null);
        let sc = scry_a04(&nodes.world, &work);

        let initialize = &ts("initialize");
        let mut pairs: Vec<(String, Value, Value)> = vec![
            (
                "initialize: protocol and workspace".into(),
                json!([
                    format!("{}.{}", text(&initialize["version"]["major"]), text(&initialize["version"]["minor"])),
                    initialize["workspaceId"]
                ]),
                json!([sc.version, sc.workspace]),
            ),
            (
                "sync: roots".into(),
                {
                    let mut roots: Vec<String> =
                        ts("sync")["roots"].as_array().into_iter().flatten().map(text).collect();
                    roots.sort();
                    json!(roots)
                },
                json!(sc.roots),
            ),
            ("create: a session".into(), json!(ts("create")["operationState"] == "succeeded"), json!(sc.created)),
        ];
        for (phase, screen) in &sc.screens {
            let t = ts(&format!("screen:{phase}"));
            pairs.push((format!("screen {phase}: rows"), t["rows"].clone(), json!(screen.rows)));
            pairs.push((format!("screen {phase}: cursor"), t["cursor"].clone(), screen.cursor.clone()));
            pairs.push((
                format!("screen {phase}: row 0 text and attributes"),
                json!(ts_runs(&t["runs0"])),
                json!(merged(screen.runs0.clone())),
            ));
        }
        let stat = ts("stat");
        let ts_stat: serde_json::Map<String, Value> = sc
            .stat
            .as_object()
            .unwrap()
            .keys()
            .map(|key| (key.clone(), stat.get(key).cloned().unwrap_or(Value::Null)))
            .collect();
        let read = ts("read");
        let save = ts("save");
        let stale = ts("staleSave");
        pairs.extend([
            (
                "input: no byte refused or uncertain".into(),
                json!([ts("input")["refused"], 0]),
                json!([if sc.notices.is_empty() { "0" } else { sc.notices.as_str() }, sc.detached]),
            ),
            ("stat".into(), Value::Object(ts_stat), sc.stat.clone()),
            ("read".into(), json!({"length": read["length"], "sha256": read["sha256"], "text": read["text"]}), sc.read),
            ("save: effect, length, sha256".into(), json!([save["effect"], save["length"], save["sha256"]]), sc.save),
            (
                "stale save: a conflict, nothing written".into(),
                json!([stale["kind"], stale["disposition"]]),
                json!([if sc.stale.0 == 1 && sc.stale.1.contains("conflict") { "conflict" } else { "?" }, "none"]),
            ),
            (
                "missing file: notFound, no effect".into(),
                ts("error:missingFile")["kind"].clone(),
                json!(if sc.missing.0 == 1 && sc.missing.1.contains("No such file") { "notFound" } else { "?" }),
            ),
            (
                "end: the session exited".into(),
                ts("end")["state"].clone(),
                json!(if sc.end.starts_with("exited") { "exited" } else { sc.end.as_str() }),
            ),
        ]);

        let mut report = Vec::new();
        let mut differ = 0;
        for (name, t, s) in &pairs {
            if t == s {
                report.push(format!("same\t{name}"));
            } else {
                differ += 1;
                report.push(format!("DIFFERS\t{name}\n\tts:   {t}\n\tscry: {s}"));
            }
        }
        report.push("TypeScript only (scry cannot express it):".into());
        for key in ["error:unknownMethod", "error:unknownField", "reconnect", "lookup"] {
            let mut observation = ts(key);
            if let Some(object) = observation.as_object_mut() {
                object.remove("step");
            }
            report.push(format!("\t{key}: {observation}"));
        }
        report.push(format!("\ttitle: {} (scry attach does not show the title)", ts("screen:initial")["title"]));
        let report = report.join("\n");
        println!("{report}");
        assert_eq!(differ, 0, "the TypeScript client and scry differ:\n{report}");
    }

    #[test]
    fn scry_screens_parse_into_rows_runs_and_the_cursor() {
        let drawn = "old\x1b[?25l\x1b[1;1H\x1b[0mplain \x1b[0;1;38;5;1mbold-red\x1b[0m \x1b[0;38;2;10;20;30mrgb\x1b[0m   \
                     \x1b[2;1H\x1b[0mline two  \x1b[3;1H\x1b[0m   \x1b[0m\x1b[J\x1b[2;5H\x1b[?25h";
        let screen = last_screen(drawn);
        assert_eq!(screen.rows, ["plain bold-red rgb", "line two"]);
        assert_eq!(screen.cursor, json!({"row": 1, "col": 4}));
        assert_eq!(
            merged(screen.runs0),
            [
                ("plain ".to_string(), Value::Null, 0),
                ("bold-red".to_string(), json!(1), 1),
                (" ".to_string(), Value::Null, 0),
                ("rgb".to_string(), json!("#0a141e"), 0),
            ]
        );
        let ts = json!([
            {"text": "plain ", "n": 6, "fg": null, "flags": null},
            {"text": "bold-red", "n": 8, "fg": 1, "flags": 1},
            {"text": null, "n": 1, "fg": null, "flags": 0},
            {"text": "rgb", "n": 3, "fg": "#0a141e", "flags": null},
            {"text": null, "n": 60, "fg": null, "flags": null},
        ]);
        assert_eq!(ts_runs(&ts), merged(last_screen(drawn).runs0));
    }
}
