# Questions for Spec 001-foundation

Answered under the owner's instruction of 2026-10-31: "For any questions that come up, go with your recommended."

## Repo Context Checked

- `docs/design.md` sections 3, 9 and 10 (Phase 0) give the profile fields, the placeholders, the restore rules, the paths and the task list. None of those are asked again below.
- `prototypes/gpui-trial/Cargo.toml` pins gpui-kit `=0.8.1` and enables six tree-sitter grammars. gpui-kit 0.8.1 also offers Java, TypeScript, JavaScript, Python, YAML, Go, HTML, CSS and Kotlin.
- The local cargo registry has `serde_json_lenient` 0.2.4, `indexmap` 2.14.2, `uuid` 1.29.0, `schemars` 1.2.3, `dirs` 6.0.0, `shellexpand` 3.1.2 and `tempfile` 3.27.0. It has no `jsonc-parser` and no `cargo-bundle`.
- `prototypes/gpui-trial/src/sessions/terminal.rs:725` already sets `TERM_PROGRAM=scryne`.
- The prototype's README says the headless trial runs 64 checks against the fixture layout (`agent`, `shell`, `tunnel` and `logs` terminals).
- No `ptyprobe.py` exists in the repository. It was a scratch script.

## Must Answer

### Topic: build and process

#### Q1 - Which JSONC parser?
**Recommend:** `serde_json_lenient` 0.2.4. It plugs into serde directly, reports line and column, is the parser Zed uses, and is already in the local registry.
**If wrong:** swap one function in `config.rs`.

> Decision: accept recommendation

#### Q2 - How are the headless trial's fixture-specific checks kept passing once Scryne's own default layout replaces the fixture layout?
**Recommend:** the trial moves into `app/` as Scryne's integration suite. Checks that depend on the layout build their panels explicitly instead of relying on the default layout. A check whose behaviour no longer exists is removed, and the trial's header lists the removal with its reason.
**If wrong:** the trial count drops without a record, and later phases lose regression cover.

> Decision: accept recommendation

#### Q3 - Who handles the git steps (the tag and the commits)?
**Recommend:** the AI creates the local lightweight tag `gpui-trial-final` and a branch `phase-0` from `main`. It commits once per completed phase on that branch, with the plan's evidence in the commit, and never pushes. This overrides the workflow's default that only the human commits, so that each phase is a separate diff the owner can review or revert.
**If wrong:** the owner squashes or resets the branch. Nothing leaves the machine.

> Decision: accept recommendation

#### Q4 - Which Phase 0 checks can only the owner do?
**Recommend:** the plan lists these as an owner checklist, not as AI gates:
- an hour of real work;
- the first Mac pull and `mac-check.sh`;
- `--help` on the work Mac for Codex, Copilot, pi, `agy` and devbox;
- the devbox 7501 probe;
- PATH when Scryne is started from the GNOME launcher or the Dock;
- Shift+Enter in real TUIs.

The AI phases end on automated evidence.
**If wrong:** an AI phase would be stuck waiting on hardware and accounts it cannot reach.

> Decision: accept recommendation

#### Q5 - Should the AI run the Linux Claude permission probe? It costs one prompt on the owner's subscription.
**Recommend:** yes, once. A scratch Python PTY script runs `claude` with a prompt that triggers a permission request, and the 7501 reports it records go into the plan's notes. The script lives in `app/scripts/ptyprobe.py`, so the owner can rerun it on the Mac and in devbox.
**If wrong:** one prompt is spent. Phase 1a then plans without knowing whether `blocked` arrives in-band.

> Decision: accept recommendation

### Topic: behaviour

#### Q6 - How are agents detected for the starter file?
**Recommend:** run `$SHELL -l -i -c 'command -v claude codex copilot pi agy'` with a 5 s timeout, and accept only output lines that are absolute paths. The interactive flag picks up PATH entries made in rc files. Discarding everything that is not a path drops any noise those files print.
**If wrong:** the starter file misses an installed agent, and the owner adds the profile by hand.

> Decision: accept recommendation

#### Q7 - What does Shift+Enter send by default?
**Recommend:** `ESC CR`. The owner's checklist compares it with LF in Claude and Codex.
**If wrong:** the owner changes `terminal.shift_enter` in the config. No code changes.

> Decision: accept recommendation

#### Q8 - How is the Mac bundle built?
**Recommend:** a small `scripts/bundle-mac.sh` that writes `Info.plist` (bundle id `io.github.rstehwien.scryne`, taken from the repository's owner) and copies the release binary into `Scryne.app/Contents/MacOS`. `cargo-bundle` is not installed and adds a tool for the owner to maintain.
**If wrong:** switch to `cargo-bundle` later. The bundle id can be changed before any release.

> Decision: accept recommendation

## Useful Clarifications

### Topic: scope

#### Q9 - Does Phase 0 generate the JSON schema (`scryne schema`)?
**Recommend:** no. The `$schema` key is accepted, and schema generation comes with the Phase 3 config work. That keeps `schemars` out of Phase 0.
**If wrong:** editors get no completion for `settings.jsonc` until Phase 3.

> Decision: accept recommendation

## How to Answer

Every question needs an explicit decision, placed directly under the question it answers.

To take the recommendation as written:

> Decision: accept recommendation

To override it:

> Decision: [the answer]

To defer, because it cannot be answered yet:

> Question: [what you need first]
