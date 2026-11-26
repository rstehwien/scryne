# 013-scryned questions 03

Answer each question with `> Decision:` under it, then run `fold-questions`.
`> Decision: accept recommendation` takes the recommendation as written.

## The GPUI app in this tree

Checked: `app/Cargo.toml:127-134` and `app/src/sessions/daemon.rs`. Every
session in the GPUI app runs on the local 0.1 `scryned` through
`scryne-client`, `scryne-protocol` and `scryne-transport`. The app's unit tests
start a 0.1 daemon (`app/Cargo.toml:169-170`). The `trial` feature does too.

1. 013 removes protocol 0.1 (questions 02, Q2). What happens to the GPUI app,
   which cannot run sessions without it?

   **Recommendation:** take the GPUI app out of the workspace build in 013. Its
   last 0.1 state stays in Git and is tagged. The workspace then holds the
   daemon, the core, `scry` and their tests, so the `AGENTS.md` checks verify
   only code that is moving forward. Whichever desktop path you choose later
   starts from the 0.2 core. If this is wrong and you want the GPUI app to keep
   working, 013 must also port its sessions, terminal rendering and status view
   to 0.2 and `screen-v1`. That is a large share of the cycle, spent on code that
   may be replaced by Electron.
   
   > Decision: accept recommendation

## Conformance client

Checked: `specs/012-scryned-design-final-review.md` (A04 asks for a non-Rust
viewer built from the protocol reference only; Python or TypeScript suggested).

2. Which language is the independent viewer client written in?

   **Recommendation:** TypeScript on Node, using only the standard WebSocket and
   JSON facilities. It stays independent of the Rust core, which is what A04
   tests. An Electron client will run the WebAssembly core, not this code, so
   independence survives that choice. It also shows early whether the protocol
   is comfortable to use from JavaScript. Python gives the same independence but
   tells you nothing about the Electron path.

  > Decision: accept recommendation
  
  > Note: There are a large number of ratatui links here: https://github.com/ratatui/awesome-ratatui.  The following repos state what I asserted about markdown and the editor https://github.com/celestia-island/ratatui-markdown https://github.com/vipmax/ratatui-code-editor