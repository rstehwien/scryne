# Scry TUI interaction design

Scry is Scryne’s Ratatui terminal client for steering agent sessions, reading and annotating documents, reviewing Git changes, and managing work across multiple daemon workspaces. The default interaction is nonmodal, mouse-capable, and discoverable through one command system.

Status: consolidated interaction design, November 28, 2026. Q1–Q18 and R1–R6 are resolved. The [shared client policy](client-editing.md) remains normative for file editing and recovery; this document specifies TUI presentation and interaction. Requirements established in the design discussion are stated directly. Proposed defaults and unresolved choices are identified explicitly. This document specifies intended behavior, not implemented capabilities.

The central guarantees are predictable panel placement, visible keyboard focus and command targets, Focus mode enabled by default, shared document views, and separation of view lifetime from process lifetime.

# Interaction principles

- Typing in Source edits immediately; ordinary editing does not require a mode transition.

- Mouse menus, command search, progressive key menus, and direct shortcuts invoke the same commands.

- Opening a resource follows named destination rules, regardless of current keyboard focus.

- Moving a panel is persistent, including across client restarts and later reopening of that resource.

- Background activity never steals focus, reorders tabs, expands projects, or changes a user-selected filter.

- Closing or hiding a session view does not end its process.

- Files use Source, Preview, and Diff presentations in the same panel by default; a Markdown file has Edit, formatted and editable, in place of Preview.

- A user can operate the entire application without a mouse, and can discover actions without memorizing shortcuts.

- Remote and local resources retain explicit workspace identity.

# Resource and layout model

| Concept | Meaning |
| --- | --- |
| Workspace | Persistent environment owned by one scryned daemon; contains projects and resources |
| Workspace collection | Optional client-side grouping of workspace connections, such as Work or Personal |
| Project | Named grouping of files, folders, repositories, and sessions within a workspace |
| Area | Named collapsible region containing one or more groups |
| Group | Named tab container and concrete destination for opening panels |
| Layout split | Geometry arranging areas or groups side by side or above one another |
| Panel | Movable content surface selected by a tab |
| Composite panel | One tab containing its own split tree of document views or terminal views |
| Document | Shared buffer, base, undo history, recovery data, and save state |
| View | Presentation of a document or session within a panel |
| Active project | Project selected by Focus mode |
| Keyboard focus | Exact widget or view receiving input; distinct from active project |

Area and group IDs are stable configuration references; display labels can change without breaking routing. Physical positions such as left and right are not identities. Moving the agents group to the center does not change its ID.

A file identity includes workspace ID and canonical workspace location. A session identity includes workspace ID and session ID. Composite panels and explicit extra views have their own persistent view identities.

# Configurable layouts and routing

Users can define split geometry, proportions, minimum sizes, named areas/groups, collapse behavior, and default destinations by panel type. Groups accept mixed panel types. No region is intrinsically restricted to agents, documents, or terminals.

Three supported arrangements are:

| Preset | Navigation | Center | Right |
| --- | --- | --- | --- |
| Documents centered | Attention above projects | Documents above terminals | Agents |
| Agents centered | Attention above projects | Agents | Documents above terminals |
| Shared work tabs | Attention above projects | Agents | Documents and terminals in the same group |

The default is Documents centered. Choosing Agents centered or Shared work tabs changes configuration, not application semantics.

## Illustrative configuration

This example selects the alternative Agents centered layout; the shipped default
remains Documents centered.

Decision: user configuration uses TOML with named layout nodes. The example below illustrates the chosen representation; exact field names remain a schema sketch. A row places children left to right; a column places them top to bottom. Child order defines visual order, and weights are relative among siblings. Validate that root and child references exist, each non-root node has exactly one parent, all nodes are reachable, there are no cycles, weights match children and are positive, and destinations resolve to groups. Keep parsing and validation separate from rendering so a future Electron client can use a TOML parser or shared Rust/WASM implementation.

```toml
version = 1
default_layout = "agents-centered"
focus_mode = true
restore_layout = true
remember_panel_placement = true

[layouts.agents-centered]
label = "Agents centered"
root = "screen"
fallback_group = "work"

[layouts.agents-centered.nodes.screen]
kind = "row"
children = ["navigation", "agents", "work"]
weights = [2, 5, 5]

[layouts.agents-centered.nodes.navigation]
kind = "column"
area = "navigation"
children = ["attention", "projects"]
weights = [1, 3]

[layouts.agents-centered.nodes.attention]
kind = "group"

[layouts.agents-centered.nodes.projects]
kind = "group"

[layouts.agents-centered.nodes.agents]
kind = "group"
area = "primary"

[layouts.agents-centered.nodes.work]
kind = "group"
area = "reference"

[layouts.agents-centered.destinations]
attention = "attention"
projects = "projects"
agent = "agents"
document = "work"
scratch = "work"
terminal = "work"
```

This named layout puts agents in the center and documents, scratch files, and terminals in tabs on the right. Swap agents and work in screen.children to reverse their positions. To separate terminals, introduce a reference-stack column with work and terminals group children, replace work with reference-stack in screen.children, and route terminal to terminals. Other named layouts are defined under layouts with their own root, nodes, and destinations.

Destination rules may also match workspace, project, or launch profile. Ordinary open reuses an existing panel unless an explicit command requests otherwise. For a new or reopened panel, precedence is: explicit destination supplied by the command, remembered resource placement, configured routing rules in listed order (first match wins), panel-type destination, then fallback group. Warn about obvious shadowed rules. Explicit named-layout switching discards placement overrides and routes panels using the new layout’s rules and defaults.

## Opening and moving

Ordinary open first finds an existing panel for the resource and reveals it in its current location. A hidden area is revealed. Explicit Open here moves/reveals the existing panel there; Open additional view is a separate command.

If no panel exists, use routing precedence above. User placement survives closing the tab and quitting the client. Reset placement clears that resource’s override; changing a type default does not silently relocate existing or previously moved resources.

Dragging a tab or using Move panel to group updates placement state. A separate Use this group for new agents/documents/terminals action changes routing defaults. Join merges the focused group into its neighbour (the group before it in its row or column, else the one after), its tabs in order after the neighbour's, and dragging a group's last tab out of it joins the emptied group away; any group but the navigator's joins, a group the named layout defines included, its destinations and placements moving to the neighbour until Reset layout or Switch layout brings it back. Maximize makes the focused group fill everything but the navigator until Maximize is chosen again, its strip's restore mark is clicked, or another group is focused; it is not saved and never resizes a terminal. Close area hides an area in the active project only, kept per project in client state; the area returns when something routes to it or with Show hidden areas. The status line's Layout button opens Switch layout…, Split right, Split down, Join, Maximize and Reset layout. Resize outer and internal splits by dragging dividers or using Resize split commands that identify the boundary being adjusted. Resizing or renaming groups preserves their identities. Proposed sizing model: preferred cell sizes for navigation/utility regions and flexible weights for document/agent regions, with minimum sizes and optional maxima. Flexible siblings absorb available space according to weights; the flexible region is configurable rather than hard-coded to the physical center. Manual resizing updates preferred dimensions or relative weights in persistent runtime state; automatic window-size adaptation does not overwrite them. While compact, resizing affects only the explicitly adjusted visible boundary and preserves hidden split preferences.

Deleted destinations resolve through the configured fallback, with an actionable notice. Invalid configuration retains the last usable layout. Configuration changes do not discard drafts or end sessions.

Store user configuration separately from application-written layout state. Named layouts define geometry and default destinations; Switch layout offers a searchable list. Normal dragging and resizing update the active layout’s runtime state, not hand-authored configuration, and those adjustments survive client restarts. Explicitly switching layouts resets outer geometry to the chosen definition, discards prior custom placement overrides (including remembered locations of closed resources), and routes open panels to the chosen layout’s defaults. Switching back does not recover the discarded custom arrangement. Documents, drafts, sessions, and Focus mode are preserved; this is a presentation change, not a close/reopen or process restart. Save layout as is explicit and lets users retain a preferred arrangement as a named definition. Preserve tab-internal composite splits while moving the composite as a unit. Each composite has a persistent routing role (document, agent or terminal), initially inherited from its first view and explicitly changeable through Treat tab as. Route the whole composite using that role under the new layout’s rules and defaults, retaining internal splits and home project. Focus changes between internal views do not change the role.

# Composite tabs and responsive layout

Decision (014 questions 03): until composite tabs get their own spec, a tab holds one view and Scry offers no Split tab; this section is the plan for that spec. Layout splits arrange tab groups. Tab-internal splits arrange views under one tab.

A terminal composite can contain a grid of independent sessions, such as an API server, frontend server, tests, and a tunnel. Adding a terminal split asks whether to attach an existing session or launch a new one, with project, environment, profile, and cwd shown. Splitting a terminal must not ambiguously clone a running process. Each composite has a home project, defaulting to the active project when created. Its views may reference sessions from other projects or workspaces without changing session ownership. Focus mode shows or hides the whole composite by its home project; it never filters or rearranges individual internal views. Show across projects is optional, including for mixed-project composites. Each leaf labels its actual workspace/project, and commands target the focused leaf’s resource rather than assuming the home project.

A document composite can show Source and Preview together, or an explicit Diff presentation beside Source. All document leaves share one document and undo history. Scroll linking is optional. Side-by-side diff is a comparison presentation within a leaf, distinct from a user-created layout split.

Closing a leaf removes that view. Closing a composite tab closes its views without terminating sessions. Closing the last view of an edited document follows Save/Discard/Cancel. Extract view to group and Move view into composite are explicit commands.

Decision: adapt small screens through temporary collapse or maximization while leaving the saved layout and remembered destinations untouched. Honor configured minimum sizes and collapse priorities; protect the focused view. When necessary, show only the focused group, or temporarily maximize the focused internal view if its composite cannot fit. Keep command access, a focus picker, and a compact global attention indicator available. Opening a resource routes it to its intended group and reveals that group rather than relocating it. As space returns, restore automatically hidden areas and internal splits using their stored sizing preferences; manually collapsed areas stay collapsed. Prevent threshold flicker. Tune actual minimum dimensions through implementation testing; below a usable size, display a clear terminal-too-small state. Proposed default collapse order hides navigation and an unfocused utility-terminal area before sacrificing the document/agent pairing.

Drag targets and keyboard Move/Split commands must distinguish group-level splits from tab-internal splits.

# Workspaces and the Projects panel

Use a shallow accordion navigator rather than a deeply indented workspace/project/resource tree. Collections are optional, client-local labels grouping multiple workspaces, such as Work, Personal, or Client A. They do not create another daemon or ownership boundary. Support at most one collection level; do not allow nested collections. No collection is required: users with one or two workspaces see workspace headers directly, with no compulsory collection wrapper. Collection headers, when used, can expand independently and retain aggregate attention/change indicators while collapsed.

Each workspace header shows its label, connection state, and aggregated attention/change summary when collapsed. Expanding a workspace shows project headers; expanding a project shows groups for Agents, Shells, Scratch and Files, in that order, each hidden while empty; an Agents or Shells group holding one row draws no label, and that row takes the label's place, its icon saying whether it is an agent or a shell; the project's menu and commands always offer New agent, New shell, New file and New folder. Files is one tree of the project's folders with Git status on every entry, coloured by status in every mode, and a filter bar: All, Changed (changed files and the folders above them) and a name filter. There is no separate Changes group. Rows show names, never full paths; the status line shows the full path of the selected or hovered row.

Decision: multiple workspaces may be expanded simultaneously, but only one project is expanded in Focus mode across the client window. Workspace disclosure is a browsing operation; expanding one workspace does not collapse another or switch the active project. Activating a project collapses the previously active project, including across workspaces. Browsing or selecting a row must not silently activate another project; Enter or an explicit open activates it when needed. Collapsing a workspace or collection hides navigator contents without changing the active project or its panels. Preserve disclosure state across restarts; background events never expand it. With Focus mode off, multiple projects may be expanded.

A group heading's marker sits under its project's icon and its label under the project's name; the group's rows start under the label. Double-click a project or group heading to collapse or expand it. Collapsing the active project keeps its tabs visible, including in Focus mode. On a group heading, Left collapses the group and Right expands it. Enter still runs the heading’s `+` command where available. Collapsing `FILES` hides the filter bar and the entire tree, even for a single folder. Reopening it restores the filter and expanded folders.

Decision: Add workspace… asks in one dialog for a route (this machine, an SSH host, a Podman or Docker container, or a WSS URL) and a name, and logs in from inside `scry tui`. This machine starts the local daemon when none runs and mints a token, asking nothing; Connect to this machine does the same, and the empty navigator offers it. Podman and Docker mint the token in the background. WSS asks for the URL, workspace ID, certificate pin or CA, and the token secret in a masked field. SSH runs `ssh` in batch mode first, and only when it needs a password, passphrase or host-key answer suspends `scry tui`, reruns it in the same terminal and returns. The check of the new token that follows runs `ssh` in batch mode too; where it would ask again, the workspace is added with that token and its band says `ssh` needs an answer. A failed login shows its message and keeps the dialog's values. Installing a daemon on another host stays a later setup workflow. When the local route's daemon does not answer, `scry tui`'s first attempt and Reconnect start it, as `scry login` does, and the status line says `Started scryned on this machine`; the retries after a lost connection do not, so `scry daemon stop` is not undone, and a remote route never starts one (spec 022, questions 03, 3). Add workspace… naming a removed workspace's route shows it again with its stored token, without a login. New project… asks for a name and a first folder, typed as a path on the workspace's host with `~` for its home; Add folder… adds another. The navigator never shows roots or asks about them.

Workspace commands are Add workspace…, Rename workspace…, Remove workspace… (hides it from this client; its profile, token, daemon, projects and sessions stay), Forget and revoke… (revokes the connection's token on the daemon, then deletes the profile and token here), Reconnect workspace, Reconnect all workspaces and Edit workspace settings… (the daemon's own settings file, below). None of them stops the daemon or its sessions. Stop daemon, Disconnect client and collections stay later work.

## Adaptive summaries

Keep titles readable at narrow widths. Flow status tokens after the title when they fit; otherwise wrap onto a secondary row within the same selectable card.

