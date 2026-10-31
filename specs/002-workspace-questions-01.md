# Questions for Spec 002-workspace

Answered under the owner's instruction of 2026-10-31: "For any questions that come up, go with your recommended."

## Repo Context Checked

- `docs/design.md` sections 1, 3 and 6 set:
  - the folder rules (Close folder only, Open recent, `workspace.json`);
  - the label chain;
  - the restore rules;
  - the 340 px left dock with the Inbox above the Explorer.
- `prototypes/gpui-trial/src/workspace/layout.rs:41` has `LayoutFile`, which stores one `root` and rejects a layout saved for another root. `LAYOUT_VERSION` is 1.
- `prototypes/gpui-trial/src/actions.rs` has `NewTerminal`, `ToggleExplorer` and `Quit`. It has no rename or new-session action.
- `docs/design.md` section 8 already plans a Lucide/Feather notice for any release.

## Must Answer

### Topic: identity

#### Q1 - Which glyphs stand for the agents?
**Recommend:** Lucide SVGs (ISC licence), copied into `assets/icons/agents/` together with Lucide's licence file. The mapping:

| Name | Lucide glyph |
| --- | --- |
| `claude` | `sparkle` |
| `codex` | `code-xml` |
| `copilot` | `plane` |
| `pi` | `pi` |
| `antigravity` | `orbit` |
| `terminal` | `square-terminal` |
| `server` | `server` |
| `tunnel` | `cable` |
| `database` | `database` |

No vendor logos are used.
**If wrong:** an SVG file is swapped; no code changes.

> Decision: accept recommendation

#### Q2 - What does Rename look like?
**Recommend:** a small dialog with one text input and the current label selected. Double-clicking the tab, F2 and the tab menu all open it, so there is one code path. Enter saves; an empty name clears it.
**If wrong:** an inline tab editor replaces the dialog later; the stored name is the same.

> Decision: accept recommendation

### Topic: layout and resume

#### Q3 - What happens to layout files saved by the prototype?
**Recommend:** `LAYOUT_VERSION` becomes 2, and any other version is ignored in favour of the default layout. The state directory is new anyway.
**If wrong:** a prototype layout opens with a stale root; nothing is lost.

> Decision: accept recommendation

#### Q4 - Where is the Resume button for an `ask` session, and the Restart button for an agent with no `resume`?
**Recommend:** a one-line banner at the top of the terminal panel, showing the profile's icon, "agent not running" and the button. The banner disappears once the button is pressed or the owner types in the shell.
**If wrong:** only the banner's placement changes.

> Decision: accept recommendation

#### Q5 - How is "most recently focused" known after a restart, for `resume_latest`?
**Recommend:** each session persists a last-focused counter in the layout. Among sessions with the same profile and cwd, the one with the highest counter resumes.
**If wrong:** the wrong Codex tab gets `--last`; the other offers Resume.

> Decision: accept recommendation

#### Q6 - What is in the Inbox placeholder?
**Recommend:** a panel keyed `inbox` with the Inbox title and one muted line saying that it lists what needs the owner once agent status arrives. It is a singleton, so reopening it focuses it.
**If wrong:** only the text changes; Phase 1b replaces the panel.

> Decision: accept recommendation

## Useful Clarifications

### Topic: folders

#### Q7 - Is the first workspace folder the command-line argument when there is one?
**Recommend:** yes. A command-line folder is added in front of the saved folders for that run only, and the Explorer selects it.
**If wrong:** it appears last instead.

> Decision: accept recommendation

## How to Answer

Every question needs an explicit decision, placed directly under the question it answers.

To take the recommendation as written:

> Decision: accept recommendation

To override it:

> Decision: [the answer]

To defer, because it cannot be answered yet:

> Question: [what you need first]
