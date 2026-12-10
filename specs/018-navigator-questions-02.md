# 018-navigator questions 02

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

Questions 2, 7 and 9 of [questions 01](018-navigator-questions-01.md) had no
decision and come back here as 1, 3 and 5; 2, 4 and 6 answer the questions
left on 4, 8 and 11.

## Agents and shells

Checked: `docs/scryned-protocol.md` (`project.remove` with `orphan`,
`session.move`, `terminal.create` with `projectId: null`, "Nothing
recreates a session by itself"); `scry/src/main.rs` and `terminal.rs`
(`scry new` without `--project` sends `projectId: null`);
`scryned/src/workspace.rs` (`session_move`, implemented and tested).

1. Where do sessions outside every project show?

   A session leaves a project in two ways: Remove project with Keep running
   (`project.remove` with `orphan`), and `scry new` without `--project`. It
   is never adoption: `scryned` lists only processes it started itself, and
   nothing in the protocol attaches a `claude` running in another terminal
   window. Moving between projects needs no protocol change: `session.move`
   is in 0.2, and the spec now has Move to project… (from your question 10
   answer). A session cannot move to another workspace, because its process
   runs on that daemon's host.

   **Recommendation:** keep the spec's `No project` entry under the
   workspace, drawn only when it has any, with Move to project… on each of
   its rows. If wrong: project-less sessions show only in Attention and Go
   to.

   > Decision: accept recommendation

2. Do Agents and Shells drop their label when a group holds one row?

   **Recommendation:** no. The one-folder rule removes a tree level; a
   group label is not a level, and it carries the `+` for New agent or New
   shell. Dropping it for one row would put a lone agent beside a labelled
   Shells group, so the same row would look different depending on
   neighbours. Empty groups are already hidden. If wrong: a single agent or
   shell sits directly under the project and New agent or New shell moves
   to the project's menu only.

   > Decision: Agents and Shells can drop their folder if there is only one.  The icon will indicate what it is.  I'd like to avoid undue nesting if I can.

## Workspaces

Checked: `scry/src/run.rs` (`login`, `read_secret`), `route.rs`
(`bootstrap` runs `ssh` or `<engine> exec`, its prompts on the terminal),
`profiles.rs` (`profiles.json`), `secrets.rs` (Keychain, Credential Manager
or `secrets.json`, keyed by profile name); [022](022-getting-started-spec.md)
Starting the daemon 2.

3. How does Add workspace… log in, and what if `scry tui` starts before any
   workspace exists?

   What `scry login` needs differs by route. This machine: it starts the
   local daemon if none runs, then asks for a token secret you minted with
   `scryned token new`. SSH: it runs `ssh` to mint a token on the host, so
   `ssh` may ask for a password, a key passphrase or a new host key. Podman
   and Docker: it runs `exec` in the container, which asks nothing. WSS: it
   needs the URL, workspace ID, certificate pin or CA, and a token secret.
   "Hands the terminal" means `scry tui` suspends and `ssh` runs in the same
   window, as `git commit` opens an editor, then the TUI returns; no second
   terminal. With no profiles, the empty state offers Add workspace… (your
   question 12 answer); 022 starts the local daemon only when a local
   profile exists.

   **Recommendation:** the login code runs inside `scry tui`, from one
   dialog. This machine starts the daemon if needed and mints its token
   with `scryned token new`, as the SSH route does on its host, so it asks
   nothing; Connect to this machine does the same. WSS takes its secret in
   a masked field. Podman and Docker run in the background. SSH runs with
   `BatchMode` first; only when `ssh` needs a prompt does the TUI suspend
   and rerun it in the same window. If wrong: every route suspends the TUI
   for `scry login`, and this machine still asks for a pasted secret.

   > Decision: accept recommendation

4. Is Remove a hide, and re-adding a match by route?

   Your question 8 answer is folded as: Remove hides the workspace; its
   profile and token stay on this machine. Add workspace… naming the same
   route (this machine, SSH destination, container, or URL) shows it again
   with no login. Forget and revoke… revokes the token on the daemon and
   deletes both locally. Matching by workspace ID instead would need a
   connection, which over SSH mints a new token.

   **Recommendation:** confirm that model. If wrong: Remove deletes the
   profile but keeps the token, and re-adding looks the token up after
   connecting.

   > Decision: accept recommendation

## Folders and roots

Checked: `docs/scryned-protocol.md` (`Location` is a root plus path
segments; project items are roots; `root.add` starts repository discovery;
`search.names` indexes under roots; `file.locate` registers a standalone
root); `docs/daemon-architecture.md` (a root is "the unit of listing,
watching and repository discovery"); `docs/requirements.md` (Light
scanning); [021 questions 01](021-protocol-next-questions-01.md) 2.

5. How does the user pick a folder outside every registered root?

   A root is a folder the daemon has been told about. Every file the
   protocol names is a root plus a path inside it, so roots bound what
   clients list, read, save and watch, what the name index covers and where
   Git repositories are found. They keep scanning to folders you chose. They
   are not a security boundary: an agent or shell runs as the daemon's user
   and reaches anything that user can, as 021 notes. A `~/src` root would
   not help: each project folder must itself be a root, and `~/src` would
   index and scan every checkout under it.

   **Recommendation:** roots stay invisible. New project…, Add folder… and
   opening a file by path register what they need, and the navigator never
   shows or asks about roots. In 018, a typed path completes from `~` and
   inside registered roots; 021's `host.listFolders` then completes anywhere
   on the host, so `~/src/` lists every checkout. Removing a folder leaves
   its root registered. If wrong: 018 waits for 021, or roots get their own
   management commands.

   > Decision: accept recommendation

## Startup

Checked: `docs/tui-design.md` (startup restores the open panels and
"never silently relaunches dead sessions"); `scry/src/tui/persist.rs`
(`tui-state.toml`).

6. Doesn't `scry tui` restore everything on start anyway?

   It does: workspaces come from your profiles, projects and running
   sessions from each daemon, and open tabs, layout and expansion from
   client state, so every running agent reattaches as you left it. Resume
   is for an agent whose process has ended: you quit it, it crashed, or the
   daemon or machine restarted (state `lost`). It starts a new process with
   the agent's resume flag, such as `claude --resume <id>`, to continue the
   conversation. Startup never does that by itself, because it starts
   processes and can spend tokens.

   **Recommendation:** no change. If wrong: startup resumes lost agents
   automatically, or a later spec adds Resume all for a project.

   > Decision: accept recommendation
