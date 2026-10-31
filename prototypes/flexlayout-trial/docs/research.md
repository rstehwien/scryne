# Component and integration research

A record of Electron-era research, kept with the FlexLayout prototype. The current plan is [docs/design.md](../../../docs/design.md).

Research notes from 2026-10-30. These are candidates and source pointers, not a
dependency lockfile. Recheck the exact versions, licenses, and capabilities when
implementing; development-branch features are not necessarily released features.

The owner has reopened the layout choice and does not want to purchase
Dockview Enterprise. See [FlexLayout and Dashfoo](layout-alternatives.md) for
the updated comparison. The Dockview section below preserves the earlier findings.

The owner also requested explicit tree alternatives and a stronger component
evaluation process. See [tree comparison](tree-alternatives.md) and
[selection criteria](component-selection.md). A first component trial now exists;
see [trial results](results.md). A second trial in Rust with
GPUI is described in [GPUI trial results](../../gpui-trial/docs/results.md).

## Proposed component stack

| Capability | Candidate | Application responsibilities |
| --- | --- | --- |
| Desktop shell | Electron | Process separation, filesystem access, packaging, OS integration |
| UI | React / TypeScript | Application state, workflows, accessible controls |
| Layout | FlexLayout first candidate; Dashfoo alternative | Named areas, routing, collapse/reveal, panel discovery |
| Terminal | xterm.js + node-pty | Launch profiles, stream handling, lifecycle, session identity |
| Markdown | Vditor first; Milkdown/Crepe alternative | File persistence, source preservation, external edits |
| Code and diffs | Monaco | Shared document models, baselines, saving, scratch recovery |
| File tree | Arborist and Headless Tree shortlist | Lazy enumeration, repository context, decorations |
| Git | Installed Git CLI | Multi-repository review state, staging actions, commits |
| Attention | Application model + adapters | Normalize events, unread state, routing, deduplication |

### Electron and Monaco

Electron is a reasonable component host for this workflow. Avoid eager work
across all repositories, blocking the UI with Git/filesystem operations, or
unbounded terminal output queues. Measure idle work, paste handling, and
background sessions instead of inferring responsiveness from installer size.

Monaco is an embeddable editor, not the VS Code workbench or extension host.
Using Electron and Monaco does not automatically make VS Code extensions usable.
Document persistence and restoration remain application responsibilities.

