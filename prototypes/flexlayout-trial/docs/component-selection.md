# Component selection criteria

A record of Electron-era research, kept with the FlexLayout prototype. The current plan is [docs/design.md](../../../docs/design.md).

Owner direction, 2026-10-30: select excellent components that fit Scryne's actual
workflow and MIT licensing model. Existing stack entries are candidates, not
automatic choices because they were mentioned first.

## How a candidate becomes a selection

For each substantial component, record:

1. The user interactions it must support, including the difficult cases.
2. Credible alternatives and why the recommended option fits better.
3. The exact package/version, license, required add-ons, and any paid feature
   boundary. Required capabilities must be available without a paid proprietary
   component. Preserve required notices and examine the packaged dependencies.
4. Maintenance evidence, release compatibility, accessibility, and integration
   effort. Popularity alone is not evidence of fit.
5. A small working trial with representative data and neighboring components.
6. Observed results, remaining limitations, and the reason for adopting it.

Distinguish documented capability, a working demonstration, measured behavior,
and the owner's assessment of how it feels. Do not label a library "best in
class" based on feature lists alone. Prefer quality of the complete workflow
over maximizing each isolated library's feature count.

MIT is Scryne's project license. MIT dependencies are the straightforward default;
another permissive license needs an explicit compatibility/notice check rather
than an assumption that it is either identical to MIT or automatically excluded.
No paid Dockview Enterprise dependency is planned.

## Current evidence and next trials

| Component | Current position | Most important trial |
| --- | --- | --- |
| Layout | FlexLayout first, with a [first trial](results.md); Dashfoo untried | Owner hands-on use; visible-window and macOS runs; drags into areas |
| Project tree | Arborist and Headless Tree [both trialed](results.md#tree-comparison-arborist-and-headless-tree); RCT and react-vtree compared on paper | Drag integration, rename, multiple explorers, screen reader |
| Terminal | xterm.js + node-pty in the first trial with bash only | Actual agent CLIs and TUIs, resize redraw, screen restore, host/sandbox profiles |
| Markdown | Vditor first; alternatives in research notes | Editable tables/images and ordinary comments, source round trips, minimal formatting churn |
| Code/diff | Monaco in the first trial (edit mode only) | Diff mode on the same model, external updates, scratch recovery; check transitive `dompurify` advisory |
| Git | Installed Git CLI proposed | Multi-repo status scheduling, diff/staging correctness, human-controlled commits |

Only the first component trial has run, headlessly on Linux; no row is complete
and nothing has been selected. The table reflects the Electron-era candidates;
the owner has since chosen GPUI (see [decisions](../../../docs/decisions.md)), so these rows
are kept for reference. Platform choice does not remove the need to test
OS-specific behavior.

A [GPUI trial](../../gpui-trial/docs/results.md) ran the same checks on a different
platform: GPUI Kit's dock, editor, Markdown preview and diff, an
`alacritty_terminal`-based terminal, and a custom lazy explorer. It passed 61 of
64 checks headlessly and used about a third of Electron's memory in a real
window. It compares platforms rather than filling a row above, and the owner
has not yet used it (since tried; the owner chose GPUI on 2026-10-30).

See [research](research.md), [layout comparison](layout-alternatives.md),
[tree comparison](tree-alternatives.md), and [prototype checks](open-questions.md).
