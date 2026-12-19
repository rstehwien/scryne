# Review captures

Each `*.capture` file here is a script that drives `scry tui` and captures
its screen between steps. `tests/captures.rs` runs each script as a test;
add a line for a new script to the list there.

Write the review page with, from `app/`:

```
SCRYNE_CAPTURES="$PWD/target/captures" cargo test -p scryne-integration-tests --test captures
```

and open `target/captures/index.html`. The directory gets one
`<script>.<capture>.html` fragment per capture (`<script>.<capture>.<theme>.html`
for a script run under several themes) and an `index.html` showing every
script's captures in order, scripts in name order and each script's
captures grouped by theme. A relative `SCRYNE_CAPTURES` is taken from
`app/integration-tests/`. The page uses nothing from outside it.

Every script starts `scry tui --glyphs unicode` (or the set `glyphs`
names) against a new TUI sandbox (workspace `alpha` with projects `atlas`
and `notes`, workspace `beta` with `beacon`, built from `../fixtures/`) once
the navigator shows both workspaces (or, with `empty`, none; with
`first-start`, once the Glyph check shows). `NO_COLOR` and `COLORTERM` are empty
unless `env` sets them, so with no `theme` a script draws in 16 colours.

The sandbox's client state marks the daemon's terminal program, `scryne`,
as told about the keyboard, since a daemon's terminal answers no keyboard
query and every script would otherwise open on the keyboard notice. A
script that captures the notice starts with `first-start`, which removes
that client state: on Linux and macOS the notice is a startup notice of
its first screen (Windows asks nothing and shows none).

Each script also runs under the `terminal` theme with `COLORTERM` empty,
with no theme and `COLORTERM` empty (16 colours), and with `NO_COLOR=1` over
its first theme, each in its own sandbox; the test fails if any capture of
those runs draws an RGB colour, and names the capture and cell. The
`terminal` theme passes content's RGB colours through, a session's and a
picture's, and pictures are drawn in half blocks only with truecolor, so its
check claims none. A run the script already
makes is not repeated. Only the script's own runs are written to the page.

## Format

One step per line. Blank lines and lines starting with `#` are ignored.
Text goes in double quotes and cannot hold a double quote. Leading steps
come before every step that drives `scry tui`, in any order, each once
(`env` once per name, `daemon-env` once per workspace and name, `file`,
`files`, `program` and `setting` any number of times); a theme's name is
lowercase letters, digits and hyphens.

