# Spec 008-tabs: tab management

## Goal

Fewer tabs, and none lost by accident. A single click previews a file or a tabless session in one reusable tab, focus mode shows only the current project's tabs, and a tab's menu closes tabs in bulk. Closing never ends a session; only unsaved files ask.

## Requirements

### R1 The preview tab

1. Each center tab group has at most one preview tab. Its title is in italics.
2. A single click on a file row in the Projects panel, in the normal tree or the changed-only view, shows that file in the preview tab of the last focused center group, replacing what it showed. So does a single click on a session row whose session has no tab. An item already in a tab is focused instead.
3. A file opens in the preview in the mode a click would open it in: Diff from the changed-only view, Source or Preview from the normal tree.
4. Next file and Previous file (spec 007 R4) show their file in the preview tab of the current file's group. When the current file is that preview, it is replaced. Spec 007 R4.5 no longer applies.
5. The preview becomes an ordinary tab when the owner double-clicks its row or its tab, presses Enter on its row, edits the file, types in the session, drags the tab, or chooses **Keep open** from the tab's menu. A preview tab is never dirty.
6. The layout keeps a preview tab as a preview.

### R2 Closing

1. Closing an agent or terminal tab whose process is running removes the tab only. The session keeps running, and stays under its project in the Projects panel with its status badge. Nothing asks.
2. Closing an exited session's tab closes the session.
3. Closing a file with unsaved edits asks **Save**, **Discard** or **Cancel**. Every other tab closes without asking.
4. Closing several tabs at once with unsaved files among them asks once, naming those files: **Save all**, **Discard all** or **Cancel**. Cancel closes nothing.
5. R2.1 to R2.4 hold for the tab's X, the tab menu, and the Close panel key (Ctrl+Shift+W).

### R3 The tab menu

1. Right-clicking a tab opens its menu:

| Item | Does | Shown |
|---|---|---|
| Close | closes this tab | always |
| Close others | closes every other tab in this group | always |
| Close to the right | closes the tabs after this one in this group | always |
| Close saved | closes every tab in this group except unsaved files | always |
| Close all | closes every tab in this group | always |
| Keep open | makes the preview an ordinary tab | on the preview tab |
| Pin / Unpin | R4.4 | always |
| Split right, Split down | moves this tab into a new group beside or below its own | always |
| End session | ends the session, asking first while an agent is working or needs the owner | on a running session's tab |

2. Close items act only on tabs focus mode shows. A disabled item has nothing to close.

### R4 Focus mode

1. The Projects panel header has a **Focus** toggle, also bound to Ctrl+Shift+O (Cmd+Shift+O on macOS). It is off when the workspace is first made, and the layout keeps it. While it is on, the header reads PROJECTS · FOCUS.
2. With it on, the center and bottom areas show only the current project's tabs and pinned tabs. Other tabs are hidden, not closed: sessions keep running, unsaved edits stay, and each comes back when its project becomes current or focus mode goes off. Focus mode narrows tabs only: the Inbox, the Projects panel, status badges and the title bar's counts show every project.
3. The current project is the project of the row last clicked, right-clicked or opened with Enter in the Projects panel or the Inbox. Focusing a tab, or showing or hiding an area, never changes it. A file belongs to the first project in panel order holding its path. The current project's header in the Projects panel is marked. Turning focus mode on with no current project takes the selected row's project.
4. A pinned tab shows in every project and has a pin icon. A tab whose item belongs to no project counts as pinned. The layout keeps pins.
5. A group whose tabs are all hidden shows the project's name and "Nothing open here".
6. Next attention (spec 006), an Inbox row or the Ctrl+K picker going to a hidden tab makes its project current, unless the tab is pinned or of no project.

## Acceptance

- Single-clicking three files in turn leaves one italic preview tab, showing the third. Typing in it makes it an ordinary tab, and a fourth click opens a new preview.
- A click on a running terminal with no tab shows it in the preview tab; typing in it keeps it.
- From spec 007's changed-only view, Next file six times leaves one preview tab, showing the sixth file, and no other new tabs.
- X on a running agent's tab removes the tab; the agent keeps running under its project, and a click on its row shows it again. End session on a working agent asks first.
- Close all on a group holding two terminals, a saved file and two unsaved files asks once, naming both files. Cancel leaves all five; Discard all closes all five, and both terminals still run under their project.
- Close to the right on the second of four tabs leaves the first two.
- With two projects open, each with a terminal and a file, Focus on and a click on project B's file hides project A's tabs. A pinned log terminal from A stays. Focus off brings every tab back.
- After a relaunch, focus mode, pins and the preview tab are as they were.
