# Layout alternatives: FlexLayout and Dashfoo

A record of Electron-era research, kept with the FlexLayout prototype. The current plan is [docs/design.md](../../../docs/design.md).

Research update: 2026-10-30. The owner does not want to buy Dockview Enterprise.
Layout-library selection is reopened. FlexLayout is the recommended first
prototype candidate; Dashfoo is an alternative, not yet rejected. FlexLayout
0.11.1 has since had an automated, headless integration trial on Linux; see
[trial results](results.md). Dashfoo has not been installed or tried.

## FlexLayout

The published v0.11.1 documentation describes draggable tabsets, wrapping and
pinned tabs, overflow navigation, nested layouts, JSON persistence, and state
preservation during tab moves. It also supports floating and popout layouts.
The project uses MIT, without an Enterprise package in the reviewed feature set.

- [Tagged documentation](https://github.com/caplin/FlexLayout/blob/v0.11.1/README.md)
- [License](https://github.com/caplin/FlexLayout/blob/master/LICENSE)
- [Releases](https://github.com/caplin/FlexLayout/releases)

The border model is particularly relevant: split borders consume layout space
when opened, while overlay borders temporarily cover the main layout and close
on a pointer action in that layout. `enableAutoHide` means hiding an empty border
strip; it is not the same option as overlay behavior. These features are a useful
starting point for named areas, not proof that arbitrary multi-group regions
collapse and restore exactly as Scryne requires.

- [Border attributes](https://github.com/caplin/FlexLayout/blob/master/src/model/IJsonModel.ts)

Keyboard tab selection, splitter resizing, menu navigation, and focus controls
are documented. A global searchable panel picker with attention ordering remains
an application feature; an ordinary overflow menu does not solve that by itself.

- [Accessibility and keyboard behavior](https://github.com/caplin/FlexLayout/blob/master/docs/accessibility.md)

## Dashfoo

Dashfoo describes itself as an MIT early-adopter library. It provides composable
React controls, JSON state, docking, in-app floats, and optional styling. Its
current documented limitations include pointer-only docking, no native window
popouts, and no built-in persisted-schema migrations.

Inactive content unmounts by default. `keepMounted` retains it across tab switches,
but moving between tabsets can still remount content. This raises the importance
of document/session ownership outside React panel components.

- [Repository, lifecycle, and limitations](https://github.com/pedroapfilho/dashfoo)
- [Published React package and API](https://www.npmjs.com/package/@dashfoo/react)

Its public parts and styling control are attractive for a bespoke UI. The package
documents overflow controls and configurable persistence. Its primary feature
list does not establish an equivalent to FlexLayout's edge-border behavior;
in-app float minimization is not the same as collapsing a named docked area.
The repository and published package declare MIT; the raw license file could
not be retrieved through the research browser, so verify it in the exact package
before adoption.

## Recommendation and evaluation

Prefer FlexLayout for the first trial because its documented behaviors cover
more of Scryne's immediate layout needs, and it has an established release history.
This is an engineering judgment from documentation, not measured superiority.
Dashfoo is worth keeping as the alternative if custom composition outweighs the
additional lifecycle and maturity risk.

Both still require Scryne to implement file identity, attention state, named
areas, session persistence, and cross-repository navigation. A layout manager
does not decide whether two panels represent the same file or agent.

Before adopting either, exercise:

1. A running xterm.js session moved between tabsets and hidden/restored repeatedly.
2. A dirty Monaco document and a Vditor document through the same moves, retaining
   content, undo state, selection, and useful scroll position.
3. An attention notification revealing a previously collapsed area and selecting
   its intended tab without restarting the underlying session.
4. A crowded tabset and global picker, including duplicate filenames from
   different repositories.
5. JSON save/restore with named areas and a multi-split terminal arrangement.

## FlexLayout trial results

Summary of the [trial results](results.md); the evidence labels
and caveats there apply. Observed in the trial:

1. Running terminals and a dirty Monaco document survived tabset moves, splits,
   moves into a border and into a sublayout, area collapse/reveal, and maximize.
   FlexLayout did not remount panel components for any of those. Recreating the
   `Layout` from JSON did remount them; externally owned state restored.
2. A named multi-group area worked as a border tab hosting a sublayout
   (`subLayoutId`). Collapse, badge roll-up, and reveal from attention are
   application code. Limits: border positions only, and one open area per border.
3. Attention in a hidden area revealed the area and tab without restarting the session.
4. A crowded tabset produced an overflow menu; duplicate names were labeled by
   repository; the picker found tabs in collapsed areas.
5. Layout JSON restored after renderer reload and app restart. Terminals
   reattached to live PTYs after reload; after restart they were new processes.

Still untested: visible windows and feel, macOS and Windows, pointer drags beyond
one tab-to-tabset gesture, floating and popout panels, Vditor, and layout schema migration.

## Terminology mapping

Keep Scryne's user-facing words stable while comparing implementations:

| Scryne | Dockview reference | FlexLayout / Dashfoo |
| --- | --- | --- |
| Panel | Panel | Tab node plus rendered content |
| Group | Group | Tabset |
| Tab | Panel's tab selector | Tab selector |
| Area | Application-level region | Application-level region; borders may help in FlexLayout |

FlexLayout also has browser-style tab groups inside a tabset. Those are different
from Scryne's existing use of "group" for the tabbed container; use "tabset" in
implementation-specific discussions to avoid that ambiguity.
