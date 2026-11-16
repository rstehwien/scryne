# Scryne app

Scryne's desktop app, in Rust. It started as a copy of the
[GPUI component trial](../prototypes/gpui-trial/README.md), which stays as the
trial record; its results are in
[results.md](../prototypes/gpui-trial/docs/results.md). The design and the
phased plan are in [docs/design.md](../docs/design.md).

Stack:

- [GPUI Kit](https://gpui-kit.com) 0.8.1 (Longbridge's library, formerly
  gpui-component) for the dock, editor, Markdown view, diff view, and controls. It
  pins `gpui-pre` 0.3.10, a weekly crates.io snapshot of Zed's GPUI.
- `alacritty_terminal` 0.26 for terminal state, with a custom GPUI element for
  rendering and input. Sessions and their PTYs run in `scryned`, the per-user
  daemon in `crates/scryned` (spec 011), so they outlive the UI.

The headless trial (below) checks:

- moving panels between tab groups, splits, and the collapsible bottom "Utilities"
  area;
- collapsing and revealing areas, including from an attention badge;
- crowded tabs with duplicate file names, an overflow menu, and a searchable picker;
- saving and restoring the layout (in-process rebuild and simulated restart);
- whether live terminal sessions and unsaved documents survive all of the above;
- a lazy, virtualized explorer over a 200-repository fixture;
- repository rows: branch, counts, operation and dot, kept current by Git
  commands, sweeps and `discovery` settings;
- Markdown Source / Preview / Diff modes on one file panel, with byte-exact saves;
- pastes, an output flood, and resize redraw.

## Docs

The trial's records stay with the prototype:

- [results.md](../prototypes/gpui-trial/docs/results.md): what the trial observed and measured.
- [design-process.md](../prototypes/gpui-trial/docs/design-process.md): how the GPUI design was reached:
  alternatives considered, evidence, and review notes.

## Prerequisites

Rust stable 1.96 or newer. On Ubuntu:

```bash
sudo apt install gcc g++ clang pkg-config libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev libvulkan-dev libssl-dev libzstd-dev
```

At runtime you need an X11 display and a Vulkan driver (Mesa's
`mesa-vulkan-drivers` on AMD/Intel). On Linux Scryne always connects through
X11, which in a Wayland session is XWayland (`sudo apt install xwayland`;
Ubuntu's desktop has it). Without `DISPLAY`, or when that display refuses the
connection (no usable `XAUTHORITY`, say, when started outside the desktop
session), it stops before opening a window with an error naming both
variables, and exits 2.

### Web and media previews

The `previews` feature adds the native web engine, `gpui-webview`: WebKitGTK
on Linux, WKWebView on macOS. Video and audio play in its HTML `<video>` and
`<audio>` elements with their standard controls. On Ubuntu it needs:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav
```

WebKitGTK decodes media through GStreamer: `gstreamer1.0-libav` has H.264 and
AAC, `-good` Matroska, VP9 and WAV, `-base` Opus. macOS needs nothing extra;
its engine does not play `.mkv`, `.flv` or `.ogv`.

`scripts/linux-bundle.sh`, `linux-install.sh` and `mac-bundle.sh` (so also
`mac-install.sh`) build with `previews`; the Linux ones stop first, naming
the packages, when WebKitGTK's development files are missing. Plain `cargo
build` and `cargo run` leave it out: add `--features previews`. A build
without it shows "No web engine" in the Browser Preview, with Open in
browser. A missing GStreamer decoder is found when a file plays, not
before: the player says "this format or codec is not supported by the web
engine here", with Retry and Open externally, and other formats still play.
`scripts/preview-checks.sh` has GStreamer decode each required format first
and names any decoder that is missing.

To check the engine in a real window:

```bash
scripts/preview-fixtures.sh            # writes target/preview-fixtures
cargo run --features previews --bin preview-probe -- --auto target/preview-fixtures
```

`--auto` prints a `PASS`/`FAIL` line per check (page JavaScript and WebGL;
each fixture opens paused, plays, seeks and pauses, and the corrupt one fails;
hide/show; hiding under an overlay) and exits non-zero on any failure. Without
`--auto` the window stays open with the media controls on the page and buttons
for hide/show and the overlay. `preview-fixtures.sh` needs `ffmpeg` with
libx264, libvpx and libopus. The first build compiles about 535 crates;
a clean debug or release build took under a minute on a 32-core machine.

To check the Browser Preview (the right-dock web page) in a real window:

```bash
scripts/browser-probe.sh [SCRATCH_DIR]
```

It serves `fixtures/browser-probe` on a free local port and runs the
workspace on scratch settings and state with a recording opener, so nothing
external is launched. It prints a `PASS`/`FAIL` line per check: the page
loads, hides under the picker, a dialog, a collapsed dock and
another project's focus, stays shown beside a notification, returns without
reloading, does not follow `mailto:` or `file:` links, reports a refused
connection, is parked (Linux) or released on close, and
the app quits cleanly with a page open. `SCRATCH_DIR`, the optional
argument of every probe script, holds its settings, state and files.

Opening an `.html` file shows its saved page in the Browser Preview (Source,
or the file panel's Preview button, moves between page and source). The page
and what it links to, its own video and audio included, are served by a
loopback server inside Scryne (`http://127.0.0.1:PORT/TOKEN/…`, a random
port and per-root token each run, only its own `Host` accepted) from its
access root: the outermost project folder holding it, else its own folder.
Files outside that root, symlinks included, web pages asking for local files
and every request while a web page is shown are refused and reported. Saving the source in Scryne reloads the page; other changes wait for
Reload. To check it in a real window:

