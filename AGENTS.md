# AGENTS.md — rules for AI agents working on Scryne

The Rust workspace is in `app/`; run cargo commands from there.

## Verification

Before a change or a plan phase is called done, all of these pass:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --features trial -- -D warnings
cargo test --workspace --features trial
cargo audit
```

- Clippy's pedantic group is on for every crate through `[workspace.lints]` in `app/Cargo.toml`. A pedantic lint that does not fit the project is turned off there, workspace-wide, with a comment giving the reason. Never add `#[allow(...)]` to get past a check.
- Formatting follows `app/rustfmt.toml`.
- A `cargo audit` advisory is fixed, or listed with its reason in `app/.cargo/audit.toml`.

## Not yet met

The checks above are the target. Until an item below is met, that check does not block a phase, but a change must not make it worse. Remove each item once it is met.

- The code is not yet formatted. Formatting lands as one commit of its own, listed in `.git-blame-ignore-revs`.
- Pedantic is not yet enabled. Enabling it gives about 1,140 warnings, about 200 of them in `app/crates/`.
- 12 default clippy warnings remain in `app/src/`.
- `cargo audit` is not installed (`cargo install cargo-audit --locked`).
