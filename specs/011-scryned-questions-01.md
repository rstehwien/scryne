# Questions for 011-scryned

The working spec is [011-scryned-spec.md](011-scryned-spec.md); this file keeps
the first clarification pass. Q1, Q2, Q4, Q7 and Q9 to Q14 took their
recommendations, which the draft already stated. Q6 accepted a Zig build
dependency and no runtime one, and asked about kitty graphics: spec R5.8 now
passes unmodelled output through. The emulator is still chosen by Phase 01's
fidelity test, preferring `alacritty_terminal` when both pass because the UI
uses it. Q8's follow-up added R7.1's first sentence and raised Q17. Q3 and Q5
were answered with questions and carry into
[011-scryned-questions-02.md](011-scryned-questions-02.md) as Q15 and Q16.

## Repo context checked

- `docs/daemon-architecture.md`: ownership, lifecycle, transports, reattach and
  the Orca/Zed/REH/Paseo readings. The spec takes its candidate combination
  where the owner's model already decides it (detach like `emacsclient`, no
  silent restart, explicit stop listing sessions, rootless per-user daemon).
- `app/src/sessions/osc.rs`, `status.rs`: no GPUI dependency, so OSC parsing and
  status can move into the daemon as they are. `terminal.rs` mixes the PTY and
  Alacritty model with GPUI, attention and palettes; `identity.rs`, `config.rs`
  and `attention.rs` import GPUI.
- `app/src/sessions/launch.rs:117`: `SCRYNE_SESSION_ID` (a UUID) is already
  persisted in the layout, so it can be the daemon's session ID.
  `SCRYNE_PROTOCOL=1` there is the OSC 7501 protocol, unrelated to R3.
- `app/src/paths.rs`, `scripts/scryne-dev.sh`: state-directory overrides exist;
  there is no runtime directory or socket today, and no hook socket.
- `app/Cargo.toml`: one crate, no workspace. Scrollback is 10,000 rows
  (`terminal.rs:1170`).

## Must answer

### Topic: scope

#### Q1 - Do remote sessions appear in the UI in this cycle?
**Recommend:** no. This cycle proves remote through the CLI (`scry new`,
`ls`, `attach` over `ssh` and `docker exec`); spec 012 adds workspaces to
settings, remote sessions in projects, host labels and disconnect handling.
The protocol and the UI's connection set are multi-workspace from the start,
so 012 adds no protocol work. Remote folders, files and Git need the file
service anyway.
**If wrong:** this spec grows by a settings schema, a session picker by
workspace and disconnected-project behavior; probably a seventh phase.
> Decision: Accept recommendation

#### Q2 - Does every UI session run on the daemon, with no in-process fallback?
**Recommend:** yes. Two PTY paths double the testing and hide daemon bugs. The
development copy gets its own daemon (R6.1), so working on `scryned` never
touches the sessions of the installed Scryne.
**If wrong:** keep an in-process path behind a setting and test both.
> Decision: Accept recommendation

### Topic: protocol

#### Q3 - Control messages as JSON inside a binary envelope?
**Recommend:** yes. Control traffic is small; terminal bytes travel raw in data
frames, so JSON costs nothing that matters. It needs no schema compiler, is
readable in a log, and a later Electron or phone client decodes it natively.
Unknown fields are ignored, which gives additive minors for free.
**If wrong:** protobuf (as Zed) or MessagePack; only `scryne-protocol`'s codec
changes, since the envelope's type byte already separates control from data.
> Question: Would BSON be more efficient and also not require additional parsers?  True BSON can't be directly logged but translation is simple.  What would we use for sending raw data like files?  I wasn't sure what "control messages" entailed.  I may be thinking to far ahead for this spec.

#### Q4 - One connection carrying control and data, rather than two sockets?
**Recommend:** one, with control first and 64 KiB data chunks taken in turn
(R6.4). `ssh` and `docker exec` give one byte stream; Orca's two sockets would
mean two bridges. Bulk file transfer can later open a second connection with
its own `role`.
**If wrong:** a second socket per client, and two bridge processes per remote.
> Decision: Accept recommendation

#### Q5 - One protocol major per daemon, with the major in the socket name?
**Recommend:** yes. A UI of a new major starts a new daemon beside the old one,
which keeps its sessions; nothing is killed to upgrade. A minor upgrade needs
nothing: the running daemon keeps serving at its own minor until it is
stopped or idles out.
**If wrong:** daemons that speak two majors carry adapters, as Orca's legacy
adapters do.
> Question: Can the new major tell the old daemon to shut down when other connections close and "take over"?

### Topic: daemon