```text
Wide (text):
▸ payments    4 changed files · 1 needs input · 2 finished

Narrow (text):
▸ payments
  4 files · 1 input
  2 finished

Narrow (unicode glyphs):
▸ payments   ±4 ?1 ●2

Collapsed workspace:
▸ build-host   Disconnected
  ! State unavailable
```

Summaries use the configured [glyph set](#glyph-sets) and fall back from words to glyphs as width shrinks: the widest form spells each category out, narrower forms keep the count beside its glyph. Use measured terminal cell widths, not character counts. Status updates must preserve the selected item and scroll anchor even if wrapping changes row height.

Decision: indicators count distinct resources within each category. Needs input counts sessions currently waiting for permission, authentication, or an answer; Errors counts sessions with unresolved failures; Finished counts sessions with retained completion observations; Changed files counts unique files with staged, unstaged, or untracked Git changes, excluding ignored files; Review counts repositories containing commits awaiting review. Finished remains visible after viewing and clears when dismissed or when the session resumes work. Distinguish unread completions visually without treating viewing as dismissal. Hide zero counts, prioritize input and errors when space is tight, and show each running agent or shell as its own row in the expanded project. Unknown, incomplete, or disconnected state is explicitly stale/unknown, never a clean zero.

Workspace and collection aggregate counts deduplicate resources shared by overlapping projects and include collapsed projects. A file changed in both the index and working tree counts once; a session with multiple pending requests counts once within Needs input. A shared resource may appear in each relevant project summary but counts once in its workspace aggregate. Separate workspace identities remain distinct even when paths or repository names match. Categories are separate and need not sum to a unique total. Changed files does not mean unreviewed files; commit review is separate, since a clean checkout can still need review. Individual commits appear in the detailed review view.

## Glyph sets

Scry draws status, kind and tree markers from one table of named glyphs. The glyph set is a Scry client setting, `glyphs = "nerd" | "unicode" | "ascii"`, defaulting to `nerd`. It concerns only the terminal Scry draws in: Scry renders all chrome locally, so a remote workspace, an SSH route or the daemon's host never affects it, and the protocol neither carries nor negotiates it. Sessions inside terminal panels draw whatever their own programs emit.

- `nerd` expects a Nerd Font Mono variant, such as `JetBrainsMono Nerd Font Mono` (`JetBrainsMono NFM`), whose icons occupy one cell. Proportional and non-Mono Nerd Font variants draw icons wider than the cell Scry measures and misalign rows.
- `unicode` uses standard symbols present in common monospace fonts.
- `ascii` uses the text forms of the adaptive summaries.

On first start, and from Help › Glyph check, Scry shows a sample row in each set and offers to switch. A terminal cannot report its font, so Scry never guesses. Where Edit and Preview draw pictures (a graphics protocol, or half blocks under truecolor), the same dialog draws a small picture with the protocol detected and asks whether it shows; Does not show sets `[documents] inline-graphics = false`, which About's Turn on images undoes (spec 022). Every glyph is one cell under the Unicode width tables Scry measures with; the table contains no character with default emoji presentation and never appends a variation selector. Terminals configured to draw East Asian ambiguous-width characters double-wide use `ascii`, in which the navigator's disclosure marks are `>` and `v` and its selection mark `>`, not `▸`, `▾` and `›`; breadcrumbs separate with `>` and the status line reads `Input ->`.

Glyph shape carries the meaning and color reinforces it, so monochrome terminals and `NO_COLOR` lose nothing. Hovering a glyph, or the Help legend, names it. Users can override individual entries in client configuration. Profile `icon` values are glyph names from this table; an unknown name uses the profile kind's glyph.

| Name | Meaning | `nerd` (Nerd Fonts class) | `unicode` | `ascii` |
| --- | --- | --- | --- | --- |
| `changed` | Changed files | `nf-md-file_document_edit` | `±` | `files` |
| `input` | Needs input | `nf-md-account_question` | `?` | `input` |
| `error` | Unresolved error | `nf-md-alert_circle` | `✗` | `error` |
| `finished` | Finished, unread | `nf-md-check_circle` | `●` | `done*` |
| `finished-read` | Finished, read | `nf-md-check_circle_outline` | `○` | `done` |
| `review` | Commits awaiting review | `nf-md-source_commit` | `◇` | `review` |
| `running` | Running sessions | `nf-md-play_circle` | `↻` | `run` |
| `stale` | Stale or unknown state | `nf-md-cloud_question` | `◌` | `stale` |
| `disconnected` | Workspace disconnected | `nf-md-lan_disconnect` | `⊘` | `offline` |
| `ahead` / `behind` | Branch ahead / behind upstream | `nf-md-arrow_up` / `nf-md-arrow_down` | `↑` / `↓` | `ahead` / `behind` |
| `agent` | Agent session or profile | `nf-md-robot` | `◆` | `agent` |
| `shell` | Shell session or profile | `nf-oct-terminal` | `❯` | `shell` |
| `folder` / `file` | Navigator entries | `nf-md-folder` / `nf-md-file` | `▸` / `·` | `>` / `-` |
| `workspace-local` / `workspace-remote` / `workspace-container` | Workspace by route | `nf-md-laptop` / `nf-md-server` / `nf-md-docker` | `▣` | `#` |
| `project` | Project | `nf-oct-repo` | `◇` | `*` |
| `branch` | Current branch | `nf-dev-git_branch` | `⎇` | `@` |
| `folder-open` | Expanded folder | `nf-md-folder_open` | `▾` | `v` |
| `source` / `preview` / `diff` | Presentation segments | `nf-md-code_braces` / `nf-md-eye` / `nf-md-file_compare` | `≡` / `◉` / `±` | `{}` / `o` / `+-` |
| `close` / `modified` | Tab close button; unsaved changes | `nf-md-close` / `nf-md-circle_medium` | `×` / `●` | `x` / `+` |
| `filter` / `search` | Filter bar; pickers | `nf-md-filter` / `nf-md-magnify` | `⌕` / `⌕` | `=` / `/` |
| `history` | Terminal history view | `nf-md-history` | `↺` | `<<` |
| `plus` | A group label's `+`, Add folder… and an empty state's offers | `nf-md-plus` | `+` | `+` |

A file's own icon comes from the [file-type table](#icons), in `nerd` only; `unicode` and `ascii` draw `file`'s mark for every file. Help › Glyph check shows each set's chrome icons under its status marks, and the `nerd` file-type icons.

# Focus mode and attention

Focus mode is enabled by default. Only the active project is expanded for work. Activating another project collapses the previous one, restores the new project’s internal expansion state, and filters group tabs to the new project plus panels marked Show across projects.

Inactive project headers remain visible with aggregate summaries. Background file or Git updates do not expand them or toggle Show changed files only. Filtering is an explicit user choice.

The global attention panel remains available across projects and workspaces. Arrival changes indicators without focus changes. Opening an attention item deliberately activates its project and reveals its target. Merely highlighting the item does not.

Show across projects is distinct from Keep tab open. The former exempts a panel from project filtering; the latter prevents preview-tab replacement. Cross-project pinned panels retain visible workspace/project labels.

Decision: outer layout geometry is shared across all projects in the same client window, including the active named layout, group splits and sizes, and resizing. Areas closed with Close area are the exception: they are kept per project. Switching projects changes panel visibility without changing that geometry or closing resources. Each project preserves its tabs and tab order, selected panels, document positions and view modes, session views, and tab-internal splits such as terminal grids and paired Source/Preview views. Resizing an outer group affects every project in the window; resizing a tab-internal split changes that composite panel only. Manual resource placement remains persistent within the active layout until an explicit layout switch resets placements. Project activation does not automatically select a different named layout.

Reading an attention item is not resolving it. Viewing a permission request does not approve it; viewing a diff does not mark changes reviewed. Review markers bind the inspected content so subsequent changes become pending again.

# Focus indication and command targeting

At all times, show the focused group with a distinct border/title marker, the focused leaf inside a composite, and a caret or selected-row marker for the active widget. Use more than color. Keep active project and keyboard focus visually distinct. Decision: directional navigation includes visible internal split views as well as neighboring groups. Ctrl+K followed by an arrow focuses the nearest view in that direction, preferring overlap along the shared edge; at the outer edge it stays put rather than wrapping. Ctrl+K Tab and Ctrl+K Shift+Tab cycle outer groups in layout order with wrapping and restore each group’s last-focused internal view. Ctrl+K w f opens a named focus picker; Ctrl+K w b returns to the previously focused view. Skip collapsed areas and panels hidden by Focus mode. Focus movement does not automatically switch tabs, send terminal input, or acquire session control. F6 and Shift+F6 are optional group-cycling conveniences in Scry-owned views; the prefix routes work inside terminals.

The status line shows the input destination, for example: Input → agent implementation · payments · build-host. An overlay owns focus while open; its target remains visible separately.

## Target resolution

1. A context menu captures the clicked or keyboard-selected resource.

2. A command opened from a focused panel captures that panel or selected subresource, such as a diff hunk.

3. Project-scoped commands use the selected navigator entry’s project or the focused panel’s current project association. For a shared file panel, use its association in the active project when present; otherwise show an explicit association picker if ambiguous. Session ownership remains unchanged, including inside foreign-home-project composites.

4. Commands without a resource context may use the active project as a proposed target, shown before execution.

5. If a command requires a workspace, repository, or resource that cannot be unambiguously resolved, open a target picker.

The palette and progressive menu display a target breadcrumb, such as build-host › payments › agent implementation; a context menu's title is its target. An open file is named under its project, as its row in Files is (alpha › atlas › docs/design.md), never by its path on the host, so a menu titled by it is no wider than its rows. Their command rows distinguish Open, Close, End agent or shell…, and Remove from project.

Opening an overlay captures stable resource IDs. Background updates cannot retarget it. Execution revalidates existence, connection, permissions, session ownership, and relevant revision. If the target changes or vanishes, explain and require reselection rather than falling back to a different resource.

A pinned foreign-project panel targets its actual project, not the active project. Right-clicking an inactive project can manage it without changing active project. New commands show their intended owner before creation.

## Context actions

A right-click selects its target and focuses its panel, as a click does, then opens a short menu: at most eight commands for that target, in groups divided by separator lines, then More…, which opens the palette scoped to every command on that target (spec 019). Commands that do not apply are left out; one that applies but cannot run now is greyed, its reason in the status line.

| Selected item | Menu (groups divided by `·`) |
| --- | --- |
| File | Open, Open to the side, New file here, Rename, Copy path, Show changes · Move to…, Move to Trash |
| Folder | New file here, New folder, New agent here, New shell here · Rename, Copy path · Move to Trash |
| Project folder (a project of several folders) | New file here, New folder, New agent here, New shell here · Copy path · Remove from project |
| Project, or its `FILES` label | New agent here, New shell here, New file here · New project…, Add folder…, Rename project…, Activate project · Remove project… |
| Workspace band | Add workspace…, New project… · Reconnect workspace, Rename workspace…, Edit workspace settings… · Remove workspace…, Forget and revoke… |
| Agent, shell, including under `No project` | Copy · Open, Rename agent or shell…, Move to project…, Scroll history · End agent or shell…, Resume agent or shell, Remove agent or shell |
| Tab | Close, Close others, Keep open · Split right, Split down, Move panel to group · Copy path, Reveal in Files (a file's tab) · Discard scratch… (a scratch's tab) |
| Source text | Cut, Copy, Paste · New file here, New agent here, New shell here |
| Diff text | Copy · New file here, New agent here, New shell here |
| Edit text (a Markdown file) | Cut, Copy, Copy as text, Paste · Toggle checkbox, Add comment here (in a quote, Reply to comment in its place) · New agent here, New shell here |
| Preview text (any other file) | Copy · New file here, New agent here, New shell here |
| Scratch row | Open · Discard scratch… |
| Find in files hit | Open, Open to the side · Copy path, Reveal in Files |
| Empty panel area | New file here, New agent here, New shell here · Layout… |
| Filter bar | Show all files, Show changes, Show hidden files · New file here, New folder |

Each menu ends in More…. A tab's More… adds Switch layout…, Join, Maximize and Reset layout and its resource's commands, Rename among them; a file's adds Copy to…, Duplicate, Copy relative path, Open in default app and Show in file manager. Edit text's adds New file here, and lists both Add comment here and Reply to comment. Cut, Copy, Copy as text and Paste head the text and session menus (spec 020); with nothing selected they are greyed with `select text first`. New file here, New agent here and New shell here from a document, agent, shell or text act in that item's project and folder, and from an empty area in the active project's first folder; with no launch profile of the kind, New agent here or New shell here opens a dialog naming the settings file `daemon.settingsFile` gives for the workspace's host, with an example entry, offering Edit workspace settings… (Enter), Copy example (Y) and Close. New agent here and New shell here list the settings file's profiles first, then the detected ones, each detected row with `detected · PATH`; a profile row's menu (right-click, or Shift+F10 in the picker) offers Copy settings entry, which copies its whole `[profiles.ID]` entry, and Edit workspace settings….

Right-click and keyboard Context actions open the same menu. Right-click captures a target without destroying editor selection; the menu explicitly identifies it. Never use a generic Delete label where Remove membership, Delete file, Close, or End have different consequences. Decision: defer general multi-selection in the Projects navigator; initial context commands target one resource. Allow explicit aggregate commands such as Close others and repository-scoped Git actions, with their scope clearly stated. They retain normal draft protection, process-lifetime rules, and per-target failure reporting. Future general batch actions must name counts and targets, expose only applicable operations, avoid silently skipping incompatible resources, and report partial failures.

## File and folder host actions

Files and folders in the navigator, document tabs and Diff carry these actions. Folders omit Copy relative path when they are the project root.

| Action | Behavior |
| --- | --- |
| Copy path | The daemon host's native absolute path |
| Copy relative path | Relative to the project root containing the file; with several containing roots, a picker names them |
| Open in default app | Opens the actual file on the daemon's host with that host's default application |
| Show in file manager | Opens the host's file manager with the item selected |
| New shell here / New agent here | `terminal.create` with a chosen shell or agent profile, the item's folder as working directory and the item's project as owner |

Where `scry tui` runs decides the route, not the workspace. It has a clipboard of its own unless it runs over SSH (`SSH_CONNECTION` or `SSH_TTY` set) or the clipboard will not open (no display on Linux). A copy, from text, a terminal view or Copy path alike, goes to that clipboard, else through the terminal's OSC 52 clipboard sequence. When the terminal would drop OSC 52, as tmux does without `set-clipboard on`, GNU screen and the Linux console, Scry shows the text selected in a copy dialog instead. Paste reads Scry's own clipboard; without one it says to use the terminal's own paste, which arrives as a bracketed paste.

Show in file manager is labeled Show in Finder on macOS, Show in Explorer on Windows and Show in file manager elsewhere; the palette matches all three plus reveal and folder. Scry sends both to the workspace's daemon as a [host open request](scryned-protocol.md#opening-on-the-host), for a workspace on this machine too, and the daemon carries it out on its host with `open -R`, `explorer /select,` or the freedesktop `FileManager1.ShowItems` call, opening the parent folder when that call is unavailable; Open in default app uses `open`, `ShellExecute` or `xdg-open`.

The labels are the same for every workspace, this machine's included; the item opens on its workspace's host. The daemon refuses when its host has no desktop session: the action shows that reason, and Open in default app and Show in file manager stay disabled with it for that workspace until its connection changes. Opening an item the host would run (an execute bit or a launcher on Unix, a `PATHEXT` extension, shortcut or installer on Windows) asks first (`build.cmd: it is marked executable, so opening it may run it`); Show in file manager never asks. Opening a separate terminal-emulator window at a location is outside the initial release.

# Command discovery and proposed keybindings

Use one registry for stable command IDs, labels, aliases, descriptions, category paths, target types, enabled-state explanations, handlers, and contextual bindings. Generate palette results, progressive menus, context menus, and shortcut help from it.

The command palette supports fuzzy search, aliases, recent actions, and visible bindings. Strong matches outrank weak recent matches. Unavailable commands can be found with an explanation. Highlighting a command never executes a mutation.

Files, commands, open panels, projects/workspaces, symbols when available, and project text search share picker conventions but have explicit scopes. Scope labels are clickable; prefixes such as > for commands are optional accelerators. File search scope must be visible and must not silently index every workspace.

## Direct bindings

These are proposed defaults for Scryne-owned widgets, subject to terminal compatibility testing. Embedded terminal forwarding is specified separately.

| Action | Default | Progressive alternative |
| --- | --- | --- |
| Command palette | Ctrl+P (opens with `>` typed); F1 and Ctrl+Shift+P aliases | Prefix /; Command palette row in the Ctrl+K root |
| File finder | Ctrl+P, then delete `>` | Prefix f o |
| Browse commands | Ctrl+K then Enter | Prefix category letter opens a category; arrows browse after explicit entry |
| Save document | Ctrl+S | Prefix f s |
| New scratch | Ctrl+N | Prefix f n |
| Close (a tab; never ends a session) | Ctrl+W; a tab's `×` or a middle click | Prefix w c |
| Save as… | — | Prefix f S |
| Discard scratch… | — | Prefix f z |
| Find in document | Ctrl+F | Prefix s f |
| Replace in document | Ctrl+H, where delivered apart from Backspace | Prefix s r; the find bar's toggle |
| Find in files | — (terminals take Ctrl+Shift+F) | Prefix s p |
| Go to line | `:` in the palette; a click on the cursor's position | Prefix s l |
| Set language… | a click on the language chip | Prefix e l |
| Reveal in Files | — | Prefix f g |
| Copy/cut/paste | Ctrl+C / Ctrl+X / Ctrl+V; in a terminal view Ctrl+C copies only a selection, Ctrl+Shift+C where delivered | Prefix e y / e t / e v |
| Copy as text (the text as shown, from Edit) | — | Prefix e m |
| Edit / Source / Preview / Diff | a click on the presentation switch | Prefix e e / e s / e p / g d |
| Add comment here / Reply to comment / Toggle checkbox | a click on a checkbox, or Space on it, toggles it | Prefix e c / e a / e x |
| Undo/redo | Ctrl+Z / Ctrl+Y; Ctrl+Shift+Z alias | Edit group |
| Select all | Ctrl+A | Edit group |
| Extend selection | Shift+movement and Ctrl+Shift+Left/Right, where delivered | Mouse drag, double and triple click, Shift+click |
| Indent / outdent | Tab / Shift+Tab with a selection over a line break | — |
| Next/previous group | Optional F6 / Shift+F6 in Scry-owned views | Prefix Tab / Prefix Shift+Tab; Prefix arrow focuses directionally; Prefix w f chooses a target; Prefix w b returns to previous view |
| Context actions | Shift+F10, where delivered | Prefix . |
| Go to tab | — | Prefix w o |
| Layout menu | `⊞ Layout` in the status line | Prefix w y |
| Toggle Focus mode | — | Prefix p f |
| Next item needing input | — | Prefix i n |

Ctrl+N creates a scratch, not an implicitly located disk file. Ctrl+W closes a view, not a running process. Tab indents in Source, and in Edit indents a list item or goes to a table's next cell, and navigates controls in forms. Escape dismisses the nearest transient UI; it does not end sessions or close documents.

Cmd equivalents can be configured where a terminal delivers or maps them. They are not the only access path. Keyboard diagnostics shows received events and binding resolution. Ctrl+P opens the palette with `>` typed, and deleting `>` turns it into Find file; Ctrl+Shift+P is an alias, so a terminal that sends it as Ctrl+P still opens the palette. Prefix / is the palette key that works in every terminal; on macOS, F1 needs Fn. A Ctrl+Shift chord is only ever an alias, never the sole binding, and terminal history scroll has a prefix path as well as Shift+PageUp/PageDown and the wheel (see below).

### Terminal emulator collisions

Against Scry's bindings (`app/crates/scry/src/tui/commands.rs`), first checked against the 014 prototype's.

**Keyboard flags.** Scry enables bracketed paste and mouse capture. At startup it asks the terminal whether it has the kitty keyboard protocol (`app/crates/scry/src/tui/probe.rs`), and only then pushes the protocol's `DISAMBIGUATE_ESCAPE_CODES` and `REPORT_ALTERNATE_KEYS` flags (`app/crates/scry/src/tui/mod.rs`). Terminals with the protocol (kitty, Ghostty, foot, WezTerm with `enable_kitty_keyboard`, Alacritty ≥ 0.13; iTerm2 with "Report keys using CSI u") then send Ctrl+Shift+letter as its own key, so Ctrl+Shift+Z redoes and Ctrl+Shift+P opens the palette, and Alt+Shift with punctuation reaches programs in terminal views shifted. As Fresh does (`crates/fresh-editor/src/services/terminal_modes.rs`; approach only, no code copied), with spec 022's query:

- One startup query, one deadline of 1 s, before the event loop reads any input: ratatui-image's graphics query runs first, then `CSI ? u` with Device Attributes (`CSI c`) in what is left of the second. A `CSI ? flags u` reply before the Device Attributes reply means the protocol is there. With inline images off, the keyboard query has the whole second; a terminal that answers nothing waits once (022 questions 03, 1). crossterm's `supports_keyboard_enhancement()` is not used: it waits up to 2 s of its own in terminals that answer Device Attributes but not the kitty query (GNOME Terminal, Konsole, xterm, Terminal.app, tmux).
- It pushes after entering the alternate screen (`ratatui::try_init()`) and pops before leaving it (`ratatui::restore()`), on normal exit, error or panic: the main and alternate screens keep separate flag stacks, so the other order leaves the user's shell with the flags set.
- `[keyboard] disambiguate = false` in `tui.toml` turns off both flags. On Windows Scry sends no query, pushes nothing and shows no keyboard notice: the console reports Ctrl+Shift+letter apart, and crossterm reads the console, not escape sequences (022 questions 03, 2).
- With `REPORT_ALTERNATE_KEYS`, crossterm reads Ctrl+Shift+Z as Ctrl with an upper-case `Z` and no Shift; Scry gives an upper-case letter its Shift back (`tui/suspend.rs`), so the bindings tell it from Ctrl+Z.

**The keyboard notice.** When the protocol is missing, a notice names the keys that will not arrive, Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter, in a short form that fits the status line at 120 columns: `This terminal cannot send Ctrl+Shift+P/Z/F or Shift+Enter · see About` (`tui/keyboard.rs`; 022 questions 03, 9). About gives each key's alternative, read from the bindings, and the recommended terminals. It shows once per terminal program, keyed by `TERM_PROGRAM`, or `TERM` where that is unset, and recorded in the client state (`told_terminals` in `tui-state.toml`) once shown. It is a startup notice: notices raised at startup show one after another, the next after a key. About keeps it under its Keyboard line, and Keyboard shortcuts has a part saying what this terminal sends and which keys a terminal such as Ghostty keeps for itself. Scry runs either way.

**Terminals without the protocol.** In legacy encoding Ctrl+Shift+letter sends the same byte as Ctrl+letter. Ctrl+Shift+P arrives as Ctrl+P and opens the palette, which is what it means anyway. Ctrl+Shift+Z arrives as Ctrl+Z and undoes; Ctrl+Y is the redo that works everywhere. Ghostty sends Ctrl+Shift+letter, and other keys with no legacy byte such as Ctrl++, as CSI u even with no flags pushed; crossterm 0.29 parses CSI u whether or not flags were pushed, and `Binding::matches` ignores letter case.

Embedded-terminal encoding (`terminal.rs`) keeps sending children legacy bytes. Under tmux this also needs `extended-keys`.

**Ghostty** (checked with `ghostty +list-keybinds --default` on Linux). Ghostty consumes these before Scry sees them:

| Key | Ghostty action | Scry use | Workaround |
| --- | --- | --- | --- |
| Ctrl+Shift+P | command palette | Command palette alias | Ctrl+P, F1 or Ctrl+K / |
| Ctrl+Shift+F | search | none; project search is Ctrl+K s p | — |
| Shift+PageUp / PageDown | scroll page | terminal history scroll | wheel, which reaches the app, or the history view (below); Ghostty keeps these keys on the alternate screen too |
| Shift+Home / End | scroll to top / bottom | extend the selection | mouse drag, Shift+click |
| Shift+arrows | adjust selection (only while a Ghostty selection exists) | extend the selection | reach the app when Ghostty has no selection |
| Ctrl+Shift+C | copy | copy a terminal view's selection | Ctrl+C with a selection, or the menu's Copy |

Ghostty also binds Ctrl+Shift+V/T/W/N/O/E/A/I/J/Q, Ctrl+Tab, Ctrl+PageUp/PageDown, Ctrl+Enter, Ctrl+Shift+Enter, Alt+1–9, Ctrl+, and Ctrl+=/−/0. Scry uses none of these. Ctrl+Shift+Z is not a Ghostty binding, and Ghostty sends it distinctly (above). To select text with Ghostty's own selection while Scry has mouse capture, hold Shift.

Checked by hand on 2026-12-05 with `scripts/keyprobe.py`, with and without `--kitty` (Ghostty 1.3.0-dev on Linux, through remote desktop from a Mac, so function keys needed Fn). These reach the app: Shift+arrows, Ctrl+Shift+Z and Shift+Enter (distinct, as CSI u), right and left clicks, the wheel, F1, F6, Shift+F6, Shift+F10, Ctrl+K, Ctrl+], Ctrl+S and Ctrl+Q. The kitty keyboard query is answered. Without `--kitty`, Ctrl+Shift+Z still arrives as CSI u, not 0x1A. The keys that printed nothing are the ones Ghostty binds, so presumably Ghostty kept them; the remote desktop is not ruled out. To tell the two apart, add `keybind = <key>=unbind` and see whether the key then arrives.