```bash
scripts/html-probe.sh [SCRATCH_DIR]
```

It copies `fixtures/previews/site` into a scratch project (with a symlink out
of it), serves `fixtures/previews/web` locally and prints a `PASS`/`FAIL`
line per check: linked CSS, scripts, an ES module, images and JSON load; the
escape and a missing file are refused and reported; Reload rereads linked
files; the unsaved-source notice, save refresh and external-write behavior;
linked HTML, WebGL, an unreachable CDN, a web page denied the local files,
layout restore and close. `PROBE_EXTRA=a.html:b.html` also opens real pages,
read only, and reports them.

Opening a video or audio file plays it in the Browser Preview: a generated
player page with one `<video>` or `<audio>` and the engine's controls,
opened, reloaded and restored paused. Hiding the panel (an overlay, a
collapsed dock, another project in focus mode) pauses it, and showing it
again leaves it paused. A file that cannot be played (a codec the engine
lacks, a damaged or missing file) shows the reason with Retry and Open
externally. The player page and its file come from the same loopback
server (the access root checked on every request, byte ranges read from
disk a chunk at a time). Asked for as a diff, media get the asset tab,
with Play. To check it in a real window (playback is muted):

```bash
scripts/media-probe.sh [SCRATCH_DIR]
```

It writes the decoding fixtures, a copy with unknown codecs and a 90-second
1080p video (about 330 MB) into a scratch project and prints a `PASS`/`FAIL`
line per check: each fixture opens paused with controls, plays, seeks and
pauses; corrupt and unknown-codec files report errors; the large file plays
and seeks without growing Scryne's memory; a terminal echoes while it plays;
hiding pauses and revealing does not resume; reload and restore are paused;
deleted and replaced files report; a saved page's own `<video>` and
`<audio>` (`fixtures/previews/media-page.html`) play and seek; repeated
opening adds no processes, and 20 closes of the panel leave Scryne's
descriptors and WebKit processes flat. All pages share one WebKit context,
so one `WebKitNetworkProcess` stays for the session after the first
preview; each closed page's own web process ends.

To check project launch and the terminal's scrollbar and Clear Terminal in
a real window:

```bash
scripts/inspect-probe.sh [SCRATCH_DIR]
```

