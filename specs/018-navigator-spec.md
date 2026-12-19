# Spec 018-navigator: one Files tree, Agents and Shells, and managing what the navigator shows

## Goal

The navigator shows each workspace, its projects, their agents and shells,
and one Files tree per project with Git status, and lets the user add,
rename and remove workspaces, projects, project folders, agents and shells,
and move agents and shells between projects, without leaving `scry tui`.
Every empty level says what belongs there and offers the action that adds
it.

## Values

The [v3.1 mockup](../prototypes/scry-design-v3/README.md) draws these rows;
its `.txt` screens give exact characters.

| Row | Draw | Roles |
| --- | --- | --- |
| Title | `Projects`, with a `Focus mode ◉` toggle at the right | `surface.strip`, `text.muted` |
| Workspace | Full-width band: route icon, name; at the right the route word (`local`, `ssh`, `podman`, `docker`, `wss`) and a connection mark (`●` connected, `◌ stale`, `⊘` unreachable) | `surface.strip`, `workspace.route`, `workspace.connected` / `workspace.disconnected` |
| Project | Sub-header on its own shade: `▸`/`▾`, project icon, name, its folder's branch when it has one folder, and at the right its badges: attention count with the top attention glyph, and `± N` changed files | `surface.raised`; name in `text.accent` for the active project |
| Group | `AGENTS`, `SHELLS`, `FILES` label rows indented one step under the project, each with a `+` at the right | `text.muted` |
| Agent, shell | Indented under its group label, or at the label's indent when it is the group's only row; icon, name, last folder when it fits, state at the right (`↻` running, `? input`, `✗` error) | `text`, `attention.*` |
| Filter bar | One row under `FILES`: `All │ Changed` as a segmented control, then a name filter field | `surface.selected` segments; active segment `border.focused` in the focused group, `text.soft` otherwise |
| Project folder | Top-level Files entry of a project with several folders: `▸`/`▾`, folder icon, name, and at the right its branch with ahead and behind counts (`main ↑1`) | `text`, `text.muted` |
| Folder, file | Indented tree: `▸`/`▾`, icon, name, Git status letter at the right | `text`, `git.*` |
| Add folder | `+ Add folder…` as the last row of Files | `text.muted` |
| Selected row | `›` in the first column, the row on `surface.selected`, its name in `text.accent` | `surface.selected`, `text.accent` |
| Navigator area | Everything below the bands sits on `surface.navigation` | `surface.navigation` |

## Structure

1. Workspaces are bands, projects sub-headers and groups labels; only Files
   is an indented tree, and folders never draw as bands.
2. A session is an agent when it was launched from a launch profile marked
   as an agent; every other session is a shell. A shell in which the user
   starts an agent CLI stays a shell, and a row never moves between groups.
3. An agent the daemon does not detect is added as a profile with
   `agent: true` in the daemon's settings file. New agent lists every agent
   profile, and its last row names that file and key.
4. Under each project, the Agents group lists its agents and the Shells
   group its shells. A group with nothing in it is not drawn. An Agents or
   Shells group holding one row draws no label: that row takes the label's
   place, one step under the project, and its icon says whether it is an
   agent or a shell. Each group follows this on its own. Sessions outside
   every project are listed under the workspace in a `No project` entry,
   drawn only when it has any.
5. Rows and tab titles show a name, never a path. Two rows with one name in
   a list add their parent folder. The full path shows in the status line
   when a row is selected or hovered, and in Copy path.
6. A workspace or project's expansion, each folder's expansion, and each
   project's filter and Show hidden files setting persist across restarts
   in `scry`'s client state on this machine. The daemon never stores them.
7. In Focus mode, ← on the active project selects its workspace band; it
   never collapses the project.

## Files tree

1. Each project has one Files tree. A project with one folder shows that
   folder's contents at the top level; a project with several shows each
   folder as a top-level entry.
2. Folders come before files; each sorts by name, ignoring case. Folders
   show `▸` collapsed and `▾` expanded.
3. Every changed file shows its Git status letter (A, M, D, R, ?, !)
   coloured by its role in every filter mode. A folder holding a change
   shows a change mark. Ignored entries draw in `git.ignored` and hidden
   entries in `text.muted`. Each `file.list` entry carries `ignored`, true
   when its repository ignores it by the `.gitignore` rules the name index
   walks with. The filter bar's menu has a Show hidden files toggle, on by
   default; off, the project's hidden entries are not drawn.
4. A folder lists its first 2000 entries, then a row saying how many more
   there are and that Find file reaches them. The count is `total`, the
   folder's entry count, on `file.list`'s first page. `ignored` and `total`
   are optional fields of protocol 0.2.
5. The filter bar's Changed shows only changed files and the folders above
   them, all expanded. The name filter shows the files in the project's name
   index whose name contains the typed text, and the folders above them,
   expanded. All clears both.
