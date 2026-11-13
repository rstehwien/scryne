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

- Clippy's pedantic group is on for every crate through `[workspace.lints]` in `app/Cargo.toml`. A pedantic lint that does not fit the project is turned off there, workspace-wide, with a comment giving the reason. Never add `#[allow(...)]` or `#[expect(...)]` to get past a check.
- The one exception is `app/src/convert.rs`, the only place that casts a float to an integer: Rust has no other way to do it. Convert pixels and colours through its functions. Convert between integer types with `try_from`, saying what a failure means, never `as`.
- Formatting follows `app/rustfmt.toml`.
- A `cargo audit` advisory is fixed, or listed with its reason in `app/.cargo/audit.toml`. Warnings (unmaintained, unsound or yanked crates in the dependency tree) do not fail the check.
