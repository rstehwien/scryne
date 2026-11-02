# Spec 003-projects: projects lite

## Goal

The owner keeps each piece of work as a named project in one Scryne window: its folders and files, and the agents and terminals started for it, found together in the left dock.

## Requirements

### R1 The project model

1. A project has a name and an ordered list of items. Each item is a folder or a single file.
2. A project always holds at least one item or one session that has not ended. A project left with neither is removed.
3. Any folder or file can be added to any project, including one that is, holds or sits inside an item of the same or another project. Adding an item the project already holds adds nothing.
4. A directory that shows in several places is listed, watched and checked by Git once. A change on disk shows in every place it appears; expansion and selection belong to each place.
5. Projects, their names, items and order, and each session's project survive quit and relaunch.
6. The first start that finds Phase 0's open folders makes one project of them, named after the first folder, holding them and every restored session. With no folders and no sessions, there is no project.
7. A restored session whose project no longer exists joins the first project, or a new project named after its start directory when there is none.

### R2 The Projects panel

1. The Explorer's place in the left dock holds the Projects panel. Its header reads PROJECTS and has New project…, Collapse All and Refresh.
2. Each project is a row with its name, expanded by default. Under it come its sessions that have not ended, agents first and then terminals, each with its tab's icon and label; then its items, each folder a file tree that loads, watches and shows Git status as the Explorer's folders do.
3. A click on a session row focuses that session's tab, reopening a tab for a session that has none.
4. A project row's context menu has New session…, New terminal, Add folder…, Add file…, Rename and Remove project. Rename edits the name in place; an empty name is refused.
5. Remove project is enabled only while the project has no session that has not ended. It removes the project and its items; open files stay open.
6. An item row's context menu has Remove from project, which removes the item; its open files and running sessions stay. Removing the last item of a project with no sessions removes the project (R1.2).
7. With no project, the panel shows "No project yet" and a New project… button.

### R3 New project

1. New project… (header, empty panel, command palette) opens a dialog with a name field, Add folders or files…, which uses the native picker and lists the choices, and a profile list with None selected.
2. Create is enabled once the name is not empty and at least one item or a profile is chosen. Create makes the project, adds the items, selects the project row, and starts the chosen profile's session in it.
3. Escape or Cancel makes nothing.

### R4 Sessions in projects

1. A session belongs to one project, decided when it starts:

   | Started from | Project |
   | --- | --- |
   | A project's or item's row menu, or with a row selected in the panel | that row's project |
   | Anywhere else, with a session focused | the focused session's project |
   | Anywhere else | the first project |
   | Anywhere, with no project | a new project named after the start directory |

2. The directory New session offers first is the selected folder (a selected file's folder), else the focused session's start directory when that session is in the same project, else the project's first folder (a file item's folder), else the home directory.
3. The New session picker names the project the session will join.
4. A session's tab tooltip names its project after the profile and directory.
5. A session's row leaves its project's list when the session ends.

## Acceptance

- With a `workspace.json` from Phase 0 holding two folders, and a layout holding two sessions, the first start shows one project named after the first folder with both folders and both sessions under it; after a relaunch it is unchanged.
- New project… named `tunnels` with no items and the shell profile creates a project with one terminal starting in the home directory. New terminal from its row adds a second terminal under it. After quit and relaunch, both are under `tunnels`.
- With projects A and B, selecting a folder of B and starting `claude` from New session starts it in that folder, lists it under B, and its tooltip names B.
- With A holding `~/src` and B holding `~/src/scryne` and `~/src/dragon-academy`, an agent's change to a file in `~/src/scryne` shows in both trees, with its Git status in both. On Linux the inotify watch count equals the number of distinct directories listed, whatever the overlap.
- Remove project is disabled while a project's terminal runs; Remove from project on a folder with an open file leaves the file's tab open.
- A file item opens in a file panel on click, as a file row in a folder does.
