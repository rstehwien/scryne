# Product fit and evaluation criteria

Scryne is an agent development environment: the human plans, steers and reviews
work performed by existing tools. Its requirements combine projects, terminals,
Markdown, Git review and attention across independent machines and containers.
The [requirements](requirements.md) define the workflow; this document defines
how to evaluate another product or reusable component against it.

## Product fit

| Need | Evaluation criterion |
| --- | --- |
| Low-friction work | Open an existing checkout, plain directory, file or session-only project without requiring a worktree, issue, task board or agent setup |
| Multiple projects | Present active work without forcing a separate application window per repository |
| Flexible presentation | Mixed documents/terminals in groups and splits; navigate crowded or hidden views |
| Attention | Separate working, needs-input, completed, unread and reviewed; include ordinary tunnels and shells |
| Persistent work | Processes independent of clients; explicit distinction between attach, restart and conversation resume |
| Remote work | Same application semantics across local, SSH, private WSS and containers; explicit workspace/path identity |
| Native platforms | Linux, macOS and native Windows architecture, with demonstrated platform behavior rather than inferred support |
| Editing | Byte-preserving source, preview and diff; explicit saves, protected local recovery and concurrent-writer reconciliation |
| Agent choice | Existing harness authentication and environments; no required model vendor or proprietary agent workflow |
| Resource use | Bounded discovery, streams, previews and background work; no implicit language indexing of hundreds of repositories |

## Reuse criteria

A fork or plugin is useful only if it can preserve these ownership and lifecycle
boundaries. Before selecting a component, check its current license, pinned API,
platform integration and representative workload. A feature list is not evidence
of integration, performance or security. Evaluate cost only for components the
workflow actually needs; keep external applications available for unsupported
assets.

Terminal, layout, diff and daemon implementations can inform tests and design.
Reusing code requires a separate dependency and licensing decision. Product
surveys and prototype measurements are not current runtime guarantees or an
implementation plan. Candidate work remains in [TODO](../TODO.md).

## Fresh and micro (2026-12-05)

