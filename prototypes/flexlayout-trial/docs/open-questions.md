# Open questions and prototype checks

A record of Electron-era research, kept with the FlexLayout prototype. The current plan is [docs/design.md](../../../docs/design.md).

These are design questions and evaluation ideas, not a committed roadmap or a
formal spec-review questions artifact. The aim is to test the highest-risk
interactions before building the entire application.

## First useful component trial

Status: partially built. The [FlexLayout trial](results.md)
covers layout, a host terminal, a Monaco document, and both tree candidates. It
does not yet include a sandbox agent terminal, real agent CLIs, a Markdown
editor, or diff mode.

Proposed scope: an Electron window with the candidate layout library, a host
terminal, a sandbox agent terminal, a Markdown document, and a code/diff panel. Use real documents
and agent interactions. Avoid building three custom agent chat interfaces first.

### Tree component comparison

Compare Arborist and Headless Tree with the same lazy-loaded repository fixture.
See the [tree trial criteria](tree-alternatives.md#trial-before-selection). Measure
filesystem requests separately from rendering performance; virtualization alone
does not prevent scanning. Include external file updates, reveal-from-Git or
terminal links, keyboard use, and tree dragging alongside layout dragging.

### Terminal and process behavior

- Exercise the actual agent CLIs: ordinary short path/URL pastes, repeated
  pastes, multiline/large paste, Unicode, mouse selection, clipboard copy/paste,
  full-screen prompts, resizing, and interrupts. Include short pastes in document
  editors too; the reported VS Code hang involved a short clone path.
- Confirm a tab move, group split, collapse, or hidden panel never relaunches a
  process or loses its input/output state.
- Verify host and sandbox profiles run in the intended environments; failure
  must not silently substitute another execution environment.
- Flood a background terminal with output while typing in a document; check
  responsiveness, bounded queues, and useful scrollback.
- Distinguish an agent turn finishing from its process exiting and from a
  connection disappearing.
- Decide whether first-release sessions survive only view changes, application
  window closure, or full application crashes. Persisted tabs are not persisted
  processes. A separate supervisor and native agent resume are different options.

### Markdown and document behavior

- Read a rendered table/image, add a `> Decision:` comment immediately below,
  and continue editing without a separate preview pane.
- Switch source/visual/diff repeatedly without changing the file or losing undo.
- Edit one paragraph and inspect the Git diff for unrelated rewrites.
- Include front matter, reference links, raw HTML, Mermaid, fenced code,
  nested lists, tables, and unsupported extensions in preservation samples.
- Resolve relative images and links from the document's directory.
- Restore untitled scratch content after restart and recover after an abnormal
  shutdown; determine the acceptable recovery window.
- Change a file externally while its clean or dirty document is open. Preserve
  local edits and identify the conflict rather than overwriting either version.

### Document identity and diff semantics

- Define the identity key for files, including case sensitivity, symlinks,
  renames, separate worktrees, and host/container path mappings.
- Ensure opening through Git/tree/search/agent links focuses one existing panel.
- Decide whether ordinary file navigation preserves an existing diff mode.
- Decide how an explicit second view is selected when later reopening the file.
- Define editable sides for each diff comparison. Staged content must not be
  confused with the live buffer, and saving must not implicitly stage it.
- Define how dirty in-memory buffers participate in Git diffs and staging.
- Determine which cursor, scroll, selection, and undo state persists per mode.

### Layout and navigation

- Compare FlexLayout and Dashfoo for named collapsible areas, overflow, and
  content lifetime. No paid Dockview package is planned. Check that edge-border
  behavior actually accommodates multi-group areas, not just individual tabs.
- With Dashfoo, test its documented unmount/remount paths explicitly; with either
  library, keep document/session state independent of component lifetime.
- Test a crowded group with many similarly named documents and agent terminals.
- Find hidden panels through a searchable picker and overflow list without
  scrolling a tab strip manually.
- Navigate from attention to a collapsed/hidden panel and restore its previous
  location. Preserve layout stability when new alerts arrive.
- Choose a versioned configuration schema and migration strategy. Determine
  whether runtime drag changes update the config or separate saved state.
- Decide whether scripts are necessary initially or declarative presets plus
  named commands are enough.

## Attention/event design

- What minimum normalized event schema is useful across agent and non-agent
  terminals? Candidates: session ID, source, event kind, time, message, and
  confidence/provenance.
- How do hooks inside the sandbox report to the host? Compare a narrow relay,
  dedicated shared event directory, and terminal notification sequences.
- How are duplicate, stale, delayed, and out-of-order events handled?
- Which signals establish running, needs-input, idle, stopped, and unknown?
  Where does pending background work fit?
- How does a notification become read, and separately how does its underlying
  condition clear? Focusing a panel cannot imply permission was granted.
- Can users snooze an item without losing a still-active fault?
- How do scriptable terminal watchers handle prompts without newlines, ANSI
  control sequences, alternate screens, and repeated matching output?
- Prevent watcher output from collecting secrets. Notification ingestion must
  not become an arbitrary host execution channel.
- For tunnels, choose explicit process/port/end-to-end checks and avoid claiming
  one establishes all the others.

## Multi-repository review and performance

- Define repository discovery and persistence without continuously walking all
  source trees or enabling language-service indexing.
- Select a bounded refresh strategy for active versus inactive repositories;
  compare watching, polling, and explicit refresh.
- Define "reviewed" using an inspected content version or equivalent snapshot.
  Specify invalidation when an agent changes files, creates commits, or rebases.
- Surface clean branches with unreviewed commits as well as dirty working trees.
- Resolve activity-to-repository associations without assuming a session's cwd
  is the only repository it can affect.
- Handle file/hunk staging while agents continue writing. Revalidate the
  snapshot used by a staging action and show stale-state failures clearly.
- Decide how an optional commit-message suggestion is requested and returned
  as a draft using existing harnesses, without requiring a new paid API account.

## Platforms and packaging

Ubuntu and macOS are the owner's main environments; Windows support matters
for broader work use. Define the initial support matrix and practical test
access. Electron shares a rendering engine but does not eliminate OS differences.

Check native PTY packaging, shell discovery, Docker launch commands, filesystem
watchers, path/line links, clipboard formats, keyboard shortcuts, IME, graphics
fallbacks, notifications, and recovery. Keep platform-specific data and caches
outside repositories shared between host and container.

## Scope and release questions

- What is the smallest version useful enough to use daily while developing
  Scryne itself?
- Which agent adapters are first, based on actual use and available hooks?
- How much session/activity organization is helpful without becoming a project
  management system?
- When should repository visibility change, if it starts private? The current
  remote visibility has not been checked.
- Review source history, examples, and build logs before a public release;
  keep workplace-specific data out of shareable design documents.

The next design step should turn the selected behaviors into a reviewable spec
and evaluate the component risks. No implementation approval is implied by
these brainstorming notes.
