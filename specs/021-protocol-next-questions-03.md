# 021-protocol-next questions 03

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

## Editing a workspace's daemon settings

Raised by the owner under [questions 02](021-protocol-next-questions-02.md) 4.

Checked: `docs/scryned-protocol.md` (the daemon settings file is
`~/.config/scryned/settings.jsonc` or `%APPDATA%\scryned\settings.jsonc`, under
the `scryned` namespace, and "neither component rewrites the other's settings";
`daemon.settings` returns the effective settings, without the file's path or
text; `event.settingsChanged` is declared "after a reload");
[016 spec](016-file-operations-spec.md) Daemon operations 2 and the protocol's file
methods (every file request lies inside a registered root, and no root covers
the daemon's configuration directory); `docs/tui-design.md` Configuration
editing (Open configuration and Reload configuration are for the client's own
TOML files only, and "must not be resolved against the currently focused remote
workspace"); [018](018-navigator-spec.md) Structure 3,
[019](019-arrangement-spec.md) Contents 3 (a no-profile dialog shows "the
settings file's path on the workspace's host", which no method reports),
[020](020-editing-spec.md) and [022](022-getting-started-spec.md) (its guide
tells the user to edit `settings.toml` by hand); `app/crates/scryned/src/main.rs:71`
and `daemon.rs:219` (settings are read once at start; nothing reloads them and
nothing emits `event.settingsChanged`); `app/crates/scry/src/tui` (no command
opens any configuration file).

So today no client can edit a workspace's daemon settings. The only routes are
a shell on that workspace with an outside editor, or adding the daemon's
configuration directory as a project folder; either way the change applies only
after restarting `scryned`. The [021 spec](021-protocol-next-spec.md) Settings
file 1 says reload behavior is "unchanged", but there is none.

1. How does a client open and save a workspace daemon's settings?

   **Recommendation:** an Edit workspace settings… command, on a workspace
   band's context menu and in the palette, opens that daemon's `settings.toml`
   as a document in Source, with the same draft protection as any file. Two
   0.3 methods carry it: `daemon.settingsFile` (V) returns `{path, text,
   revision}` (a commented example when the file is missing), and
   `daemon.saveSettings` (mutation; `text`, `expectedRevision`) parses before
   writing. Invalid text fails `invalid` with line and column and leaves the
   file and running settings untouched; valid text is written atomically and
   applied. 019's no-profile dialog and Copy settings entry offer the
   command, and the dialog takes its path from `daemon.settingsFile`. 021 owns
   it, because it adds protocol methods and 0.3 is already a version bump.
   If wrong: the alternative is a daemon-made root over the configuration
   directory, edited with the ordinary `file.save`; that can write a file the
   daemon refuses at its next start, leaving a remote workspace unreachable
   until it is fixed over SSH. Leaving it to a shell keeps settings editing
   outside the client.

   > Decision: accept recommendation

2. When does the daemon apply a settings file changed outside the client?

   **Recommendation:** the daemon watches its settings file and reloads within
   five seconds of a change, as it does for its credential store. A valid file
   is applied and `event.settingsChanged` follows. An invalid one keeps the
   running settings, and `daemon.settings` reports the error with line and
   column, which `scry tui` shows on the workspace's band. Listeners and
   allowed origins take effect at the next start, and `daemon.settings` names
   any such setting waiting for it. 021 owns it: Settings file 1 and the
   acceptance tests already speak of reloading. If wrong: every hand edit
   needs a `scryned` restart, and detection and Git resolution run only at
   start and on `profile.detect`.

   > Decision: accept recommendation

## How to answer

Put `> Decision: accept recommendation` or your own answer under each
question, or `> Question:` for what you need first. An unanswered question
stays open and blocks the fold.
