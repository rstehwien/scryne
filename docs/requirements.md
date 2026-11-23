# Workflow and requirements

The owner's workflow and requirements, captured from the founding discussion on
2026-10-30. The plan is the [design](design.md): its Status section and section
12 hold the owner's decisions, and section 13 lists open questions. The
[decisions](decisions.md) file summarizes them.

## Why Scryne

The primary workflow is development through existing AI agents, with the human
writing and annotating specifications, reviewing plans and changes, steering
sessions, occasionally editing code, and checking builds or tests.

Managing attention across many repositories and terminals has become harder
than editing code. A normal day can involve:

- Several agents researching or implementing unrelated work.
- A specification whose changes span a DTO library, service, and client.
- Markdown artifacts that outlive any particular agent session.
- Git changes that must be reviewed and committed by the human.
- Host terminals running services, tests, or tunnels that may need attention.

Opening an entire source directory in an IDE makes cross-repository work
possible but can trigger unnecessary language-service work. The reference
workflow includes approximately 200 repositories at work. Git status checks are
useful; automatically importing Java projects or scanning dependencies is not.
Debugging and completion are low priorities. Most builds and tests use commands
such as `mvn clean test`.

VS Code's main mismatch is its layout and navigation model. Its footprint is
acceptable. Emacs provides useful buffer/window flexibility and Magit, but
terminal behavior and a preference for modern mouse-friendly interaction make
it an imperfect fit. A terminal multiplexer plus a separate editor still leaves
clipboard, navigation, and attention split between applications. cmux is an
important interaction reference, but its macOS focus does not meet the need to
use the same project on Ubuntu at home.

## Core ideas

