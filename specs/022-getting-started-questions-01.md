# 022-getting-started questions 01

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Install and update

Checked: `app/README.md` (build instructions only); `scryned --help`
(`serve`, `start`, `token`, `version`; no service command); `scry daemon`
(`stop` ends sessions, `retire` waits for them); exact protocol matching
(`docs/tui-design.md`, client state section).

1. How are the programs installed?

   **Recommendation:** install scripts that build from the checkout and copy
   both programs into `~/.local/bin` (or `--prefix`). You build from source
   on every machine; packages (Homebrew, `.deb`, a Windows installer) wait
   until someone else installs Scryne. If wrong: `cargo install --path` for
   each crate, documented in the guide, and no script.

   > Decision: accept recommendation.  We should eventually support the common install where someone uses curl and executes a script to install like `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`  Eventually we might have regular installers.  For now I'll likely pull down the project and should be able to install from there.

2. How do you update while agents are running in the old daemon?

   **Recommendation:** the script installs the new programs and leaves the
   old daemon running; when the protocol differs, it names `scry daemon
   retire` (exit once sessions end) and `scry daemon stop`. Live hand-over of
   running sessions to a new daemon is out; it would need a protocol for
   passing terminals between processes. If wrong: a later spec designs
   hand-over, and until then updates wait for a quiet moment.

   > Decision: accept recommendation

3. Can an old `scry` stay installed beside a new one for an old daemon?

   **Recommendation:** no; exact matching already decides one version of
   each at a time. During `retire`, the old daemon's sessions are reached
   with the old binaries only if you kept them yourself. If wrong: the
   scripts keep versioned copies (`scry-0.2`) and `scry` picks the one
   matching each daemon.

   > Decision: accept recommendation.  The applications (scry and scryned) should be versioned separately from the protocol so you can make bug fixes in one without having to upgrade both.  Its the protocol version that must match exactly for the client and server.  Practically speaking now I'll be installing both at the same time on any change.  I'm not sure about the scryned protocol and bug fixes though... if a bug is fixed in scryned we really want to encourage people to get the latest bug fixed version.  Maybe the scryned version and protocol version are the same but we allow bug fixes in a client without forcing a scryned update.

## Starting the daemon

Checked: 013's platform notes (systemd user units, `systemd-run`, launchd
rows in `docs/platform-testing.md`); `scry tui --help` ("never starts a
daemon"); `scry login` (starts the local daemon when none runs).

4. Does `scryned` get `service install`?

   **Recommendation:** yes on Linux (systemd user unit with
   `loginctl enable-linger` suggested, not run) and macOS (launchd agent);
   Windows starts on demand only, since it is a games machine for you. If
   wrong: the guide shows the unit and plist to write by hand.

   > Decision: accept recommendation.  Windows should eventually be a first class citizen.  I use it as a game machine but others use it for real development.  If easy to make scryned run as a windows service now, do so. If not easy, add a todo.

5. Does `scry tui` start the local daemon when it is not running?

   **Recommendation:** yes, for the local route only, as `scry login`
   already does, with a status-line note. Starting `scry tui` after a reboot
   then just works. Remote daemons are never started. If wrong: the empty
   state shows Start local daemon as a button instead.

   > Decision: accept recommendation
   > Question: what does `scry` by itself do?  I imagine that many would expect `scry` to launch the TUI by default.

## Terminal checks

Checked: [014 questions 03](014-tui-prototype-questions-03.md) 6–8 (the
keyboard notice, the recommended setup and the image check: decided);
`tui/mod.rs` (the unprobed kitty push; graphics detection waits up to 1 s).

6. Is the keyboard notice shown once per terminal program or once ever?

   **Recommendation:** once per terminal program, keyed by `TERM_PROGRAM`
   (or `TERM` when unset), so trying Scry in a second terminal still warns.
   If wrong: once ever, and a second terminal's gaps go unexplained.

   > Decision: accept recommendation

7. Does `REPORT_ALTERNATE_KEYS` stay on when the user turns off
   disambiguation?

   **Recommendation:** no; `[keyboard] disambiguate = false` turns off both
   flags, keeping one switch. If wrong: a second setting.

   > Decision: accept recommendation

## The guide

Checked: `docs/tui-walkthrough.md` (sandbox scenarios); `TODO.md` item 4
Getting started.

8. Is the guide checked by a test?

   **Recommendation:** yes, lightly: a test parses every `scry` and
   `scryned` command line in the guide and README with the programs' own
   argument parsers, so renamed commands fail CI. Running the guide end to
   end is the walkthrough's job. If wrong: the guide can drift silently.

   > Decision: accept recommendation

9. Does the guide cover Windows?

   **Recommendation:** yes for `scry` connecting to a daemon (local or over
   SSH), with install by `install.ps1`; daemon services on Windows are out.
   If wrong: the guide is Linux and macOS only, and Windows users read the
   platform notes.

   > Decision: accept recommendation

10. Does the guide show watch rules?

    **Recommendation:** yes, with a worked example: a `tunnel` profile whose
    `command` starts a tunnel script, and rules that raise Needs auth on a
    password or passcode prompt and Needs input on a sign-in URL. The daemon
    already matches these (`WatchRule` in the protocol reference), but
    nothing in the UI or docs shows the feature exists. A script can also
    report attention itself with `scry report` or OSC 7501; the guide names
    both. If wrong: watch rules stay documented only in the protocol
    reference.

    > Decision: accept recommendation
