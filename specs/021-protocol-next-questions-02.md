# 021-protocol-next questions 02

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Agent marking

Checked: `app/crates/scryne-protocol/src/methods.rs` (`terminal.startAgent`
is declared; `TerminalCreate` has `agent: Option<bool>`);
`app/crates/scryned/src/server/dispatch.rs` (no arm for `TerminalStartAgent`,
so the fallback answers `unsupported`); `app/crates/scryned/src/terminals/calls.rs`
(a launch's `agent` flag overrides its profile's); `app/crates/scryne-status/src/status.rs`
(`start_agent`, written for the GPUI client's relaunch banner, now called
only by its own unit test); `app/crates/scry`, `app/crates/scryne-client`,
`app/integration-tests`, `app/node` (none send either);
[018 spec](018-navigator-spec.md) Structure 2.

1. Does 0.3 remove `terminal.startAgent`?

   It marks a running shell as an agent, which 018 rules out: a shell stays
   a shell. No daemon implements it and no client sends it.

   **Recommendation:** yes. 0.3 drops it from `scryne-protocol` and the
   protocol reference, and `scryne-status` drops `start_agent` and its test.
   Nothing replaces it: an agent starts from an agent profile through New
   agent (`terminal.create`) or Resume (`terminal.resume`). If wrong: the
   contract keeps a method that no daemon implements and that contradicts
   018.

   > Decision: accept recommendation

2. Does 0.3 remove `terminal.create`'s `agent` flag?

   With it, a launch by `argv` becomes an agent without any profile, and a
   launch from an agent profile can be made a shell. 018 says a session is
   an agent exactly when its profile is marked as one. Nothing sends the
   flag today.

   **Recommendation:** yes; a session is an agent exactly when its profile
   is marked as one, and an `argv` launch is a shell. If wrong: the flag
   stays as a second way to mark agents, which every client must then show
   consistently with 018's groups.

   > Decision: accept recommendation

## Adding to the catalog

Checked: `docs/scryned-protocol.md` (the `profiles` settings key and the
`profile` row: `kind` may be `agent`, plus an `agent` boolean; `profile.probe`
reports which profiles' programs exist); `app/crates/scryned/src/settings.rs`
(profiles are parsed whole; a missing field takes its default, so a partial
entry is a complete profile); `app/crates/scry/src/tui` (nothing calls
`profile.probe`); `docs/scryned-protocol-next.md` (detection never writes
settings; a same-ID settings profile replaces the detected one); [021
spec](021-protocol-next-spec.md) Detected launch profiles 1 and 5.

3. Can a settings entry take part in detection, either an added agent listed
   only where its program is found, or a partial entry changing one field
   of a catalog entry?

   Today a settings profile is always listed, found or not, and one with a
   catalog ID replaces that entry whole. The owner runs daemons on four
   machines; a settings file copied between them would list an agent on a
   machine that lacks it, and launching it would fail.

   **Recommendation:** no to both. A settings profile is listed whether or
   not its program is found, and one with a catalog ID replaces the entry
   whole; Copy settings entry gives the full entry to paste and edit. An
   agent missing from one machine is removed from that machine's settings.
   If wrong: settings gain a `detect = true` key (listed only when found)
   and catalog-ID entries merge field by field, which adds a lookup per
   settings profile and a merge rule to document.

   > Decision: accept recommendation

## Command names

Checked: the catalog in the [021 spec](021-protocol-next-spec.md); this
machine's `PATH` (`claude`, `codex`, `agy`, `opencode` and `pi` resolve;
`pi` to `~/.pi/agent/bin/pi`). The collisions below are other well-known
programs with the same name, not checked on any owner machine.

4. How does detection avoid an unrelated program with a catalog command's
   name?

   Several commands are common names: Cursor's `agent`; `pi`; `goose` (also
   a database migration tool); `hermes` (also the React Native JavaScript
   engine); `copilot` (also the AWS Copilot CLI); `amp` and `kilo` (also
   terminal text editors); `dsh` (also the distributed shell package);
   `kiro` (also the Kiro editor's launcher). Name-only detection would list
   such a program as an agent. Confirming identity by running `--help`
   means executing an unknown program at every daemon start.

   **Recommendation:** detection stays by name and never runs the program,
   with two rules. Cursor is detected only when `cursor-agent` is found too
   (its installer puts both on `PATH`; confirm with its install script
   during implementation), and Kiro by `kiro-cli` alone, dropping the
   `kiro` alias. `scry profiles` and Copy settings entry show a detected
   profile's resolved program path, so a wrong match is visible and
   `profileDetection.exclude` removes it. If wrong: a per-entry identity
   check (a resolved-path or `--help` pattern) is added, and its patterns
   need upkeep as CLIs change.

   > Decision: accept recommendation .  if an agent is erroneously detected, we should be able to edit the config by hand and fix that.
   > Question: From a client, can you easily edit the configuration of a workspace's scryned?  I remember saying that scry can edit its own config, but I don't recall ever making it easy to edit a workspace config.

## How to answer

Put `> Decision: accept recommendation` or your own answer under each
question, or `> Question:` for what you need first. An unanswered question
stays open and blocks the fold.
