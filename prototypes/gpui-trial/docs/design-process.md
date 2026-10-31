# GPUI design process

This records how the Scryne design on GPUI was reached: the designs that were drafted and scored, the trial fixes it started from, the options that were looked at and not taken, what was read and run as evidence, and how review changed the draft. The plan itself is [docs/design.md](../../../docs/design.md); section numbers below refer to it. Evidence labels ([read], [measured], [ran], [docs], [unverified], [proposal], [estimate]) mean what they mean there. The trial itself is recorded in [results](results.md).

## The three candidate designs

Three designs were drafted and scored out of 40 (fit, speed to daily use, growth without rework, soundness).

| Design | Score | One line |
| --- | --- | --- |
| **MVP** (fastest path) | 34 | Short phases on real seams; attention split across two panels. **Recommended backbone.** |
| **Inbox** (attention first) | 32 | Best match to "one place"; week-long phases and inotify from day one. |
| **Projects** (projects first) | 26 | Good roll-up ideas, but makes projects structural while the owner did not yet know what projects should be. |

Taken from the Inbox design: one Inbox panel, read vs resolved, stable ordering, the Changed files section, "since you looked" counts, viewed fingerprints, and the turn-scoped "N files changed" summary. Taken from the Projects design: a 1 s "seen" delay, no automatic relaunch of anything except an agent's own resume command, the Home project and a self-hiding rail for later, and a GNOME key-clash check.

Several Inbox instances, each with a section filter (section 2), replace the MVP design's separate Changes panel.

## Trial fixes after the owner's first use

The owner's three complaints are fixed in `d3086e9` [read]:

- **Close button:** one-panel groups use `PanelStyle::TabBar`, so the tab and its × always show.
- **Scrollbars:** `ScrollbarMode::Always`, with a stronger thumb.
- **Diff:** the Diff mode tab appears only when `git diff` finds changes; the diff runs on open, save, reload and activation.

The automated trial still passes 61 of 64 checks, with the same three expected failures. The owner has not yet tried the fixes in a real window.

## Markdown editor candidates

From the owner's pasted Google AI answer, each claim checked in the Markdown research. None is needed now that no rendered editor is planned:

| Candidate | Verified facts | Verdict |
| --- | --- | --- |
| `gpui-kit-markdown-editor` 0.1.1 | Exists (Apache-2.0); builds on `editor_host` [read]. Pins `gpui-pre =0.3.9`, so **does not resolve with gpui-kit 0.8.1** [ran]. Serializer rewrites to canonical Markdown; `set_source` clears undo [read] | Reference only |
| Markion | MIT; source-backed Visual Edit, byte-faithful by design [read]. On gpui 0.2.2, so a **second GPUI** in the graph [ran] | Reference only; the best written specification |
| Velotype | Apache-2.0; binary only; pins `=0.3.9`; canonical serializer [read] | Avoid |
| "gpui-kit's own WYSIWYG editor" | **False.** Block-editor PRs #3049 and #3566 closed unmerged; 0.8.1 has only the source `Editor` | — |
| zorite-editor 0.11.3 | MIT; resolves with gpui-kit 0.8.1 to one gpui-pre 0.3.10 [ran]. Live preview over a raw `String`. Obsidian-flavoured scanner, `$$` normalisation, table comment lines, needs CRLF handling [read] | Optional 1–2 day spike, later |

No candidate has been compiled. The `cargo check` runs were stopped by the /tmp quota and then by the permission policy [ran].

## Zed crates: research on the option not taken

The design keeps the licence facts that decide the question (every Zed crate above GPUI is GPL-3.0-or-later; linking one makes the binary GPL-3.0) in section 8. The rest of the research [read in research]:

- `gpui-pre` 0.3.10 is Zed's GPUI source at 08cbb88. One file differs in `gpui` (`action.rs`), and the wgpu backend is adapted to crates.io wgpu 30.0.1.
- Every crate with `editor`, `project` or `workspace` in its closure pulls in 90–112 Zed crates. Only `git`, `terminal` and `fs` are realistic as libraries.
- Mixing Zed crates with gpui-kit needs shim crates. Resolution was verified; compilation was not. A plain Cargo `[patch]` that renames the package silently does nothing [ran].

Zed's `git` crate (22 internal crates, also drives the CLI) is the only realistic candidate if the question is reopened.

## Git status: options not used

Not used: gitoxide 0.90 (no faster on one thread, slower pooled [measured]); Git's fsmonitor on Linux (not supported in git 2.53 [ran]).

## Configuration as code

**gpui-shell is not a configuration system** [read in research]. It is a QuickJS runtime for script-built *panels*, at milestone M0 ("not a stable interface"). Its default `webview` feature switches the whole app to GPUI Fast, so it would need `default-features = false`. The closest match to wezterm-style "configuration as code" is Lua through `mlua`, returning the same config struct.

**Later, configuration as code**, only if declarative config proves too limiting: external-command hooks first (Phase 3, any language); then Lua through `mlua`, where `scryne.lua` returns the same `ScryneConfig` plus `scryne.on("attention", fn)`; gpui-shell only for user-written panels, after it leaves M0.

