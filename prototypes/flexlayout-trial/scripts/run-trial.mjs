// Automated component trial. Drives the built app through Playwright's Electron
// support and records observed behavior to trial-output/results.json.
//
//   npm run trial                 headless (Chromium ozone headless backend)
//   TRIAL_VISIBLE=1 npm run trial  real window on the current display
//
// The checks are observations of this prototype on this machine, not proof of
// general library behavior. See docs/trials/flexlayout-trial.md for interpretation.

import { _electron as electron } from "playwright";
import path from "node:path";
import fs from "node:fs";
import os from "node:os";
import { execFileSync } from "node:child_process";

const ROOT = path.resolve(import.meta.dirname, "..");
const OUT = path.join(ROOT, "trial-output");
const FIXTURE = path.join(OUT, "fixture");
fs.mkdirSync(OUT, { recursive: true });
execFileSync("node", [path.join(ROOT, "scripts/make-fixture.mjs"), FIXTURE, "200", "5000"], { stdio: "inherit" });
const userData = fs.mkdtempSync(path.join(OUT, "userdata-"));
const visible = !!process.env.TRIAL_VISIBLE;

const results = [];
const metrics = {};
function check(id, name, pass, details) {
  results.push({ id, name, pass: !!pass, details });
  console.log(`${pass ? "PASS" : "FAIL"}  ${id}  ${name}${details !== undefined ? "  " + JSON.stringify(details).slice(0, 400) : ""}`);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function launch() {
  const args = visible ? [ROOT] : ["--ozone-platform=headless", "--ozone-override-screen-size=1600,1000", ROOT];
  const app = await electron.launch({ args, cwd: ROOT, env: { ...process.env, SCRYNE_TRIAL_USER_DATA: userData, SCRYNE_TRIAL_FIXTURE: FIXTURE, SCRYNE_TRIAL_NORC: "1" } });
  const page = await app.firstWindow();
  page.on("pageerror", (e) => console.log("pageerror:", e.message));
  page.on("console", (m) => m.type() === "error" && console.log("console.error:", m.text()));
  await page.waitForFunction(() => window.__trial?.ready, null, { timeout: 30000 });
  await sleep(800);
  return { app, page };
}

const T = (page, fn, arg) => page.evaluate(fn, arg);
const shot = (page, name) => page.screenshot({ path: path.join(OUT, `${name}.png`) });
async function waitFor(page, fn, arg, timeout = 5000) {
  const t0 = Date.now();
  try {
    await page.waitForFunction(fn, arg, { timeout, polling: 20 });
    return Date.now() - t0;
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------- Launch A
let { app, page } = await launch();
const fsRoot = await T(page, () => window.__trial.root);
const spec = `${fsRoot}/repo-000/docs/service-spec.md`;

// --- Startup filesystem work (Arborist is the selected left-border tab at startup)
const startStats = await T(page, () => window.__trial.fsStats());
const promptText = await T(page, () => window.__trial.terminalText("agent-1"));
check("term.short-prompt", "Trial shells use bash --norc with a short prompt", /\[agent-1\]/.test(promptText), { firstLine: promptText.split("\n")[0] });
metrics.startup = startStats;
check("tree.startup", "Startup lists only the fixture root, not the 200 repos", startStats.listCalls === 1, { listCalls: startStats.listCalls, entries: startStats.entriesReturned });

// --- Baseline state: terminal marker, dirty document, probe state
await T(page, () => window.__trial.terminalFocus("agent-1"));
await page.keyboard.type("echo MARK-$((40+2))-A1\n");
await waitFor(page, () => window.__trial.terminalText("agent-1")?.includes("MARK-42-A1"));
const baseTerms = Object.fromEntries((await T(page, () => window.__trial.terminals())).map((t) => [t.id, t.pid]));

await page.locator(`.editor-body[data-path="${spec}"] .view-lines`).click();
await page.keyboard.press("Control+End");
await page.keyboard.type("\n> Decision: trial edit MARK-DOC\n");
await page.keyboard.press("Control+Home");
await page.keyboard.press("ArrowDown");
await page.keyboard.press("ArrowDown"); // cursor at line 3 for the view-state check
const baseCursor = await T(page, (p) => window.__trial.editorCursor(p), spec);

await T(page, () => window.__trial.reveal("probe-1"));
await sleep(100);
for (let i = 0; i < 3; i++) await page.locator('[data-probe-id="probe-1"] button').click();
await page.locator('[data-probe-id="probe-1"] input').fill("probe-text");
await T(page, () => window.__trial.reveal("doc-spec"));

async function state(label) {
  const s = await T(
    page,
    ({ spec }) => ({
      terms: window.__trial.terminals(),
      a1: window.__trial.terminalText("agent-1")?.includes("MARK-42-A1"),
      docText: window.__trial.documentText(spec)?.includes("trial edit MARK-DOC"),
      doc: window.__trial.documents().find((d) => d.path === spec),
      probe: window.__trial.probe("probe-1"),
      mounts: window.__trial.mountCounts(),
    }),
    { spec },
  );
  s.label = label;
  s.pidsStable = s.terms.every((t) => baseTerms[t.id] === undefined || baseTerms[t.id] === t.pid);
  return s;
}
const base = await state("baseline");
check("baseline", "Baseline markers present", base.a1 && base.docText && base.doc?.dirty && base.doc?.canUndo && base.probe?.clicks === 3, {
  doc: base.doc,
  probe: base.probe,
  cursor: baseCursor,
});

// Each lifecycle step: act, then verify process/document/probe state and mount counts.
const steps = [];
async function lifecycle(id, name, act, { expectProbe = true } = {}) {
  const before = await T(page, () => window.__trial.mountCounts());
  await act();
  await sleep(250);
  const s = await state(id);
  const remounted = Object.entries(s.mounts)
    .filter(([k, v]) => (before[k]?.mounts ?? 0) !== v.mounts && (before[k]?.mounts ?? 0) > 0)
    .map(([k]) => k);
  steps.push({ id, name, remounted, probe: s.probe, pidsStable: s.pidsStable });
  const parts = { pidsStable: s.pidsStable, terminalMarker: s.a1, docEdit: s.docText, dirty: s.doc?.dirty, canUndo: s.doc?.canUndo };
  const ok = Object.values(parts).every(Boolean);
  check(`life.${id}`, `${name}: PTY pid unchanged, terminal + dirty doc + undo intact`, ok, ok ? { remounted } : { remounted, ...parts });
  if (expectProbe) check(`probe.${id}`, `${name}: component-local React state survived`, s.probe?.clicks === 3 && s.probe?.input === "probe-text", s.probe);
  return s;
}

const A = (fn, arg) => T(page, fn, arg);
await lifecycle("move-tabset", "Move terminal tab to another tabset", () =>
  A(() => { const t = window.__trial; t.model().doAction(t.Actions.moveNode("tab-agent-1", "ts-work", t.DockLocation.CENTER, -1, true)); }),
);
await lifecycle("split", "Split: move terminal to a new tabset right of work", () =>
  A(() => { const t = window.__trial; t.model().doAction(t.Actions.moveNode("tab-agent-1", "ts-work", t.DockLocation.RIGHT, -1, true)); }),
);
await lifecycle("into-area", "Move dirty document into the Utilities area (sublayout) while the area is hidden", () =>
  A(() => { const t = window.__trial; t.model().doAction(t.Actions.moveNode("doc-spec", "ts-util-a", t.DockLocation.CENTER, -1, true)); }),
);
const docParent = (await A(() => window.__trial.tabs().find((t) => t.id === "doc-spec"))).layoutId;
check("area.cross-layout-move", "Main layout → sublayout move accepted by the model", docParent === "utilities", { layoutId: docParent });
await lifecycle("area-open", "Reveal Utilities area", () => A(() => window.__trial.setAreaOpen(true)));
await shot(page, "area-open");
const docCursorInArea = await A((p) => window.__trial.editorCursor(p), spec);
check("doc.viewstate", "Document cursor restored after its panel moved", docCursorInArea?.lineNumber === baseCursor?.lineNumber, { before: baseCursor, after: docCursorInArea });
await lifecycle("area-close", "Collapse Utilities area", () => A(() => window.__trial.setAreaOpen(false)));
await lifecycle("area-reopen", "Re-open Utilities area", () => A(() => window.__trial.setAreaOpen(true)));
await lifecycle("to-border", "Move terminal into the left border", () =>
  A(() => { const t = window.__trial; t.model().doAction(t.Actions.moveNode("tab-agent-1", "border_left", t.DockLocation.CENTER, -1, true)); }),
);
await lifecycle("back-to-main", "Move terminal and document back to the main layout", () =>
  A(() => {
    const t = window.__trial;
    t.model().doAction(t.Actions.moveNode("tab-agent-1", "ts-agents", t.DockLocation.CENTER, 0, true));
    t.model().doAction(t.Actions.moveNode("doc-spec", "ts-work", t.DockLocation.CENTER, 0, true));
    t.model().doAction(t.Actions.selectTab("tree-arborist"));
  }),
);
await lifecycle("maximize", "Maximize and restore a tabset", async () => {
  await A(() => { const t = window.__trial; t.model().doAction(t.Actions.maximizeToggle("ts-agents")); });
  await sleep(150);
  await A(() => { const t = window.__trial; t.model().doAction(t.Actions.maximizeToggle("ts-agents")); });
});

// --- Attention in a hidden area reveals it without restarting the session
await A(() => window.__trial.setAreaOpen(false));
const hostPid = (await A(() => window.__trial.terminals())).find((t) => t.id === "host-shell")?.pid;
await A(() => window.scryne.pty.write("host-shell", "printf 'NEEDS_%s\\n' INPUT\n"));
const attnMs = await waitFor(page, () => window.__trial.attention().length > 0, null, 3000);
await sleep(200);
const areaBadge = await page.locator(".flexlayout__border_button .attn-badge").count();
await shot(page, "attention-hidden-area");
check("attn.badge-on-hidden-area", "Watcher match in a hidden area raises a badge on the area's border button", attnMs !== null && areaBadge > 0, { attnMs, areaBadge });
await A(() => window.__trial.nextAttention());
await sleep(250);
const hostTab = await A(() => window.__trial.tabs().find((t) => t.id === "tab-host-shell"));
const hostPidAfter = (await A(() => window.__trial.terminals())).find((t) => t.id === "host-shell")?.pid;
const hostText = await A(() => window.__trial.terminalText("host-shell"));
check("attn.reveal", "Next attention opens the area and shows the tab; same PTY, output intact", hostTab.visible && hostPid === hostPidAfter && hostText.includes("NEEDS_INPUT"), { visible: hostTab.visible, hostPid, hostPidAfter });
await A(() => window.__trial.setAreaOpen(false));

// --- Real pointer drag of a tab button onto another tabset
{
  const src = page.locator(".flexlayout__tab_button", { hasText: "agent-2 (bash)" }).first();
  const dst = page.locator(".flexlayout__tabset_content").first();
  const sb = await src.boundingBox();
  const db = await dst.boundingBox();
  const before = await A(() => window.__trial.tabs().find((t) => t.id === "tab-agent-2").parent);
  const pidBefore = (await A(() => window.__trial.terminals())).find((t) => t.id === "agent-2")?.pid;
  await page.mouse.move(sb.x + sb.width / 2, sb.y + sb.height / 2);
  await page.mouse.down();
  for (let i = 1; i <= 20; i++) await page.mouse.move(sb.x + ((db.x + db.width / 2 - sb.x) * i) / 20, sb.y + ((db.y + db.height / 2 - sb.y) * i) / 20);
  await sleep(150);
  await shot(page, "drag-in-progress");
  await page.mouse.up();
  await sleep(300);
  const after = await A(() => window.__trial.tabs().find((t) => t.id === "tab-agent-2").parent);
  const pid2 = (await A(() => window.__trial.terminals())).find((t) => t.id === "agent-2")?.pid;
  check("drag.pointer", "Pointer drag moves a terminal tab to another tabset; same PTY", before !== after && pidBefore === pid2, { before, after, pidBefore, pidAfter: pid2 });
}

// --- Rebuild the model from its JSON: a full layout restore inside the session
await lifecycle("rebuild", "Recreate model from JSON (new Layout instance)", async () => {
  await A(() => window.__trial.rebuild());
  await sleep(200);
  // Render-on-demand: hidden tabs of a new Layout mount only when shown.
  await A(() => { window.__trial.reveal("probe-1"); });
  await sleep(150);
  await A(() => { window.__trial.reveal("doc-spec"); });
}, { expectProbe: false });
const probeAfterRebuild = await A(() => window.__trial.probe("probe-1"));
check("probe.rebuild-lost", "Component-local React state is lost when the Layout is recreated (expected; state must live outside panels)", probeAfterRebuild?.clicks === 0 && probeAfterRebuild?.input === "", probeAfterRebuild);
const cursorAfterRebuild = await A((p) => window.__trial.editorCursor(p), spec);
check("doc.viewstate-rebuild", "Document cursor restored after layout rebuild", cursorAfterRebuild?.lineNumber === baseCursor?.lineNumber, { cursorAfterRebuild });

// --- Crowded tabset: overflow menu, duplicate names, picker
await A(() => window.__trial.addCrowdedTabs());
await sleep(400);
await shot(page, "crowded");
const overflowBtn = page.locator(".flexlayout__tabset", { has: page.locator(".flexlayout__tab_button", { hasText: "service-spec.md" }) }).locator(".flexlayout__tab_button_overflow");
const overflowCount = await overflowBtn.count();
let overflowItems = 0;
let overflowSelected = null;
if (overflowCount) {
  await overflowBtn.first().click();
  await sleep(200);
  await shot(page, "overflow-menu");
  const items = page.locator(".flexlayout__popup_menu_item");
  overflowItems = await items.count();
  const target = items.filter({ hasText: "README.md" }).last();
  await target.click();
  await sleep(200);
  overflowSelected = await A(() => window.__trial.tabs().filter((t) => t.parent === "ts-work" && t.selected).map((t) => t.name));
}
check("tabs.overflow", "Crowded tabset exposes an overflow menu that selects a hidden tab", overflowCount > 0 && overflowItems > 0 && overflowSelected?.[0] === "README.md", { overflowCount, overflowItems, overflowSelected });
const repoLabels = await page.locator(".flexlayout__tab_button .tab-repo").count();
check("tabs.duplicate-labels", "Duplicate README.md tabs show a repository label", repoLabels >= 2, { repoLabels });

await page.keyboard.press("Control+k");
await page.locator(".picker input").fill("readme repo-033");
await page.keyboard.press("Enter");
await sleep(200);
const picked = await A(() => window.__trial.tabs().find((t) => t.selected && t.parent === "ts-work"));
const pickedPath = await A((id) => window.__trial.model().getNodeById(id).getConfig()?.path, picked?.id);
check("picker.select", "Picker query 'readme repo-033' focuses that README tab", pickedPath?.includes("repo-033/README.md"), { pickedPath });

await T(page, () => { const t = window.__trial; t.model().doAction(t.Actions.selectTab("tab-tunnel")); });
await page.keyboard.press("Control+k");
await page.locator(".picker input").fill("tunnel");
await page.keyboard.press("Enter");
await sleep(200);
const tunnelTab = await A(() => window.__trial.tabs().find((t) => t.id === "tab-tunnel"));
check("picker.hidden-area", "Picker reveals a tab inside a collapsed area", tunnelTab.visible, tunnelTab);

// One file, one panel: activating an already-open file focuses it
const tabCountBefore = (await A(() => window.__trial.tabs())).length;
const openedId = await A((p) => window.__trial.openFile(p), spec);
const tabCountAfter = (await A(() => window.__trial.tabs())).length;
check("doc.single-panel", "Opening an already-open file focuses its panel instead of duplicating it", openedId === "doc-spec" && tabCountAfter === tabCountBefore, { openedId, tabCountBefore, tabCountAfter });

// ---------------------------------------------------------------- Trees
async function treeTrial(name, tabId) {
  const m = {};
  await A((id) => window.__trial.reveal(id), tabId);
  await sleep(400);
  const box = page.locator(`[data-tree="${name}"]`);
  await A(() => window.__trial.fsResetStats());

  // Expand a 5000-entry directory.
  await A(({ name, root }) => window.__trial.explorers[name].expand(`${root}/repo-007`), { name, root: fsRoot });
  await sleep(100);
  const t0 = Date.now();
  await A(({ name, root }) => window.__trial.explorers[name].expand(`${root}/repo-007/generated`), { name, root: fsRoot });
  const bigMs = await waitFor(page, ({ name }) => window.__trial.explorers[name].visibleItemCount() > 5000, { name }, 10000);
  m.bigDirExpandMs = bigMs === null ? null : Date.now() - t0;
  m.visibleItems = await A((n) => window.__trial.explorers[n].visibleItemCount(), name);
  m.domRows = await A((n) => window.__trial.explorers[n].domRowCount(), name);
  m.listCallsForBigDir = (await A(() => window.__trial.fsStats())).listCalls;
  check(`tree.${name}.virtualized`, `${name}: 5000-entry directory renders a bounded number of DOM rows`, m.visibleItems > 5000 && m.domRows < 200, m);

  // Scroll to the end of the expanded list.
  frameReset();
  const s0 = Date.now();
  const lastGen = `${fsRoot}/repo-007/generated/Generated04999.java`;
  m.lastGeneratedIndex = await A(({ name, p }) => {
    const idx = window.__trial.explorers[name].indexOf(p);
    const el = document.querySelector(`[data-tree="${name}"]`);
    const sc = [el, ...el.querySelectorAll("*")].find((e) => e.scrollHeight > e.clientHeight + 10);
    sc.scrollTop = idx * 22 - 100;
    return idx;
  }, { name, p: lastGen });
  const lastVisible = await waitFor(page, ({ name }) => !!document.querySelector(`[data-tree="${name}"] [data-row-id$="Generated04999.java"]`), { name }, 5000);
  m.scrollToEndMs = lastVisible === null ? null : Date.now() - s0;
  if (lastVisible === null)
    m.scrollDebug = await A((name) => {
      const el = document.querySelector(`[data-tree="${name}"]`);
      const sc = [el, ...el.querySelectorAll("*")].find((e) => e.scrollHeight > e.clientHeight + 10);
      const rows = [...el.querySelectorAll("[role=treeitem]")];
      return { scrollTop: sc?.scrollTop, scrollHeight: sc?.scrollHeight, first: rows[0]?.getAttribute("data-row-id")?.split("/").slice(-2).join("/"), last: rows.at(-1)?.getAttribute("data-row-id")?.split("/").slice(-2).join("/"), n: rows.length };
    }, name);
  m.scrollMaxFrameGapMs = await A(() => window.__trial.frameStats.maxGapMs);
  check(`tree.${name}.scroll`, `${name}: scrolling ~5000 rows down renders the target row`, lastVisible !== null, { scrollToEndMs: m.scrollToEndMs, frameGap: m.scrollMaxFrameGapMs, index: m.lastGeneratedIndex, debug: m.scrollDebug });

  // Reveal an unloaded file: only its ancestry should be listed.
  await A(() => window.__trial.fsResetStats());
  const target = `${fsRoot}/repo-150/src/main/java/App.java`;
  await A(({ name, target }) => window.__trial.explorers[name].reveal(target), { name, target });
  const revealMs = await waitFor(page, ({ name, target }) => !!document.querySelector(`[data-tree="${name}"] [data-row-id="${target}"]`), { name, target }, 5000);
  const rs = await A(() => window.__trial.fsStats());
  m.revealListCalls = rs.listCalls;
  m.revealDirs = Object.keys(rs.byDir);
  const sel = await A(({ name, target }) => document.querySelector(`[data-tree="${name}"] [data-row-id="${target}"]`)?.className ?? "", { name, target });
  check(`tree.${name}.reveal`, `${name}: reveal loads only the 4 ancestor directories and selects the file`, revealMs !== null && rs.listCalls === 4 && sel.includes("selected"), { listCalls: rs.listCalls, dirs: m.revealDirs, selected: sel.includes("selected") });

  // External change in a loaded, visible directory.
  const newFile = path.join(FIXTURE, "repo-150/src/main/java", `External${name}.java`);
  fs.writeFileSync(newFile, "");
  const addMs = await waitFor(page, ({ name, p }) => !!document.querySelector(`[data-tree="${name}"] [data-row-id="${p}"]`), { name, p: newFile }, 4000);
  fs.renameSync(newFile, newFile.replace(".java", "Renamed.java"));
  const renameMs = await waitFor(page, ({ name, p }) => !!document.querySelector(`[data-tree="${name}"] [data-row-id="${p}"]`), { name, p: newFile.replace(".java", "Renamed.java") }, 4000);
  fs.rmSync(newFile.replace(".java", "Renamed.java"));
  const delMs = await waitFor(page, ({ name, p }) => !document.querySelector(`[data-tree="${name}"] [data-row-id="${p}"]`), { name, p: newFile.replace(".java", "Renamed.java") }, 4000);
  const stillSelected = await A(({ name, target }) => document.querySelector(`[data-tree="${name}"] [data-row-id="${target}"]`)?.className.includes("selected") ?? false, { name, target });
  m.external = { addMs, renameMs, delMs, selectionKept: stillSelected };
  check(`tree.${name}.external`, `${name}: external add/rename/delete appear and selection is kept`, addMs !== null && renameMs !== null && delMs !== null && stillSelected, m.external);

  // Keyboard: focus first row, move down twice, expand.
  await box.locator("[role=treeitem]").first().click();
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  const beforeKb = await A((n) => window.__trial.explorers[n].visibleItemCount(), name);
  await page.keyboard.press("ArrowRight");
  await waitFor(page, ({ name, n }) => window.__trial.explorers[name].visibleItemCount() > n, { name, n: beforeKb }, 3000);
  const afterKb = await A((n) => window.__trial.explorers[n].visibleItemCount(), name);
  const focusedId = await A((n) => window.__trial.explorers[n].focusedId(), name);
  const focusedRowShownMs = await waitFor(page, ({ n, id }) => !!document.querySelector(`[data-tree="${n}"] .tree-row.focused[data-row-id="${id}"]`), { n: name, id: focusedId }, 2000);
  m.keyboard = { focusedId: focusedId?.split("/").pop(), expandedBy: afterKb - beforeKb, focusedRowShownMs };
  check(`tree.${name}.keyboard`, `${name}: Home, ↓↓, → focuses repo-002 and expands it`, focusedId?.endsWith("repo-002") && afterKb > beforeKb && focusedRowShownMs !== null, m.keyboard);
  const roles = await A((n) => {
    const el = document.querySelector(`[data-tree="${n}"]`);
    const tree = el.matches("[role=tree]") ? el : el.querySelector("[role=tree]");
    const item = el.querySelector("[role=treeitem]");
    return { tree: !!tree, ariaExpanded: item?.getAttribute("aria-expanded"), ariaLevel: item?.getAttribute("aria-level"), ariaSelected: item?.getAttribute("aria-selected") };
  }, name);
  m.aria = roles;
  check(`tree.${name}.aria`, `${name}: tree/treeitem roles with aria-level/expanded present`, roles.tree && roles.ariaLevel !== null && roles.ariaExpanded !== null, roles);

  // Activation opens via the one-file-one-panel path.
  const before = (await A(() => window.__trial.tabs())).length;
  await A(({ name, target }) => window.__trial.explorers[name].reveal(target), { name, target: spec });
  await waitFor(page, ({ name, p }) => !!document.querySelector(`[data-tree="${name}"] [data-row-id="${p}"]`), { name, p: spec }, 3000);
  await box.locator(`[data-row-id="${spec}"]`).dblclick();
  await sleep(200);
  await box.locator(`[data-row-id="${spec}"]`).click();
  await page.keyboard.press("Enter");
  await sleep(300);
  const after = (await A(() => window.__trial.tabs())).length;
  const specSelected = await A(() => window.__trial.tabs().find((t) => t.id === "doc-spec")?.selected);
  check(`tree.${name}.activate`, `${name}: activating an open file focuses the existing panel`, after === before && specSelected, { before, after, specSelected });

  // Hide the tree panel and show it again: expansion and load cache survive.
  const vis = await A((n) => window.__trial.explorers[n].visibleItemCount(), name);
  await A(() => window.__trial.reveal("tab-agent-2"));
  await A(() => { const t = window.__trial; t.model().doAction(t.Actions.selectTab(t.model().getNodeById("tree-arborist").isSelected() ? "tree-headless" : "tree-arborist")); });
  await sleep(200);
  await A(() => window.__trial.fsResetStats());
  await A((id) => window.__trial.reveal(id), tabId);
  await sleep(400);
  const vis2 = await A((n) => window.__trial.explorers[n].visibleItemCount(), name);
  const reloads = (await A(() => window.__trial.fsStats())).listCalls;
  const mounts = (await A(() => window.__trial.mountCounts()))[`panel:${tabId}`];
  m.hideShow = { visibleBefore: vis, visibleAfter: vis2, listCallsOnReshow: reloads, mounts };
  check(`tree.${name}.hide-show`, `${name}: switching away and back keeps expansion without relisting`, vis === vis2 && reloads === 0, m.hideShow);
  metrics[`tree_${name}`] = m;
}
const frameReset = () => T(page, () => window.__trial.frameStats.reset());

const headlessStartup = await (async () => {
  await A(() => window.__trial.fsResetStats());
  await A(() => window.__trial.reveal("tree-headless"));
  await sleep(600);
  return (await A(() => window.__trial.fsStats())).listCalls;
})();
check("tree.headless.startup", "Headless Tree first display lists only the root", headlessStartup === 1, { listCalls: headlessStartup });
await treeTrial("arborist", "tree-arborist");
await treeTrial("headless", "tree-headless");
await shot(page, "trees");

// ---------------------------------------------------------------- Renderer reload
await A(() => window.__trial.reveal("tab-agent-1"));
await sleep(600); // allow the debounced layout save
const tabsBeforeReload = (await A(() => window.__trial.tabs())).map((t) => `${t.id}@${t.parent}`).sort();
const crowdedCount = tabsBeforeReload.length;
await page.reload();
await page.waitForFunction(() => window.__trial?.ready, null, { timeout: 30000 });
await sleep(1000);
const tabsAfterReload = (await A(() => window.__trial.tabs())).map((t) => `${t.id}@${t.parent}`).sort();
check("restore.reload-structure", "Renderer reload restores the saved layout structure", JSON.stringify(tabsBeforeReload) === JSON.stringify(tabsAfterReload), { tabs: crowdedCount });
const replayMs = await waitFor(page, () => window.__trial.terminalText("agent-1")?.includes("MARK-42-A1"), null, 8000);
metrics.reloadReplayMs = replayMs;
const termsAfterReload = await A(() => window.__trial.terminals());
const a1 = termsAfterReload.find((t) => t.id === "agent-1");
const a1Text = await A(() => window.__trial.terminalText("agent-1"));
check("restore.reload-pty", "After renderer reload the terminal reattaches to the same live PTY and replays output", a1?.pid === baseTerms["agent-1"] && a1?.createdPty === false && a1Text?.includes("MARK-42-A1"), {
  pid: a1?.pid,
  createdPty: a1?.createdPty,
  replayMs,
  text: replayMs === null ? a1Text?.replace(/\n+/g, "⏎").slice(0, 300) : undefined,
  mainReplay: replayMs === null ? await A(async () => { const r = await window.scryne.pty.ensure({ id: "agent-1" }); return { len: r.replay.length, hasMarker: r.replay.includes("MARK-42-A1"), tail: JSON.stringify(r.replay.slice(-300)) }; }) : undefined,
});
const docAfterReload = await A((p) => window.__trial.documentText(p), spec);
check("restore.reload-dirty-doc", "Unsaved document edits survive a renderer reload (not implemented: expected FAIL)", docAfterReload?.includes("MARK-DOC"), { hasEdit: docAfterReload?.includes("MARK-DOC") ?? null });
await app.close();

// ---------------------------------------------------------------- Launch B (restart)
({ app, page } = await launch());
const tabsAfterRestart = (await A(() => window.__trial.tabs())).map((t) => `${t.id}@${t.parent}`).sort();
check("restore.restart-structure", "Application restart restores the saved layout structure", JSON.stringify(tabsBeforeReload) === JSON.stringify(tabsAfterRestart));
const restartTerm = (await A(() => window.__trial.terminals())).find((t) => t.id === "agent-1");
check("restore.restart-pty-new", "After restart the terminal is a new process (persisted tab ≠ persisted process)", restartTerm && restartTerm.pid !== baseTerms["agent-1"] && restartTerm.createdPty, restartTerm);
await A(() => { const t = window.__trial; t.model().doAction(t.Actions.selectTab("doc-spec")); });
await sleep(400);

// --- Short repeated paste (the reported VS Code hang involved a short clone path)
// Playwright's injected Ctrl+V does not reach Electron's native Edit-menu accelerator,
// so this invokes webContents.paste(), the command that menu role performs.
const paste = () => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.paste());
const clonePath = "git@example.com:team/service-dto.git";
await app.evaluate(({ clipboard }, text) => clipboard.writeText(text), clonePath);
await T(page, () => window.__trial.terminalFocus("agent-1"));
await sleep(300);
await frameReset();
const p0 = Date.now();
for (let i = 0; i < 50; i++) await paste();
const termPasteMs = Date.now() - p0;
const pasted = await waitFor(page, ({ s }) => (window.__trial.terminalText("agent-1").replace(/\n/g, "").split(s).length - 1) >= 50, { s: clonePath }, 5000);
const termPasteCount = await A((s) => window.__trial.terminalText("agent-1").replace(/\n/g, "").split(s).length - 1, clonePath);
const termPasteGap = await A(() => window.__trial.frameStats.maxGapMs);
await page.keyboard.press("Control+c");
metrics.paste = { terminal: { presses: 50, totalMs: termPasteMs, maxFrameGapMs: termPasteGap, occurrences: termPasteCount } };
check("paste.terminal-short", "50 short clone-path pastes reach the shell prompt intact", pasted !== null && termPasteCount === 50, metrics.paste.terminal);

await page.locator(`.editor-body[data-path="${spec}"] .view-lines`).click();
await page.keyboard.press("Control+End");
await frameReset();
// Monaco dropped back-to-back paste commands issued <16 ms apart (see probe experiment);
// space them like fast human repeats instead.
const e0 = Date.now();
for (let i = 0; i < 50; i++) {
  await paste();
  await sleep(16);
}
const edPasteMs = Date.now() - e0;
await waitFor(page, ({ p, s }) => window.__trial.documentText(p).split(s).length - 1 >= 50, { p: spec, s: clonePath }, 5000);
const edCount = await A(({ p, s }) => window.__trial.documentText(p).split(s).length - 1, { p: spec, s: clonePath });
metrics.paste.editor = { presses: 50, totalMs: edPasteMs, maxFrameGapMs: await A(() => window.__trial.frameStats.maxGapMs), occurrences: edCount };
check("paste.editor-short", "50 short clone-path pastes into Monaco", edCount === 50, metrics.paste.editor);

// Large multiline paste into Monaco and into `cat` (so the shell does not execute it).
const big = Array.from({ length: 2000 }, (_, i) => `line ${i} ${"x".repeat(60)}`).join("\n");
await app.evaluate(({ clipboard }, text) => clipboard.writeText(text), big);
await frameReset();
const b0 = Date.now();
await paste();
await waitFor(page, ({ p }) => window.__trial.documentText(p).includes("line 1999 "), { p: spec }, 5000);
metrics.paste.editorLarge = { lines: 2000, ms: Date.now() - b0, maxFrameGapMs: await A(() => window.__trial.frameStats.maxGapMs) };
await T(page, () => window.__trial.terminalFocus("agent-1"));
await page.keyboard.type("wc -l\n");
await sleep(300);
await frameReset();
const c0 = Date.now();
await paste();
await page.keyboard.press("Enter");
await page.keyboard.press("Control+d");
const wcDone = await waitFor(page, () => /^\s*2000\s*$/m.test(window.__trial.terminalText("agent-1")), null, 8000);
metrics.paste.terminalLarge = { lines: 2000, ms: wcDone === null ? null : Date.now() - c0, maxFrameGapMs: await A(() => window.__trial.frameStats.maxGapMs) };
check("paste.large", "2000-line paste into Monaco and into `wc -l` in the terminal", wcDone !== null, metrics.paste);

// --- Output flood in a background terminal while typing in a document
await T(page, () => window.__trial.terminals());
await A(() => window.scryne.pty.write("agent-2", "seq 1 300000\n"));
await page.locator(`.editor-body[data-path="${spec}"] .view-lines`).click();
await frameReset();
const f0 = Date.now();
await page.keyboard.type("typing-during-flood ".repeat(10));
const typeMs = Date.now() - f0;
const floodDone = await waitFor(page, () => window.__trial.terminalText("agent-2")?.includes("300000"), null, 30000);
metrics.flood = { lines: 300000, typing200CharsMs: typeMs, maxFrameGapMs: await A(() => window.__trial.frameStats.maxGapMs), floodVisibleMs: floodDone };
const typed = await A((p) => window.__trial.documentText(p).split("typing-during-flood").length - 1, spec);
check("flood.typing", "Typing into Monaco while a background terminal prints 300k lines", typed === 10 && floodDone !== null, metrics.flood);
await shot(page, "after-paste-and-flood");
await app.close();

// ---------------------------------------------------------------- Summary
const env = {
  date: new Date().toISOString(),
  platform: `${os.platform()} ${os.release()}`,
  node: process.version,
  mode: visible ? "visible window" : "headless (ozone headless)",
};
const versions = Object.fromEntries(
  ["electron", "flexlayout-react", "react", "@xterm/xterm", "node-pty", "monaco-editor", "react-arborist", "@headless-tree/core", "@headless-tree/react", "@tanstack/react-virtual"].map((p) => [
    p,
    JSON.parse(fs.readFileSync(path.join(ROOT, "node_modules", p, "package.json"), "utf8")).version,
  ]),
);
fs.writeFileSync(path.join(OUT, "results.json"), JSON.stringify({ env, versions, results, steps, metrics }, null, 2));
const failed = results.filter((r) => !r.pass);
console.log(`\n${results.length - failed.length}/${results.length} checks passed. Results: ${path.join(OUT, "results.json")}`);
fs.rmSync(userData, { recursive: true, force: true });