**Other terminals.** These are the documented defaults, read on 2026-12-05 from each project's docs or default config: kitty conf, foot.ini, the Alacritty bindings page, the WezTerm default-keys page, Windows Terminal `defaults.json`, the GNOME Terminal help and the Konsole handbook. Items marked † come from a partial read and still need checking. None of these has been tried by hand yet.

| Key | Taken by default in | Scry use |
| --- | --- | --- |
| Ctrl+Shift+P | Ghostty, WezTerm, Windows Terminal (palettes); Konsole (print screen); kitty (hints prefix †) | palette alias |
| Ctrl+Shift+F | Ghostty, WezTerm, Windows Terminal, GNOME Terminal, Konsole, Alacritty (find); kitty (move window) | none; project search is Ctrl+K s p |
| Ctrl+Shift+Z | WezTerm (pane zoom); kitty, foot (previous prompt) | redo alias |
| Shift+PageUp / PageDown | Ghostty, WezTerm, GNOME Terminal (not rebindable), foot; Alacritty on the normal screen only (`~Alt`) | terminal history scroll |
| Shift+Home / End | Ghostty, GNOME Terminal; Alacritty on the normal screen only | extend the selection |
| Shift+Left / Right | Konsole (previous / next tab); Ghostty (only while it has a selection) | extend the selection |
| Ctrl+Shift+Left / Right | † not checked in any terminal yet | select by word |
| Ctrl+Shift+C | Ghostty; GNOME Terminal, Konsole, kitty, foot, WezTerm, Windows Terminal, Alacritty (copy †) | copy a terminal view's selection; Ctrl+C with a selection is the dependable key |
| Alt+1–9 | Ghostty, GNOME Terminal (go to tab) | none; embedded shells lose them |
| Ctrl+Tab | Ghostty, WezTerm, Windows Terminal, kitty, Terminal.app | none; embedded programs lose it |
| Alt+Enter | WezTerm, Windows Terminal (fullscreen) | none; embedded programs lose it |
| Right-click | Ghostty (context menu, only when the app has not captured the mouse); Windows Terminal (copy or paste); kitty, foot, Alacritty (extend selection, when the app has not captured the mouse) | context actions |

None of these terminals binds plain Ctrl+letter, F1, F6, Shift+F6, Shift+F10 or Ctrl+] by default. Ctrl+H is a different case: in legacy encoding it is the Backspace byte, so it opens Replace only where the terminal sends it apart from Backspace (the kitty keyboard protocol); elsewhere it deletes a character, and Replace is Ctrl+K s r or the find bar's toggle. Windows Terminal binds plain Enter to copy, which presumably acts only while there is a selection. GNOME Terminal's F10 menu accelerator works only while its menubar is shown.

