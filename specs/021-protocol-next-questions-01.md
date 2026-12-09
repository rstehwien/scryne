# 021-protocol-next questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Scope

Checked: `docs/scryned-protocol-next.md` (exact version, resize admission,
detected profiles, Git program, `host.open`: all accepted contract text);
the [014 handoff](014-tui-prototype-plan.md#handoff) table of what the TUI
needs from each; `TODO.md` Protocol-next; `docs/scryned-protocol.md`
(`root.add` takes a typed path; `file.list` stays inside roots).

1. Does protocol 0.3 take all five next-contract items in one cycle?

   **Recommendation:** yes. The exact-version rule says every change bumps
   the version and both programs update together, so five small bumps would
   cost five coordinated updates; together they are one. Detected profiles
   and Git resolution matter most for daily use (macOS daemons started by
   `launchd` have a short `PATH`). If wrong: name the items that wait; they
   cost another version bump later.

   > Decision: accept recommendation

2. Does 0.3 add `host.listFolders` for completing folder paths outside roots?

   **Recommendation:** yes: Add folder… and New project… otherwise complete
   only inside folders already registered, and a new checkout elsewhere is
   typed blind. It lists folder names only, under the daemon user's own
   permissions, which a token holder can already reach with a shell. If
   wrong: paths outside roots are typed without completion.

   > Decision: accept recommendation

3. Is OSC 26 (the proposed terminal agent protocol) in 0.3?

   **Recommendation:** no; it is not stable. It stays a watch item in
   `TODO.md`. If wrong: attention maps its states in this cycle and may
   follow a moving draft.

   > Decision: accept recommendation

## Detected profiles

Checked: `docs/scryned-protocol.md` `profile` row and `profiles` default
(one `shell`); `profile.probe`'s login-shell lookup.

4. Which agents are in the built-in catalog?

   **Recommendation:** Claude Code (`claude`), Codex (`codex`), Gemini CLI
   (`gemini`), Aider (`aider`) and opencode (`opencode`), with the resume
   flags each documents, checked against each CLI's current `--help` when
   implemented. You use Claude Code and Codex daily; the others cost a row
   each. If wrong: name the ones to add or drop.

   > Decision: Claude Code (`claude`), Codex (`codex`), Antigravity CLI (`agy`, which replaced Gemini CLI `gemini`), GitHub Copilot CLI (`copilot`), Cursor CLI (`agent`, alias `cursor-agent`), Amp (`amp`), Factory Droid (`droid`), DeepSeek Harness (`dsh`), Qwen Code (`qwen`), Kimi Code CLI (`kimi`), AWS Kiro CLI (`kiro-cli`, alias `kiro`), Kilo CLI (`kilo`), Cline CLI (`cline`), OpenCode (`opencode`), Crush (`crush`), Goose (`goose`), Hermes Agent (`hermes`), pi (`pi`) and Aider (`aider`), with the resume flags each documents, checked against each CLI's current `--help` when implemented.  I personally use claude, codex, agy, and copilot regularly but have wanted to use pi more.  There are more out there I'm sure so people should be able to edit the list to add more.


5. Does the default `shell` settings profile stay when shells are detected?

   **Recommendation:** no: the daemon's default settings no longer define
   `shell`; the detected login shell (`$SHELL` on Unix, PowerShell on
   Windows) takes ID `shell`, so existing references keep working. If wrong:
   New shell lists both `Shell` and the detected shells, one of them twice.

   > Decision: accept recommendation

## Host open and resize

Checked: `tui/host.rs` (local Open and Show today, disabled for remote
workspaces); `tui/terminal.rs` (a refused resize is kept and sent with the
next keys typed).

6. Does a local workspace use `host.open` too?

   **Recommendation:** yes, one path for every workspace: the daemon on this
   machine opens with this machine's desktop. `scry tui`'s own opener code
   is removed. A local daemon started as a service before login may lack the
   display variables; it then reports `no-desktop`, which names the fix. If
   wrong: local workspaces keep the client-side opener and two paths stay.

   > Decision: accept recommendation

7. Do CI's macOS and Windows runners run the real opener test?

   **Recommendation:** yes, with `SCRYNE_TEST_REAL_OPENER=1`: they are
   disposable and have a desktop session, so Show in file manager and Open
   of a `.txt` file can be checked there. Linux runners have no desktop; that
   check stays By hand. If wrong: every real opener check is By hand.

   > Decision: accept recommendation

8. When a resize is refused, what does the view show?

   **Recommendation:** the canonical screen padded or scrolled, with a status
   note `Sized by another client · Take control`; no automatic retry. This
   replaces today's "kept and sent with the next keys" rule. If wrong: keep
   today's deferred resize alongside admission.

   > Decision: accept recommendation

## Settings format

Checked: `docs/scryned-protocol.md` (daemon settings are `settings.jsonc`,
inherited from spec 001's editor-style settings); `docs/tui-design.md` (the
client's `tui.toml` and `layouts.toml` are TOML by decision);
`scryned/src/settings.rs` (a JSONC stripper in front of the JSON parser).

9. Do the daemon's settings move to TOML in 0.3?

   **Recommendation:** yes, as `settings.toml`, so every file a user edits is
   TOML; 0.3 already changes the settings (`profileDetection`, `git.path`)
   and the guide (022) is about to document them. No conversion of an old
   `settings.jsonc`: no deployment depends on one, so the daemon only
   reports that it found and ignored it. If wrong: settings stay JSONC and
   users edit two formats.

   > Decision: move to `settings.toml`. scryned and scry have had no real use
   > beyond integration tests and manual testing, so the breaking change
   > needs no handling of an old `settings.jsonc`.
