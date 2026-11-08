# Questions for Spec 008-tabs, first pass

## Repo Context Checked

- `docs/design.md` section 6, "Tabs: preview, hide and end": the preview rules R1 follows, and End session, Split right and Split down, the Inbox's X and the Projects panel's X, none of which the spec includes yet.
- `TODO.md`, "Ideas for later": focus mode as the owner wrote it, with preview, shown-in-focus and pinned panels.
- `app/src/workspace/mod.rs::on_layout_changed`: X on a running terminal already leaves the session running without a tab. X on an unsaved file closes it without asking.
- gpui-component 0.8.1 `dock/tab_panel.rs`: the tab's X calls `TabGroupContext::close` at once, with no way for Scryne to stop it. The tab itself has no right-click hook, but a panel can supply its own tab element, which can have a context menu.
- `app/src/workspace/mod.rs` key bindings: Ctrl+Shift+W closes a panel; Ctrl+Shift+F and Ctrl+Shift+O are free.

## Must Answer

### Topic: scope

#### Q1 - Which tab menu items beyond the five Close items and Keep open?
**Recommend:** Add **Split right** and **Split down** (the design has them, and `move_panel_to` already exists) and **End session** on a session's tab. Keep Close saved. Leave out Copy path and Reveal in Projects panel for now.
**If wrong:** Without End session, the only way to end a hidden agent is from inside it; extra items cost about an hour each.
> Decision: Accept recommendation

#### Q2 - Does End session ask first?
**Recommend:** Only while an agent is working or needs the owner, as the design decided. Closing never asks (R2.1); ending is a separate, explicit act.
**If wrong:** If it never asks, a misclick ends a working agent mid-turn and loses its turn.
> Decision: Accept recommendation.

#### Q3 - Do the design's Inbox and Projects panel X rules belong here?
**Recommend:** No. The Inbox's row list is not built yet, so its X rule has nothing to act on. The Projects panel's X can wait for the Inbox spec, which touches the same dock.
**If wrong:** This spec grows by about half a day.
> Decision: Accept recommendation

### Topic: focus mode

#### Q4 - Which areas does focus mode filter?
**Recommend:** The center and the bottom area. The left and right docks hold the Projects panel and the Inbox, which serve every project.
**If wrong:** Center only keeps every project's bottom terminals in view, so a busy bottom area stays busy. Pin solves the opposite case: a tunnel terminal from one project that you want everywhere.
> Decision: Accept recommendation

#### Q5 - What makes a project current?
**Recommend:** As R4.3 says: the project of the most recently focused session or file, or of any row clicked in the Projects panel. Focusing a pinned tab, or one that belongs to no project, leaves it unchanged.
**If wrong:** If only an explicit click on a project header switches, focus mode never surprises you, but Next attention and Quick open need their own rule to switch.
> Decision: Accept recommendation

#### Q6 - Which key toggles focus mode?
**Recommend:** Ctrl+Shift+O (Cmd on macOS), for "only this project". Ctrl+Shift+F is free too, but people expect it to mean Find in files, which `TODO.md` lists as an idea.
**If wrong:** Only a rebinding; any free Ctrl+Shift chord works.
> Decision: Accept recommendation

#### Q7 - Is focus mode per window or per project set?
**Recommend:** One toggle per workspace, saved with the layout. Pins are per tab, saved with the layout.
**If wrong:** Hardly matters while one window holds one workspace.
> Decision: Accept recomendation

## Useful Clarifications

#### Q8 - With unsaved files in a bulk close, does Cancel close the others?
**Recommend:** No; Cancel closes nothing (R2.4). One answer covers the whole action, so nothing changes behind your back.
**If wrong:** Closing the clean tabs and keeping the dirty ones is what Close saved is for.
> Decision: Accept recomendation

#### Q9 - Is there a setting to turn preview tabs off?
**Recommend:** Not in this spec. The design keeps it as the fallback if preview tabs prove wrong; it is about an hour later.
**If wrong:** No way out if single-click previews annoy you before then.
> Decision: Accept recommendation

#### Q10 - Does the preview tab live in the bottom area too?
**Recommend:** No. Only center groups have one (R1.1); a click always previews in the last focused center group, as files open today.
**If wrong:** A preview in the bottom area would need its own rule for which group a click lands in.
> Decision: Accept recomendation

## Notes for the plan

- R2.3 needs Scryne to stop a close: either Scryne draws the tab's X itself and turns off the kit's, or gpui-component gets a hook that can refuse a close. The plan picks one.
- The tab menu hangs on each panel's tab element. A right-click on the tab's padding, outside that element, may open nothing.
