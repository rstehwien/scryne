# Spec 002-workspace: folders, session identity and resume

## Goal

The owner opens and closes chosen folders, starts sessions from their profiles, tells sessions apart by icon and label, and gets each agent conversation back after quitting.

## Requirements

### R1 Icons and labels

1. A session's icon is the first of: the session's own setting, the profile's `icon`, or a generic terminal glyph.
2. `icon` is the name of a bundled glyph or a path to an SVG file.
3. The bundled glyphs are monochrome Lucide SVGs, stored with Lucide's licence; none is a third-party logo.

   Names and glyphs: `terminal` square-terminal, `server` server, `tunnel` cable, `database` database, `claude` sparkle, `codex` code-xml, `copilot` plane, `pi` pi, `antigravity` orbit.

4. A profile's `color` tints the icon.
5. A session's label is the first of: a name the owner typed, the OSC 0/2 title, the profile's `label`, or the program name of the command.
6. **Rename** opens a dialog with one input, prefilled with the current label and selected. Double-click on a tab, F2 or the tab menu opens it. Enter saves the name, which is persisted. An empty name brings back the automatic label.
7. Tabs show icon and label. When two labels are equal, the repository name is appended, then a number. The tooltip shows the profile and the cwd; a file tab's tooltip shows its full path.

### R2 Starting sessions

1. **New session** (Ctrl+Shift+N; Cmd+Shift+N on macOS) lists profiles with icons and labels, then **Edit profiles…**. It then asks for a directory:
   - The default is the folder or repository selected in the Explorer, else the focused session's start directory, else the first workspace folder, else the home directory.
   - The list also shows the workspace folders.
   - A typed path to an existing directory works.
2. **New terminal** (Ctrl+Shift+T) uses `default_profile`, else the first Terminal-kind profile. If there is neither, it opens a built-in `$SHELL` session with no profile.
3. **Edit profiles…** opens `settings.jsonc` in a file panel.
4. A session opens in its profile's `area`. If the profile has none, an agent opens in the center group that last held a focused agent, and any other session opens in the bottom area.

### R3 Workspace folders

1. `workspace.json`, in the state directory, holds the open folders in order and up to 20 closed folders, newest first.
2. The first run seeds the open folders from the config's `folders`. With none, the Explorer shows an **Open folder…** button.
3. **Open folder…** uses the native picker and accepts several folders at once. A folder named on the command line is open for that run only. It comes first in the list and is selected.
4. **Close folder**, in the Explorer header, a top-level node's context menu and the picker, stops watching the folder and changes nothing on disk.
5. Closing a folder with open files or sessions under it asks:
   - **Close folder only**, the default;
   - **Close folder and its tabs**, which goes through the unsaved-document and running-agent warnings.
6. **Open recent** lists the closed folders and reopens the chosen one.
7. There is one Explorer, keyed `explorer`, with each open folder as a top-level node.
8. Open folders never nest: opening one inside an open folder reveals it instead, and opening one that holds open folders closes those.

### R4 Layout

1. `layout.json`, in the state directory, is not keyed to a folder. Its version is 2, and a file with any other version is ignored in favour of the default layout.
2. The default layout:
   - The left dock is 340 px wide. It holds an Inbox placeholder above the Explorer: a singleton panel keyed `inbox` with one muted line: it will list what needs the owner once agent status arrives.
   - The center holds a session started from `default_profile`.
   - There is a bottom Utilities area.
3. **Toggle Explorer** reveals and focuses the area that holds the Explorer, or collapses it. Areas are named by position: Left, Right, Bottom and Main.
4. **Reset layout** returns the Explorer to the left dock.

### R5 Quit and resume

1. The quit prompt lists unsaved documents and running agent sessions, with each session's icon and label. An agent session counts as running if it was started from an agent profile and has not exited.
2. On relaunch, each agent session follows its profile's `restore` setting. The default is `resume` when the profile has a `resume` command.
   - **`resume`** types `<resume> || <resume_fallback>` in bash, zsh and fish, and only `<resume>` in other shells. If the resume command needs an unknown `{agent_session}`, the fallback runs directly. If there is also no fallback, the session restores as `ask`.
   - **`ask`** shows a banner at the top of the panel with the icon, "agent not running" and a Resume button that runs `resume_pick`. Pressing the button or typing removes the banner. `resume_pick` defaults to `resume` when all of its placeholders can be filled, and otherwise to `command`.
   - **`shell`** opens a plain shell.
3. Each session persists a last-focused counter. When a profile sets `resume_latest`, only the session with the highest counter for each cwd and profile resumes. The others restore as `ask`.
4. An agent profile without `resume` restores as a shell, with the same banner offering a Restart button. Terminal and Program sessions start again from their profiles.

## Acceptance criteria

- `cargo build`, `cargo test --lib` and the headless trial pass in `app/` on Linux.
- Unit tests cover:
  - the icon and label chains, and duplicate-label suffixes;
  - the `workspace.json` format, including the recent-folders cap;
  - the default directory for New session;
  - each restore decision, including `resume_latest` and an unknown `{agent_session}`.
- Headless trial checks cover:
  - opening two folders, then closing one while a terminal under it keeps running;
  - Open recent;
  - the New session picker in file order, and with an empty `profiles` object;
  - a rename that survives a simulated restart;
  - the quit prompt listing agent sessions;
  - Toggle Explorer after the Explorer is moved to the right dock.