| Step | What it does |
| --- | --- |
| `size COLS ROWS` | Before any other step, the size `scry tui` starts at (120 32 otherwise); later, a resize |
| `theme NAME` | Leading: writes `theme = "NAME"` to the sandbox client's `tui.toml` |
| `themes NAME ...` | Leading: runs the script once per theme, each as `theme` would; captures are named `<capture>.<theme>`. Not with `theme` |
| `env NAME VALUE` | Leading: sets the variable for `scry tui`; a value with spaces, or an empty one, goes in double quotes |
| `glyphs SET` | Leading: starts `scry tui --glyphs SET`, `nerd`, `unicode` or `ascii` |
| `agent` | Leading: alpha's daemon also offers the fixture agent's launch profile, Fixture agent (`../fixtures/fixture-agent.sh`, `.ps1` on Windows), so New agent here starts it |
| `detect` | Leading: alpha's daemon also detects agents and shells, its login `PATH` a folder holding only an empty executable `claude`, so New agent here lists Claude Code, detected there, after alpha's settings profiles. With `agent` its settings list Shell and Fixture agent; without, none |
| `daemon-env WORKSPACE NAME VALUE` | Leading, `alpha` or `beta`: once the sandbox is built, that workspace's daemon is started again with the variable set (a value as `env` takes it), and alpha's profile for beta follows beta to its new port. `SCRYNED_TEST_PROTOCOL_VERSION 0.5` makes it claim protocol 0.5; `SCRYNED_TEST_NO_DESKTOP 1` makes its test opener report no desktop session. With beta's set, `scry tui` starts once beta's band shows, not beacon |
| `needs PROGRAM ...` | Leading, once: programs the daemons need on this host, such as `pdftoppm` and `ffmpeg` for previews. Without one, the script's test says why and runs nothing, unless `SCRYNE_TEST_REQUIRE` names it |
| `first-start` | Leading: starts `scry tui` with no `--glyphs`, so the first-start Glyph check opens (with `env COLORTERM truecolor`, with the image check's picture and question), and with no client state, so a terminal program not yet told about the keyboard gets the keyboard notice. Not with `glyphs`, `empty` or `restart` |
| `stopped alpha` | Leading: alpha's daemon, the local route's, is stopped before `scry tui` starts with `SCRYNED_BIN` the built `scryned`, so `scry tui` starts it, says so in the status line and connects; that daemon is stopped when the run ends. Not with `empty` or `daemon-env alpha` |
| `empty` | Leading: starts from a sandbox with no connection profiles, projects or roots, once `scry tui` shows `No workspaces.`; alpha's daemon does not run until Add workspace… starts it, and it is stopped when the run ends. Not with `agent`, `detect`, `daemon-env`, `first-start`, `stopped alpha`, `hold`, `stop beta` or `restart` |
| `file "PATH" "TEXT"` | Leading, any number: writes the text to PATH in alpha's work folder (`atlas/.env`; `atlas` and `notes` are its projects' folders), making its folders |
| `program "PATH" "TEXT"` | Leading, any number: as `file`, and marked executable on Unix; on Windows a name ending in a `PATHEXT` extension (`.cmd`) is a program |
| `files "FOLDER" COUNT` | Leading, any number: writes COUNT empty files, `entry-0000.md` on, into FOLDER in alpha's work folder |
| `key KEY ...` | Keys pressed one after another |
| `type "TEXT"` | Text typed in one write |
| `click TARGET` | A left click |
| `right-click TARGET` | A right click |
| `hover TARGET` | The pointer moved there with no button held |
| `drag TARGET to TARGET` | The left button pressed at the first, moved to the second and held |
| `drop` | The held button released where the drag ended |
| `wait "TEXT"` | Waits up to 30 s for the text anywhere on the screen |
| `gone "TEXT"` | Waits up to 30 s for the text to be nowhere on the screen |
| `restart "TEXT"` | Waits up to 30 s for a draft holding the text in the recovery store, kills `scry tui` as a crash would, and starts it again at its size once both workspaces show |
| `setting "LINE"` | Appends the line to the sandbox client's `tui.toml` (`[documents]`, then `line-numbers = false`), which `scry tui` reads at its next start: leading, before every other step, the first start, after the theme; later, a `restart` must follow |
| `daemon-setting WORKSPACE "LINE"` | Appends the line to `alpha`'s or `beta`'s daemon `settings.toml`, the file replaced whole, which the daemon's watch reloads within seconds; wait for what it shows |
| `hold COLS ROWS` | Another client attaches to alpha's newest session, takes control of it at that size and keeps it, renewing its lease, until the run ends: this client's view of it is view only, and its resizes are refused; once per script |
| `stop beta` | Stops beta's daemon, so what `scry tui` shows of beta goes stale; once per script |
| `capture NAME` | Waits for the screen to stay the same for 0.3 s (at most 5 s) and captures it as `NAME`: lowercase letters, digits and hyphens, once per script |

A `KEY` is one character (`w`, `?`), `Space`, `Enter`, `Esc`, `Tab`,
`BackTab`, `Backspace`, `Delete`, `Up`, `Down`, `Left`, `Right`, `Home`,
`End`, `PageUp`, `PageDown`, `F1` to `F12`, `Ctrl+` a letter or one of
`@[\]^_`, or `Alt+` a character.

A `TARGET` is a cell, `COL,ROW` counted from 0, or `"TEXT"`: the cell where
the text first starts, waited for as `wait` does, moved by an optional
`COLS,ROWS` after it (`"atlas" +4,-1`). The first target after a
`right-click`, with only `wait`, `gone` and `capture` between, is an entry
of the menu it opens: the text waited for above the status line, where the
screen did not show it before the right-click.