To override mouse capture, hold Shift in Ghostty, kitty, foot, Alacritty, WezTerm, GNOME Terminal and Konsole. Ghostty sets this with `mouse-shift-capture` and WezTerm with `bypass_mouse_reporting_modifiers`.

Platform notes:
- The native Windows console reports Ctrl+Shift+letter distinctly, so the legacy-encoding problem does not apply there.
- On macOS, the top row sends media keys unless Fn is held or the system setting is changed. That makes F1 and F6 awkward on a Mac.
- macOS Option does not act as Alt or Meta by default in Terminal.app or iTerm2.
- Terminal.app's "Control-K" and "Control-W" shortcuts are the shell's line editing, so they reach the program.
- Fresh's keyboard docs (`docs/configuration/keyboard.md`) add: some macOS terminals turn Ctrl+Shift+Z into a caron (ˇ) rather than a chord; Home and End scroll the terminal's buffer instead of reaching the program; Ctrl+arrows go to Mission Control. Fresh's macOS keymap uses Ctrl+Alt in place of Ctrl+Shift.

Under multiplexers:
- tmux passes Ctrl+Shift+letter only with `extended-keys`, and holds Esc for `escape-time`.
- Zellij's default preset binds plain Ctrl+P, Ctrl+N, Ctrl+S, Ctrl+O, Ctrl+Q, Ctrl+T, Ctrl+G and Ctrl+H to its modes. This is from memory; check it with `zellij setup --dump-keybinds default`. Zellij also opens a context menu on right-click and resizes panes on Ctrl+wheel.

Taken together, the dependable defaults are F1, the Ctrl+K prefix and plain Ctrl+letters, except under Zellij. A Ctrl+Shift chord is dependable only as an alias, and history scroll needs a non-Shift path.

**Terminal history without Shift+PageUp.** After Fresh's scrollback mode (`docs/features/terminal.md` there): the Scroll history command (Ctrl+K a h, the palette and a session's context menu) puts the focused terminal view into a history view, marked in its status line, with a cursor that PageUp/PageDown, the arrows, Home/End and Ctrl+Home/End move, scrolling to keep it shown; with Shift they extend a selection. Typing returns to the live screen and the keys go to the program; Escape clears a selection, then returns without sending anything. Wheel-up and Shift+PageUp enter the same view, and wheel-down past its end leaves it. It is per view, so another client or view of the session keeps following output.

These notes feed the 014 by-hand checks for key delivery in each terminal used. `python3 -I scripts/keyprobe.py` (add `--kitty` for the disambiguated encoding) enters the alternate screen with mouse reporting as Scry does and names every key, click and paste it receives; a key that prints nothing was kept by the terminal.

## Progressive command tree

Proposed categories: f Files, e Edit, s Search, p Projects and workspaces, a Agents and sessions, g Git and review, w Views and layout, i Attention, ? Help. Dot opens target-specific actions; slash enters command search.

Examples: Prefix w r splits the outer group right; Prefix w d splits down; Prefix w m moves the panel; Prefix w j joins the focused group into its neighbour; Prefix w a maximizes it. Prefix a n launches a session through an explicit profile picker. Prefix g c shows changes. Prefix p w opens the workspace picker.

Pressing the prefix shows a pending indicator immediately and shortcut hints after approximately 300 ms. Fast sequences execute without waiting. There is no choice timeout. At the pending root, Ctrl+K followed by an arrow always moves focus, regardless of whether the popup has appeared. Enter explicitly enters root-menu browsing, where arrows select items and Enter activates the selection. Entering a category by its shortcut also enables arrow navigation within that category. Items are clickable; clicking Browse commands explicitly enters root-menu browsing. The root's hints, in the status line, read: “Arrows: move focus · Enter: browse commands.” Popup timing never changes key meaning. Ctrl+K / opens command search and Ctrl+K Escape cancels.

Backspace goes up one category; Escape cancels the sequence; slash enters search within the displayed category. Invalid continuations never leak into a document or shell: a key that means nothing to the pending Ctrl+K closes it with a notice, and one in a browsed menu leaves it open. Keep category order stable and show unavailable actions dimmed, with the reason in the status line when hovered or selected. Clicking the `Ctrl+K Commands` keycap opens the root as a menu; clicking a category opens its commands and clicking a command runs it, so a mouse user reaches every command a key reaches.

Rows in the Ctrl+K menus, context menus and the palette show a command's label and its key only; a menu is as wide as its longest row. The hovered row, or with no pointer over the list the selected row, puts its description in the status line, or for a disabled row its reason, after its whole label when the row was cut. Clicking a disabled row leaves the list open with its reason in the status line. While a list is open a notice never cuts away its row's description or reason: one from before the list waits until it closes, and a refused click's gives way when another row is named and goes when the list closes. While a list is open its key hints are in the status line, not at its foot. The wheel over a list scrolls that list, never what is behind it, and a click outside a list closes it.

# Embedded terminal input and mouse interaction

Decision: Ctrl+K is the configurable progressive-command prefix everywhere in the full TUI, including agent and terminal panels. Ctrl+K followed by Ctrl+K sends one literal Ctrl+K to the originally focused terminal, subject to normal session-control checks, and returns focus to it. This is an untimed sequence, not a timed double-tap. Ctrl+K followed by Escape cancels without forwarding input. Ctrl+K followed by / opens command search. Keep Ctrl+] as detach only in standalone attach mode. In the full TUI, Ctrl+] must not quit the client, close a panel, or detach a session; forward it to the focused terminal as ordinary input when no Scry overlay owns focus. Validate prefix and pass-through behavior with actual agent CLIs, shells, tmux, SSH, and terminal emulators.

Ctrl+K is intercepted by Scry throughout the TUI. Ctrl+C in a terminal copies and clears the view's selection when it has one, as Windows Terminal and VS Code do, and otherwise reaches the child as interrupt; Ctrl+V reaches the child, and text pastes with the terminal emulator's own paste. A selection is never copied on mouse release. Escape, Tab, Ctrl+P, and function keys otherwise belong to the child unless an explicit configured Scry binding overrides them. Scry overlays capture input and do not forward it, except through deliberate pass-through commands. Reconnecting does not replay uncertain input. The terminal status line advertises Scry commands: Ctrl+K.

The terminal status shows connected/view-only/control state. Decision: one view of a terminal session per client instance, across its windows, groups and composites. Opening that session reveals its existing view; moving it relocates that view. A new split creates a distinct session or attaches a session not already displayed. Multiple clients may observe the same server-owned session.