The owner's statement of what makes Scryne worth building, 2026-11-10. No
existing tool combines them. Several are structural, so a plugin for another
tool cannot add them. The [daemon architecture](daemon-architecture.md#workspace-model-and-clients)
defines the headless workspace boundary; the product comparison is in
[comparison](comparison.md#fork-or-plugin-instead-of-scryne-2026-11-09).

- **An ADE.** A near-IDE experience, focused on many projects and agents across
  several machines.
- **Every file, every mode.** Where appropriate: view, edit, Git diff, WYSIWYG
  and open with an external application. Not every binary needs a viewer; a
  Blender file opens in Blender.
- **UI and daemon are separate.** Work keeps running while the UI is closed or
  disconnected.
- **The UI fits how you work.** It is customizable, with sensible defaults.
- **Local, SSH and containers feel the same.** A phone client may come later.
- **Projects are loose collections.** A project holds zero or more folders,
  terminals and agents. Worktrees can be spun off so similar work proceeds at
  the same time.
- **Frictionless.** Open the app and start a project quickly; add other things
  as you go.
- **Light scanning.** Never bring the machine to its knees, as VS Code did when
  working through WSL.
- **Attention management.** Show what needs attention, with one inbox for
  everything.
- **Focus mode.** Switch to a project and see just what it needs, without
  hunting through every tab and panel.
- **All dev work in one place.** This eventually needs good Git tools and a
  browser.

Agents start as their own CLIs in terminals, so the terminal is essential.
Structured integration such as ACP may come later, alongside terminals rather
than replacing them.

## Work, artifacts, repositories, and sessions

Work may be research, design, implementation, or review. It need not have a
specification. A **project**, if added, is an optional named group of related sessions,
repositories and documents, shown as a tree; it never filters what is shown
(design section 1).

A typical piece of implementation work may contain a spec, questions, a plan,
and several agent sessions. Sessions often happen in series: draft a spec,
critique it, create a plan, implement a phase, and review the result. One
session can also span several stages. Do not force a fixed pipeline or one session per spec.

Most work concerns one repository. Some work has a main repository holding the
spec and additional repositories with related changes. Sessions and repositories
therefore have many-to-many relationships. An agent's current directory alone
does not describe its entire scope.

Managing several projects and many repositories in one tool is essential
(owner, 2026-11-01). Today that means several VS Code windows, or one window on
`~/src` with over 150 repositories and the memory and CPU that costs, although
most of them are not in active use and a research project can touch several.
"Just having all my active projects where I can see them will help."

Allow ungrouped sessions and later association with a project. Do not assume
an agent's internal subagents are independently accessible terminal sessions.
Application metadata can record relationships, but Markdown files remain durable
artifacts readable without Scryne.

## Markdown and occasional code editing

Markdown is a primary communication surface with agents. Comments are inserted
directly where they belong. For example:

> Decision: ...

That comment is an ordinary blockquote saved in the Markdown file, not a private
application annotation. Adding a comment from the Preview must not require
switching to Source. Source mode remains readily available. Mermaid diagrams
should render; graphical editing of Mermaid is low priority. Editing their
fenced source in place is sufficient initially.

Code editing needs syntax highlighting and normal editor operations, without
requiring language servers. Scratch documents should survive application closure.
Mouse selection, copy/paste, and keyboard navigation all matter. Test ordinary
short pastes as well as large/multiline input.

## One file, multiple view modes

The user explicitly wants one open panel per file by default. Editing and diffing
are modes of that panel, not reasons to open duplicate tabs.

- Code documents have edit and diff modes.
- Markdown documents have Source, Preview, and Diff modes.
- Diff presentation can be inline or side by side, with an explicit comparison
  target such as unstaged, staged, or branch changes.
- Opening from the tree, a Git change entry, search, a terminal link, or an agent
  reference finds the existing document panel first.
- A request to inspect a diff focuses that panel and selects the relevant diff.
- Reveal a collapsed area and bring an obscured tab into view when navigating.
- A second view is an explicit action. It should share the document rather than
  silently create a divergent unsaved buffer.

Exact behavior when a normal file-open request finds a panel already displaying
a diff remains a design detail. Preserve edits and undo history across modes.
Keep the working document, disk version, Git index, and comparison base distinct.

## Flexible layout and navigation

Use the agreed [terminology](glossary.md): panels belong to tabbed groups. Named
areas are an application-level concept for arranging and hiding related groups.

Any panel type can occupy any group. A terminal has the same placement freedom
as a document, Git review list, or attention inbox. Preferred destinations from
configuration are defaults, not permanent placement restrictions.

Multiple panels in a group appear as tabs. Splitting an area creates several
groups so multiple terminals or documents can be visible together. Desired area
behaviors include collapsing to reclaim space, restoring the previous layout,
and potentially a temporary slide-out reveal. Configuration files should be
able to describe named areas and default panel destinations. A graphical settings
editor is not required initially.

Defaults come first and choices come later (owner, 2026-11-10). Each panel type
has a default area, so nothing has to be chosen before work starts:

| Panel type | Default area |
| --- | --- |
| Projects, Inbox | Left |
| Agents, files | Middle |
| Terminals | Bottom |
| Browser | Right |

Dragging a panel elsewhere is always allowed, and the default area can be
changed in configuration. Asking a new user to place everything would break
the frictionless start.

Splitting is not limited to the edges. A tab can hold its own split layout, for
example a grid of the terminals running port forwards. Day to day, the
arrangement will likely stay close to VS Code's. The flexibility is for
arranging things differently when a task calls for it.

Too many tabs must not make work disappear. Proposed navigation includes:

- A searchable picker of all open panels, with repository/project and area.
- An accessible overflow list for each group.
- Recent-panel switching and next-item-needing-attention navigation.
- Attention counts on collapsed areas and groups containing hidden tabs.
- Path/repository labels when basenames collide.

Avoid unsolicited focus changes and automatic tab reordering when notifications
arrive. Panel placement and process/document lifetime must be separate: moving
or hiding a terminal must not restart its agent.

## Attention as a shared capability

The application needs to distinguish ongoing state from unread events. Reading
an alert is not the same as resolving the condition that caused it.

| Source | Examples of attention |
| --- | --- |
| Agent session | Input needed, permission requested, turn finished, failure |
| Terminal/process | Password or MFA prompt, command exit, lost connection |
| Repository | New uncommitted changes, new commits not yet reviewed |
| Document | Unsaved edits, changed on disk, changes since last inspection |
| Service/tunnel | Process stopped, authentication needed, health check failed |

An agent finishing a turn is not proof that a spec is complete or tests passed.
Likewise, a silent terminal is not proof of completion. A filesystem change is
external until an integration supplies evidence of who caused it; do not label
every external edit as an AI edit.

Where status comes from, in what order, and the session states are set in
[design](design.md) sections 2 and 3. Keep background-work indicators separate
where available. Notifications should reveal the relevant panel on demand, even
if it is hidden, without stealing focus merely because an event arrived.

## Git review across repositories

Maintain a repository overview that emphasizes changes needing review instead
of presenting all repositories equally. Changes can belong to work that
spans several repositories, while Git operations remain per repository.

Needed operations include file/hunk selection, staging, unstaging, inline or
side-by-side diffs, and commits. Branch comparisons are needed for reviewing
other people's work and agent-created commits. A clean working tree is not
equivalent to having nothing to review.

At work the human must review and commit, then create a pull request. At home
agents may commit on branches. Scryne should accommodate both workflows without
imposing the work policy everywhere. An optional suggested commit message should
land in an editable draft, with the human retaining control of the commit action.

Agent autonomy comes in levels, apart from isolation (owner, 2026-11-01). At
home agents now implement whole specs and plans and commit along the way on a
branch (a worktree would be better); pushing is not ruled out. At work agents
could do the same, with the human guarding the final merge into a branch (with
squashed commits) and the push to GitHub, and opening the pull request to the
default branch by hand, which work requires. Separately, work agents run in
Docker to keep them away from credentials on the host.

Track review against the content inspected: later changes should become pending
again. Do not clear review state merely because a repository panel received focus.
Define how staged changes and concurrent agent edits affect that state before
implementing it.

## Host and sandbox coexistence

Primary personal platforms are Linux and macOS, Ubuntu first; Windows is a
later test target. Agents can run locally or through an existing Docker/devbox
launcher while the editor, Git review, and host service/tunnel terminals remain
on the host.
The reference sandbox shares the source directory and can use matching host and
container paths.

Existing work-specific security controls and curated command tools remain
external. Scryne should respect a configured launcher and environment rather
than recreate that security system or silently fall back to host execution.
Those work-specific controls are not required at home.

Isolation comes in levels (owner, 2026-11-01). Git worktrees are the minimum
for agents editing code safely; a human gate on merging that work into another
branch, especially the default branch, is optional. A container keeps agents
away from host credentials while sharing the host's source at the same path,
which separates what the human may do from what the agent may do while both
work on the same code. Scryne should work seamlessly with the app on the host
and every agent shell in the container, without managing Docker itself.
Remote machines over SSH may come later, as an SSH project whose files, agents
and diffs look local to the machine running Scryne. Scryne does not add or
block an agent's full-autonomy flags; the launch profile decides.

Session identifiers should route events independently of repository paths.

Tunnels must run on the host in the reference workflow. Process health, a
listening port, and actual connectivity are different signals. The app should
surface authentication prompts without recording passwords.

## Scope boundaries

The initial focus is agent monitoring, Markdown/code editing, Git review and
commits, flexible layouts, and terminal attention. Scryne is not a new agent
harness and should not require its own model service or paid inference offering.
Subscription-based agent CLIs are first-class; local and API-backed harnesses
are welcome too.

Built-in Jira, GitHub PR comment management and browser automation are not
initial requirements. Existing command tools and web interfaces can continue
doing that work. An embedded browser previews local HTML, web pages and media
in one right-dock panel (spec 009); it is a preview, not automation. Optional integrations may later produce Markdown
artifacts or attention events.

Tracking what to do next is a possible future need, if it is done at all
(owner, 2026-11-01). Attention is not the only thing that gets lost: so does
what needs doing. Jira covers some of it at work, but the owner keeps their own
to-do lists too. Spec-driven development records what is done and what is in
progress, but the owner still asks an agent to summarize what comes next. Some
project management could come later; seeing every active project comes first.
The [comparison](comparison.md) lists ADEs that pair a task board with agents.
