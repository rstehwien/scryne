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
the navigator shows both workspaces (or, with `empty`, none). `NO_COLOR` and `COLORTERM` are empty
unless `env` sets them, so with no `theme` a script draws in 16 colours.

Each script also runs under the `terminal` theme, with no theme and
`COLORTERM` empty (16 colours), and with `NO_COLOR=1` over its first theme,
each in its own sandbox; the test fails if any capture of those runs draws
an RGB colour, and names the capture and cell. A run the script already
makes is not repeated. Only the script's own runs are written to the page.

## Format

One step per line. Blank lines and lines starting with `#` are ignored.
Text goes in double quotes and cannot hold a double quote. Leading steps
come before every step that drives `scry tui`, in any order, each once
(`env` once per name, `file` and `files` any number of times); a theme's name is lowercase letters, digits and
hyphens.

| Step | What it does |
| --- | --- |
| `size COLS ROWS` | Before any other step, the size `scry tui` starts at (120 32 otherwise); later, a resize |
| `theme NAME` | Leading: writes `theme = "NAME"` to the sandbox client's `tui.toml` |
| `themes NAME ...` | Leading: runs the script once per theme, each as `theme` would; captures are named `<capture>.<theme>`. Not with `theme` |
| `env NAME VALUE` | Leading: sets the variable for `scry tui`; a value with spaces, or an empty one, goes in double quotes |
| `glyphs SET` | Leading: starts `scry tui --glyphs SET`, `nerd`, `unicode` or `ascii` |
| `agent` | Leading: alpha's daemon also offers the fixture agent's launch profile, Fixture agent (`../fixtures/fixture-agent.sh`, `.ps1` on Windows), so New agent here starts it |
| `empty` | Leading: starts from a sandbox with no connection profiles, projects or roots, once `scry tui` shows `No workspaces.`; alpha's daemon does not run until Add workspace… starts it, and it is stopped when the run ends. Not with `agent`, `stop beta` or `restart` |
| `file "PATH" "TEXT"` | Leading, any number: writes the text to PATH in alpha's work folder (`atlas/.env`; `atlas` and `notes` are its projects' folders), making its folders |
| `files "FOLDER" COUNT` | Leading, any number: writes COUNT empty files, `entry-0000.md` on, into FOLDER in alpha's work folder |
| `key KEY ...` | Keys pressed one after another |
| `type "TEXT"` | Text typed in one write |
| `click TARGET` | A left click |
| `right-click TARGET` | A right click |
| `hover TARGET` | The pointer moved there with no button held |
| `drag TARGET to TARGET` | The left button pressed at the first, moved to the second and held |
| `drop` | The held button released where the drag ended |
| `wait "TEXT"` | Waits up to 30 s for the text anywhere on the screen |
| `restart "TEXT"` | Waits up to 30 s for a draft holding the text in the recovery store, kills `scry tui` as a crash would, and starts it again at its size once both workspaces show |
| `setting "LINE"` | Appends the line to the sandbox client's `tui.toml` (`[documents]`, then `line-numbers = false`), which `scry tui` reads at its next start; a `restart` must follow |
| `stop beta` | Stops beta's daemon, so what `scry tui` shows of beta goes stale; once per script |
| `capture NAME` | Waits for the screen to stay the same for 0.3 s (at most 5 s) and captures it as `NAME`: lowercase letters, digits and hyphens, once per script |

A `KEY` is one character (`w`, `?`), `Space`, `Enter`, `Esc`, `Tab`,
`BackTab`, `Backspace`, `Delete`, `Up`, `Down`, `Left`, `Right`, `Home`,
`End`, `PageUp`, `PageDown`, `F1` to `F12`, `Ctrl+` a letter or one of
`@[\]^_`, or `Alt+` a character.

A `TARGET` is a cell, `COL,ROW` counted from 0, or `"TEXT"`: the cell where
the text first starts, waited for as `wait` does, moved by an optional
`COLS,ROWS` after it (`"atlas" +4,-1`).
