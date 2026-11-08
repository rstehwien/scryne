# Spec 003-projects: projects lite

## Goal

The owner keeps each piece of work as a named project in one Scryne window: its folders and files, and the agents and terminals started for it, found together in the left dock.

## Requirements

### R1 The project model

1. A project has a name and an ordered list of items, each a folder or a file. Projects keep the order they were made in; the first project is the top one.
2. A session stays in its project until Scryne forgets it: its process has exited and it has no tab. A project left with no item and no session is removed.
3. Any folder or file can be added to any project, even one that holds, sits inside or is another item of any project. Adding one it already holds adds nothing.
4. A directory that shows in several places is listed, watched and checked by Git once. A change on disk shows everywhere it appears; expansion belongs to each place, and the panel's one selection is a row.
5. An item inside a repository shows that repository's Git status, whether or not the repository's root is listed anywhere.
6. Projects, their names, items and order, and each session's project survive quit and relaunch. `workspace.json` keeps its closed-folder list untouched.
7. A `workspace.json` holding a folder list becomes one project, named after the first folder, holding those folders and every restored session. With no folders and no sessions, there is no project.
8. A restored session whose project no longer exists joins the first project, else a new one named after its start directory.
9. `scryne FOLDER` selects and reveals FOLDER in the first project holding it, as an item or inside one. With none, a new project named after FOLDER holds it.

### R2 The Projects panel

1. The Projects panel takes the Explorer's place. Its header reads PROJECTS and has New project…, Collapse All and Refresh.
2. Each project is a row with its name, expanded by default. Under it come its sessions, agents first and then terminals, with their tabs' icons and labels, marked once exited; then its items, each folder a lazily loaded, watched file tree with Git status.
3. Clicking a session row focuses its tab, reopening one if it has none.
4. A project row's menu has New session…, New terminal, Add folder…, Add file…, Rename and Remove project. Rename edits the name in place and refuses an empty one.
5. Remove project is enabled only while none of the project's sessions is running. Removing closes its exited sessions' tabs; open files stay open.
6. A file or directory row's menu has Copy path and, below an item, Copy relative path, relative to that item. An item row's menu also has Remove from project; the item's open files and running sessions stay.
7. With no project, the panel shows "No project yet" and a New project… button.
8. The command palette offers New project… and Add folder…, which adds to the project a new session would join (R4.1). Nothing offers Open folder…, Close folder or Open recent.
9. A link reveals its path in the focused session's project when that project holds it, else in the first project that does, under the deepest item holding it. A path in no project gets a notice.

### R3 New project

1. New project… opens a dialog with a name field, Add folders or files…, which uses the native picker and lists the choices, and a profile list with None selected.
2. Create is enabled once the name is not empty and at least one item or a profile is chosen. Create makes and selects the project and starts the profile's session in R4.2's directory.
3. Escape or Cancel makes nothing.

### R4 Sessions in projects

1. A session belongs to one project, decided when it starts:

   | Started from | Project |
   | --- | --- |
   | A row's menu, or with the Projects panel focused | the selected row's project |
   | With a session focused | the focused session's project |
   | Anywhere else, with a row selected in the panel | that row's project |
   | Anywhere else | the first project |
   | No project at all | a new project named after the start directory |

2. New session first offers the selected folder (a selected file's folder) when a row decided the project, the focused session's start directory when a session did; otherwise, or when that directory is gone, the project's first folder (a file item's folder), else home.
3. The New session picker, and the tab tooltip after the profile and directory, name the session's project.
4. A session's row leaves its project's list when Scryne forgets the session.

## Acceptance

- A `workspace.json` holding two folders and a layout holding two sessions start as one project named after the first folder, holding both of each; a relaunch changes nothing.
- New project… `tunnels` with no items and the shell profile makes one terminal in the home directory under it; New terminal from its row adds a second. Both are under it after a relaunch. When one exits, its row stays, marked exited, until its tab closes.
- With projects A and B, selecting a folder of B and starting `claude` from New session starts it in that folder, lists it under B, and its tooltip names B. With an agent of A focused afterwards, Ctrl+Shift+N offers A and that agent's start directory.
- With A holding `~/src` and B holding `~/src/scryne`, `~/src/scryne/app` and `~/src/dragon-academy`, a change to `~/src/scryne/app/Cargo.toml` shows, with its Git status, in all three trees. On Linux, inotify watches equal the distinct directories listed plus one Git directory per tracked repository.
- `scryne ~/src/scryne` selects it in B; `scryne /tmp/x` adds a project `x` holding it.
- Remove project is disabled while a project's terminal runs; Remove from project on a folder with an open file leaves the file's tab open.
- Clicking a file item opens it as a file row would.