The owner asked how two terminal editors compare with Scry:
[Fresh](https://github.com/sinelaw/fresh) v0.5.10 (commit `c3b9259`,
2026-12-03) and [micro](https://github.com/micro-editor/micro) v2.0.15
(master on 2026-12-05). Both were cloned and their documentation and some
source read. Neither was built or run, so nothing below is a usability test.
Scry is compared as of 014 Phase 07.

**Summary.** Fresh is the closest product to Scry found so far: a Rust
terminal editor with a command palette, menus and mouse, a background daemon,
an agent dock with attention marks, SSH and container workspaces, Git review
and Markdown preview. It differs from Scryne where Scryne's requirements are
strictest: process lifetime, the daemon and client split, and multi-machine
work. micro is a plain editor; it is a reference for editing feel and nothing
more. Scryne moved to GPL-3.0-or-later on 2026-12-05, so Fresh's code can be
adapted with its notice; micro is Go.

### Fresh against the product fit

| Need | Fresh | Compared with Scry |
| --- | --- | --- |
| Low-friction work | `fresh FILE` opens just that file with no daemon. A bare `fresh` opens the folder's workspace. New Workspace defaults to a new worktree on a fresh branch for a Git project; working in the project folder is a choice under Details | Close. Scry opens any checkout or folder with no worktree step |
| Multiple projects | The Orchestrator dock lists workspaces (one per task, usually one worktree) across projects and machines, with folders, pins and search. A Workboard (kanban) is optional | Comparable list. Fresh's "workspace" is a task; Scryne's is a daemon holding projects |
| Flexible presentation | Tabs and splits per workspace; Markdown dual mode shares one tab | Scry has named TOML layouts, routing by type and remembered placement; Fresh's docs show nothing equivalent |
| Attention | `●` waiting, `✓` finished and unseen, `*` working; Claude Code state from its own hooks, other agents guessed from terminal output; **Explain State** says which; **Jump to Attention** and **Jump Back** | Strong for agents. No attention for ordinary shells or tunnels, which Scryne covers |
| Persistent work | The daemon holds the whole editor: buffers, layout and terminals. Clients relay keys and screen over a Unix socket or named pipe, like tmux. Ctrl+Q offers Detach or Quit and Stop All. Restored and remote terminals are re-spawned PTYs with saved scrollback; agents come back through their resume command | Weaker. Agents are children of the editor process, so an editor crash or quit ends them. Scryne keeps processes in `scryned`, apart from any client, and keeps attach, restart and conversation resume distinct |
| Remote work | SSH (needs Python 3 on the host), devcontainer and Kubernetes "authorities"; a workspace binds to one. Remote terminals are `ssh -t` from the daemon's machine, re-spawned after reconnect. The alternative is running `fresh -a` on the host, which leaves it out of the local dock | Different shape. Scry connects to a `scryned` on each machine over private WSS, so remote agents do not depend on the client machine staying awake. Fresh has devcontainer lifecycle commands Scryne does not |
| Native platforms | Linux, macOS and Windows (winget, a Windows terminal crate, named pipes). Fresh Desktop is Electron showing `fresh --web`, one project per window | Similar reach. Its Electron path matches the one the owner is weighing for the desktop |
| Editing | Hot exit keeps unsaved buffers across quit, crash and detach; a second Fresh opening the same file gets it read-only; Save All and auto-save skip a file changed on disk. Multi-cursor, LSP, vi and Emacs keymaps, multi-gigabyte files | Fresh is the stronger code editor. Scry's Editing draft, three-way Review and create-if-absent are more explicit about concurrent writers; Fresh's byte preservation was not checked |
| Markdown | Compose and dual mode, editable; Enter continues lists; Mermaid and math drawn by external commands (`termaid`, `utftex`); images through `kitten icat`, off by default | Scry renders Mermaid and images in process and edits a Markdown file formatted, the cursor's line as source; Enter continues lists there |
| Git review | Review Diff over the working tree, a range or a stash; stage, unstage and discard by hunk or line; log, blame; line comments kept per repository, exported to Markdown or JSON | Ahead of Scry, which shows Diff from Git reads with no staging |
| Interaction | Command palette, menu bar, mouse, no modes; keybinding editor; vi and Emacs keymaps optional | Matches the owner's [interaction style](tui-design.md#interaction-principles) |
| Agent choice | Claude Code, Codex, opencode, aider or any command. Imports Claude and Codex transcripts and tmux panes, and lists Claude cloud and Desktop sessions | Comparable; no required vendor |
| Resource use | About 970,000 lines of Rust; LSP servers per workspace; TypeScript plugins in QuickJS | Not measured |

### Why not switch to Fresh, fork it or write plugins

Switching gives up what Scryne exists for: agents that outlive every client,
several daemons on several machines in one client, and attention for every
terminal, not just agents. A fork has the same problem Orca had: 159 commits
in the 30 days to 2026-12-05 and an agent account as its top contributor.
Plugins cannot move terminals out of the editor process: a plugin-supplied
backend may only use the local filesystem and spawn locally or through
`docker exec` (`crates/fresh-editor/src/services/authority/mod.rs`).

If the owner wants to try it, one hour answers the open questions: Fresh
Orchestrator with a Claude agent in an existing checkout, no worktree; one SSH
machine; kill the daemon and see what comes back; close the laptop lid during
a remote agent run.

### micro against the product fit

micro is a single static Go binary meant as a friendlier nano: Ctrl+S, Ctrl+C
and Ctrl+Z keys, strong mouse support, splits and tabs, multiple cursors, Lua
plugins with a plugin manager, a diff gutter and about 130 syntaxes. It has no
daemon, no remote model beyond running it over SSH, no agents, no attention,
no Markdown preview, no file tree and no Git review. Its `term` command opens a
terminal pane on Unix only; on Windows it reports an unsupported system. The
command bar (Ctrl+E) runs commands with Tab completion, but it is a typed
command line, not a searching palette. About 27,000 lines of Go, MIT, a few
commits a month.

On editing it has two things worth comparing with Scry's recovery:
modified buffers are backed up every 8 seconds and offered back when the file
is reopened after a crash, and a `reload` option chooses prompt, auto or
disabled when the file changes on disk. Scry's Editing draft and Following
file already cover both, with more care for concurrent writers.

### What Scry can take

Each belongs to the phase that would build it, not a new
plan.

- **Explain State** (Fresh): a command saying why an agent shows as working
  or waiting, and whether the state came from the agent's hooks or was guessed
  from output.
- **Jump to Attention** and **Jump Back** (Fresh): one command to the next
  session needing input, and one to return.
- **Review comments as a handoff** (Fresh): comments on a diff saved per
  repository and exported as Markdown for an agent to read.
- **Open a location for the human** (Fresh `open-file path:10-25@"message"
  --wait`): a command an agent runs to show the user a range with a note in
  the running client. It shows the human something and drives nothing, so it
  fits an ADE rather than a harness.
- **Save All skips files changed on disk** (Fresh), reporting which were
  skipped and why.
- **Session import** (Fresh): scan a machine for Claude and Codex transcripts
  and tmux panes and offer to resume one.
- **Markdown list continuation** (Fresh): Enter continues bullets, numbers and
  checkboxes. `scry tui` does this in Edit.
- **Plain editing keys** (micro): Ctrl+S, Ctrl+Z, double-click a word,
  triple-click a line, as a baseline for Source editing.