## What was checked for this document

"This document" in this section means [docs/design.md](../../../docs/design.md).

**Read in the prototype at `d3086e9`:** `attention.rs`, `lib.rs`, `actions.rs`, `panels/mod.rs`, `sessions/terminal.rs` (`ShellSpec`, `Listener`, `WatchReader`, `LineWatcher`, `spawn_with_id`, `next_id`), `workspace/mod.rs` (`build_default_layout`, `area_name`, `on_toggle_explorer`, key bindings, dock sizes), `workspace/layout.rs` (`LayoutFile`), `panels/explorer/mod.rs` (`key`), `panels/terminal/mod.rs` (attention clearing), `panels/file/git.rs::diff_file`, `theme.rs` and `skin.rs` (`ScrollbarMode::Always`, `PanelStyle::TabBar`), `Cargo.toml` (edition 2024, tree-sitter features), and the `d3086e9` commit.

**Read in the cargo registry and system:** gpui-base 0.8.1 `dock/tab_group.rs` (`draggable`, `is_last_panel`); gpui-pre 0.3.10 `app.rs` (system notifications) and `window.rs` (`set_window_title`); gpui-pre-linux 0.3.10 Wayland `request_attention`; alacritty_terminal 0.26.0 `event_loop.rs` and `tty/unix.rs` (env handling); `/etc/profile.d/80-systemd-osc-context.sh` (emits OSC 3008). Presence of `schemars` 1.2.3, `serde_json_lenient` 0.2.4 and `libc`; `jsonc-parser` is absent.

**Ran on this machine:** `gsettings` for IBus and GNOME key bindings; `claude --help` (2.1.314); `codex resume --help` (0.147.0); `XDG_SESSION_TYPE`; `env` for the `CLAUDE_*` names a parent session exports.

**Checked after the second round:** gpui-pre-apple 0.3.10's `build.rs` does nothing unless the build host is macOS, and its `metal_renderer.rs` includes a file that script generates, so a cross-check from Linux cannot work; gpui-kit 0.8.1 already enables `runtime_shaders` [read]; the prototype binds Ctrl+Shift+T (Cmd+Shift+T on macOS) to `NewTerminal` [read: `workspace/mod.rs`].

**Checked after the owner's answers:** `command -v` for each agent (only `claude` and `codex` are installed at home); gpui-pre 0.3.10 ships a `gpui-pre-macos` backend that implements `show_system_notification`, and has `App::prompt_for_paths` and a `secondary` key modifier, but no dock badge API; the prototype already keeps the OSC 0/2 title as `osc_title` and uses it as the tab title; `KeyBinding::new` rejects `secondary-` while `KeyBinding::load` resolves it; macOS notifications are disabled outside an app bundle [all read].

**Taken from this round's research and review, with their own evidence:** all timings and watch counts, agent behaviour, licence counts, crate resolution, gpui-base `decorations.rs`, the OSC 3008 and OSC 7/133 shell run under `script`, and the 61/64 trial result after `d3086e9`.

**Not done:** nothing was built or run in Scryne for the design. All module names, keys, thresholds and estimates are proposals.

## Review notes

The draft was revised against a critique. Every critique fix was applied. These were adjusted:

- **A1 (Markdown).** The critique says the draft overrode a recorded owner decision. [decisions](../../../docs/decisions.md) also records that the owner accepted source plus preview to trial GPUI, so the requirement was relaxed, not overridden. The fix was still applied: it became question 1, which the owner has since answered (section 12, Owner decisions).
- **B1 (environment).** Applied: scrub at startup, only when started with `CLAUDECODE` set, no wildcard. The critique's three-name list is kept as the minimum, but a parent Claude Code session here exports about 30 `CLAUDE_*` names, including its session id [ran]. Phase 0 checks which matter and makes the list configurable.
- **B13 (Inbox width).** The critique offered three options. The design picks a 340 px left dock plus a truncation order, keeping one-line rows and `uniform_list`.
- **D3 (Shift+Enter).** Applied with `ESC CR` as default, but marked [unverified] and tested against LF (Zed's choice) in Phase 0.
- **D4 (directory move).** Done in Phase 1c, the first point after Phase 1. (Later changed when the docs were reorganized: Phase 0 now copies the prototype into a new `app/` directory and leaves `prototypes/gpui-trial` as the trial record.)
- **B3 (Codex hooks).** The research snippet has no `Interrupt`; the critique adds it. Included, with a 1 s timeout.

**After the owner's answers**, the revision was checked by two independent reviewers, one for fidelity to the answers and one for technical claims. All 17 findings were applied. The main corrections: bash ignores `--rcfile` in a login shell, and the first zsh `ZDOTDIR` plan would have skipped either Scryne's hooks or the owner's `~/.zprofile`; `secondary-` in a default binding would panic; macOS notifications need an app bundle; Scryne's session UUID is no longer reused as Claude's conversation id; `codex resume --last` cannot restore two sessions in one directory; the socket and the fsmonitor note now cover macOS.
