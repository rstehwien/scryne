# Getting started with Scryne

This guide takes you from a checkout to agents working on your own projects,
on this machine and on others. It stays short: where Scry's own screens
explain something (an empty workspace, a dialog, a refusal), it points you
there. Every `scry` and `scryned` command line here is checked against the
programs' argument parsers by `app/integration-tests/tests/docs.rs`.

`scryned` is the daemon. It owns one workspace on its machine: the projects,
agents and shells there, which keep running while no client is connected.
`scry` is the client: `scry` alone is the terminal UI, and with a command,
such as `scry version`, the command line (`scry --help` lists them). One
`scry` shows the workspaces of every connection profile you have made.

## Install

You need a checkout of this repository, Git, and Rust stable 1.96 or newer
(from rustup). On Linux and macOS:

```sh
scripts/install.sh
```

On Windows, see [Windows](#windows). The script builds `scry` and `scryned`
in release mode and installs both into `~/.local/bin`. `--prefix` names
another directory:

```sh
scripts/install.sh --prefix ~/bin
```

`--only scry` builds and installs just the client, and `--only scryned` just
the daemon, as for a machine that only runs your sessions. The other program,
if it is there, is left as it was.

It prints the installed versions and the protocol version both speak, and
says when the directory is not on your `PATH`. `scry version` prints the
same later, with the running daemon's version.

To update, pull and run the script again. It always installs both programs
together and keeps no older copies. A daemon that is already running keeps
running with its agents and shells, on its old version:

- When it speaks the same protocol, the script says a newer `scryned` is
  installed and suggests retiring the old daemon, which lets it exit once
  its sessions end; the next `scry` starts the new one.
- When it speaks another protocol, the new `scry` cannot reach it. The
  script suggests retiring it, or stopping it, which ends its sessions now:

```sh
scry daemon inspect     # prints its revision
scry daemon retire --rev Hk2pQ9xVtA7mWc3LsE0bNg
scry ls                 # its running sessions, each to confirm by ID:
scry daemon stop --rev Hk2pQ9xVtA7mWc3LsE0bNg --session q3T9vX2mKpL0aB7cD4eF1g
```

## The daemon

You need not start the daemon yourself: when this machine's daemon is not
running, `scry` starts it, and its status line says `Started scryned on this
machine`. It never starts a daemon on another machine.

To have it start at login instead:

```sh
scryned service install
scryned service status
```

- On Linux it is a systemd user unit, `~/.config/systemd/user/scryned.service`,
  restarted if it fails. A user unit runs only while you are logged in, unless
  linger is on; when it is off, `install` suggests `loginctl enable-linger`
  and leaves it to you.
- On macOS it is a launchd agent,
  `~/Library/LaunchAgents/com.scryne.scryned.plist`, restarted if it fails.
- On Windows it is a logon task; see [Windows](#windows).

`install` also starts the daemon now, unless one is already running, in
which case the service takes over at the next login. `scryned service
uninstall` removes it again. `scryned start` starts a daemon by hand.

## First start

Run `scry` in a terminal. (With its output piped, it prints its help
instead.)

The first start asks two things in one dialog. Pick the row whose glyphs
each fill one cell with the bars in line: `nerd` needs a Nerd Font such as
`JetBrainsMono Nerd Font Mono`, `unicode` any good font, and `ascii` works
everywhere. Below it a small picture is drawn with the graphics protocol
Scry detected: answer whether it shows. Does not show turns inline images
off; About turns them on again. Help › Glyph check asks both again.

If your terminal lacks the kitty keyboard protocol, a notice names the keys
that will not arrive (Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and
Shift+Enter). It shows once per terminal program; Help › About keeps it and
says what to press instead. Ghostty, kitty, WezTerm and iTerm2 send every key.
In tmux, set `extended-keys on`, `set-clipboard on` and `allow-passthrough
on`, as the [README](../README.md#recommended-setup) shows.

Then the Projects navigator opens on `No workspaces.` Its empty state offers
Connect to this machine, which starts this machine's daemon and connects to
it in one step, and Add workspace… for a daemon elsewhere. From there each
empty state says what comes next.

You need to remember three keys. F1 or Ctrl+P opens the command palette,
which finds every command by name. Ctrl+K opens the command menus, and each
menu row shows its key: Ctrl+K a n is New agent here, for example. Ctrl+Q
quits. Help › Keyboard shortcuts lists every command and its keys. A right
click, or Shift+F10 on what is selected, opens its menu.

## Agents and shells

The daemon looks on its login `PATH` for the agents and shells of its
built-in catalog: Claude Code, Codex, GitHub Copilot CLI, OpenCode, Aider,
Goose and others, and Bash, Zsh, Fish, Nushell and PowerShell. Each one found
is a detected profile. With a project selected, New agent here (Ctrl+K a n)
lists the agents and New shell here (Ctrl+K a t) the shells, each with the
program it found. Agents keep their own sign-in, models and settings.

An agent installed after the daemon started is not listed until it looks
again: Agents › Detect profiles (Ctrl+K a d), or

```sh
scry profiles --detect
```

`scry profiles` lists the profiles with where each comes from.

To pin a profile, or add your own, edit the daemon's `settings.toml`: right
click the workspace's band › Edit workspace settings… (Ctrl+K p s). It opens
in Scry (a new file has every key commented out, as an example), and a
save applies at once. A profile whose ID is a catalog entry's replaces the detected one
whole, so the copy you pin keeps its command and resume rules as you set
them. In New agent here, a profile's menu › Copy settings entry gives you
the detected entry to start from. A profile of your own:

```toml
[profiles.claude-plan]
name = "Claude (plan)"
kind = "agent"
command = "claude --permission-mode plan"
agent = true
restore = "resume"
resumeLatest = "claude --continue"
```

`command` is typed into your login shell in the project's folder, so your
shell's `PATH` and aliases apply. When the workspace has no profile at all,
New agent here says so and offers Edit workspace settings… and Detect
profiles.

## Watch rules

An agent that reports its own state marks its row and Attention by itself.
For anything else, such as a tunnel or VPN script that stops to ask for a
password or to show a sign-in link, a profile's watch rules read its output.
A rule's `pattern` is a regular expression matched against each output line;
a match sets `status` until you type a line break, or a line matches
`until`. This `tunnel` profile raises Needs auth on a password or passcode
prompt, and Needs input on a sign-in URL:

```toml
[profiles.tunnel]
name = "Work tunnel"
kind = "command"
command = "~/bin/work-tunnel.sh"

[[profiles.tunnel.watch]]
label = "Tunnel password"
pattern = '(?i)(password|passcode)[^:]*:\s*$'
status = "needsAuth"

[[profiles.tunnel.watch]]
label = "Tunnel sign-in"
pattern = 'https://\S+'
status = "needsInput"
until = '(?i)\b(connected|authenticated)\b'
```

It is not an agent, so New shell here lists it. A script can also report its
state itself, with `scry report blocked` and the like (inside a session
`SCRYNE_SESSION_ID` names it), or by writing an OSC 7501 report to its
terminal:

```sh
scry report blocked --kind auth --app tunnel --message "VPN passcode"
scry report clear
printf '\033]7501;state=blocked:kind=auth:app=tunnel\033\\'
```

A report is `idle`, `working`, `blocked` (with `--kind` `permission`,
`question` or `auth`), `done`, `error` or `clear`. While a script reports,
watch rules give way to it for 30 minutes.

## Projects

A project is a name for one or more folders on a workspace's host, and the
agents and shells working in them. A connected workspace with none offers
New project… (Ctrl+K p p): give it a name and a folder, which Tab completes
anywhere on that host; `~` is that host's home. Add folder… (Ctrl+K p d)
adds another folder to the selected project. Each project lists its agents,
shells and files, with the Git branch and changes of each repository in it.
Projects belong to the workspace, so every client of it sees them.

## Remote workspaces

A workspace on another machine or in a container is its own daemon with its
own projects. Install `scry` and `scryned` there too. Then, from this
machine, make a connection profile for it, either with Projects › Add
workspace… (Ctrl+K p n), which asks for the same, or on the command line:

```sh
scry login build-box --ssh me@build-box
scry login --podman dev
scry login --docker dev
scry login desk --url wss://desk.example.ts.net:7701/rpc --workspace aZ4kP0vR8sT2wX6yB1cD3e --pin sha256:4be1a1b1bbf4f9a5f3e0e2d6c8b7a9c1d2e3f405162738495a6b7c8d9e0f1a2b
```

- `--ssh` runs `scry` on that host over `ssh` once to start its daemon if
  none runs and mint a token, then connects through `ssh` each time. When
  `scry` is not on the `PATH` of a non-interactive `ssh` session there, name
  it, as in `--remote-scry .local/bin/scry`. `ssh` asks its own questions
  (a password, a new host key) in your terminal.
- `--podman` and `--docker` reach a daemon in a running container through
  `exec`; `scripts/scryned-container.sh` starts one.
- `--url` connects to a daemon's private WSS listener (`[[listeners]]` in
  its settings), trusting its key's pin or a CA. Its workspace ID and pin
  are `workspaceId` and `spkiSha256` in its `endpoint.json`, and its token
  secret comes from `scryned token new --label laptop` on its host, read
  from your terminal.

A profile is named after its destination, container or host unless you
name it first, as `build-box` above. `scry login` makes the new profile the
current one, so the next command, such as `scry ls`, goes to that
workspace; `scry use local` goes back to this machine's (`scry use
build-box` makes any profile current), and `--connection` picks one for one
command, as in `scry --connection build-box ls`.

Add workspace… puts the workspace in the navigator at once, with its own
band. A profile made on the command line shows in a running `scry` only at
its next start.

## Windows

Install from PowerShell, with Rust from rustup:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install.ps1
```

It installs `scry.exe` and `scryned.exe` into `%USERPROFILE%\.local\bin`
(`-Prefix` names another directory; `-Only scry` or `-Only scryned` installs
just one). While a daemon is running, Windows will
not overwrite its program, so the script renames the running one to
`scryned.exe.old` beside the new one and deletes it at the next install.

`scryned service install` registers a Task Scheduler task, `scryned`, that
runs `scryned start` at your logon, with your normal rights, only while you
are logged on. Where registering it needs administrator rights, it writes a
`scryned` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
instead. Neither restarts a daemon that fails; the next `scry` starts it.

`scry` connects to the daemon on this machine as on any other, and to
daemons elsewhere over SSH with the OpenSSH client Windows includes, as in
[Remote workspaces](#remote-workspaces). Scry reads keys from the Windows
console, so every key arrives and no keyboard notice shows.

## Files

| What | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Daemon settings, `settings.toml` | `~/.config/scryned/` | `~/.config/scryned/` | `%APPDATA%\scryned\` |
| Daemon state: workspace identity, projects, tokens and the log, `scryned.log` | `~/.local/state/scryned/` | `~/Library/Application Support/scryned/` | `%LOCALAPPDATA%\scryned\` |
| Daemon descriptor, `endpoint.json` | `run/` in its state | `run/` in its state | `run\` in its state |
| Scry's settings: connection profiles (`profiles.json`), `tui.toml`, `layouts.toml` and `themes/` | `~/.config/scryne/` | `~/Library/Application Support/scryne/` | `%APPDATA%\scryne\` |
| Scry's client state: `tui-state.toml`, drafts and scratches (`recovery/`), `scry edit`'s kept copies (`edits/`), pending operations | `~/.local/state/scryne/` | `~/Library/Application Support/scryne/` | `%LOCALAPPDATA%\scryne\` |

On Linux, `XDG_CONFIG_HOME` and `XDG_STATE_HOME` move these as usual, and
`XDG_CONFIG_HOME` moves the daemon's settings on macOS too. `SCRYNED_CONFIG`
names the daemon's settings file, `SCRYNED_STATE_DIR` its state and
`SCRYNED_RUNTIME_DIR` its descriptor's directory. `SCRYNE_CLIENT_DIR` puts
both of Scry's in one directory. Tokens are kept in the macOS Keychain and
the Windows Credential Manager, and on Linux in `secrets.json` in the client
state; `SCRYNE_CREDENTIAL_STORE=file` uses that file everywhere.

## Recovery

Agents and shells run in the daemon, not in Scry, so:

- **Scry crashes or you quit.** Agents and shells keep running. Every
  document you are editing, and every scratch, is saved to Scry's
  `recovery/` at most two seconds behind your typing, and comes back at the
  next start, unsaved changes included. A second `scry` on the same machine
  opens documents read only, and says why.
- **The connection is lost.** The workspace's band shows it stale with the
  error and a retry countdown; its agents and shells keep running on the
  daemon. Keep editing: drafts stay here, and a save whose answer was lost
  is checked when the connection comes back. Projects › Reconnect workspace
  (Ctrl+K p r) retries now.
- **The daemon restarts.** A daemon that is stopped or crashes ends its
  processes (retiring it waits for them to end), and its agents and shells
  show `○ lost`. A machine that crashes or reboots does the same. Nothing
  starts again by itself: the tab of a lost one offers Resume (Enter) and
  Remove, as Agents › Resume agent or shell (Ctrl+K a u) and Remove agent or
  shell do. Resume starts it again by its profile's resume rule, which
  continues an agent's conversation where its CLI supports that, and the new
  one replaces the lost one. Agents › Resume all lost agents and shells
  (Ctrl+K a l, or the tab's Resume all button) does so for every one in the
  connected workspaces, except an agent whose conversation another already
  continues. Projects and settings are kept. On Linux and macOS, the service that
  `scryned service install` sets up restarts a daemon that fails; otherwise
  the next `scry`, or Reconnect, starts it.
