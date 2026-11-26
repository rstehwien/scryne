# 013-scryned questions 05

From the review notes in [questions 04](013-scryned-questions-04.md). Answer
each with `> Decision:` under it, then run `fold-questions` for this file.
`> Decision: accept recommendation` takes the recommendation as written.

## Routes

Checked: `docs/scryned-protocol.md:181-201`. The container route is already a
`docker exec` byte bridge with no SSH. The listener is "loopback-only by
default", so a daemon setting can add another listen address.

1. You asked whether a container needs SSH. It does not. The old diagram drew
   the laptop's route to a container on another machine, which needs SSH to
   reach that machine first. A published port also works: the daemon inside
   the container listens on the container interface, and the host maps it.
   Which container routes does 013 build?

   **Recommendation:** both, with no SSH. `scry login --docker <container>`
   (or `--podman`) runs `exec` once to read the endpoint descriptor and mint a
   token. After that, scry connects straight to the published port if the
   profile names one, and otherwise carries traffic over the exec bridge. The
   bridge matters because a port cannot be published on a container that
   already exists. Publish to host loopback (`-p 127.0.0.1:P:P`) unless you
   want other machines to reach it. If this is wrong, a container created
   without a published port cannot be reached.
   
   > Decision: accept recommendation

## Credentials

Checked: `docs/scryned-protocol.md:255-300` (lineage, `descendants`,
`full`/`viewer` scope).

2. Remove token lineage?

   **Recommendation:** yes. Every token is independent. `credential.issue`
   makes a token with no parent, revoke removes exactly one token, and
   `scryned token revoke --all` stays as the recovery path. `issuerId`,
   `descendants` and the tombstones go. Use one token per device so revoking a
   lost laptop leaves the others working; nothing stops you from sharing one.
   
   > Decision: accept recommendation

3. Remove the `viewer` token scope?

   **Recommendation:** yes; every token has your full authority. A viewer token
   can already type into a terminal, and a shell can do everything the scope
   forbids, so it protects very little. A lost phone is handled by revoking its
   token. If this is wrong, the daemon carries a second authority level that
   gives a false sense of safety.
   
   > Decision: accept recommendation

4. The lightest client profile is called `viewer`, but a phone must send prompts
   and make small edits, such as answering questions in Markdown. What does
   the lightest profile include?

   **Recommendation:** rename it `light` and add a simple save: replace a whole
   text file with the observed revision. On conflict the client shows your text
   and the daemon's text side by side, and you choose; there is no merge and no
   recovery store. `editor` (merge, recovery, deletion restore) and `preview`
   stay as they are. The cost is that a phone edit can be lost if the app is
   killed before Save.
   
   > Decision: accept recommendation

## Attention

Checked: `docs/scryned-protocol.md:566-570, 620-633` and
`app/crates/scryne-status/src/osc.rs:174`. Attention today comes from OSC 7501
reports, OSC 7 and 133 shell boundaries, BEL, `monitor` exit, hook reports,
and `WatchRule` regular expressions in launch profiles. `WatchRule` already
covers `Enter Password:`, and a launch profile or `terminal.create` can carry
its own rules.

5. Should the daemon also read the common desktop notification sequences?

   **Recommendation:** yes, in 013. OSC 9 (iTerm2, Windows Terminal), OSC 777
   `notify` (foot, Ghostty, rxvt) and OSC 99 (kitty) set `needsInput` with their
   text as the message, source `report`. OSC 9;4 is a progress report and
   sets `working`, not attention. I do not know OSC 26 as a notification
   sequence; name the program that sends it and it can be added. If this is
   wrong, tools that only send standard notifications never reach the Inbox.
   
   > Decision: accept recommendation.  OSC 26 is informational https://otty.sh/learn/osc-26-terminal-agent-protocol/ right now it just seems proposed

## Limits

Checked: `docs/scryned-protocol.md:873, 905, 1060, 1086-1098`. You asked how
large files and long terminal backlogs move:

| Data | How it moves | Default bound |
| --- | --- | --- |
| File read | Ranges of at most 4 MiB, streamed with credit; read any size range by range | Hash check up to 1 GiB |
| File save | One upload, verified, then a conditional replace | 16 MiB per save; 256 MiB upload staging |
| Terminal backlog | A checkpoint carries the newest 200 rows; older rows page 1000 at a time | 10,000 rows kept per session |

Every limit is a daemon setting and is advertised to clients.

6. Are those defaults right?

   **Recommendation:** keep them. A file over the save limit opens read-only
   with a "too large to save here" note, and Open still hands it to a local
   tool. Raise `terminalScrollbackRows` in settings if 10,000 rows is too few.
   
  > Decision: accept recommendation.

## scry commands

Checked: `specs/013-scryned-spec.md` R3. It has file read and save but no
directory listing.

7. You asked whether scry commands can list projects, list folders, list
   changed files, download a file, edit it locally and upload it. Should they?

   **Recommendation:** yes. Everything a UI does except rendering is a command.
   Add a directory listing (`file.list`) and `scry edit <file>`: it downloads
   the file, runs `$VISUAL` or `$EDITOR` on the copy, and saves it with the
   revision it downloaded. On conflict it keeps your copy and prints both
   revisions. `scry get` and `scry put --rev` do the same in two steps.

    > Decision: accept recommendation.
