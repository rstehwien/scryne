# AGENTS.md — rules for AI agents working on Scryne

The Rust workspace is in `app/`; run cargo commands from there.

## Verification

Before a change or a plan phase is called done, all of these pass:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p scryne-protocol --target wasm32-unknown-unknown
cargo build -p scryne-client --target wasm32-unknown-unknown
cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo build --workspace --all-targets --target x86_64-pc-windows-gnu
cargo audit
cargo deny check licenses
```

- The Windows checks need `rustup target add x86_64-pc-windows-gnu` and MinGW-w64 (`gcc-mingw-w64-x86-64` on Ubuntu). They compile and lint the Windows adapters; Windows tests run in CI (`.github/workflows/ci.yml`).

- Clippy's pedantic group is on for every crate through `[workspace.lints]` in `app/Cargo.toml`. A pedantic lint that does not fit the project is turned off there, workspace-wide, with a comment giving the reason. Never add `#[allow(...)]` or `#[expect(...)]` to get past a check.
- No crate casts a float to an integer. A crate that has to gets one module that is the only place it does, with an `#![expect]` on that module giving the reason, because Rust has no other way to do it. Convert between integer types with `try_from`, saying what a failure means, never `as`.
- Formatting follows `app/rustfmt.toml`.
- Every dependency's license must be compatible with Scryne's GPL-3.0-or-later. `cargo deny check licenses` enforces the list in `app/deny.toml`; a license is added there only with a comment saying why it is compatible. Install the tool with `cargo install cargo-deny --locked`.
- Code adapted from another project keeps its copyright notice and names the source repository and commit in a comment where it lands.
- A `cargo audit` advisory is fixed, or listed with its reason in `app/.cargo/audit.toml`. Warnings (unmaintained, unsound or yanked crates in the dependency tree) do not fail the check.

## Tests, not manual checklists

- Every acceptance criterion a test can check is an automated test that `cargo test --workspace` runs on Linux, macOS and Windows: locally, and on the three CI runners. Tests that drive the TUI run it against temporary daemons.
- A test that must touch a real OS service the developer's own machine should keep (Trash, opener, clipboard) runs only when an environment variable that CI sets is present, so CI's disposable runners still cover it.
- A plan lists a developer observation only for what no test can reach: a particular terminal emulator's key delivery or graphics, a remote desktop, a visual judgment. Each says why it cannot be automated. Visual judgments use review captures where they exist.
