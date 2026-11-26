# 013-scryned questions 06

From the plan review and [the design review](013-scryned-design-review.md).
Answer each with `> Decision:` under it, then run `fold-questions` for this
file. `> Decision: accept recommendation` takes the recommendation as written.

## Platforms and tooling

Checked: `app/crates/scryned/Cargo.toml` (synchronous daemon on `libc` and
`poll`), `app/Cargo.lock` (`tokio`, `rustls` and `ring` arrive only through
GPUI), `crates/scryned/src/pty.rs:7-55`. No 013 artifact or doc names a runtime,
WebSocket or TLS crate. This machine has `clang`, `ssh`, `sshd` and `node`, and
no Docker, Podman, MinGW or Windows/macOS Rust target.

1. Which async runtime, WebSocket and TLS crates does 0.2 use?

   **Recommendation:** `tokio`, `tokio-tungstenite` over `rustls` with the
   `ring` provider, and `rcgen` for the generated ECDSA certificate. These are
   the most widely used and audited choices; `ring` builds on Windows without
   the CMake and NASM that `aws-lc-rs` needs. ConPTY's synchronous pipes run on
   blocking threads. If wrong: replacing the runtime touches every service.
   
   > Decision: accept recommendation

2. When do macOS and Windows first run?

   **Recommendation:** Phase 04 puts PTY/process, protected storage, filesystem
   and launcher behind adapter interfaces, and Windows code is compile-checked
   on Linux every phase from then on (`x86_64-pc-windows-gnu` target plus
   MinGW-w64). After the terminal phase, a developer-run phase smoke-tests
   connect, launch, input, resize, client exit, reattach and end on a native
   Mac and Windows machine. `implement-spec` stops there and resumes after you
   record the result. If wrong: six more service phases are built on
   Linux-shaped assumptions.
   
   > Decision: accept recommendation

3. How is the container route tested?

   **Recommendation:** install rootless Podman on this machine so the
   container route, bridge loss and a daemon started independently of its
   exec bridge are automated tests. Docker is checked by you in Phase 14. If
   wrong: the container route has only manual evidence.
   
   > Decision: accept recommendation.  I installed podman and the podman-docker compatability

4. Is a native Linux arm64 run part of 013 acceptance?

   **Recommendation:** yes, run by you in Phase 14 when arm64 hardware is
   available; otherwise Phase 15 records it as an evidence gap rather than a
   pass. If wrong: the platform table's arm64 row stays unproven.
   
   > Decision: I may not have all the testing environments discussed.  I have this AMD Strix Halo machine with dual boot Ubuntu and Windows, a Mac Mini (barebones M4), and my work Macbook Air.  Not sure how I can test arm64.  Maybe GitHub Actions for some CI and manually test on the environments I have. 

## Protocol contract

Checked: `docs/scryned-protocol.md:458-466, 733-768, 1217-1252` (input credit),
`80-103, 916-918, 932-948` (locations, links, save),
`49-53, 371-372, 942` (light save), `896-910` (ranged reads).

5. How does a client learn which input bytes reached the PTY?

   **Recommendation:** credit becomes flow control only and returns when the
   daemon consumes a frame, written or refused. A new
   `event.inputDelivered {attachmentId, offset, length}`, coalesced within
   `inputCreditCoalesceMs`, reports written bytes. With `event.inputRefused`,
   every sent byte ends as delivered, refused or, after loss, uncertain. Today
   the example credits 65536 before any delivery, and refused bytes either
   exhaust the window or make credit meaningless. If wrong: one event type to
   remove.
   
   > Decision: accept recommendation

6. What does `replace` do when the final component is a symlink or reparse
   point, and how are daemon writers serialized?

   **Recommendation:** replace follows a final link and publishes atomically
   in the target's directory when the target is inside a registered root, and
   refuses with `unsupported` otherwise. Create never follows a link. Daemon
   writers serialize on the resolved native target, so nested roots and case
   aliases share one lock. If wrong: dotfiles edited through links either
   lose the link or refuse to save.
   
   > Decision: accept recommendation

7. What does a light client keep after the user presses Save?

   **Recommendation:** no draft, as decided in questions 05, but each submitted
   save (operation ID, target, expected revision, submitted bytes) is recorded
   through the host storage adapter until its outcome is known, then deleted.
   If storage is refused, the save is still sent and the client says its
   outcome will not survive a restart. If wrong: a phone killed mid-save cannot
   tell whether the save landed.
   
   > Decision: accept recommendation

8. How do ranged reads of one large file stay consistent?

   **Recommendation:** the first range observes and hashes the whole file once
   and returns its revision. Later ranges bound to that revision check only
   length, modified time, change time and `nativeId` before and after each
   range. The client hashes the assembled bytes against the digest and discards
   them on mismatch. Today a 1 GiB file read in 4 MiB ranges is hashed 256
   times. If wrong: a metadata-preserving in-place write is caught at the end
   rather than mid-read, which `consistency: checked` already permits.
   
   > Decision: accept recommendation

## Scope

Checked: spec R2.3-4 and R5.2, `app/crates/scryne-client/tests/wasm.rs` (a
build test only), `docs/scryned-protocol.md:174-211, 245-258`.

9. How much of the WebAssembly and browser path does 013 prove?

   **Recommendation:** 013 adds a Node test host that loads the actual WASM
   core through a minimal JavaScript adapter and runs connect, sync, attach,
   input and a save conflict against a real daemon. Real browsers, phones,
   page suspension and Origin from a real page go to the client spec. Private
   WSS supports one certificate deployment: certificate and key files named in
   daemon settings, as `tailscale cert` produces, tested with a throwaway local
   CA. If wrong: browser-only problems surface in the client spec.

   > Decision: accept recommendation
   
## Notes

### Podman installed
All of the following works
```
sudo apt update
sudo apt install -y podman uidmap passt

grep "$USER" /etc/subuid /etc/subgid

podman info --format '{{.Host.Security.Rootless}}'

podman run --rm docker.io/library/hello-world

sudo apt install -y podman-docker
```