Input and deliberate resizing acquire control atomically when the terminal is free. Accepted input or a deliberate resize renews the five-second lease. A deliberate resize means a user window/divider resize or Fit, not a response to output, server dimensions, reconnection, focus, background layout changes or automatic collapse/restoration; Scry sends `terminal.resize` with `expectedGeneration: null` when it does not hold control, so the daemon decides ([resize admission](scryned-protocol.md#resize-admission-and-passive-views)). Resizing never takes control from another holder. A refused resize shows `Sized by another client · Take control` in the status line and is dropped: it is not kept, not retried when the lease frees, and typing in the view sends no resize with the keys. Take control, then Fit, sizes the terminal here. Passive attach, focus and reconnect never acquire or renew control.

The daemon owns one canonical terminal size. Other clients anchor that screen at the panel's upper left, fill spare space with background, and allow scrolling, with a scrollbar on each clipped axis, when the screen exceeds the viewport; do not independently rewrap it. Receiving new server dimensions never triggers a resize back to local dimensions. Hidden panes retain the last server size and never resize to zero. This supports moving between machines while idle clients remain open without competing for size.

Mouse support includes caret placement, drag selection, double-click word selection, wheel scrolling under the pointer, tab selection, split resizing, panel movement, and context menus. Scrolling does not change keyboard focus. Every drag has a keyboard equivalent with a destination chooser.

Programs in a terminal view never get clicks or drags, even when they request mouse events (spec 020). The wheel goes to a program on the alternate screen, which has no history here to scroll: as wheel reports when it asked for the mouse, else as arrow keys. Shift+Enter sends a line feed, as Ctrl+J does, which agents take as a new line and shells as Enter. Selecting output needs no separate mode: a drag selects on the live screen and in the history view alike, double and triple click select a word and a line, Shift+click extends, and Shift with the arrows, Home and End extends an existing selection; release copies nothing. Ctrl+C with a selection copies and clears it, and without one reaches the program; Ctrl+Shift+C copies where the terminal delivers it apart from Ctrl+C. The session's context menu starts with Copy. Do not rely on right-click always being available: terminal-emulator interception may prevent its delivery, and Ctrl+K . opens the same menu.

Separate internal clipboard, system clipboard availability, and terminal-emulator paste. Support bracketed paste and treat pasted text as text rather than shortcut sequences. Test multiline and large pastes.

# Documents and Preview

Decision: one file within a workspace has one shared document and one default panel, with explicit visibility associations to projects. Opening it from another project reuses the panel, adds that project association, and keeps the requested project active; overlapping folder membership alone does not make the panel visible in every project. Placement and Source/Preview/Diff presentation are shared, while each project retains its tab order. Moving the panel changes its group wherever it appears. Closing it in one project removes only that association; invoke normal draft protection when closing the final remaining view/association. Show across projects remains a separate visibility override. Explicit additional views can have independent placement and presentation while sharing the document, draft, and undo history. A temporary panel becomes kept open when associated with a second project. File operations use workspace/file identity; project operations explicitly identify the association being acted on. Equal paths in different workspaces remain different documents.

Temporary tab lifetime is separate from document presentation and edit state. Decision: allow one temporary document tab per project per group. Resolve the resource’s destination first; opening an already-open resource reveals its existing panel. Otherwise, a new file can replace only that project’s temporary document tab in the chosen group. Never replace an agent, terminal, scratch, another project’s hidden document, or a panel marked Show across projects. Keep open, double-click, editing, moving a tab, creating an additional view, or adding an internal split makes the affected document tab kept open. Saving does not make it temporary again. Show a clear temporary-tab marker and Keep open action; allow temporary tabs to be disabled. Preview view refers to rendered document presentation, not tab lifetime.

Document state is Following file / Editing draft, independently of Temporary / Kept tab lifetime and Source / Preview / Diff presentation. Source accepts typing immediately, including after saving. First local change enters Editing draft and protects draft and recovery base. Confirmed explicit Save of the current generation returns to Following file without changing presentation or making a kept tab temporary; newer edits and failed or uncertain saves remain protected. Undo to identical bytes or an external write matching the draft does not end Editing draft. These states belong to the shared client core, not the daemon: the daemon supplies file bytes, revisions and change notifications, while the client owns tab lifetime, drafts, recovery and merge. Preserve the normative behavior in [client-editing.md](client-editing.md) under the new terminology. While Following file, external changes may conditionally refresh the content only if location, revision, local generation and state still match. While Editing draft, show that the file changed externally and offer a base/local/remote merge preview; fetching a remote candidate never overwrites the draft. Apply merge is explicit and undoable even for non-overlapping changes; overlaps require resolution. New typing or a changed remote revision invalidates the merge preview. Applying a merge adopts the remote revision as the new base; Save remains a separate explicit, revision-checked action. Exact TUI merge controls remain an implementation detail and do not require direct editing in Diff view.

## Editing Markdown in Edit

Decision (spec 024): a Markdown file opens in Edit, which draws it formatted and is where it is read and edited. Its switch reads `Edit │ Source │ Diff`. Edit, Source and Diff share one buffer, one undo history and one draft; switching keeps the cursor on its character. Edit and Source also keep the line at the top; Diff has its own top, and coming back from it returns to theirs. Only what the user edits changes in the file: nothing is reformatted, and no item but the one Tab moves is renumbered. A read-only file, or one that is not UTF-8, opens nothing and says why when a key is typed.

What the cursor is in is open, shown as source; the rest is formatted. Nothing is open until a click or a key places the cursor.

| The cursor is in | Open |
| --- | --- |
| A heading, list item or quote of one source line, or a blank line | That line, with its marker |
| A paragraph of several source lines | All of them, as written |
| A fenced code block, front matter or HTML | The block, fences included |
| A table | The cell; the rest stays drawn |
| An image or a Mermaid diagram | Its source, with the picture kept below and drawn again when the cursor leaves |

Up and Down move by the rows drawn, keeping the column; Left and Right by source character. A click lands on the character clicked. Opening or closing a line keeps the cursor's row where it was on screen; while the whole document fits in the view, its first row stays at the top instead. A selection opens only the line its moving end is on. Copy takes the source, Copy as text the text shown, and Find and Replace work on the source.

| Key or command | Does |
| --- | --- |
| Enter in a list item or quote | Starts the next item, with the same bullet, the next number or an unchecked box; ends the list on an empty item; goes on with the `>` of a quote |
| Tab, Shift+Tab in a list item | Puts the item under the one above, or takes it out. A number that starts a list right below text becomes 1, as Markdown takes any other for more of that text, and the first item of a numbered list taken out gets the number after the item it was in |
| Tab, Shift+Tab, Enter in a table | The next cell, the previous one, the row below; a typed `\|` is escaped. A cell emptied in a row without outer pipes gets the pipe that keeps it a cell. Rows and columns are added, moved and removed in Source |
| A click on a checkbox, Space on it | Toggles it; a click leaves the cursor where it was |
| A paste of several lines in a quote | Each line, a blank one too, goes on with the quote's marks. Over the marks themselves, or outside a quote, the text goes in as it is, as it does in Source |
| Add comment here, Reply to comment | Insert an ordinary blockquote below the cursor's block, or inside the comment, and leave the cursor in it with its label selected; Tab changes the label (Note, Question, Decision, Reply, none) until text is typed. A new comment starts with `Decision:` in a file whose name contains `questions`, and with no label elsewhere. In a footnote's definition the quote is a part of it. Below a block with no end, such as a code fence not closed, none is added, and a notice says why |

Each is one undo step, and the first change enters Editing draft. A typed character lays out only the blocks around it before it is drawn; the whole follows in the background.

## Diff, external changes and pictures

Decision: initial Diff text is read-only, with a clearly labeled comparison target such as saved working tree, staged changes, HEAD, or a named range. Edit in Source here switches the same panel to the corresponding working-document location while preserving the comparison target, selected hunk, and scroll position for returning to Diff. Reuse the document buffer and undo history. Where historical or deleted content has no working-file location, explain that rather than implicitly creating or restoring a file. Initial Git support is read-only: status, diffs, history and worktree listing. Stage, unstage, commit and other Git mutations are deferred to a future coordinated client/server protocol revision. Do not substitute client-side Git commands or injected terminal input. Marking reviewed is separate review metadata, not a Git mutation. Future Git writes remain explicit actions separate from text editing. Distinguish a comparison against an unsaved draft from Git’s saved working-tree changes; staging must not silently save or operate on content different from the reviewed target. Direct editing of the working-document side is deferred; historical and index sides remain read-only.

External changes from agents or other writers automatically refresh documents in Following file, whether their tabs are Temporary or Kept. Editing draft documents show that the server file changed and offer explicit base/local/remote reconciliation; their drafts are never overwritten. Agent writes happen on the server independently of client drafts; explicit client Save sends a revision-checked write to the server. Attribute changes to an agent only when reliable metadata supports that attribution. Recovery follows shared client policy, including bounded checkpoint intervals, failed-save handling, deletion restoration, and no silent eviction of drafts. Decision: use per-file change notifications and configurable refresh timings: 2 seconds of quiet after the most recent change, a 15-second minimum interval between automatic refreshes during repeated bursts, and a 30-second maximum pending wait before attempting a refresh during continuous changes. Measure pending wait from the first unapplied change, not the latest notification; later notifications do not restart that bound. An isolated change can refresh after the quiet period when the rate limit allows. Show Newer version available promptly, coalesce notifications, and fetch the latest validated content rather than replaying intermediate revisions. Refresh now bypasses timing delays but retains revision and draft-safety checks. The maximum wait bounds an attempt, not guaranteed success: unstable reads or disconnection retain displayed content and a pending/stale indication. Preserve reading position where possible, never steal focus, and avoid repeated toast notifications. Hidden tabs may defer fetching/rendering until revealed. Editing draft shows File changed on server · Review changes; repeated changes update the same notice. Merge review fetches the latest server revision; subsequent changes mark the review outdated without replacing the draft or merge result. File-level quiet detection does not depend on the agent finishing its session. Validate configurable refresh timings as finite positive values with quiet time and minimum interval no greater than the maximum pending wait. These content-refresh timings do not govern draft recovery checkpoints or application of external configuration changes.

Decision: render images and supported Mermaid diagrams inline automatically when both renderer and terminal capabilities permit. Markdown text remains the baseline. Fit images to the panel with aspect ratio preserved and offer an enlarged view. Provide Show source and Open source here for Mermaid. Unsupported or failed content shows image alt text/path or Mermaid source plus a concise explanation; never silently omit it. Offer Open externally or Export where inline viewing is inadequate. Resolve relative assets in the document’s owning workspace; external viewing of remote assets requires explicit fetch/export or an accessible URL. Clip graphics to their panel, remove them when hidden, and handle scrolling/resizing without leaving graphics over other panels. Keep rendering off the input path with bounded work and cancellation on document changes; allow inline graphics to be disabled. Determine exact Mermaid syntax, image-format, and terminal coverage through implementation prototypes; complete Mermaid compatibility is not assumed. A TUI does not reproduce a native browser surface; external browser opening is the baseline for active web content.

## Renderer coverage and shared limits

Decision: inherit the finite cache, active-memory, protected-recovery and rendering
limits in [client editing](client-editing.md#preview-caches-and-live-refresh),
including its Mermaid limits. These are established starting defaults, not an
unspecified TUI budget. Configuration may adjust them to finite values. Preserve
the separation between disposable render/cache data and protected drafts,
scratches and Trash; cache pressure never authorizes deleting protected content.
Resource exhaustion or rendering failure shows a useful fallback and an explicit
reason without losing edits. Preserve scoped workspace reads and the prohibition
on automatic external-resource fetching.

Exact renderer coverage remains implementation-dependent until library evaluation.
Broad Mermaid family support is a target, not an MVP acceptance guarantee. The
visual goal is to see Markdown with actual images and understandable Mermaid
diagrams: styled Markdown source alone does not satisfy that goal. Render diagrams
graphically where supported; evaluate spatial ASCII/Unicode diagrams as an
alternative on text-only terminals. Raw source and image alt text are graceful
fallbacks, not substitutes for evaluating real visual rendering. Show supported
coverage and fallback reasons. Library selection and final coverage will be
decided after prototypes using representative documents, images and diagrams.

### Library and hybrid-editing evaluation

Candidates and references, not selected dependencies:

- [tui-markdown](https://github.com/joshka/tui-markdown) for styled Markdown;
  evaluate the user-proposed pairing with `merman` for diagram output. Verify the
  exact `merman` package, license, supported syntax and output before selection.
- `pulldown-cmark` source-offset parsing and `ratatui-textarea` as integration
  candidates; preserve the shared document, undo and recovery model rather than
  adopting an independent widget buffer as authoritative.
- [markdown-reader](https://github.com/leboiko/markdown-reader) and
  [md-tui](https://github.com/henriklovhaug/md-tui) as rendering/integration references.
- [edamame](https://github.com/mijowi/edamame) as inspiration for hybrid editing:
  render inactive content and reveal source on the active line, as
  [Edit](#editing-markdown-in-edit) does with Scry's own renderer.

Verify exact versions, dependency licenses, maintenance, embedding suitability,
image protocols, source mapping and cancellation/resource limits during evaluation.
Prefer parser-recognized fenced blocks and source ranges over literal splitting
on triple-backtick strings, so nested blocks, alternate fences and edit mappings
remain correct. Any preprocessing is render-only and must not rewrite document
source or break its source-offset mapping.

# Scratch documents and view lifetime

New scratch opens immediately without a path, filename, or daemon request. It receives a stable client-local identity, optional project association, language mode, and recoverable content.

Scratch documents support Source/Preview, search, rename, Keep open, Show across projects, Save as, and Export copy. Spec 020 shipped New scratch, the Scratch group, search, Save as and Discard scratch…; Rename, Export copy, Trash and Restore for scratches, and the unassigned collection, are later. The normal flow is New scratch → edits → optionally Save as a new file; scratches need never become files. Save as picks the location in Scry's own location browser, the one Move to… and Copy to… use: workspace, then project, then a folder in that project's Files tree, then the name. Creating a new file uses create-if-absent and needs no replacement prompt. Export copy writes a copy while retaining the scratch.

Decision: Save as follows normal save-generation handling. Preserve scratch recovery and the pending operation until the server confirms the outcome. Continued typing is allowed. Confirmed success associates the document with the authoritative file while preserving view and undo continuity: enter Following file only if the submitted generation is still current; otherwise use submitted bytes as the saved base and retain newer edits in Editing draft. Failed saves retain the scratch; unknown outcomes retain the operation record and must be reconciled before retrying. Persist the identity/recovery transition atomically so a crash cannot lose content between scratch and file identities.

Destination collisions are an exceptional Save as path, not an extra step for new files. For an existing destination not already open in this client, require explicit replacement confirmation and a revision-checked save; intervening external changes conflict rather than being overwritten. If the destination is already open, offer Choose another path, Show existing document, or Cancel. Resolve and close that document through its normal Save/Discard/Cancel flow before replacing it, even if it currently has no edits. Never silently combine independent drafts or undo histories, or create two document buffers for the same file. Recheck local destination ownership before dispatching the save and coordinate in-flight destination identity so opening the same path during Save as cannot introduce a second buffer. If a file appears after selecting a new path, report a collision rather than automatically replacing it.

Decision: new scratches default to the active project but remain stored on the originating client until Save as. An unassigned scratch collection is also available. Project removal preserves associated scratches as unassigned documents. Offline scratches remain usable; they do not automatically synchronize to other clients.

What 020 shipped: New scratch (Ctrl+N, Prefix f n) opens `Scratch-N` in the active project at once, in italic, with its record in the recovery store from creation. A Scratch group under the project lists each scratch by name and first line; selecting one and pressing Enter reopens it, and Find file matches scratch names. Closing a scratch's tab hides it without asking, and it stays hidden across restarts; quitting never asks about scratches. Discard scratch…, in the Scratch row's and the tab's menus and the palette, asks once, naming the scratch and its line count, then deletes it for good. Save as… on a scratch or a file opens the location browser; a scratch saved becomes the file and leaves the group, and a file's tab, with its text and undo, becomes the new file's while the original keeps its text on its host. An existing destination offers Replace, Another name… or Cancel; a destination already open with a draft is refused rather than resolved in the dialog.

Decision: retain scratches indefinitely with automatic durable checkpointing and no age-based cleanup. Closing a tab preserves its searchable scratch. Delete scratch moves it to recoverable Trash; Restore reverses deletion. Trash has no automatic expiration. Empty trash is an explicit permanent-deletion action. Client restart or crash recovers the last successful checkpoint. Show storage usage and warn before configured limits; never silently evict scratches or Trash to make room. If checkpointing fails, show Not persisted and offer export rather than implying durability.

| Action | Resource consequence |
| --- | --- |
| Switch project | Filters visibility; retains panels and drafts |
| Close agent/terminal view | Removes view; process continues |
| Reopen session | Reattaches existing process if alive |
| End session | Terminates identified process explicitly |
| Restart session | Creates new process/session |
| Resume agent conversation | Uses agent integration; distinct from process reattachment |
| Close last edited file view | Save/Discard/Cancel; failed save prevents closure |
| Close scratch view | Retains recoverable scratch |
| Quit client | Leaves daemon sessions running and preserves local recovery |

Decision: startup restores the last open set of panels, including project-specific tabs, selected views, document presentation, and composite internal splits. Explicitly closed tabs stay closed, while their remembered group locations remain available for deliberate reopening. Panels hidden by Focus mode remain logically open and reappear when their project is activated. Closing a session view does not end its process, and closing a scratch view does not delete its recoverable contents. Restored session views reattach to existing processes when available; restoration never silently relaunches dead sessions. Show retained exit or unavailable state and offer Restart or Resume when supported: the view of a lost session, or of an exited one whose last screen is gone, asks for no attachment, says what happened, and has Resume (also Enter) and Remove buttons; the resumed session takes its tab, and its row goes. Resume all lost agents and shells does this for every lost session of the connected workspaces, on request only; of agents that would continue the same conversation it resumes the latest and leaves the rest. Closed projects with live work remain discoverable. Remembered placement is independent of the open set and remains subject to the explicit layout-switch reset policy.

# Configuration editing and defaults

The MVP opens and edits its own TOML configuration files using its normal Source editor. Provide Open configuration, Open keybindings configuration where separate, View default configuration, Reload configuration, and Restore defaults through command search and Help. A graphical settings or keybinding editor is not required for the MVP.

Ship a useful default configuration with documented settings and named layouts. Client configuration is client-local and remains accessible without a connected daemon. It must not be resolved against the currently focused remote workspace. Label configuration documents clearly, reuse the editor’s draft protection, and validate syntax and semantics with actionable file/line diagnostics. Keep the last usable configuration when a reload fails; built-in defaults provide startup recovery if no usable user configuration is available.

Decision: validate and apply supported configuration settings after an explicit save in the TUI. Invalid configuration produces actionable diagnostics and leaves the last usable running configuration active. External edits require explicit Reload configuration; merely refreshing a configuration document does not apply its settings. Identify settings requiring restart. Restore defaults offers scoped resets for preferences, keybindings and layouts, with a backup of affected configuration before replacement and clear consequences. Preserve connections, credentials, drafts, scratches, Trash, projects and sessions. Layout reset is separate from other preferences. Failed parsing never implicitly resets settings.

Decision: client-local configuration uses the same document buffer, Following
file/Editing draft state machine, undo, merge and recovery semantics as workspace
files, through a client-local storage adapter. Give it an explicit local identity
independent of workspace IDs; reopening the configuration reveals its existing
document. Save uses an atomic local write with external-change checks rather than
a daemon request. Confirmed writes validate and apply supported settings; invalid
saved TOML remains editable with diagnostics while running settings retain their
last usable values. External changes follow normal document reconciliation, but
refreshing the document does not apply settings: external changes require Reload.

Before Restore defaults, resolve every affected Editing draft document through
Save / Discard / Cancel, including editing states with no net difference. Cancel
stops reset; failed or uncertain saves also stop it until resolved. Do not require
closing these views. After resolution, back up the affected on-disk configuration
before replacement, write the scoped defaults atomically, then update open views
and apply validated supported settings. A failed backup or write aborts reset;
never report success or discard recovery when the outcome is uncertain. Recheck
for external changes before replacement so a concurrent external edit is not
silently overwritten. Reset only the selected preferences, keybindings or layout;
preserve connections, credentials, drafts, scratches, Trash, projects and sessions.

Decision: a workspace daemon's own settings are not client configuration. Edit
workspace settings…, on the workspace band's context menu and in the palette
opens that daemon's `settings.toml` through `daemon.settingsFile` as a Source
document of that workspace with the normal draft protection. Save sends `daemon.saveSettings`, which validates before
writing; an invalid save keeps the draft and shows the error's line and column.
The daemon reloads its file within five seconds of an outside change; a reload
error shows on the workspace band with its line and column
(`Settings not applied: line L, column C: …`), and settings that wait for the
daemon's next start are named there (`Waiting for scryned's next start:
limits`). Open configuration, Reload configuration and Restore
defaults never touch daemon settings, and neither component rewrites the
other's settings.

# About and help

Provide Help and About commands with Scry version, build date when embedded, source revision/build identifier when available, platform/architecture, and relevant protocol information. Show the scryned version for each connected workspace, not one misleading global daemon version. Unavailable metadata is labeled unavailable; disconnected cached information is labeled stale. Build date means build metadata, not the current date.

Include a user-activated link to [Scryne](https://scryne.com/) and a copyable URL when a browser cannot be launched. The main page may initially be empty; essential help must be bundled and usable offline. Help should include getting started, command discovery, current effective shortcuts, focus and layout controls, attach versus TUI escape behavior, temporary versus kept tabs, session lifetime, configuration recovery, and troubleshooting. Help must explain Ctrl+K and double-prefix pass-through prominently.

Basic guidance and actionable empty states are MVP requirements. A guided tutorial and richer web documentation can follow later. Configuration and Help remain usable without daemon connectivity. About information distinguishes client build, per-workspace daemon build, matching protocol version, and local rendering/platform limitations; it does not present negotiated application capabilities.

# Visual design

Decided for the daily-use specs, from the Phase 08 findings and [014 questions 03](../specs/014-tui-prototype-questions-03.md) (V1–V10 are its questions 19–28), with the themes (V1–V3) as [017 questions 01](../specs/017-visual-design-questions-01.md) settled them.

## Direction

Modern minimalist workbench, in the manner of lazygit, yazi and Fresh. Structure comes from background shades and one accent colour rather than heavy borders. Scry is an IDE-style client (tree, tabs, palette, status line), not a dashboard and not a retro or neon console.

- **One accent.** The focused panel, the active tab and the selected row use the accent; everything else is neutral. The focused group's edges are heavy and in the accent, joined to the light dividers (`┨` `┡` `┩`); no `▶` marks it.
- **Quiet chrome.** Unfocused borders and dividers are muted. Panels are told apart by shade and a title row more than by boxes, which also saves rows and columns.
- **Looks clickable, answers the pointer.** Anything that can be clicked or dragged looks like a control (tab, button, segmented switch, grip), highlights on hover, and shows a pressed or dragging state. A drag always shows where it will land. Hover also names the control in the status line, since a terminal has no tooltips.
- **Icons first.** With the `nerd` glyph set, chrome uses icons where today it mixes icons and words; words remain in the `ascii` set, in hover names and in the Help legend. Shape carries meaning and colour reinforces it, as for glyphs.
- **Degrades cleanly.** Every theme reads in 16 colours and under `NO_COLOR` (modifiers only); truecolor adds shades, not meaning.

## Widgets

Every interactive or stateful element, the states it draws, and the reference to follow. States: normal, hover, pressed, focused, selected, active, disabled, dragging, stale.

| Widget | Where | States | Reference and notes |
| --- | --- | --- | --- |
| Panel title row | navigator and Attention; a tab group's tab strip is its title | normal, focused, stale | no box; the focused group's dividers are heavy and in the accent |
| Tab strip | groups | tab normal, hover, active (focused / unfocused group), temporary (italic), modified, dragging; close button hover and pressed; overflow arrows; a maximized group's restore mark | Fresh `view/shell/tabs.rs`: active tab on its own background, `×` with a hover pill, `‹` `›` scroll caps, shortest unique names; a middle click closes a tab; a maximized group's strip ends in `⊟` in `text.accent` |
| Presentation switch | documents: Source, Preview, Diff; Edit, Source, Diff for a Markdown file | normal, hover, active, unavailable | a one-row segmented control (button group) with icons: clearly a control, unlike text, and unlike a tab, which can close and drag. Its row also holds the document's state and, at the right, the language chip, the encoding and line ending when not UTF-8 and LF, and the cursor's `line:column` in Source and Edit; a narrow group drops those (the position first), then the icons, before the state |
| Divider | between groups and composite views | normal, hover, dragging | Fresh: one cell, accent on hover, live resize |
| Drop zone | tab drag | edge (split), centre (move), tab strip (insert) | Fresh `app/tab_drag.rs`: bordered box and background wash; edge bands 25%; 3-cell drag threshold |
| Scrollbar | documents, tree, lists, terminal history, a live terminal screen larger than its view | track, thumb, thumb hover, dragging | Fresh: background colours only (glyphs leave gaps between rows), a horizontal one the lower half of its row (`▄`; the whole row in ASCII or without colours), click jumps, thumb drags; the wheel over a horizontal one scrolls the view up and down, and the horizontal wheel moves the bar; shown on overflow, vertical and horizontal; on a live terminal drawn over its last column or row, never changing the size Fit asks for. The tree, menus, palette and pickers never scroll sideways: a row that does not fit ends in `…`, a path keeps its end (`…/src/tui/view.rs`), as does a path within a row or a breadcrumb (`Target: …/view.rs`), and hover names the whole row in the status line |
| Tree | Projects panel | workspace, project, folder, file, session rows; hover, selected, expanded; Git status; filtered | one Files tree with status and filters (Phase 08 finding) |
| Filter bar | under `FILES` | All, Changed, name filter; Show hidden files in its menu | replaces the separate Changes section |
| Text view | Source, Diff, terminal history | cursor, selection, search match, gutter, current line | selection by drag, double and triple click, Shift+click; Source wraps a Markdown file's long lines at words (`word-wrap` in `[documents]`), other files scroll sideways, and Toggle word wrap switches the document shown |
| Diff view | Diff | added, removed, changed-word, hunk header | background tints, not only foreground colour |
| Edit | Markdown | open line, paragraph's line or table cell on `line.current`; an open block on the view's background, as a drawn one is; loading, fallback reason | [Editing Markdown in Edit](#editing-markdown-in-edit) |
| Preview | images; data files, tables, archives, PDF and media ([Previews](#previews)) | loading, fallback reason | |
| Menu | Ctrl+K, context menus, the Layout menu | item normal, hover, selected, disabled (reason in the status line); separator; More… | label and key only, the key in `text.muted`; a visible "Command palette  /" row at the Ctrl+K root; a context menu holds at most eight entries in groups divided by `text.muted` lines, then More… |
| Palette and pickers | palette, Find file, Go to tab, Theme | input, scope chips, results with match highlight | Fresh's one palette: `>` for commands, no prefix for files; command rows are label and key only |
| Dialog and prompt | confirm, New file, Review | buttons normal, hover, default, focused | buttons drawn as buttons |
| Button and checkbox | dialogs, empty states, task lists | normal, hover, pressed, disabled | |
| Badge | summaries, counts, connection | per attention role | from the glyph table |
| Status line | bottom | input destination, notice, hover name, a menu row's description or disabled reason, key hints while a menu or the palette is open, attention, modes (history view, drag); at its right the `⊞ Layout` button, then the `Ctrl+K Commands` and `Ctrl+P Palette` keycaps | text that does not fit ends in `…`, but a path the cut reaches (in a notice, a daemon's reason, the target's breadcrumb or the named row) is cut at its start and keeps its end; a cell clear of the indicators at its right; when space is short the Layout button goes first, then the keycaps, before the compact indicators |
| Empty state | any empty panel or section | | says what goes here and offers the action (below) |

## Style roles

Scry styles everything through named roles; no widget names a colour. A theme assigns each role a foreground, background and modifiers. Roles follow Fresh's theme keys (`themes/*.json` there), reduced to what Scry draws.

| Group | Roles |
| --- | --- |
| Surfaces | `surface`, `surface.navigation` (navigator and Attention), `surface.raised` (menus, palette, dialogs), `surface.strip` (tab strip and status line ground), `surface.hover`, `surface.selected` |
| Text | `text`, `text.soft`, `text.muted`, `text.disabled`, `text.accent`, `text.on-accent` |
| Structure | `border`, `border.focused`, `divider`, `divider.hover`, `title`, `title.focused` |
| Tabs | `tab.active`, `tab.active.unfocused`, `tab.inactive`, `tab.hover`, `tab.close.hover`, `tab.modified` |
| Controls | `button`, `button.hover`, `button.default`, `input`, `input.selection`, `match` (fuzzy match characters) |
| Scrolling and drag | `scrollbar.track`, `scrollbar.thumb`, `scrollbar.thumb.hover`, `dropzone`, `dropzone.border` |
| Text views | `cursor`, `selection`, `search.match`, `gutter`, `line.current` |
| Git | `git.added`, `git.modified`, `git.deleted`, `git.renamed`, `git.untracked`, `git.conflict`, `git.ignored`, `diff.added`, `diff.removed`, `diff.word` |
| Attention | `attention.input`, `attention.error`, `attention.finished`, `attention.review`, `attention.running`, `attention.stale` |
| Workspaces | `workspace.connected`, `workspace.disconnected`, `workspace.route` |

Syntax colours come from the highlighter's theme, paired with each Scry theme (V3).

## Themes and configuration

- Client setting `theme`, beside `glyphs`: `"terminal"` or a built-in or user theme name. Scry draws all chrome locally, so a remote workspace never affects it.
- **`terminal`** uses only the terminal's 16 colours and modifiers, as Fresh's `terminal.json` does: chrome follows the terminal's own theme (Ghostty's, for instance), and syntax uses `two-face`'s ANSI theme, as today. It is the fallback when the terminal does not report truecolor (`COLORTERM` is not `truecolor` or `24bit`) and the base under `NO_COLOR`.
- **Built-in themes:** `tokyo-night` (dark, the default with truecolor), `catppuccin-latte` (light), `high-contrast` and `terminal`. Each RGB theme comes from a known family and names the syntax theme and the 16-colour terminal palette made to go with it, so code, chrome and session output match. `tokyo-night`'s role colours follow the [v3.1 mockup](../prototypes/scry-design-v3/README.md); its syntax theme is Tokyo Night's own `.tmTheme`, bundled with its notice, and the others' come from `two-face`. More families (Catppuccin Mocha, Gruvbox, Nord, Dracula, Solarized) come later as theme files.
- **Overrides:** a `[theme.roles]` table in `tui.toml` overrides single roles of whichever theme is active, as glyph overrides do. TOML cannot make `theme` both a name and a table, so beside `[theme.roles]` the name moves into the table: `[theme]` with `name = "…"`.
- **User themes** are TOML files in `themes/` in the client configuration directory, one per theme, named by the file: `syntax`, `[roles]` and `[terminal]` as the built-in files in `tui/style/themes/` give them, and optionally `extends = "NAME"` to start from another theme. Without `extends` a theme starts from no roles, with `terminal`'s syntax theme and session colours. A file that does not parse, or names an unknown role, colour, syntax theme or theme to extend, is not applied: the notice names the file, its line and the problem, and Theme… lists it greyed with the problem. A problem in `[theme.roles]` drops only the overrides.
- **Switching:** Views › Theme… (Ctrl+K w t) lists every theme and previews each as the selection moves; Enter keeps it and writes `theme` to `tui.toml`, changing no other line, Escape restores the theme in use. A theme never changes layout or text, only drawing.
- **Session colours:** in an RGB theme a session's 16 ANSI colours and its default foreground and background draw in the theme's `[terminal]` palette; colours 16–255 and RGB pass through. `terminal` passes every colour through. Under `NO_COLOR` every theme draws with `terminal`'s modifiers and no colour.
- **Images:** without a graphics protocol, Edit and Preview draw pictures as half blocks only when `COLORTERM` reports truecolor; otherwise they show each picture's text and the reason (017 questions 03, question 3).

## Icons

Chrome uses icons in the `nerd` set from the [glyph table](#glyph-sets): workspaces by route, project, branch, expanded folder, the presentation segments, close, modified, filter, search and history, each with `unicode` and `ascii` forms. The navigator (018) draws the route, project, branch, folder and filter icons, tabs `close` and `modified`, and the presentation row its segments; search and history icons wait for their views.

File types: about 60 extensions and names (languages, data, documents, images, archives, configuration) map to Devicons and Seti classes, adapted from Fresh's `view/file_icons.rs` (`tui/icons.rs`). The tree, tabs and Find file draw them in `nerd`; any other file, and every file in `unicode` and `ascii`, takes the `file` glyph.

Git status stays as letters (A M D R ? !) coloured by role (V5).

**Workspaces must not read as folders.** The navigator is an accordion, not one tree: a workspace is a full-width header band (route icon, label, host and connection state on `surface.strip`); a project is a sub-header with its own shade and icon; Agents, Shells and Files are labelled groups beneath it, except that an agent or shell alone in its group takes the label's place, and only Files is an indented tree. Folders never use a band.

## Previews

Preview shows images and, since spec 023, the files below, each on any
workspace. Markdown and its diagrams show in
[Edit](#editing-markdown-in-edit).

| File | Preview | Opens in |
| --- | --- | --- |
| JSON, YAML, TOML | Formatted in the file's own key order and syntax, highlighted, with `▾`/`▸` in `gutter` on each object and array; a click on the marker, or Enter with the caret on its line, folds it to `{ … }`, `[ … ]` or `[table] …`. A file that does not parse shows `Not valid JSON at line L, column C: …`, then its source | Source |
| CSV, TSV | A table of the header and the first 1000 rows: the header in `title` on `surface.strip`, columns divided by `│` in `divider`, each as wide as its widest shown cell up to a third of the view, cut with `…`. A longer file ends in `Showing 1,000 of 48,213 rows · Source shows all` in `text.muted`; a wide table scrolls sideways with its bar on the view's bottom row | Source |
| `.zip`, `.tar`, `.tar.gz`, `.tgz`, `.tar.xz`, `.tar.zst` | A tree of entries, folders first, then by name ignoring case, drawn as navigator rows with size and UTC date columns in `text.muted`; folders fold as data files do; entries do not open. The daemon lists the archive (`file.archive`), so a remote one is never downloaded | Preview |
| PDF | The first page as a picture, then `2 pages · 650 B` in `text.muted` | Preview |
| Video | A frame from about a tenth of its length, then `0:02 · 320×180 · mpeg4 · 7 KiB` | Preview |
| Audio | `0:02 · mp3 · 4 KiB`, then a `name: value` line per tag | Preview |

Formatted views (data files, tables, archives) are read only, and the status
line says so: `formatted, read only · Source edits the file`, or for an
archive `read only · entries do not open here`. Data files and tables open in
Source, as they are edited as text daily; Edit › Preview formats them.
Copy and Find in Preview work on the text shown, and Go to line lands on
the line showing a source line, but an archive has no lines.

The daemon makes the PDF page, the video frame and the details on request
(`file.preview`) with `pdftoppm`, `ffmpeg` and `ffprobe` on its host, never
installing them, and caches them under its state directory, keyed by the
file's SHA-256 and the size asked for, up to 256 MiB per workspace. Scry asks
for a PDF or video at the view's pixel size, and again when the view changes
size. A file of
these formats is never read with `file.read`.

A file is binary when a NUL byte appears in its first 8000 bytes. Source is
unavailable for a binary file (the switch dims it; hover says `Source: binary
file`), it opens in Preview, and Diff says `binary: no text to compare`.

**Fallback.** A file Preview cannot show draws one line: an icon, the reason,
then `[ Source ]` for a text file and `[ Open in default app ]`, in
`text.muted` and as buttons. The reasons: too large (past 16 MiB, or past 16
MiB to format a data file or table), a binary file of a type Preview does not
show, a tool missing on the workspace's host (`Needs pdftoppm, which beta's
host does not have: install it there`), a terminal that draws no images (the
half blocks shown beneath), or a read error. The line is cut with `…` at any
width, the buttons giving way first, and hover names the whole reason in the
status line.

Still candidates, each needing its own spec: fonts as a sample, standalone
Mermaid, notebooks, SQLite and office formats; a hex Source view for binary
files; playing media, which Open in default app (`host.open`) does.

## Empty states and first run

From an empty start (no connection profiles), each level explains itself and offers its next action:

1. No workspaces: what a workspace is (a `scryned` daemon on this machine, in a container or on a remote host), with Add workspace… and, when a local daemon answers or `scryned` is installed beside `scry`, Connect to this machine (spec 022).
2. A workspace with no projects: New project…, which asks for a name and a first folder.
3. A project without agents or shells: New agent here and New shell here, each starting in its first folder. A project always has a folder, so every new project reaches this state.

Every empty panel says what goes there and offers its action as a button. `scripts/tui-sandbox.sh --empty` starts with no connection profiles, so this can be walked from ground zero (V9; walkthrough Scenario 13.4).

## Decisions

| | Decision |
| --- | --- |
| V1 Default theme | `tokyo-night` when truecolor is reported, `terminal` otherwise; one palette command switches |
| V2 Theme sources | Scry's own roles and TOML theme files; built-in RGB themes are known families (`tokyo-night`, `catppuccin-latte`) plus `high-contrast` |
| V3 Syntax colours | Each built-in theme names its family's syntax theme: `two-face`'s, or Tokyo Night's bundled `.tmTheme`; `terminal` keeps the ANSI one |
| V4 Borders | No full boxes: title row, background shade, single-cell dividers; accent on the focused panel's title and edge |
| V5 Git status | Status letters coloured by role; folders above a change marked; an untracked folder, which Git names without its files, is marked and its files show `?`, and Changed draws it as a folder holding them; colours show in every filter mode |
| V6 File-type icons | In the tree, tabs and Find file |
| V7 Hover | Every control and row, named in the status line; redraw only when the hovered target changes |
| V8 Media previews | Spec 023: PDF pages, video frames and media details made by the daemon on request (`file.preview`) and cached there; archives listed by the daemon (`file.archive`) |
| V9 Empty start | `scripts/tui-sandbox.sh --empty` and a walkthrough scenario, in the daily-use spec |
| V10 Where it lands | All visual work in the daily-use spec; 014 Phase 09 fixes behaviour only |

## Other daily-use decisions

| Area | Decision |
| --- | --- |
| Terminal support | README and `scry tui --help` recommend Ghostty, kitty, WezTerm or iTerm2 with a Nerd Font such as `JetBrainsMono Nerd Font Mono`, images on; each checked with `scripts/keyprobe.py`. New icons are designed for Nerd only, with a generic fallback |
| Kitty keyboard check | Shipped in 022 ([Keyboard flags](#terminal-emulator-collisions)). The startup terminal query asks for kitty keyboard support beside graphics; when missing, a one-time notice names the keys that will not work and the recommended terminals, and About keeps the line. Scry still runs |
| First-start check | Shipped in 022. Beside the glyph samples, a small image with the detected protocol and "does this show?"; no turns images off, a setting undoes it |
| Management | Add, rename and remove workspaces (connection profiles), projects and project folders from right-click and the palette; removal confirms and says what it affects (a project's removal affects every client, deletes no files). Removing a workspace hides it and keeps its profile and token, so adding the same route back needs no login; Forget and revoke… is the separate, explicit command that revokes the token and deletes both |
| Agents and shells | A session is an agent when launched from a profile marked as an agent; a shell never becomes one. End terminates (confirmed while running), and the row then reads `ended`, never an error, Remove clears an exited one, Rename sets the name shown in tabs, Move to project… moves one between projects, `No project` included |
| New file | Asks for the name first, starting in the folder where New file ran, then opens the empty draft that its first Save creates; the file then shows in the tree. A document with no name is a scratch (Ctrl+N) |
| Context menus | At most eight entries for the target, grouped by separator lines, then More… opening the palette filtered to the target; commands that do not apply are left out. Menus and the palette take clicks and the wheel |
| Tab overflow | `‹` `›` caps at the strip's ends scroll it a tab at a time and may scroll the active tab out of view; a newly selected tab scrolls into view, Go to tab's choice too; Go to tab lists every tab with its group and project |
| Arrangement | A Layout button in the status line offers Switch layout…, Split right, Split down, Join, Maximize and Reset layout, and a tab's More… lists them; Join merges a group into its neighbour, and dragging out a group's last tab joins it away. Maximize fills everything but the navigator, as Fresh and the GPUI client do, until chosen again or another group is focused. Close area closes an area in the active project only; Reset layout brings back the named layout and that project's closed areas |
| Git | Status in the tree and the Changed filter; Git operations run in a shell. Fuller Git work, worktrees included, is a later spec |

# Client state and implementation boundaries

Scry speaks protocol 0.4 ([reference](scryned-protocol.md)), which adds
spec 023's archive listings (`file.archive`) and PDF, video and audio
previews (`file.preview`) to protocol 0.3. Spec 021 completed 0.3:
detected launch profiles, which give New agent here and New shell here their
choices without hand-written settings, the daemon's Git program
(shown in About), daemon settings in TOML edited from Scry and reloaded,
opening on any workspace's host, resize admission and folder completion
anywhere on the host. The [next-contract document](scryned-protocol-next.md)
records accepted changes not yet implemented; it holds none today.

A session's name is its label when it has one, else its launch profile's name.
`scry tui` writes that name into the session's `meta` as `profileName` when it
creates the session, so a session whose profile has since left the settings
keeps the name it started with (rows read `❯ Shell`, not the program). Sessions
started by `scry new`, or by builds before 021, fall back to the program.

Decision: require exact matching client/server protocol versions (both major and
minor). No application capability negotiation, version fallback or backward
compatibility is required. Update `scry`, the Scryne UI and `scryned` together
when the protocol changes. Refuse incompatible workspace connections with both
versions and an actionable update message; retain access to client-local
configuration, scratches and recovery. Product builds may differ when their
protocol version matches. Git is read-only initially. Terminal-emulator keyboard
and graphics negotiation is independent and remains necessary.

Workspace-file saves use daemon services; client-local configuration uses the local adapter and scratches remain client-local until Save as. The client persists layout geometry, groups, destinations, resource placement overrides, open/closed views, composite arrangements, active project, pins, presentation modes, navigation state, and local draft/scratch recovery. The daemon remains authoritative for workspace resources, files, sessions, process state, and shared attention. It does not track which files the client has open.

Disconnected resources retain identity and placement with stale labels. Paths are interpreted within their owning workspace. Two clients can maintain different layouts without changing daemon state.

Use Ratatui as the rendering foundation and a backend event layer for input. Ratatui’s event-handling guidance describes application-managed input; Crossterm exposes right mouse-button events. Thus right-click contextual menus are feasible when the terminal forwards them, but Scryne must implement or integrate menu state, hit testing, focus, and command dispatch. This is not a claim that Ratatui provides a complete IDE context-menu system. [Ratatui event handling](https://ratatui.rs/concepts/event-handling/) · [Crossterm mouse buttons](https://docs.rs/crossterm/latest/crossterm/event/enum.MouseButton.html)

Evaluate Markdown, image, editor, menu, and terminal components from [awesome-ratatui](https://github.com/ratatui/awesome-ratatui). Selection criteria include shared-document integration, mouse/selection behavior, source mapping, Unicode cell widths, clipboard/paste, capability fallback, performance, maintenance, and licensing. Do not make product behavior depend on one widget’s incidental state model. Decision: set [celestia-island/ratatui-markdown](https://github.com/celestia-island/ratatui-markdown) aside because of its Synthetic Source License (SySL); it is not an active dependency candidate. Evaluate alternatives with established permissive licenses. Markdown, Mermaid, and image support remain product goals, independent of this library.

Negotiate enhanced keyboard support and keep fallback paths. The Kitty protocol documents capability negotiation and disambiguation of legacy key encodings. [Keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/)

Zed provides contextual bindings and progressive key discovery; VS Code provides familiar command/file picker conventions. These inform the design without prescribing terminal-specific routing. [Zed keybindings](https://zed.dev/docs/key-bindings) · [VS Code interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface)

# Design questions and decisions

## Q1 TOML with named layout nodes

**Description:** TOML with named layout nodes.

**Recommendation:** Versioned schema; validate references, tree structure, weights, and destinations. Evaluate routing rules in listed order, first match wins, using the precedence accepted in R1.

> Decision: TOML with named layout nodes accepted. Ordered first-match routing and its precedence are accepted in R1.

## Q2 Shared geometry across projects

**Description:** Shared geometry across projects.

**Recommendation:** One outer layout per client window, including resizing; preserve project-specific tabs, selections, and tab-internal splits

> Decision: One outer layout per client window, including resizing; preserve project-specific tabs, selections, and tab-internal splits

## Q3 Named layouts and switching

**Description:** Named layouts and switching.

**Recommendation:** Switching applies the chosen layout’s defaults and discards prior custom placements; ordinary restart preserves adjustments within the active layout

> Decision: Switching applies the chosen layout’s defaults and discards prior custom placements; ordinary restart preserves adjustments within the active layout

## Q4 Restore open panels and respect explicit closure

**Description:** Restore open panels and respect explicit closure.

**Recommendation:** Restore the last open set; keep explicitly closed tabs closed and remember their locations for deliberate reopening

> Decision: Restore the last open set; keep explicitly closed tabs closed and remember their locations for deliberate reopening

## Q5 Workspace and collection expansion

**Description:** Workspace and collection expansion.

**Recommendation:** Multiple expanded workspaces; one expanded project in Focus mode; optional collections limited to one level, with no required collection wrapper

> Decision: Multiple expanded workspaces; one expanded project in Focus mode; optional collections limited to one level, with no required collection wrapper

## Q6 Resource counts and completion lifecycle

**Description:** Resource counts and completion lifecycle.

**Recommendation:** Count sessions needing input, sessions with errors, retained finished sessions, unique changed files, and repositories needing commit review; deduplicate aggregates; distinguish unread completions and retain Finished until dismissal or resumed work

> Decision: Count sessions needing input, sessions with errors, retained finished sessions, unique changed files, and repositories needing commit review; deduplicate aggregates; distinguish unread completions and retain Finished until dismissal or resumed work

## Q7 TUI command prefix and standalone detach

**Description:** TUI command prefix and standalone detach.

**Recommendation:** Ctrl+K everywhere in the TUI; double-prefix sends literal Ctrl+K to the terminal; Ctrl+] detaches only standalone attach and never exits the TUI

> Decision: Ctrl+K everywhere in the TUI; double-prefix sends literal Ctrl+K to the terminal; Ctrl+] detaches only standalone attach and never exits the TUI

## Q8 Directional focus and group cycling

**Description:** Directional focus and group cycling.

**Recommendation:** Directional movement includes internal splits; group cycling restores the last-focused view; provide named focus picker and previous-view command

> Decision: Directional movement includes internal splits; group cycling restores the last-focused view; provide named focus picker and previous-view command

## Q9 Temporary tabs across document groups

**Description:** Browsing files should limit tab clutter while preserving project boundaries and deliberate arrangements. Temporary-tab lifetime is independent of Source, Preview, or Diff presentation.

**Recommendation:** Allow one temporary document tab per project per group. Resolve placement first. Keep a tab open automatically when moved, split, edited, or explicitly kept. Saving never makes a kept tab temporary again.

> Decision: Accepted. One temporary tab per project per group; keep tabs open automatically when moved or split, and do not make them temporary again after saving.

## Q10 Editing Markdown in Preview

**Description:** Rendered Preview should support the main ADE workflow of reading plans and leaving decisions or questions at the relevant block. Full WYSIWYG also requires reliable cursor movement, selection, source mapping, and Markdown preservation.

**Recommendation:** Initially support Add comment here, replies to existing comment blockquotes, and checkbox toggles directly in Preview. Use a focused multiline input anchored to the selected block. Edit ordinary Markdown blockquotes directly in the shared document as the user types; use the same editing state, recovery and undo history as Source. Closing the editing surface retains its edits. Validate generation/source mappings before rendered edits, preserve unrelated source bytes, and keep Save explicit. Offer Open source here for arbitrary edits. Add block-level in-place editing next, before attempting full WYSIWYG.

**Tradeoffs:** This delivers the review-and-annotate workflow sooner and preserves source fidelity, but ordinary prose edits initially require Source. Block editing offers more convenience with moderate complexity; full WYSIWYG requires substantially broader selection, editing, and round-trip behavior.

> Decision: Accepted. Start with comments, replies, and checkboxes directly in Preview. Source and Preview share one document and one editing state machine; Preview editing directly changes the source buffer, with no separate comment submission lifecycle. Add block-level editing later.
>
> Superseded by spec 024: a Markdown file is edited in [Edit](#editing-markdown-in-edit), the cursor's line as source.

## Q11 Editable Diff in the initial release

**Description:** Direct diff editing can make small corrections convenient, but requires cursor mapping through deleted lines and collapsed context, hunk recomputation after edits, and handling of concurrent agent changes.

**Recommendation:** Start with read-only diff text and Edit in Source here in the same panel, preserving comparison and navigation context for returning. Keep review actions explicit. This prioritizes predictable review navigation at the cost of a Source round-trip for corrections. Defer direct working-document-side editing.

> Decision: Accepted. Start with read-only diff text and Edit in Source here; defer direct diff editing.

## Q12 Scratch retention, deletion undo, export, and quotas

**Description:** Scratches should be effortless to create and reliable enough for unnamed notes. Closing a view, deleting a scratch, and permanently removing its contents are distinct actions.

**Recommendation:** Retain client-local scratches indefinitely, checkpoint automatically, and use recoverable Trash without automatic expiration. Provide explicit Restore, Empty trash, Save as, and Export copy. Warn on storage limits or checkpoint failures rather than evicting content. This prioritizes recovery and predictable retention, at the cost of deliberate cleanup and no automatic cross-client synchronization.

> Decision: Accepted. Keep scratches indefinitely with recoverable deletion and no automatic Trash expiration. Save as normally creates a new file, using normal save-generation handling. Existing destinations require explicit replacement; an already-open destination must first be resolved and closed without losing its draft.

## Q13 Mixed-project terminal composites under Focus mode

**Description:** A composite may contain sessions from several projects. Filtering its individual leaves would disrupt an intentional arrangement. Session-only projects are valid: a Tunnels project can contain one split terminal tab with SSH and Rabbit tunnels and no folders or agents. It need not be visible across projects; monitoring and global attention remain available while its views are hidden. Attention depends on observed session state or configured monitoring, not on assuming a running process guarantees tunnel connectivity.

**Recommendation:** Assign each composite a home project and apply Focus mode to the whole tab. Allow foreign-project/workspace sessions while preserving their ownership and explicit labels. Make Show across projects optional; route commands to the focused leaf. This preserves geometry and avoids forcing mixed-project tabs into every project’s view, while requiring clear identity cues.

> Decision: Accepted. Use a home project and whole-tab visibility, with Show across projects optional for mixed-project composites. A session-only Tunnels project with SSH and Rabbit tunnels can remain hidden while global attention reports conditions needing action.

## Q14 Workspace add flow and daemon provisioning

**Description:** Adding a workspace connects this client to a daemon-owned environment. Installing or starting a daemon introduces separate host, container, service-lifetime, authentication, and version-management work.

**Recommendation:** Connect existing daemons first, verify identity, offer local discovery, and provide clear setup/start instructions when unavailable. Keep installation and startup as a later explicit workflow. This keeps initial scope focused but requires separate setup on a new machine.

> Decision: Accepted. Start with connecting existing daemons and clear setup instructions. Add daemon installation and startup later.

## Q15 Image/Mermaid support across terminal capabilities

**Description:** Preview should display useful diagrams and images while remaining readable when the renderer or terminal cannot display particular content. Diagram rendering and terminal image display are independent capabilities.

**Recommendation:** Automatically render inline where supported, with source/text fallbacks, explicit error explanations, and external viewing/export. Preserve workspace-aware asset resolution and correct panel clipping. Establish exact coverage during implementation. Inline rendering improves review continuity but adds compatibility and rendering work; external viewing interrupts the workflow but covers unsupported content.

> Decision: Accepted. Automatic inline rendering with clear fallbacks; inherit shared resource limits. Determine exact renderer coverage after library evaluation. Seeing images and diagrams is the visual goal; broad Mermaid coverage is a target rather than an MVP guarantee.

## Q16 Exact minimum sizes and narrow-screen behavior

**Description:** Proportional shrinking can make every panel unusable. Temporary compact presentation must preserve intended destinations, manually adjusted sizing, and the configured layout so expansion restores a useful arrangement.

**Recommendation:** Temporarily collapse low-priority areas or maximize the focused group/internal view, then restore automatically as space returns. Preserve saved geometry and distinguish automatic hiding from manual collapse. Use flexible content regions to fill available space and preferred sizes for utility regions. This preserves usable content at the cost of temporarily hidden panels; exact minima and sizing-schema fields require implementation validation.

> Decision: Accepted. Temporary collapse and maximization with automatic restoration; keep the saved layout untouched. Splits must remain user-resizable and content regions must fill available space.

## Q17 Multi-selection context commands

**Description:** General multi-selection improves repetitive operations but requires clear scope for mixed resource types, projects, and workspaces, plus predictable handling of incompatible targets and partial failures.

**Recommendation:** Begin with single-resource context commands while permitting explicitly scoped aggregate commands such as Close other tabs and repository-scoped Git actions. Defer general multi-selection. This prioritizes reliable targeting at the cost of extra actions for arbitrary bulk cleanup.

> Decision: Accepted. Defer general multi-selection, but allow explicit commands such as Close other tabs and repository-scoped Git actions.

## Q18 Moving a file panel shared by overlapping projects

**Description:** A file can belong to overlapping projects within one workspace. Opening it from another project must preserve its draft and must not unexpectedly switch project focus.

**Recommendation:** Reuse one default panel with explicit project visibility associations, shared placement/presentation, and per-project tab order and closure. Keep a panel open once shared by multiple projects. Offer additional views for independent arrangements while retaining one document and undo history.

> Decision: Accepted. Share the default panel across explicitly associated projects, with shared placement and closing it separately in each project.

Named destinations, agent-centered layouts, shared document/terminal groups, persistent panel movement, default Focus mode, and recoverable scratch files are requirements rather than open questions.

# Follow-up decisions and implementation details

Q1–Q18 and R1–R6 are resolved. No numbered interaction-policy questions remain open. Proposed sizing defaults, collapse order, unconfirmed command-category details, renderer coverage, and implementation validation remain explicitly provisional; they do not reopen the accepted interaction policies.

## R1 Routing rule order

**Description:** Define predictable precedence when several destinations or routing rules could apply to a panel.

**Recommendation:** After finding an existing panel or honoring an explicit destination/remembered placement, apply explicit rules in listed order, first match wins; then use the panel-type default and fallback group. Warn about shadowed rules.

> Decision: Accepted. Ordinary open reuses an existing panel unless explicitly directed otherwise. New or reopened panels use an explicit destination, then remembered placement, then ordered first-match routing rules, then the panel-type default and fallback group. Warn about obvious shadowing. Explicit named-layout switching resets placement to the new layout’s rules and defaults.

## R2 Arrow keys in progressive menus

**Description:** Ctrl+K followed by an arrow is assigned to directional focus, while arrows also navigate menu rows. A popup delay must not change what the same key sequence does.

**Recommendation:** Reserve arrows at the pending root for focus movement regardless of elapsed time. Enter explicitly enters menu-browsing mode, where arrows navigate rows; clicking Browse commands enters that mode immediately. Once a category is explicitly entered, arrows navigate that category. Show the distinction in hints. Alternative: move directional actions under a longer chord and let root arrows always browse.

> Decision: Accepted. Keep Ctrl+K followed by an arrow for directional focus. Enter explicitly starts root-menu browsing; arrows then navigate menu items. Entering a category also allows arrow navigation there. The delayed popup does not change key meaning, and the root hints explain both actions.

## R3 Document state terminology

**Description:** Temporary tab and Preview view now describe different concepts, and the former preview/edit document-state terminology also needed distinct names.

**Recommendation:** Use Temporary tab / Kept tab for tab lifetime, Source / Preview / Diff for presentation, and Following file / Editing draft for document state. Preserve existing transitions, recovery and external-change merge semantics. Repository documentation now uses these terms without renaming protocol identifiers or changing recovery behavior.

> Decision: Accepted. Use Temporary / Kept, Source / Preview / Diff, and Following file / Editing draft. Preserve the existing client-owned recovery and merge behavior: refresh following files safely, notify when an edited file changes externally, and offer an explicit base/local/remote merge without overwriting the draft.

## R4 Configuration reload and reset

**Description:** Define when configuration changes take effect and the scope of restoring defaults.

**Recommendation:** Validate and apply supported settings after an explicit save, retain the last usable state on errors, and also provide Reload configuration for external changes. Explain restart-only settings. Make Restore defaults scoped, with a backup and explicit consequences; preserve connection definitions, credentials, drafts, scratches, Trash, and daemon resources. Reset layout separately from other preferences.

> Decision: Accepted. Apply supported configuration changes after explicit Save, use explicit Reload for external changes, and provide scoped resets with backups. Preserve user data, connections and sessions; reset layouts separately.

## R5 Composite placement when switching layouts

**Description:** Named-layout switching resets outer placement, while composite internal splits should stay intact. Agent and ordinary terminal leaves can require different destinations in the new layout.

**Recommendation:** Assign each composite a persistent routing role such as document, agent, or terminal, initially based on its first view and explicitly changeable. Route the whole composite by that role, preserving its internal splits and home project. Avoid deriving its destination from whichever leaf happens to be focused.

> Decision: Accepted. Use a persistent, explicitly changeable routing role for composite tabs, initially inherited from the first view. Move the whole composite according to that role when switching layouts, preserving its internal splits and home project. Focus never changes the role.

## R6 Automatic refresh during agent edits

**Description:** Keep following files current without repeatedly disrupting reading while agents or other writers change them. Protect local drafts and expose external changes for explicit reconciliation.

**Recommendation:** Use per-file change notifications, a 2-second quiet period, a 15-second minimum interval between automatic refreshes, and a 30-second maximum pending wait before attempting refresh. Make all three timings configurable. Indicate newer content promptly, provide Refresh now, preserve reading position, and keep Editing draft protected. Hidden views may defer fetching until revealed; failed reads retain the displayed content and stale indication.

> Decision: Accepted. Use these configurable refresh timings. Automatically refresh Following file documents, whether Temporary or Kept; notify and offer merge review for Editing draft documents without overwriting their contents.

Exact minimum dimensions, sizing schema fields, renderer coverage, rendering dependencies, and terminal/keybinding compatibility are implementation validation work. Shared resource limits are inherited defaults; prototype validation may motivate explicit adjustments, not silently different TUI policies. They do not reopen the accepted interaction policies.

# Architecture review disposition

The six pre-plan review findings are resolved:

1. Edit and Source use one document and editing state machine;
   what Edit changes is found in a layout of the text as it is.
2. Scratch Save as preserves newer generations and uncertain outcomes; existing
   destinations need explicit replacement and open destinations must be resolved.
3. Exact matching protocol versions replace application capability negotiation;
   initial Git remains read-only and writes require a coordinated future revision.
4. One terminal view per client; input and deliberate resize acquire free control,
   while passive clients pad/scroll without competing or taking occupied control.
5. Shared resource limits apply; renderer coverage awaits library evaluation with
   clear fallbacks and images/diagrams as the visual goal.
6. Local configuration shares editing/recovery semantics through a local adapter;
   reset resolves affected drafts before backing up and replacing selected settings.

No interaction-policy decision from this review blocks implementation planning.
The plan must audit current code against the target docs, especially initialization
schema and resize ownership, rather than assume documentation changes changed the
runtime. Include renderer/editor prototypes, source mapping and shared-buffer
integration, layout sizing/schema validation, and a usable merge-review interface.
These are implementation and evaluation tasks, not promises of completed features.

# Acceptance scenarios

1. From an agent on the right, open a file: it appears in documents, not the focused agent group. Repeat with agents in the middle and shared document/terminal tabs on the right.

2. Move a file or session, close its tab, quit and reopen scry, then reopen the resource: it returns to the moved destination.

3. Open equal file paths from two workspaces: identities, target breadcrumbs, drafts, and placement remain distinct.

4. Switch projects in Focus mode: previous project collapses, appropriate tabs change, pins remain, and background changes do not expand anything.

5. Resize the navigation area: summary tokens reflow without losing selection, attention visibility, or scroll position.

6. Collapse a workspace: its header still indicates unresolved attention and changes; disconnect makes stale/unknown state explicit.

7. Right-click a foreign project or invoke Context actions on its selected row: commands clearly target that project without silently acting on the active project.

8. Open a palette on a pinned foreign-project panel: target stays fixed while background events arrive.

9. Use an agent’s Ctrl+C, Escape, and Tab normally; Ctrl+K opens Scry commands and Ctrl+K Ctrl+K sends one literal Ctrl+K to the child. Canceling a pending chord leaks no input. Ctrl+] never exits or detaches the full TUI, while standalone attach retains Ctrl+] detach.

10. Create a terminal grid with distinct sessions; opening an existing session reveals its one client view. Close one leaf and then the tab: sessions remain discoverable and running. After five idle seconds, a deliberate resize acquires a free lease. A second client displays the resulting size without sending a competing resize; occupied control requires explicit takeover. Refused sizes are not automatically retried when control becomes free.

11. In Edit, typing, adding a comment or toggling a checkbox changes the buffer Source shows and enters Editing draft with normal recovery; undo and save are shared. An agent's change to a file being followed keeps the cursor on its text; it cannot overwrite a draft.

12. Create a scratch, close it, restart the client, and recover it; Save as to a remote workspace identifies the destination explicitly. New destinations require no replacement prompt. Typing during Save as preserves newer edits after confirmation; unknown outcomes retain scratch recovery and are reconciled before retry. Existing destinations require explicit replacement, already-open destinations must first be resolved, and concurrent creation or revision changes cannot be silently overwritten.

13. Discover an unfamiliar command by mouse, search, and progressive keys: all paths show the same target and perform the same action.

14. Close the final edited document view after a failed save: closure is canceled and recovery remains intact.

15. Restore after an exited session or unavailable destination: do not spawn processes or discard views; explain and offer explicit recovery choices.

16. Open client configuration without a daemon, edit and recover it through the
shared document model. Invalid saved TOML leaves running settings intact. External
changes reconcile without applying settings until Reload. Reset an affected draft:
Cancel or failed Save prevents reset; successful resolution precedes backup and
scoped replacement. Backup/write failures preserve recoverable data and do not
report success. Unaffected settings and user data survive.

17. Connect with a mismatched protocol version: show both versions and update
guidance, refuse workspace operations, and keep local scratches/configuration
available. Initial Git commands cannot mutate repositories through a hidden
client-side fallback.

18. Render supported images and diagrams; unsupported, oversized or failed content
shows clear fallbacks. Cache pressure and rendering failure never delete protected
drafts, scratches or Trash, and never bypass scoped resource access.

Validate these journeys before expanding the default keymap or committing to optional rich editing components.