#### Q6 - How is the daemon's emulator chosen?
**Recommend:** Phase 01 records real sessions and tests an `alacritty_terminal`
serializer against `libghostty-vt`, by R10's fidelity check. Choose the
serializer if both pass: it adds no Zig toolchain to the musl and macOS builds,
it is the UI's own emulator, and Alacritty already keeps the scrollback.
**If wrong:** if only `libghostty-vt` passes, the build needs Zig; if neither
does, the cycle stops at Phase 01 and the plan is revisited.
> Decision: I'm not worried about installing Zig if it just means build time complexity.  Runtime complexity would be a problem.  `alacritty_terminal` seems like it would work fine unless people are expecting kitty graphics.  Would the daemon be able to pass that along to the client even if it can't emulate it? 

#### Q7 - Defer Paseo's separate terminal-holder process?
**Recommend:** defer. Q5 already means installing a new build never ends
sessions; only an explicit stop does. Keep session code behind one module
boundary so a holder can be split out later.
**If wrong:** a second process and its own frozen protocol in this cycle.
> Decision: Accept recommendation

#### Q8 - Exit after 10 minutes with no sessions and no connections?
**Recommend:** yes. An old daemon left by an upgrade then goes away when its
last session ends, and a live session always keeps the daemon running.
**If wrong:** a daemon stays until stopped; harmless but it accumulates.
> Decision: Accept recommendation
> Question: What keeps the daemon running on my docker or ec2 instance so I can connect and start using it?  Do I have to go manually start it?

#### Q9 - Are status and unread shared by every client?
**Recommend:** shared, held by the daemon. One person uses Scryne; reading an
agent's result on the Mac should clear it on Ubuntu too.
**If wrong:** unread becomes per `client_id`, a field on `session.changed`.
> Decision: Accept recommendation.  The expected use is that one person is using these daemons on their own accounts from multiple places.  I'd seemlessly switch between using the local UI on my linux box, my personal mac, and my work mac (maybe my phone) all pointing at the same session.  I'm not planning to share this with someone.  Its not an enterprise tool used by a team coordinating one set of agents.  Its and ADE to replace an IDE for a developer.

#### Q10 - Detached lifetime on Linux and macOS?
**Recommend:** Linux: `systemd-run --user --scope` when a user manager runs,
else `setsid`; macOS: `setsid` and a double fork. A launchd agent waits until
logout survival on the Mac is shown to matter.
**If wrong:** a launchd plist and install step on macOS now.
> Decision: Accept recommendation

### Topic: install

#### Q11 - How does `scryned` reach a remote machine or container?
**Recommend:** by hand this cycle: copy the musl binary onto `PATH` (for the
devbox, the mounted `~/src` or an image layer). The refusal message (R3.5)
says what to update. Automatic, versioned upload as Zed does is a later spec.
**If wrong:** an install step over `ssh`/`docker cp` with versioned directories.
> Decision: Accept recommendation

## Useful clarifications

#### Q12 - Is `scry attach` (a terminal client in the CLI) worth building?
**Recommend:** yes. Its checkpoint is VT bytes, so attaching only writes them to
the outer terminal and puts it in raw mode, and it tests remote and reattach
without any UI work. It also lets the owner reach an agent from a plain SSH
login.
**If wrong:** remote is tested with `ls` and a test client only.
> Decision: Accept recommendation

#### Q13 - The executable name: `scryned`?
**Recommend:** `scryned`, as the docs use. The name appears in the shorthands,
socket and docs.
**If wrong:** a rename across those before release.
> Decision: Accept recommendation

#### Q14 - Is the command-line client a separate binary from the daemon?
**Recommend:** yes. `scryned` keeps the daemon, `connect --stdio`, `start`,
`stop` and `version`, and later agent hooks, which run where the agent runs.
`scry` is a client for people, a peer of the GUI on a shared `scryne-client`
crate, and can grow (Inbox, projects, a full-screen terminal UI) without
enlarging the daemon. Two clients on one protocol keep the protocol complete.
The cost is a second file to copy where a person wants to type; one multicall
file with a symlink would remove it. Check `scry` for name clashes on Ubuntu,
macOS and the devbox before settling it.
**If wrong:** one `scryned` binary carries every subcommand, and a later
terminal UI grows inside the daemon's binary.
> Decision: Accept recommendation.  Keeping the daemon separate from any UI is preferred.

## How to answer

Put a decision directly under each question:

> Decision: accept recommendation

> Decision: [your answer]

> Question: [what you need first]

Every question needs an answer; an unanswered one stays open and blocks the fold.

Next: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 011-scryned-questions-01.md into 011-scryned-spec.md`