6. Selecting a file opens it, whether or not it changed. Show changes and
   Review changes set the Changed filter.
7. Deleted files appear in Changed with `D` and open as their last committed
   text in Diff.

## Management

| Target | Commands |
| --- | --- |
| Workspace | Add workspace…, Rename, Remove, Forget and revoke…, Reconnect, Edit workspace settings… |
| Project | New project…, Rename, Remove, Add folder…, Activate |
| Project folder | Remove from project |
| Agent, shell | Rename, Move to project…, End, Resume, Remove |

1. Add workspace… asks in one dialog for a route (this machine, SSH host,
   Podman or Docker container, or a WSS URL) and a name, and logs in from
   inside `scry tui`. This machine starts the local daemon if none runs and
   mints a token with `scryned token new`, asking nothing; Connect to this
   machine does the same. Podman and Docker mint the token in the
   background. WSS asks for the URL, workspace ID, certificate pin or CA,
   and the token secret in a masked field. SSH runs `ssh` with `BatchMode`
   first; only when `ssh` needs a password, passphrase or host-key answer
   does `scry tui` suspend, rerun it in the same terminal, and return when it
   exits. A failed login shows its message and keeps the dialog's values.
2. Renaming a workspace changes its connection profile's name. Removing
   one hides it from the navigator; its connection profile and stored token
   stay on this machine, and its daemon, projects and sessions are
   untouched, which the confirmation says. Add workspace… naming a removed
   workspace's route (this machine, SSH destination, container or URL) shows
   it again with its stored token, without a login.
3. Forget and revoke… confirms, revokes the connection's own token on the
   daemon (`credential.revoke`), then deletes the profile and its token on
   this machine. When the workspace is not connected, it deletes them
   locally and the confirmation says the token stays valid until revoked on
   the daemon's host.
4. New project… asks for a name and a first folder, both required. Add
   folder… adds a folder to a project. Both take a path typed on the
   workspace's host and register the folder as a root; `root.add` on
   `scryned` expands a leading `~` or `~/` to its user's home. The path
   completes from the registered roots that start with what is typed, then
   from the folders inside a root through `file.list`. On this machine,
   roots under the home show with `~` and a typed `~` completes. The
   navigator never shows roots or asks about them.
5. Removing a project confirms and says that it changes every client and
   deletes no files. When the project has agents or shells, the dialog lists
   them and offers Keep running, the default button, which moves them to
   `No project`, and End them.
6. Removing a folder from a project deletes no files, leaves its root
   registered, and is refused, with the reason, while it is the project's
   last folder.
7. Move to project… moves an agent or shell, including one under
   `No project`, to another project of its workspace (`session.move`).
8. End asks for confirmation while the process runs. Resume starts a new
   session from an exited or lost one with its profile's resume rule
   (`terminal.resume` with `auto`), continuing an agent's conversation.
   Remove clears an exited or lost one and its kept screen. Rename sets the
   name shown in rows and tabs.
9. Each command is in the target's context menu and the palette. A group
   label's `+` runs New agent, New shell or New file in that project; New
   file asks for a name in the project's first folder. New agent and New
   shell are also in the project's context menu and the palette. Edit
   workspace settings… is listed unavailable, with the reason "opens the
   daemon's settings file once protocol 0.3 (021) serves it".

## Empty states

1. With no connection profiles, the navigator explains that a workspace is a
   `scryned` daemon on this machine, in a container or on a remote host, and
   offers Add workspace…; when a local daemon answers, it also offers
   Connect to this machine.
2. A connected workspace with no projects offers New project….
3. A project without sessions offers New agent here and New shell here,
   each starting in its first folder; one with no folders also offers Add
   folder….
4. `scripts/tui-sandbox.sh --empty` and `scripts/tui-sandbox.ps1 -Empty`
   start the sandbox's daemons with no connection profiles, projects or
   roots.

## Acceptance

1. End-to-end tests open a changed and an unchanged file from the Files
   tree and from Find file; find folders first with `▸`/`▾`; find the
   2000-entry row; switch to Changed and back; and find expansion, filter
   and Show hidden files restored after a restart.
2. End-to-end tests run each management command against temporary daemons,
   including Remove project with each session choice, Move to project… from
   `No project`, refusal of a last folder, a removed workspace whose daemon
   keeps its sessions and which Add workspace… shows again without a login,
   and Forget and revoke… after which the daemon refuses the token.
3. A test runs Add workspace… for this machine, which asks nothing, and for
   SSH through the harness's `sshd`, and finds the new workspace connected;
   a failed login returns to the dialog with its message.
4. A test launches a fixture profile marked as an agent, and a shell that
   runs the same program, and finds each in its group's place with no
   label; after a second agent and a second shell start, the fixture agent
   is under Agents and the shell under Shells.
5. A test starts from `--empty` and reaches a running shell through the
   empty states alone.
6. Review captures show the navigator with several workspaces, the filter
   modes, and each empty state.
