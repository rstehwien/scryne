# Electron-era decisions and history

Owner positions and project history from before GPUI was chosen on 2026-10-30,
moved here from `docs/` when the docs were reorganized on 2026-10-31. The text
is kept as it was written. None of it is current; the owner's current decisions
are in [decisions](../../../docs/decisions.md) and the plan is the
[design](../../../docs/design.md).

## Desktop platform: Electron, then GPUI

From the GPUI platform decision in `docs/decisions.md`:

History: Electron was the earlier choice, for component availability and a
consistent rendering engine; the [FlexLayout trial](results.md) tested it. GPUI
had been set aside because the terminal and editable Markdown would be more
work. The [GPUI trial](../../gpui-trial/docs/results.md) built a working
terminal, and the owner relaxed WYSIWYG Markdown (see below). Tauri was set
aside for platform webview differences. The owner later added (2026-11-01)
that the reason was the testing burden of `wry`, which would have meant testing
the UI on every machine, more than its size; Tauri with `cef-rs` as its
renderer would have changed that view.

## Markdown: the earlier WYSIWYG position

From "Markdown and scope" in `docs/decisions.md`:

Earlier position, kept for history: editable rendered Markdown was central,
especially ordinary inline blockquote comments, tables, and images, and
permanent side-by-side preview was not the desired default.

From "Markdown and occasional code editing" in the founding workflow notes (now
`docs/requirements.md`):

The default desired experience is an editable rendered document, with tables and
images visible and comments inserted directly where they belong. For example:

> Decision: Using Vditor is probably a sufficient editor to start with.

Adding one must not require a side-by-side preview or switching out of a
read-only preview mode.

The owner replaced this on 2026-10-30 with Source plus Preview and inline
comments added from the Preview (design section 7).

## Layout licensing follow-up

The owner does not want to pay for Dockview Enterprise. The layout selection
is reopened to evaluate FlexLayout and Dashfoo. MIT remains the project license.
See the [layout comparison](layout-alternatives.md); this is a research update,
not approval to implement either library.

## Component shortlist

From "Component quality and fit" in `docs/decisions.md`:

The initial stack is a shortlist, not a completed evaluation. See
[selection criteria](component-selection.md).

From "Working recommendations, still to validate" in `docs/decisions.md`:

The Electron-era shortlist (FlexLayout, xterm.js, Monaco, Vditor, React tree
libraries) is kept in [research](research.md) and the trial notes for reference.

## Terminology origins

The panel/group/area vocabulary in the [glossary](../../../docs/glossary.md)
started from Dockview. The removed wording:

- Glossary intro: "Keep the agreed vocabulary, initially based on Dockview,
  while the layout library is reevaluated." and "FlexLayout and Dashfoo call
  the tabbed container a **tabset**; Scryne calls it a **group**. See the
  [layout terminology mapping](layout-alternatives.md#terminology-mapping)."
- Glossary rows: Area, "This is application terminology, not a Dockview
  primitive."; Group, "Called a tabset in FlexLayout and Dashfoo."
- Glossary reference: [Dockview core concepts](https://dockview.dev/docs/core/overview/).
- Decisions, "File identity and layout": "Use the agreed panel/group/tab
  terminology, initially based on Dockview, without tying it to a specific
  library."
- Handoff, "Essential context": "Initial terminology came from Dockview, but no
  framework is required by those words."
- Glossary row, renamed to Project in the current glossary: "Activity | A
  proposed optional grouping of related research, design, implementation, or
  review work, artifacts, repositories, and agent sessions." The founding notes
  said: "An **activity** is a proposed optional grouping for related work. It
  may be research, design, implementation, or review. It need not have a
  specification." The design calls it a project and leaves it undecided
  (design section 1).
- Glossary Repository row: "Exact worktree identity needs design." The design
  now sets the keys (section 1).
- The earlier containment example, before the design's default layout:

  Typical containment:

  ```text
  Workspace
    Area: work
      Group
        Panel: service-spec.md [Source | Visual | Diff]
        Panel: Service.java [Edit | Diff]
    Area: agents
      Group
        Panel: planning session terminal
        Panel: review session terminal
      Group
        Panel: research session terminal
    Area: utilities
      Group
        Panel: host tunnel terminal
        Panel: test terminal
  ```

  The arrangement is an example, not a fixed set of areas. Any panel type can go
  in any group. Splits create additional groups; multiple panels in one group
  remain tabbed.

## Founding-discussion proposals replaced by the design

From the founding workflow notes (now `docs/requirements.md`). The
[design](../../../docs/design.md) made different choices: sections 2 and 3 set
the session states and put in-band terminal reports (OSC 7501) first and hooks
later, and the owner decided that sandbox paths match the host's, with an
ingest-only socket for hooks inside a container.

From "Attention as a shared capability":

Prefer explicit agent lifecycle hooks. Accept explicit notification commands or
terminal notification sequences as additional sources. Scriptable output watchers
are useful for tools without hooks, including host tunnel prompts, but their
inferences should be identifiable and should avoid duplicate alert storms.

Possible dashboard states are working, needs attention, turn finished, exited
or disconnected, and unknown.

From "Host and sandbox coexistence":

Primary personal platforms are Ubuntu and macOS; Windows is also a target.

Keep path mapping configurable for other setups.

An event bridge from the sandbox to the host may use a narrow relay or a dedicated
shared event directory. This is a proposal, not a selected transport.

From "One file, multiple view modes":

- Markdown documents have source, visual, and diff modes.

## VS Code paste hang

From "Current usability observation" in the founding workflow notes:

During the discussion the user reported repeated VS Code hangs when pasting,
although VS Code is normally stable for them. The user clarified that they were
pasting a short repository clone path, not a large block of text. No diagnosis
was performed; input size is not an established explanation. This is not
evidence of an Electron-wide bug.

The test requirement that came from it, "Test ordinary short pastes as well as
large/multiline input", stays in the requirements.
