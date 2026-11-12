# Questions for 011-scryned, second pass

The working spec is [011-scryned-spec.md](011-scryned-spec.md); this file keeps
the second clarification pass. The first is
[011-scryned-questions-01.md](011-scryned-questions-01.md). All five questions
took their recommendations and are folded: Q15 keeps JSON control messages,
Q16 adds `daemon.retire` and the session list in `refuse` (R3, R8, R9.5), Q17
uses a systemd scope only with linger (R7.1), Q18 runs `~/.local/bin/scryned`
over SSH with `--scryned PATH` (R6.2), and Q19 is R1's split and wasm check.
Q16's note about versions during development raised Q20, in
[011-scryned-questions-03.md](011-scryned-questions-03.md).

## Must answer

### Topic: protocol

#### Q15 - Control messages as JSON, or BSON?
Control messages are the requests, replies and events in R4.2: `hello`,
`session.create`, `attach`, `resize`, status changes, `ping`. There are a few a
second at most, each well under 1 KB. Bulk bytes never go in them. Terminal
output and input travel as data frames (R2.1 type 1): raw bytes tagged with a
stream ID. File contents will go the same way in a later spec. A control
request such as `file.read` returns a stream ID, the bytes follow as data
frames, and a separate `bulk` connection can carry them so they never delay
keystrokes (Q4).

BSON would not help. For small messages it is usually no smaller than JSON:
it repeats field names as JSON does and adds length and type bytes. Each side
still needs a BSON library, including a later web or phone client, where JSON
is built in. If control traffic ever needs to shrink, CBOR or MessagePack are
the compact choices. Both have serde support, so only `scryne-protocol`'s codec
would change, as a new major.

**Recommend:** JSON for control messages, raw data frames for every bulk byte.
**If wrong:** a codec swap inside `scryne-protocol`, at the cost of logs that
need a decoder.
> Decision: Accept recommendation

#### Q16 - Can a daemon of a new major retire the old one?
Yes, if the old daemon can understand the request, so it must be in the
frozen set beside `hello`, `welcome` and `refuse`. After a `refuse`, the client
may send `daemon.retire`. The old daemon then takes no new sessions and exits
when its last session ends and its last connection closes. The new daemon
starts beside it and takes every new session.

Taking over the live sessions is a different thing. The new daemon would need
the old one's PTY file descriptors (passed over the socket), each emulator's
state, and some way to see the children's exit codes, since those children
stay children of the old process. That is the separate terminal holder of Q7,
which you deferred: with a holder, daemon majors change freely while the
holder keeps the PTYs.

Until then, sessions on an old-major daemon are invisible to a new UI.
`refuse` therefore lists them (ID, `meta` label, argv, PID), so the UI can say
"3 sessions are still running on scryned 0.4.1".

**Recommend:** add `daemon.retire` to the frozen set and the session list to
`refuse`. Live takeover comes with the terminal holder. Keep majors rare by
making every possible change a minor.
**If wrong:** live takeover now means building the holder (Q7) in this cycle.
> Decision: Accept recommendation.  During development I won't mind replacing the scryned regularly.  I expect minors will be very common during this time and the first major is when I'm "done" and ready to make public.  After that majors would be rare.

### Topic: lifetime and install

#### Q17 - Use a systemd scope only when the user has linger enabled?
R7.1 puts the daemon in `systemd-run --user --scope` whenever a user manager
runs. Without linger, though, the user manager stops when the last login ends,
and its scopes stop with it. On an EC2 host, logging out of SSH would end every
agent. A plain `setsid` process survives logout under Ubuntu's
`KillUserProcesses=no`.

**Recommend:** use a scope only when `loginctl show-user` reports
`Linger=yes`. Otherwise use `setsid`, and `scryned start` warns when
`KillUserProcesses=yes` and linger is off, naming `loginctl enable-linger`.
**If wrong:** without the scope, a desktop daemon shares the UI's application
cgroup, so an out-of-memory kill aimed at the UI can take the daemon too.
> Decision: Accept recommendation

#### Q18 - Where do the transport shorthands find `scryned` on the far side?
`ssh host scryned` runs a non-interactive shell, and Ubuntu's `.bashrc` returns
before `~/.profile` would add `~/.local/bin` to `PATH`, so a copy installed
there is not found. `docker exec` uses the image's `PATH`.

**Recommend:** shorthands run `~/.local/bin/scryned` over SSH and `scryned`
from `PATH` in containers. `--scryned PATH` (in `scry`, and per workspace in
spec 012's settings) overrides either. R3.5's update message names the path it
ran.
**If wrong:** people must edit their shell startup files before the first
remote connection works.
> Decision: Accept recommendation

### Topic: other UIs

#### Q19 - Is the client's shared core I/O-free and checked to build as WebAssembly?
The split exists for remote machines and so the UI can be replaced, for
example by Electron. A wasm module cannot open a socket or start `ssh`; Node
would do the I/O and pass bytes in. Spec R1 now splits the client:
`scryne-client` holds the state (handshake, requests, attach offsets,
controller, reconnect timing) and does no I/O; `scryne-transport` does the I/O
for the GPUI app and `scry`. R1.4 builds both core crates for
`wasm32-unknown-unknown`, so a socket call cannot creep into the core. The
checkpoint is VT bytes, so xterm.js replays it without shared emulator code.

**Recommend:** accept R1's split and R1.4's build check. Write no Electron
or wasm bindings until an Electron UI is actually started.
**If wrong:** without the check, the core picks up I/O, and an Electron UI
reimplements the client in TypeScript or uses a native Node addon
(`napi-rs`), which needs builds per platform.
> Decision: Accept recommendation

## How to answer

Put a decision directly under each question:

> Decision: accept recommendation

> Decision: [your answer]

> Question: [what you need first]

Every question needs an answer; an unanswered one stays open and blocks the fold.

Next: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 011-scryned-questions-02.md into 011-scryned-spec.md`
