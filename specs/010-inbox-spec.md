# Spec 010-inbox: the Inbox and project indicators

## Goal

One place shows every session that needs the owner, grouped by project, and every project header in the Projects panel shows the most important indicator of what it holds. The Inbox shows attention only: a working or idle session is in the Projects panel, not the Inbox.

## Requirements

### R1 Which sessions have a row

1. A session has an Inbox row while one of these holds, and only then:

   | Group | Status and unread (spec 006 R2, R4) |
   | --- | --- |
   | Needs you | `needs-permission`, `needs-input`, `needs-auth`, `error` (an abnormal exit included) |
   | Done | `done`, read or not; `exited` with code 0 while unread |

2. A row leaves when its session's state leaves the table: a needs-* row on the status change spec 006 R2.1 and R2.4 give, an `error` row on typing, a new `working`, restart or close, a `done` row on typing, `working`, `blocked` or dismissal (R4.3), an exit-0 row when it is read.
3. Every agent with a row has its own row. Rows are never merged.
4. The Inbox shows every project, in focus mode too.

### R2 Layout

1. The Inbox is a tree. Each project with at least one row has a header: its name, an amber count of its Needs you rows and a green count of its Done rows, each hidden at zero. A project with no rows has no header.
2. With rows from one project only, the header is hidden and the rows sit at the top level.
3. Under a header come the project's agents, then its other sessions. Within each, Needs you rows come first, then Done rows, each oldest first by when the session entered its state.
4. Headers sort by their most urgent row: projects with a Needs you row first, the longest-waiting at the top, then projects with only Done rows, the same way.
5. A row or header moves only when its group or order key changes. While the pointer is over the Inbox, nothing moves; pending moves apply when it leaves.
6. The owner can collapse a header, which then also shows the badge of its most urgent row. Nothing collapses or expands by itself. Collapse state is kept in the layout.

### R3 Rows

1. A row is one line, the height of a Projects panel row:

   | Part | Content |
   | --- | --- |
   | Icon | The session's icon with its badge (spec 006 R5.1) |
   | Label | The session's label, semibold while unread |
   | Detail | The 7501 `msg` of the record shown (spec 006 R1.5), else the status label ("Needs permission", "Done", "Exited") |
   | Time | Time in state: `now`, `4m`, `2h`, `3d`, updated every 30 s |

2. When the row is too narrow, the detail truncates first, then the label. The time never truncates. The tooltip gives the label, project, status with its source, the full detail and the live cwd.

### R4 Actions

1. A click or Enter on a row goes where a click on the session's Projects panel row goes: its tab, else the preview tab, making its project current (spec 008 R4.3, R4.6). It never changes a status.
2. Space on a row marks it read. On a Done row it also dismisses it.
3. Dismissing sets the session to `idle` with source `manual`, which removes its row. Every Done row's context menu has **Dismiss**, and the Inbox header row has **Dismiss all done**, acting on every Done row the Inbox shows.
4. A needs-* or `error` row's context menu has **Clear status**, which sets `idle` with source `manual`.
5. Every row's context menu also has **Go to** (R4.1) and **Mark read**.
6. Keys while the Inbox has focus: ↑/↓ and j/k move the selection; → and ← expand and collapse a header; Enter and Space as above; Esc returns focus to the previously focused panel.
7. Ctrl+Shift+I (Cmd+Shift+I on macOS) focuses the Inbox, revealing its area and restoring it from its strip (R5.3). Pressed while the Inbox has focus, it returns focus to the previously focused panel. With no rows, it leaves the layout unchanged and shows "Nothing needs you" in the status bar for 3 s.
8. Status tooltips and the status bar show `manual` as "cleared by you".

### R5 Size

1. With no rows, the Inbox is hidden, minimized or not: its slot collapses and the panels sharing its split take the space. It appears again when it has a row.
2. When the Inbox shares a split with other panels, its height follows the lines it draws (its rows, and project headers when they show), from one line's height up to half the group's height; the Projects panel takes the rest. It appears, hides and resizes only when that line count changes, and not while the pointer is over it or the panels sharing its split. A height the owner drags is kept as its maximum.
3. The Inbox header has a minimize button, also bound to the command `inbox.minimize`. A minimized Inbox keeps its place and split. While it has rows, the Projects panel shows a one-line strip at its top: `INBOX`, the total amber and green counts, and `▸`. A click on the strip restores the Inbox.
4. Hiding the Projects panel while the Inbox is minimized restores the Inbox first, so the strip is never lost.

### R6 Project indicators

1. Each project header in the Projects panel shows one indicator at its right edge: the most important of its sessions' badges (spec 006 R5.1) and its folders' Git dots (spec 004), whether the header is expanded or collapsed. A session badge keeps its glyph; a Git dot stays a dot.
2. Importance, strongest first:

   | Rank | Indicator |
   | --- | --- |
   | 1 | needs-* badge (amber) |
   | 2 | unread `error` badge (red) |
   | 3 | Git conflict or operation in progress (red dot) |
   | 4 | unread `done` or exit-0 badge (green) |
   | 5 | other unread badge (blue) |
   | 6 | read `error` badge (red outline) |
   | 7 | any other Git dot, by spec 004's order |
   | 8 | read `done` badge (green outline) |
   | 9 | `working` badge (grey ring) |

3. A read `exited` session contributes nothing. A project with nothing to show has no indicator.
4. The indicator's tooltip lists the project's counts in words: "2 need you, 1 done, 3 working, 2 repositories changed", omitting zeros.
5. The indicator updates within one render of the change that causes it.

## Acceptance

- `cargo build`, `cargo test --lib` and the headless trial pass in `app/` on Linux.
- Unit tests cover R1's membership and leaving rules, R2.3 and R2.4's ordering, R2.5's frozen order, R4.3 and R4.4's `manual` status, and R6.2's ranking for every adjacent pair.
- Headless trial, with fake agents printing OSC 7501 from `bash --norc` in two projects:
  - a blocked agent appears under its project in Needs you, with its `msg`, and leaves when it reports `working`;
  - an agent reporting `done` appears in Done, stays after focus, and leaves on typing and on Dismiss;
  - Dismiss all done empties Done and leaves Needs you;
  - header order follows R2.4, and a hidden header with one project;
  - Enter on a row in focus mode makes its project current and focuses its tab;
  - the Inbox is hidden with no rows, its height follows its rows, and minimize shows the strip with counts;
  - each R6.2 rank on a project header, expanded and collapsed.
- Owner checks on Linux: a Claude permission request appears in the Inbox under the right project, Ctrl+Shift+I and Enter go to it, and approving it removes the row; a project header shows amber while any of its agents is blocked, even with its folders changed.

## Scope boundary

Repositories to review, changed files, documents in disk conflict, desktop notifications, hooks and the ingest CLI, group by repo, Inbox filters, several Inbox instances, and starting sessions from Inbox rows are outside this cycle.