- [Electron performance guidance](https://www.electronjs.org/docs/latest/tutorial/performance)
- [Monaco documentation and extension-compatibility FAQ](https://github.com/microsoft/monaco-editor)

### Terminal

xterm.js supplies terminal emulation; node-pty supplies the platform PTY process
connection. The renderer can remain on the host while its PTY runs an existing
sandbox entry command. The WebGL add-on provides optional GPU rendering.

Validate actual agent CLIs: prompt input, multiline paste, alternate screens,
mouse selection, Unicode, resizing, and rapid output. No library name establishes
compatibility with every CLI behavior.

The xterm.js 6.0.0 tagged image-add-on documentation lists SIXEL and iTerm image
protocols. At research time, the development branch also described partial
Kitty graphics support as alpha/work in progress. Graphics are optional for
Scryne, so this should not drive the initial terminal choice.

- [xterm.js](https://github.com/xtermjs/xterm.js)
- [node-pty](https://github.com/microsoft/node-pty)
- [Terminal APIs, including link providers and events](https://xtermjs.org/docs/api/terminal/classes/terminal/)
- [WebGL add-on](https://github.com/xtermjs/xterm.js/blob/master/addons/addon-webgl/README.md)
- [Image add-on at 6.0.0](https://github.com/xtermjs/xterm.js/blob/6.0.0/addons/addon-image/README.md)
- [Image add-on development branch](https://github.com/xtermjs/xterm.js/blob/master/addons/addon-image/README.md)

### Markdown

Vditor provides WYSIWYG, instant-rendering, and source/split-view modes, with
CommonMark/GFM support, tables, images, Mermaid, and front matter. Its source
preview can be hidden. It is the first candidate to try against the actual
comment-heavy specification workflow.

Milkdown/Crepe is an alternative rich Markdown editor with tables, images, and
code blocks. Budget integration work for the desired source toggle and Mermaid
block behavior rather than assuming an exact ready-made experience.

Neither candidate should be assumed to preserve arbitrary Markdown byte for
byte. Switching modes without edits must not rewrite files; localized edits
should avoid unrelated formatting churn. Preserve unknown constructs or offer
source editing. Bundle the necessary renderers/assets for local use and resolve
local images without requiring an upload service.

- [Vditor](https://github.com/Vanessa219/vditor/blob/master/README_en_US.md)
- [Milkdown Crepe](https://milkdown.dev/docs/guide/using-crepe)
- [MDXEditor source/diff modes, another alternative](https://mdxeditor.dev/editor/docs/diff-source)

### Dockview: core versus Enterprise

Dockview's core and framework packages are MIT licensed. `dockview-enterprise`
is separately licensed proprietary software. Reading the same repository does
not make Enterprise code available under MIT.

At research time the free edition included tabbed docking, splits, basic tab
overflow, custom headers, floating groups, maximize/restore, and saved layouts.
Searchable/recent-first overflow, auto-hide edge groups, and some other controls
were Enterprise features. Scryne can implement its own open-panel picker and
area visibility behavior around the MIT APIs. Do not copy Enterprise code to do
so. Investigate the public extension points during the layout prototype.

- [Core concepts](https://dockview.dev/docs/core/overview/)
- [Layout serialization](https://dockview.dev/docs/core/state/save/)
- [Feature/license comparison](https://dockview.dev/docs/overview/licence/)
- [Package license boundaries](https://github.com/dockview/dockview/blob/master/LICENCE.md)
- [react-arborist](https://github.com/jameskerr/react-arborist)

## cmux as an interaction reference

cmux is an inspiration for session organization and attention, not a selected
code dependency. Its docs describe provider-specific lifecycle hooks associating
agent sessions with terminal surfaces, explicit `cmux notify` calls, terminal
notification sequences, and built-in prompt/turn detection. Recorded agent
states and notifications are richer than simply noticing an idle terminal.

Its notification metadata can distinguish turn completion, permission requests,
idle reminders, and pending background work. Remote integrations relay events
back to the UI. This suggests that Scryne can keep native CLI interaction and
still build useful monitoring, without replacing the agent harness. cmux's
exact remote transport is not automatically suitable for Docker devbox.

- [cmux agent hook integrations](https://github.com/manaflow-ai/cmux/blob/main/docs/agent-hooks.md)
- [cmux notifications](https://github.com/manaflow-ai/cmux/blob/main/docs/notifications.md)

## Agent integration routes

Start with separately installed native CLIs and small attention adapters. Treat
authentication as the harness's responsibility. A configured subscription-based
profile must not silently turn into an API-billed profile.

| Tool | Initial approach | Possible later integration |
| --- | --- | --- |
| Codex | CLI with its own login and lifecycle notifications | App Server for structured session/events/approval UI |
| Claude | Claude Code CLI with subscription login and hooks | Agent SDK only after checking authentication and distribution fit |
| Copilot | Copilot CLI with its login and hooks | Copilot SDK / CLI server protocol |
| Antigravity | `agy` CLI with Google-account login and hooks | Validate richer capabilities only if needed |
| Pi | Existing configured CLI, including local models | Extension or structured event adapter |
| Other harnesses | Configurable command and terminal | Optional hook, notification, or output-watcher adapter |

Codex App Server supports custom clients and ChatGPT authentication. Its
authentication/distribution guidance and experimental transport status need to
be checked for the actual version and use case. Do not confuse OpenAI's general
Agents SDK with integration into the existing Codex harness.

Claude Code subscription login is documented for the CLI. The Claude Agent SDK
is a different integration route: its docs restrict third-party products from
offering claude.ai login/rate limits without prior approval. A rich custom UI
must not be assumed to preserve CLI subscription behavior.

Copilot's SDK exposes the CLI engine and documents subscription usage. Antigravity
documents a CLI, account authentication, and lifecycle hooks; exact prompt and
completion coverage still needs practical testing. Pi documents local-model
operation and a DeepSeek provider, allowing those experiments without building
a new harness in Scryne.

Provider protocols, session resume behavior, hook names, and account terms can
change. These pointers establish routes to investigate, not blanket support or
tested compatibility:

- [Codex App Server](https://learn.chatgpt.com/docs/app-server)
- [Codex authentication](https://learn.chatgpt.com/docs/auth)
- [Claude Code authentication](https://code.claude.com/docs/en/authentication)
- [Claude Agent SDK](https://code.claude.com/docs/en/agent-sdk/overview)
- [Copilot SDK](https://github.com/github/copilot-sdk)
- [Antigravity authentication](https://antigravity.google/docs/install?tab=cli)
- [Antigravity hooks](https://antigravity.google/docs/hooks/)
- [Pi local models](https://pi.dev/docs/latest/llama-cpp)
- [Pi providers](https://pi.dev/docs/latest/providers)

## Other frameworks considered

GPUI Kit (gpui-kit.com) is Longbridge's gpui-component, renamed. It builds on
`gpui-pre`, a weekly crates.io snapshot of Zed's GPUI, and is not compatible
with the gpui-ce community fork. It provides editor, diff, and docking controls,
and was used for the [GPUI trial](../../gpui-trial/docs/results.md), which chose it over
gpui-ce and the year-old crates.io `gpui` for activity and packaging. An embedded `gpui-ghostty`
project combines Ghostty VT parsing/state with a custom GPUI renderer; it does
not reuse Ghostty's renderer and should not be assumed to inherit the complete
Ghostty application's capabilities. Comparable editable Markdown integration
remains a larger task than on the web stack.

- [GPUI Kit editor](https://gpui-kit.com/component/editor/)
- [GPUI Kit diff](https://gpui-kit.com/component/diff/)
- [GPUI Kit docking](https://gpui-kit.com/component/dock/)
- [gpui-ghostty](https://github.com/Xuanwo/gpui-ghostty)

## License review scope

The top-level licenses checked for Electron, React, Monaco, xterm.js, node-pty,
Vditor, Mermaid, react-arborist, and Dockview's core/framework packages were MIT.
This was not a complete audit of transitive dependencies, renderer assets,
fonts, binaries, optional add-ons, or future selected versions. Preserve license
and copyright notices in distributions and check the actual packaged inventory.
Agent executables and SDKs have their own terms; launching installed tools is
not a decision to redistribute their binaries.
