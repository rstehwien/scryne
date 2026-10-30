# Brainstorm and workflow

Captured from the founding discussion on 2026-10-30. This records intended
behavior and possible approaches, not an implementation plan. See
[decisions](decisions.md) for what has been selected and
[open questions](open-questions.md) for what still needs design work.

## Why Scryne

The primary workflow is development through existing AI agents, with the human
writing and annotating specifications, reviewing plans and changes, steering
sessions, occasionally editing code, and checking builds or tests.

Managing attention across many repositories and terminals has become harder
than editing code. A normal day can involve:

- Several agents researching or implementing unrelated activities.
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

## Work, artifacts, repositories, and sessions

An **activity** is a proposed optional grouping for related work. It may be
research, design, implementation, or review. It need not have a specification.

A typical implementation activity may contain a spec, questions, a plan, and
several agent sessions. Sessions often happen in series: draft a spec, critique
it, create a plan, implement a phase, and review the result. One session can also
span several stages. Do not force a fixed pipeline or one session per spec.

Most activities concern one repository. Some have a main repository holding the
spec and additional repositories with related changes. Sessions and repositories
therefore have many-to-many relationships. An agent's current directory alone
does not describe its entire scope.

Allow ungrouped sessions and later association with an activity. Do not assume
an agent's internal subagents are independently accessible terminal sessions.
Application metadata can record relationships, but Markdown files remain durable
artifacts readable without Scryne.

## Markdown and occasional code editing

Markdown is a primary communication surface with agents. The default desired
experience is an editable rendered document, with tables and images visible
and comments inserted directly where they belong. For example:

> Decision: Using Vditor is probably a sufficient editor to start with.

That comment is an ordinary blockquote saved in the Markdown file, not a private
application annotation. Adding one must not require a side-by-side preview or
switching out of a read-only preview mode. Source mode remains readily available.
Mermaid diagrams should render; graphical editing of Mermaid is low priority.
Editing their fenced source in place is sufficient initially.

Code editing needs syntax highlighting and normal editor operations, without
requiring language servers. Scratch documents should survive application closure.
Mouse selection, copy/paste, and keyboard navigation all matter.

## One file, multiple view modes

The user explicitly wants one open panel per file by default. Editing and diffing
are modes of that panel, not reasons to open duplicate tabs.

- Code documents have edit and diff modes.
- Markdown documents have source, visual, and diff modes.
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

Too many tabs must not make work disappear. Proposed navigation includes:

- A searchable picker of all open panels, with repository/activity and area.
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

Prefer explicit agent lifecycle hooks. Accept explicit notification commands or
terminal notification sequences as additional sources. Scriptable output watchers
are useful for tools without hooks, including host tunnel prompts, but their
inferences should be identifiable and should avoid duplicate alert storms.

Possible dashboard states are working, needs attention, turn finished, exited
or disconnected, and unknown. Keep background-work indicators separate where
available. Notifications should reveal the relevant panel on demand, even if it
is hidden, without stealing focus merely because an event arrived.

## Git review across repositories

Maintain a repository overview that emphasizes changes needing review instead
of presenting all repositories equally. Changes can belong to an activity that
spans several repositories, while Git operations remain per repository.

Needed operations include file/hunk selection, staging, unstaging, inline or
side-by-side diffs, and commits. Branch comparisons are needed for reviewing
other people's work and agent-created commits. A clean working tree is not
equivalent to having nothing to review.

At work the human must review and commit, then create a pull request. At home
agents may commit on branches. Scryne should accommodate both workflows without
imposing the work policy everywhere. An optional suggested commit message should
land in an editable draft, with the human retaining control of the commit action.

Track review against the content inspected: later changes should become pending
again. Do not clear review state merely because a repository panel received focus.
Define how staged changes and concurrent agent edits affect that state before
implementing it.

## Host and sandbox coexistence

Primary personal platforms are Ubuntu and macOS; Windows is also a target.
Agents can run locally or through an existing Docker/devbox launcher while the
editor, Git review, and host service/tunnel terminals remain on the host.
The reference sandbox shares the source directory and can use matching host and
container paths. Keep path mapping configurable for other setups.

Existing work-specific security controls and curated command tools remain
external. Scryne should respect a configured launcher and environment rather
than recreate that security system or silently fall back to host execution.
Those work-specific controls are not required at home.

An event bridge from the sandbox to the host may use a narrow relay or a dedicated
shared event directory. This is a proposal, not a selected transport. Session
identifiers should route events independently of repository paths.

Tunnels must run on the host in the reference workflow. Process health, a
listening port, and actual connectivity are different signals. The app should
surface authentication prompts without recording passwords.

## Scope boundaries

The initial focus is agent monitoring, Markdown/code editing, Git review and
commits, flexible layouts, and terminal attention. Scryne is not a new agent
harness and should not require its own model service or paid inference offering.
Subscription-based agent CLIs are first-class; local and API-backed harnesses
are welcome too.

Built-in Jira, GitHub PR comment management, browser automation, and an embedded
browser are not initial requirements. Existing command tools and web interfaces
can continue doing that work. Optional integrations may later produce Markdown
artifacts or attention events.

## Current usability observation

During the discussion the user reported repeated VS Code hangs when pasting,
although VS Code is normally stable for them. The user clarified that they were
pasting a short repository clone path, not a large block of text. No diagnosis
was performed; input size is not an established explanation. Test ordinary short
pastes as well as large/multiline input. This is not evidence of an Electron-wide
bug.
