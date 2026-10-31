# Spec 001-foundation: the Scryne app, its config and its launch profiles

## Goal

Scryne is a GPUI desktop app in `app/`. It reads the user's own launch profiles from a JSONC file and starts terminals, agents and programs from them, each with a stable session id. It builds on Linux and is ready for the owner to build on a Mac.

## Paths

| Item | Linux | macOS |
| --- | --- | --- |
| Config file | `$XDG_CONFIG_HOME/scryne/settings.jsonc`, default `~/.config/scryne/settings.jsonc` | same as Linux |
| State directory | `$XDG_STATE_HOME/scryne/`, default `~/.local/state/scryne/` | `~/Library/Application Support/scryne/` |
| Overrides | `$SCRYNE_CONFIG` (file), `$SCRYNE_STATE_DIR`, `$SCRYNE_LAYOUT` (layout file) | same |

## Requirements

### R1 App crate

1. `app/` is the crate `scryne` with the binary `scryne`. `prototypes/gpui-trial` is unchanged, and the local tag `gpui-trial-final` marks its last commit.
2. gpui-kit stays at `=0.8.1`. No Zed crates are used. Every new dependency is pinned with `=`.
3. `cargo test --lib` and the headless trial (`cargo run --features trial --bin trial`) pass. Trial checks that depend on a layout build their own panels. The trial's header lists its expected failures and every check it has removed.

### R2 Configuration

1. `settings.jsonc` is parsed with `serde_json_lenient` into typed structs with `deny_unknown_fields` and defaults. The `$schema` key is accepted.
2. The top-level keys are `version`, `folders`, `default_profile`, `profiles`, `terminal.shift_enter` and `scrub_parent_agent_env`. `profiles` is an ordered map, and every listing shows profiles in file order.
3. A load error reports the file, line, column and message.
4. The config is loaded at startup, when `settings.jsonc` is saved from a Scryne file panel, and on **Reload settings**.
5. A failed reload keeps the last good config and shows the error in a prompt. A failed startup load runs with no profiles and shows the same prompt.
6. `~` and `$VAR` are expanded in `program`, `shell`, `icon` paths and `folders`.
7. If `settings.jsonc` is missing at startup, Scryne writes it once from the embedded `assets/starter-settings.jsonc`. The file contains:
   - a `terminal` profile;
   - an agent profile for each of `claude`, `codex`, `copilot`, `pi` and `agy` for which `$SHELL -l -i -c 'command -v …'` prints an absolute path within 5 s.

   Scryne never writes the file again.
8. No profile name and no agent command line appears in `src/`, except in the starter template and tests.

### R3 Profiles

| Kind | Fields |
| --- | --- |
| Terminal | no `command` or `program`; optional `shell` |
| Agent | `command`, `agent: true`; optional `shell`, `resume`, `resume_fallback`, `resume_latest`, `resume_pick`, `restore` |
| Program | `command` with an optional `shell`, or `program`, which replaces the shell; optional `monitor`, `watch` |

Every kind also accepts `icon`, `label`, `color`, `area` (`center`, `bottom`, `left` or `right`) and `shift_enter`.

1. A load is rejected if:
   - a profile has both `command` and `program`, or has `shell` together with `program`;
   - `restore` is not `resume`, `ask` or `shell`;
   - a template uses a placeholder other than `{agent_session}`, `{cwd}` and `{session}`;
   - `default_profile` names a profile that does not exist.
2. Without `shell`, the shell is `$SHELL -l`. With `shell`, the given program and arguments are used as they are.
3. A `command` is written to the shell once the shell has produced output and then been quiet for 1 s, and at most 5 s after launch.
4. Placeholders are shell-quoted when substituted:
   - `{agent_session}` is a fresh UUID made at launch whenever the command contains it, and is stored with the session.
   - `{cwd}` is the session's start directory.
   - `{session}` is the Scryne session id.
5. A session keeps the resolved profile it started with, and that profile is persisted with the session.

### R4 Sessions

1. Each session has a UUID v4, persisted in the layout.
2. The child's environment gains `SCRYNE_SESSION_ID`, `SCRYNE_PROTOCOL=1`, `TERM_PROGRAM=scryne` and `TERM_PROGRAM_VERSION`.
3. When `CLAUDECODE` is set at startup, `main` removes each variable named in `scrub_parent_agent_env` before any thread starts. The default list is `config::DEFAULT_SCRUB`: what a Claude Code session or its host app exports to its children, including `CLAUDE_CODE_CHILD_SESSION`, and no owner setting such as `CLAUDE_EFFORT`.
4. Shift+Enter sends the profile's `shift_enter`. Without one, it sends `terminal.shift_enter`, which defaults to `ESC CR`.

### R5 macOS and languages

1. Built-in key bindings use `primary!`. Platform-specific code lives in per-OS modules.
2. `scripts/bundle-mac.sh` builds `Scryne.app` with `CFBundleIdentifier` `io.github.rstehwien.scryne`.
3. `scripts/mac-check.sh` builds the bundle, runs `cargo test --lib`, launches the app once and prints a checklist for manual checks.
4. `scripts/ptyprobe.py` runs a command in a PTY, answers the OSC 7501 query, and prints each OSC report with a timestamp.
5. Syntax highlighting adds gpui-kit's Java, TypeScript, JavaScript, Python, YAML, Go, HTML, CSS and Kotlin grammars to the existing ones.

## Acceptance criteria

- `cargo build`, `cargo test --lib` and the headless trial pass in `app/` on Linux.
- Unit tests cover:
  - config parsing in file order;
  - validation errors with their line;
  - path expansion;
  - starter-file generation from a fake PATH;
  - placeholder substitution and quoting;
  - the environment scrub list;
  - session ids that survive a layout round trip.
- `--session-id`, `--resume` and `--conversation` appear in `src/` only in tests.