It writes scratch settings with a stub `claude` profile that only prints,
and checks that a new project is current in focus mode, an agent in a
one-folder project starts there unasked while two folders ask, dragging the
scrollbar thumb through streaming output stays put and follows at the
bottom, and Clear Terminal empties a session that keeps printing.

To run every check above in turn, with a summary:

```bash
scripts/preview-checks.sh [SCRATCH_DIR]
```

It prints the engine's versions, writes the fixtures, has GStreamer decode
each one on Linux (`gst-launch-1.0`, from `gstreamer1.0-tools`) and names
any missing decoder, then runs `preview-probe --auto` and the four probe
scripts, keeping each one's log in `SCRATCH_DIR`. Set
`PROBE_SHOT=scripts/x11-shot.py` (Linux; needs `xwininfo` and Python's
Pillow) to save a screenshot of each step. The probes run in real windows on
scratch state and launch nothing external; media are muted.

While the browser has a page, notifications stack at the window's top left,
clear of the right dock, so the page stays shown; it hides only when a
notification's column would reach it (a narrow window, a zoomed dock). On
Linux a closed Browser Preview parks its native page, hidden and with its
web process ended, and the next one reuses it: tearing a page down leaves
WebKit render buffers behind.

Licences: WebKitGTK and GStreamer are system libraries (LGPL), linked
dynamically; `gstreamer1.0-libav` is FFmpeg's decoders. `gpui-webview` is
MIT, `lb-wry` Apache-2.0 and the `webkit2gtk` bindings Apache-2.0 or MIT.
The fixtures under `fixtures/previews` and `fixtures/browser-probe` are
written for Scryne, and the media fixtures are generated by
`preview-fixtures.sh` from FFmpeg's test sources. The three.js page loads
three.js (MIT) from its CDN at run time; nothing of it is in the repository.

## Run it

```bash
cargo run --release --bin make-fixture -- .fixture
```

```bash
cargo run --release -- .fixture
```

`make-fixture` writes a synthetic workspace: `repo-001` to `repo-200`, a
5000-file directory in `repo-007/generated`, Markdown samples in `docs/` (tables,
an image, `> Decision:` comments, a 2000-line document, CRLF and
no-final-newline files), a real Git repository in `repo-001` with uncommitted
changes, a clean repository in `sandbox`, one with an untracked file three
levels down in `work/team/deep`, and `upstream/clone`, a clone of the bare
`upstream/origin.git`. It refuses to write into a non-empty directory that lacks its marker file.

