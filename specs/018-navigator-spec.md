# Spec 018-navigator: one Files tree, Agents and Shells, and managing what the navigator shows

## Goal

The navigator shows each workspace, its projects, their agents and shells,
and one Files tree per project with Git status, and lets the user add,
rename and remove workspaces, projects, project folders, agents and shells
without leaving `scry tui`. Every empty level says what belongs there and
offers the action that adds it.

## Values

The [v3.1 mockup](../prototypes/scry-design-v3/README.md) draws these rows;
its `.txt` screens give exact characters.

| Row | Draw | Roles |
| --- | --- | --- |
| Title | `Projects`, with a `Focus mode ◉` toggle at the right | `surface.strip`, `text.muted` |
| Workspace | Full-width band: route icon, name; at the right the route word (`local`, `ssh`, `podman`, `docker`, `wss`) and a connection mark (`●` connected, `◌ stale`, `⊘` unreachable) | `surface.strip`, `workspace.route`, `workspace.connected` / `workspace.disconnected` |
| Project | Sub-header on its own shade: `▸`/`▾`, project icon, name, its folder's branch when it has one folder, and at the right its badges: attention count with the top attention glyph, and `± N` changed files | `surface.raised`; name in `text.accent` for the active project |
| Group | `AGENTS`, `SHELLS`, `FILES` label rows indented one step under the project, each with a `+` at the right | `text.muted` |
| Agent, shell | Icon, name, last folder when it fits, state at the right (`↻` running, `? input`, `✗` error) | `text`, `attention.*` |
| Filter bar | One row under `FILES`: `All │ Changed` as a segmented control, then a name filter field | `surface.selected` segments; active segment `border.focused` in the focused group, `text.soft` otherwise |
| Project folder | Top-level Files entry of a project with several folders: `▸`/`▾`, folder icon, name, and at the right its branch with ahead and behind counts (`main ↑1`) | `text`, `text.muted` |
| Folder, file | Indented tree: `▸`/`▾`, icon, name, Git status letter at the right | `text`, `git.*` |
| Add folder | `+ Add folder…` as the last row of Files | `text.muted` |
| Selected row | `›` in the first column, the row on `surface.selected`, its name in `text.accent` | `surface.selected`, `text.accent` |
| Navigator area | Everything below the bands sits on `surface.navigation` | `surface.navigation` |

## Structure

1. Workspaces are bands, projects sub-headers and groups labels; only Files
   is an indented tree, and folders never draw as bands.
2. Under each project, the Agents group lists sessions whose profile is an
   agent and the Shells group lists the rest. A group with nothing in it is
   not drawn. Sessions outside every project are listed under the workspace
   in a `No project` entry, drawn only when it has any.
3. Rows and tab titles show a name, never a path. Two rows with one name in
   a list add their parent folder. The full path shows in the status line
   when a row is selected or hovered, and in Copy path.
4. A workspace or project's expansion, each folder's expansion and each
   project's filter persist in client state across restarts.

## Files tree

1. Each project has one Files tree. A project with one folder shows that
   folder's contents at the top level; a project with several shows each
   folder as a top-level entry.
2. Folders come before files; each sorts by name, ignoring case. Folders
   show `▸` collapsed and `▾` expanded.
3. Every changed file shows its Git status letter (A, M, D, R, ?, !)
   coloured by its role in every filter mode. A folder holding a change
   shows a change mark. Ignored entries draw in `git.ignored`. Hidden
   entries draw in `text.muted`; the filter bar's Show hidden files toggle,
   on by default, hides them per project.
4. A folder lists its first 2000 entries, then a row saying how many more
   there are and that Find file reaches them.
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
| Workspace | Add workspace…, Rename, Remove, Reconnect |
| Project | New project…, Rename, Remove, Add folder…, Activate |
| Project folder | Remove from project |
| Agent, shell | Rename, End, Resume, Remove |

1. Add workspace… asks for a route (this machine, SSH host, Podman or Docker
   container, or a WSS URL) and a name, then hands the terminal to
   `scry login` with those arguments, so passwords and host-key prompts work
   as in a shell, and returns to `scry tui` when it exits. A failed login
   shows its message and keeps the dialog's values.
2. Renaming a workspace changes its connection profile's name. Removing one
   deletes its connection profile and stored token on this machine; the
   daemon, its projects and its sessions are untouched, which the
   confirmation says.
3. New project… asks for a name and a first folder. Add folder… adds a
   folder to a project. Both take a path typed on the workspace's host, with
   `~` for its home and completion inside registered roots, and register the
   folder as a root.
4. Removing a project confirms, says that it changes every client and
   deletes no files, and chooses for its agents and shells: keep them running
   outside any project, or end them, listing them.
5. Removing a folder from a project deletes no files and is refused, with the
   reason, while it is the project's last folder.
6. End asks for confirmation while the process runs. Resume starts a new
   session from an exited or lost one with its profile's resume rule. Remove
   clears an exited or lost one and its kept screen. Rename sets the name
   shown in rows and tabs.
7. Each command is in the target's context menu and the palette. A group
   label's `+` runs New agent, New shell or New file in that project; New
   file asks for a name in the project's first folder.

## Empty states

1. With no connection profiles, the navigator explains that a workspace is a
   `scryned` daemon on this machine, in a container or on a remote host, and
   offers Add workspace…; when a local daemon answers, it also offers
   Connect to this machine.
2. A connected workspace with no projects offers New project….
3. A project with no folders or sessions offers Add folder…, New agent here
   and New shell here.
4. `scripts/tui-sandbox.sh --empty` and `scripts/tui-sandbox.ps1 -Empty`
   start the sandbox's daemons with no connection profiles, projects or
   roots.

## Acceptance

1. End-to-end tests open a changed and an unchanged file from the Files
   tree and from Find file; find folders first with `▸`/`▾`; find the
   2000-entry row; switch to Changed and back; and find expansion and
   filter restored after a restart.
2. End-to-end tests run each management command against temporary daemons,
   including Remove project with each session choice, refusal of a last
   folder, and a removed workspace whose daemon keeps its sessions.
3. A test runs Add workspace… for this machine and for SSH through the
   harness's `sshd`, and finds the new workspace connected; a failed login
   returns to the dialog with its message.
4. A test starts from `--empty` and reaches a running shell through the
   empty states alone.
5. Review captures show the navigator with several workspaces, the filter
   modes, and each empty state.
