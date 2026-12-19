# 018-navigator questions 03

Raised while planning. Implementation goes ahead with each recommendation as
a draft. None is folded into the spec until you answer.

## What the daemon tells the Files tree

Checked: `specs/018-navigator-spec.md` Files tree 3–4;
`docs/scryned-protocol.md` `file.list` (line 651: entries carry `hidden`
and `repositoryId`, nothing about ignore rules) and Page fields (line 595:
`items`, `nextCursor`, `snapshotId`, no count); `git.status` (line 747),
which lists no ignored file; `scryned/src/files/calls.rs` `list`, which
reads and sorts the whole folder before paging. Responses may gain fields:
"Unknown response/event fields are ignored" (line 72).

1. How does `scry tui` know an entry is ignored, to draw it in
   `git.ignored` with `!`?

   **Recommendation:** `scryned` adds an optional `ignored: boolean` to
   each `file.list` entry, true when the entry's repository ignores it,
   decided with the same `.gitignore` rules the name index walks with. It
   is additive, so 0.2 clients and daemons still work together, and
   `docs/scryned-protocol.md` documents it. If wrong: ignored entries draw
   as ordinary ones until 021's protocol 0.3 adds a way.

   **Draft in use:** Phase 05.

   > Decision: accept recommendation

2. Where does the 2000-entry row's "how many more" come from?

   **Recommendation:** `file.list`'s first page gains an optional
   `total: Count`, the folder's entry count, which the daemon already has
   because it reads the whole folder before paging. Additive, as in 1. If
   wrong: the row says only that more entries exist ("More than 2000
   entries; Find file reaches them"), or the client pages on to count,
   which costs a request per 200 entries.

   **Draft in use:** Phase 05.

   > Decision: accept recommendation

## Paths typed on another host

Checked: `specs/018-navigator-spec.md` Management 4;
[questions 02](018-navigator-questions-02.md) 5 (completion from `~` and
inside roots in 018, anywhere with 021's `host.listFolders`);
`docs/scryned-protocol.md` `root.add` (line 645: `nativePath` as typed);
`scryned/src/terminals/launch.rs`, which expands `~` only in launch
profiles. Only the daemon knows its user's home on an SSH, container or
WSS host.

3. Who turns `~` into the host's home, and what does "complete from `~`"
   offer before 021?

   **Recommendation:** `root.add` on `scryned` expands a leading `~` or
   `~/` in `nativePath` to its user's home, documented in
   `docs/scryned-protocol.md`. Completion offers the registered roots
   whose path starts with what is typed (shown with `~` for the home),
   then the folders inside a root through `file.list`. Typing `~/src/`
   thus lists the checkouts already registered; every other folder there
   waits for 021. If wrong: `scry tui` expands `~` only for this machine,
   and other hosts take absolute paths until 021.

   **Draft in use:** Phase 07.

   > Decision: accept recommendation (folded with the Phase 07 form; under protocol 0.2 `scry tui` knows only this machine's home, so roots on other hosts cannot show or complete with `~`)

## Edit workspace settings…

Checked: `specs/018-navigator-spec.md` Management (line 82 lists it);
[021](021-protocol-next-spec.md) Settings file 5–7, which define it on
`daemon.settingsFile` and `daemon.saveSettings`, new in protocol 0.3;
`docs/tui-design.md` (line 542); `tui/commands.rs`, which lists commands
of later phases as unavailable with the reason.

4. What does Edit workspace settings… do in 018?

   **Recommendation:** it is listed in the band's context menu and the
   palette, unavailable with the reason "opens the daemon's settings file
   once protocol 0.3 (021) serves it", as the registry lists other later
   commands. New agent's last row names the settings file and the
   `agent: true` key instead. If wrong: 018 opens the settings file of
   this machine's daemon as an ordinary file, which needs a root for the
   daemon's configuration folder, and nothing for other hosts.

   **Draft in use:** Phase 04.

   > Decision: accept recommendation

## A project with no folders

Checked: `specs/018-navigator-spec.md` Management 4 (New project… asks for a
first folder), Empty states 3 (a project with no folders or sessions offers
New shell here) and Acceptance 5 (reach a running shell from `--empty`
through the empty states alone); `docs/tui-design.md` ("Creating a project
does not require a folder"). As written, no empty state reaches New shell
here: a new project always has a folder, and a project with folders and
no sessions draws no Shells group.

5. Does New project… require a first folder?

   **Recommendation:** yes, it stays required. Any project without sessions
   offers New agent here and New shell here, each starting in its first
   folder. Empty state 3 is then reached by every new project. Under
   protocol 0.2 a project with no folders cannot start a session, because
   `terminal.create` needs a `cwd` in a registered folder. If wrong: a
   project without folders starts its sessions in the host's home, which
   registers `~` as a folder and puts the whole home in the name index.

   **Draft in use:** Phase 09.

   > Decision: accept recommendation

## Focus mode and ←

Checked: `specs/018-navigator-spec.md` Structure and Focus mode, and
`tui/app/keys.rs`. In Focus mode, ← on the active project selects its
workspace band rather than collapsing the project. The spec does not say
which is right.

6. What does ← do on the active project in Focus mode?

   **Recommendation:** keep the current behaviour (it selects the band).
   Collapsing the only project shown would leave an empty navigator. If
   wrong: ← collapses the project as it does outside Focus mode.

   **Draft in use:** none; current behaviour unchanged.

   > Decision: accept recommendation