Scryne opens the workspace folders saved in `workspace.json` in the state
directory; on the first run, the `folders` in `settings.jsonc`. A folder named
as the one argument is opened first, for that run only. The explorer shows each
open folder as a top-level node, and shells start in the first folder. Open
folder… (in the explorer header and the Ctrl+K picker) adds folders with the
native picker; Close folder (the header, a folder's context menu, the picker)
closes one, asking first when tabs are open in it; the picker lists recently
closed folders to open again. The default layout has:

- a 340 px left dock with the Inbox (a placeholder until agents report their
  status) above the explorer;
- a session from `default_profile` in the center (else the first Terminal
  profile, else a plain `$SHELL`);
- an empty bottom Utilities area, collapsed.

Areas are named by position: Left, Right, Bottom and Main. Toggle Explorer
follows the explorer: dragged to the right dock, it collapses and reveals that
dock. Reset layout (in the picker) puts everything back.

Files open in the surface their kind needs. Text and Markdown open in the
file panel, images in the image panel. Video, audio and binary files such as
`.blend` open in an asset tab: the file's name, path and size, Open in default
app, and Copy path. A missing or unreadable file opens there too, with the
error and Retry. The editor never decodes binary data, and changed-only
navigation shows binary files in the same asset tab, never as a text diff.
Open in default app is also on file rows in Projects and in a file tab's
menu. It runs `xdg-open` (Linux), `open` (macOS), or `$SCRYNE_OPENER` when
set, with the path as the only argument and no shell. A failure shows as a
notification. A file with unsaved edits opens as saved, with a notice.

The layout is saved to `layout.json` in the state directory (or to
`$SCRYNE_LAYOUT`) and restored on the next start, whichever folders are open. Terminals restored after a
restart are new processes.

Quitting asks first when files have unsaved changes or agent sessions are
running, listing both with each agent's status; an agent session is one
started from an agent profile, or any session that has sent an OSC 7501
report, until it returns to its shell. On the next start each agent session follows its
profile's `restore`: `resume` (the default when the profile has a `resume`)
types `<resume> || <resume_fallback>` in bash, zsh and fish and the resume
alone in other shells, or the fallback when `{agent_session}` is unknown;
`ask` shows an "agent not running" banner whose Resume button types
`resume_pick` (else `resume`, else `command`); `shell` is a plain shell. An
agent profile without `resume` gets the banner with Restart, which types
`command` with a new `{agent_session}`. Typing in the session removes the
banner. With `resume_latest`, only the session focused last among those with
the same profile and directory resumes; the others get the Resume banner.
Terminal and program sessions start again from their profiles.

### Agent status

Every session shows what its agent reports, with no setup, from OSC 7501
(and OSC 3008 and 7 for command boundaries and the directory), even for an
agent typed by hand into a plain terminal. Scryne answers the `7501;?` query
itself. A badge on the session's icon, on its tab, in the tab menu and on its
row in the Projects panel, shows its state: an amber lock, `?` or key when it
needs you, a red ✕ when it failed, a green check when it finished (filled
until you look, outlined after a second of keyboard focus), a blue dot for a
bell or a watch match, a grey ring while it works and a grey square after an
exit. The title bar counts the sessions that need you or failed (amber) and
the finished ones you have not looked at (green); clicking either, or
Ctrl+Shift+A, goes to the next one. The tab's tooltip names the status and
its source. A profile's `watch` rules take a `state` (`needs-permission`,
`needs-input` or `needs-auth`) and an `until` pattern that ends the status;
`monitor: true` on a shell profile gives a typed command's end `done` or
`error` while you are elsewhere.

### Settings and state

| File | Linux | macOS | Override |
| --- | --- | --- | --- |
| `settings.jsonc` | `$XDG_CONFIG_HOME/scryne/`, default `~/.config/scryne/` | same as Linux | `$SCRYNE_CONFIG` (the file) |
| state (`layout.json`) | `$XDG_STATE_HOME/scryne/`, default `~/.local/state/scryne/` | `~/Library/Application Support/scryne/` | `$SCRYNE_STATE_DIR` |
| scryned's socket | `$XDG_RUNTIME_DIR/scryne/`, else `<state>/run/` | `<state>/run/` | `$SCRYNE_RUNTIME_DIR` |

`settings.jsonc` holds the launch profiles. It allows comments and trailing
commas, and rejects unknown keys. When it is missing at startup, Scryne writes
it once from [assets/starter-settings.jsonc](assets/starter-settings.jsonc),
with a `terminal` profile plus a profile for each agent the login shell finds
on its PATH, and never writes it again. A load error names the file, line and
column. A failed load at startup runs with no profiles. Reload settings, in
the picker, reads the file again; when that fails the settings in use stay.

A session started from a profile keeps that profile, as it was then, in the
layout. A profile's `command` is typed into its shell once the shell has
printed something and been quiet for a second, and at most 5 s after launch,
with `{agent_session}`, `{cwd}` and `{session}` filled in and shell-quoted.
Shift+Enter sends the profile's `shift_enter`, else `terminal.shift_enter`
(ESC CR).

New session (Ctrl+Shift+N; Cmd+Shift+N on macOS) lists the profiles in the
file's order, then Edit profiles…, which opens `settings.jsonc` (writing the
starter file first when there is none). Saving it from that panel reloads the
settings. After a profile, it asks for a directory: the folder selected in the
Explorer, else the focused session's directory, else the first workspace
folder, else home; the workspace folders follow, and a typed directory works.
An agent profile in a project whose only item is an existing folder starts
in that folder without asking; its "Choose directory for …" row asks instead.
New terminal starts `default_profile`, else the first Terminal profile, else
`$SHELL` with no profile, in that same directory. A session opens in its
profile's `area`; without one, an agent joins the center group that last held
a focused agent and anything else opens in Utilities.

