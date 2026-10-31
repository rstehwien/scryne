# Tree component comparison

A record of Electron-era research, kept with the FlexLayout prototype. The current plan is [docs/design.md](../../../docs/design.md).

Research date: 2026-10-30. Arborist 4.0.1 and Headless Tree 1.8.0 have since
had a first integration trial on a shared lazy fixture; see the
[tree results](results.md#tree-comparison-arborist-and-headless-tree).
React Complex Tree and react-vtree have not been installed or tried. Nothing below
is a benchmark or a selection.

## Recommendation

Compare **React Arborist** and **Headless Tree** in a small integration trial.
Arborist is the more complete starting point; Headless Tree's asynchronous data
model makes it a strong contender for Scryne's many-repository workspace. Keep
React Complex Tree and react-vtree in the record, but neither is the first choice
from the evidence below. This is a shortlist, not a selection or a measured
"best in class" claim.

## Candidates

| Candidate | Strength | Fit concern | Position |
| --- | --- | --- | --- |
| React Arborist | Integrated virtualization, selection, keyboard navigation, rename, filtering, drag/drop | Application supplies loaded tree data; asynchronous filesystem loading and invalidation need an adapter | First complete-component trial |
| React Complex Tree | Rich accessible interactions, multi-selection, custom asynchronous data providers, multiple-tree environments | No built-in virtualization established in reviewed documentation; its author now offers a successor designed for virtualization | Consider if its interaction model proves materially better |
| react-vtree | Virtualized rendering, custom tree traversal, asynchronous tree updates | A rendering foundation; complete explorer selection, keyboard/ARIA behavior, renaming, and drag/drop would require additional implementation | Reserve for a specialized rendering need |
| Headless Tree | Async loader with caching/invalidation, composable behaviors, customizable rendering | Application builds the row UI and adds a virtualization library | Strong alternative; evaluate alongside Arborist |

### React Arborist

The documented component combines the common explorer interactions with
virtualization. Selection can follow navigation elsewhere in the application.
Its API accepts tree data and exposes expansion events, so lazy enumeration is
an application integration task rather than an automatic filesystem service.

The current README also documents shared react-dnd setup for external drop
targets. Test that against layout dragging, multiple tree panels, and dropping a
file path into a terminal. These gestures have different meanings and must not
interfere. Check the selected release's React, Node, and peer-dependency versions;
the development README can describe newer behavior than an installed release.

- [Repository and API](https://github.com/jameskerr/react-arborist)
- [MIT license](https://github.com/jameskerr/react-arborist/blob/main/LICENSE)

### React Complex Tree

Its custom provider interface supports asynchronous item retrieval, optional
batch retrieval, and change notifications. This makes it more than a static
in-memory tree. Its accessibility documentation is a useful reference for the
interactions Scryne should preserve.

However, the official successor, Headless Tree, explicitly addresses rendering
flexibility and virtualization. For a new application with potentially large
expanded directories, evaluate that successor before adopting RCT. This is not
a claim that RCT is abandoned or cannot be customized to handle large trees.

- [Repository and successor announcement](https://github.com/lukasbach/react-complex-tree)
- [Custom data provider](https://rct.lukasbach.com/docs/guides/custom-data-provider/)
- [Accessibility](https://rct.lukasbach.com/docs/guides/accessibility/)
- [MIT license](https://github.com/lukasbach/react-complex-tree/blob/main/LICENSE)

### react-vtree

This library uses react-window and a caller-supplied tree walker, with fixed and
variable row sizing. Its async option preserves tree state across data rebuilds;
it does not itself retrieve filesystem data. It is appealing when custom
rendering and traversal dominate the problem, but Scryne also needs a complete
keyboard/mouse explorer. Rebuilding those behaviors would need a clear benefit.

- [Repository and API](https://github.com/Lodin/react-vtree)
- [License file](https://github.com/Lodin/react-vtree/blob/main/LICENSE)

The repository identifies its license as MIT. The research browser could not
retrieve the raw license file; verify the actual installed package before adoption.

### Headless Tree

The official successor to RCT offers an async loader with loading states,
cached item data, targeted invalidation, and batch child-data retrieval. These
are promising integration points for directory expansion and filesystem changes.
They do not replace Scryne's filesystem service or its scheduling policy.

Virtualization is supplied separately. The documentation demonstrates integrating
the flat list of expanded items with a virtualizer, so it is not a complete
virtualized widget by itself. Any chosen virtualizer needs its own license and
integration evaluation.

Some RCT pages still advertise the successor as beta, and the migration guide
still says keyboard dragging is unavailable. Current dedicated documentation
describes the keyboard-drag feature. Verify the exact release, rather than
carrying those older summaries forward as definitive limitations.

- [Project](https://github.com/lukasbach/headless-tree)
- [Async loading and invalidation](https://headless-tree.lukasbach.com/features/async-dataloader/)
- [Virtualization recipe](https://headless-tree.lukasbach.com/recipe/virtualization/)
- [Migration differences](https://headless-tree.lukasbach.com/guides/rct-migration/)
- [Keyboard drag and drop](https://headless-tree.lukasbach.com/features/kdnd/)
- [MIT license](https://github.com/lukasbach/headless-tree/blob/main/LICENSE)

## The performance requirement belongs to Scryne too

Virtualization reduces rendered DOM rows. It does not prevent eagerly walking
200 repositories, building every node in memory, running language servers, or
launching unbounded Git commands. None of these libraries is itself a Java indexer.

The proposed application design should:

- Keep a repository registry without recursively loading every file at startup.
- Enumerate directories on demand, with caching and targeted invalidation.
- Separate Git-status collection from tree expansion; a closed repo can be dirty.
- Limit concurrent filesystem/Git work and avoid blocking the renderer.
- Keep an explicit distinction between filtering loaded entries and searching
  filenames across unloaded repositories. Search should not silently trigger a
  whole-workspace source scan just because the tree filter changed.
- Preserve selection, focus, and expansion across external filesystem changes.

## Trial before selection

Use the same fixture and interactions for Arborist and Headless Tree:

1. About 200 repository roots with children initially unloaded. Record directory
   requests and startup work, not only frame rate.
2. Expand a very large directory and scroll/filter while a terminal emits output.
3. Reveal an unopened file from a terminal link or Git result, loading only its
   necessary ancestry and focusing the existing document panel.
4. Add, rename, and remove entries externally; preserve unrelated view state and
   display load errors/retries sensibly.
5. Exercise keyboard navigation, multi-selection, rename, and screen-reader
   semantics after virtualization and custom row rendering.
6. Test tree dragging beside layout dragging, path insertion into terminals, and
   multiple explorer panels. Avoid mutating real repositories during trials.
7. Hide, move, and restore the tree panel without losing its useful view state.

Status after the first trial: checks 1–5 and 7 ran for both trees, except
screen-reader use, multi-selection, rename, and load-error display. Check 6
(drag interactions) has not run. Both passed lazy startup (one listing), exact
ancestry reveal (four listings), external add/rename/delete, keyboard navigation,
and bounded DOM rows for a 5000-entry directory. The differences were in
integration work: Arborist needs a lazy-loading adapter; Headless Tree needs
application-owned rendering and virtualization. A virtualizer measurement bug
appeared when the tab was hidden. Neither npm tarball ships a LICENSE file.

Use [component selection criteria](component-selection.md) for the final record.
