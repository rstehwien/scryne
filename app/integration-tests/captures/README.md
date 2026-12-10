# Review captures

Each `*.capture` file here is a script that drives `scry tui` and captures
its screen between steps. `tests/captures.rs` runs each script as a test;
add a line for a new script to the list there.

Write the review page with, from `app/`:

```
SCRYNE_CAPTURES="$PWD/target/captures" cargo test -p scryne-integration-tests --test captures
```

and open `target/captures/index.html`. The directory gets one
`<script>.<capture>.html` fragment per capture and an `index.html` showing
every script's captures in order, scripts in name order. A relative
`SCRYNE_CAPTURES` is taken from `app/integration-tests/`. The page uses
nothing from outside it.

Every script starts `scry tui --glyphs unicode` against the TUI sandbox
(workspace `alpha` with projects `atlas` and `notes`, workspace `beta` with
`beacon`, built from `../fixtures/`) once the navigator shows both
workspaces.

## Format

One step per line. Blank lines and lines starting with `#` are ignored.
Text goes in double quotes and cannot hold a double quote.

| Step | What it does |
| --- | --- |
| `size COLS ROWS` | As the first step, the size `scry tui` starts at (120 32 otherwise); later, a resize |
| `key KEY ...` | Keys pressed one after another |
| `type "TEXT"` | Text typed in one write |
| `click TARGET` | A left click |
| `right-click TARGET` | A right click |
| `hover TARGET` | The pointer moved there with no button held |
| `drag TARGET to TARGET` | The left button pressed at the first, moved to the second and held |
| `drop` | The held button released where the drag ended |
| `wait "TEXT"` | Waits up to 30 s for the text anywhere on the screen |
| `restart "TEXT"` | Waits up to 30 s for a draft holding the text in the recovery store, kills `scry tui` as a crash would, and starts it again at its size once both workspaces show |
| `capture NAME` | Waits for the screen to stay the same for 0.3 s (at most 5 s) and captures it as `NAME`: lowercase letters, digits and hyphens, once per script |

A `KEY` is one character (`w`, `?`), `Space`, `Enter`, `Esc`, `Tab`,
`BackTab`, `Backspace`, `Delete`, `Up`, `Down`, `Left`, `Right`, `Home`,
`End`, `PageUp`, `PageDown`, `F1` to `F12`, `Ctrl+` a letter or one of
`@[\]^_`, or `Alt+` a character.

A `TARGET` is a cell, `COL,ROW` counted from 0, or `"TEXT"`: the cell where
the text first starts, waited for as `wait` does, moved by an optional
`COLS,ROWS` after it (`"atlas" +4,-1`).