Drag a terminal's scrollbar thumb to read back through its output; a view
scrolled up stays put while output arrives, and the live bottom follows it.
Clear Terminal, in the tab group's ⋯ menu, empties the screen and scrollback
of a running session without sending it anything.

A terminal's tab shows its icon and label; the tooltip shows its profile and
directory. The icon is the session's own, else the profile's `icon`: a bundled
glyph (`terminal`, `server`, `tunnel`, `database`, `claude`, `codex`,
`copilot`, `pi`, `antigravity`; Lucide, ISC licence) or a path to an SVG
file. The profile's `color` (`#rgb`, `#rrggbb` or a name such as `orange`)
tints it. The label is the name given by Rename, else the program's title
(OSC 0/2), else the profile's `label`, else the command's name. Equal labels
get the repository name, then a number. Rename (double-click the tab, F2, or
the tab's menu) keeps the name in the layout; an empty name brings back the
automatic label.

Every session has a UUID, kept in the layout. Its programs get it as
`SCRYNE_SESSION_ID`, with `SCRYNE_PROTOCOL=1`, `TERM_PROGRAM=scryne` and
`TERM_PROGRAM_VERSION`. When Scryne is started from inside Claude Code
(`CLAUDECODE` is set), it first removes the variables named in
`scrub_parent_agent_env` from its own environment.

### Keys

On Linux and Windows the plain Ctrl shortcuts work outside terminals. Inside a
terminal those keys go to the shell, and the Ctrl+Shift alternates work
everywhere. macOS uses Cmd for the Ctrl-letter shortcuts and needs no
alternates; Ctrl+\` and Shift+Esc are the same on every OS.

| Action | Outside terminals | Everywhere |
| --- | --- | --- |
| Go to panel or file, or run a command (picker) | Ctrl+K | Ctrl+Shift+K |
| Toggle explorer | Ctrl+B | Ctrl+Shift+B |
| Toggle Utilities area | | Ctrl+\` |
| Next panel needing attention | | Ctrl+Shift+A |
| New session (profile, then directory) | | Ctrl+Shift+N |
| New terminal (`default_profile`) | | Ctrl+Shift+T |
| Close tab | Ctrl+W | Ctrl+Shift+W |
| Zoom / restore group | | Shift+Esc |
| Quit (asks about unsaved files and running agents) | Ctrl+Q | Ctrl+Shift+Q |
| File panel: Source / Preview / Diff | Ctrl+1 / 2 / 3 | |
| Save | Ctrl+S | |
| Terminal copy / paste | | Ctrl+Shift+C / Ctrl+Shift+V |
| Rename the focused terminal | | F2 |

The picker's commands are Reload settings and Reset layout. The tab overflow
menu is the chevron at the right end of each tab bar. The title-bar bell counts
panels that need attention, and the sun/moon button switches between the
Scryne Dark and Scryne Light themes.

## Automated trial

```bash
cargo run --features trial --bin trial
```

The trial runs the real views headlessly: GPUI's test platform with a real text
system and wgpu's headless renderer, so no window appears and the screenshots
show real fonts and GPU output. It generates `trial-output/fixture`, runs its
checks (182 after spec 009) twice, and writes the following to `trial-output/`:

- `results.json`, plus `results-run1.json` and `results-run2.json`;
- a screenshot per visual check.

Each run has a scryned of its own: the trial builds `scryned` first, gives
each run `trial-output/run-N/` as its runtime directory and
`trial-output/state-N/` as its state directory, and stops the daemon when the
run ends. `trial --single N` alone needs `SCRYNE_RUNTIME_DIR` set.

It takes about four minutes in a debug build. Timings are coarse, from a debug
build without a display; they are not frame timings.

Per-module development checks, which also write screenshots to `trial-output/dev/`:

```bash
cargo run --features trial --example dev_terminal
```

The other examples are `dev_explorer`, `dev_file`, and `dev_shell`. Their
sessions run on the scryned of `$SCRYNE_RUNTIME_DIR`; set it to a scratch
directory so they do not land on the daemon your own sessions run on. Unit tests:

```bash
cargo test --lib
```

## On Ubuntu

The trial covers what needs no display. For what does, on the Ubuntu desktop:

```bash
scripts/linux-check.sh
```

It builds the release binary and a desktop entry with `scripts/linux-bundle.sh
--install` (the entry, "Scryne (dev)", goes to
`~/.local/share/applications/scryne-dev.desktop`), runs `cargo test --lib`
and `scripts/preview-checks.sh` (scratch state, so the native checks above),
copies `~/.local/state/scryne/*.json` to a dated backup directory beside them,
launches Scryne, and prints a checklist of what to try by hand. It uses the
real state directory, so quit an installed Scryne first (see below).

## On a Mac

The Mac build cannot be checked from Linux. After pulling on a Mac:

```bash
scripts/mac-check.sh
```

It builds `target/release/Scryne.app` with `scripts/mac-bundle.sh` (bundle id
`io.github.rstehwien.scryne`, ad-hoc signed), runs `cargo test --lib` and
`scripts/preview-checks.sh` (needs `ffmpeg` with libx264, libvpx and libopus,
from Homebrew, for the media fixtures), opens the app the way the Dock does,
and prints a checklist of what to try by hand. On macOS `media-probe`'s
memory, descriptor and process figures are not measured (it says so); the
MKV fixture is expected to fail there with the decode error.

## Application icons

The [icon assets](assets/icons/app/README.md) use Cybergyre's copper and
verdigris palette: a patinated gear in a crystal ball. Linux installers put
the scalable SVG in `$XDG_DATA_HOME/icons/hicolor/scalable/apps/scryne.svg`
(default `~/.local/share/icons/...`) and use `Icon=scryne`. The Mac bundler
converts the 1024 px PNG to `Scryne.icns` with `sips` and `iconutil`, embeds
it in the app, and declares it in `Info.plist` before signing.

A multi-resolution `scryne.ico` is also included for Windows. Windows
packaging is not implemented yet; the ICO is ready for a future executable
resource or shortcut.

## Using Scryne while developing it

Scryne runs the sessions you work in, so the copy you work in should not be
the one you are changing. Work in an installed copy, and run the build you
are changing beside it with a state directory of its own.

1. Install a stable copy from a commit that passes the trial:

   ```bash
   scripts/linux-install.sh
   ```

   It builds the release binary and static `scryned` and `scry`, copies them
   to `~/.local/bin/` (`--prefix DIR` for elsewhere), keeps each copy it
   replaces as `<name>.previous`, and points the `Scryne` desktop entry at it. Later
   builds leave it alone. `--rollback` swaps the previous copy back in;
   `~/.local/share/scryne/installed.txt` names the commit installed, with
   `+uncommitted` when the tree had changes. On a Mac, `scripts/mac-install.sh`
   does the same with `~/Applications/Scryne.app` (`--dir DIR`), keeping
   `.Scryne.previous.app` beside it.

2. Start the build you are changing with its own state, from a terminal in
   the installed copy:

   ```bash
   scripts/scryne-dev.sh
   ```

   It builds `scryned`, then runs `cargo run --release --features previews`
   with `SCRYNE_STATE_DIR` set to `~/.local/state/scryne-dev`
   (`$SCRYNE_DEV_STATE_DIR` for elsewhere) and `SCRYNE_RUNTIME_DIR` to its
   `run/`, so the development copy runs its own scryned and sessions. The first run copies the
   installed copy's layout and projects there; later runs keep what the
   development copy saved. `--reseed` copies them again, `--fresh` starts
   empty (both keep the replaced files in a `backup-*` folder), `--debug`
   runs a debug build, and arguments after `--` go to Scryne.

   Two copies on one state directory overwrite each other's `layout.json`
   and `workspace.json`: the last to save wins. Settings can be shared; set
   `$SCRYNE_CONFIG` too when changing them.

3. Restarting the installed copy leaves its sessions running on its scryned;
   it reattaches to them. Test a fix in the development copy.

4. Fix Scryne in a Git worktree of its own, added to the Scryne project as a
   folder, so an agent's fix and your own edits stay apart. Each worktree
   has its own `target/`, so its first build is a full one.

The automated trial opens no saved layout or project list, so it is safe to
run beside either copy. It is CPU-heavy, though, and slows the others while
it runs.

## Syntax highlighting

Source mode highlights Markdown, Rust, TOML, Bash, diffs, JSON, Java,
TypeScript (and TSX), JavaScript, Python, YAML, Go, HTML, CSS and Kotlin, by
file extension or name (`language_for` in `src/documents.rs`). The grammars
beyond Markdown, Rust, TOML, Bash and diff added 1.5 s to a clean debug build
(39.7 s to 41.2 s) and 9 MB to the release binary (67.7 to 76.7 MB).

## Layout of the code

| Path | Purpose |
| --- | --- |
| `src/sessions/terminal.rs` | Terminal sessions: the `Term` each one's screen is, input, status. Owned by the `Sessions` global, not by panels. |
| `src/sessions/daemon.rs` | The UI's connection to the local `scryned`: launch, attach, the reader and writer threads, reconnect, other levels. |
| `src/sessions/launch.rs` | Sessions from launch profiles: the spec, placeholders and quoting, the typed command's timing, the environment. |
| `src/panels/terminal/` | Terminal panel and GPUI element: rendering, keys, mouse, selection, palette, box drawing. |
| `src/documents.rs` | Document store: one buffer per path, byte-exact save, disk polling and conflicts. |
| `src/panels/route.rs`, `src/workspace/routing.rs`, `src/panels/asset.rs`, `src/external.rs` | File routing (which surface opens a file), the asset tab, Open in default app. |
| `src/panels/browser/`, `src/workspace/browser.rs` | Browser Preview: panel, navigation rules (`policy.rs`), engine adapter (`engine.rs`, `native.rs`), saved local pages (`local.rs`), the media player page (`player.rs`) and its loopback stream (`stream.rs`). |
| `src/panels/file.rs`, `src/panels/file/` | File panel with Source (GPUI Kit `Editor`), Preview (`TextView` Markdown) and Diff (`git diff` + `Diff`) modes. |
| `src/panels/explorer/` | Lazy explorer on `uniform_list`, `notify` watcher, `git status` marks. |
| `src/workspace/` | Window chrome, dock layout, open-or-focus, attention badges, layout persistence, tab overflow menu. |
| `src/picker.rs`, `src/attention.rs`, `src/theme.rs` | Panel picker, attention store, Scryne themes (`assets/themes/scryne.json`). |
| `src/fixture.rs`, `src/bin/make-fixture.rs` | Fixture generator. |
| `src/platform/` | What differs between operating systems: login shell, process id, signals, raw paths, `primary!` chords, window options. |
| `scripts/` | `mac-bundle.sh`, `mac-install.sh` and `mac-check.sh` for the owner's Mac, `linux-bundle.sh`, `linux-install.sh` and `linux-check.sh` for the Ubuntu desktop; `preview-checks.sh`, which runs spec 009's native probes (`preview-fixtures.sh`, `browser-probe.sh`, `html-probe.sh`, `media-probe.sh`, `inspect-probe.sh`; screenshots with `x11-shot.py`); `ptyprobe.py`, which runs an agent in a PTY and prints its OSC 7501 reports (`--help`). |
| `src/headless.rs`, `src/bin/trial*` | Headless rendering helper (feature `trial`) and the automated trial. |
| `examples/dev_*.rs` | Per-module headless checks used while building. |

Fonts come from the system. The theme picks the first installed family from a
preference list, putting fonts with a separate bold file first. GPUI 0.3.10 on
Linux renders a variable font's bold as regular.
