// Focused experiments behind findings recorded in docs/trials/flexlayout-trial.md.
//
//   node scripts/experiments.mjs paste    Monaco: back-to-back paste commands, both input paths
//   node scripts/experiments.mjs redraw   Your default shell: does resizing a narrow split erase
//                                         output above a long, wrapping prompt?
//
// Run "npm run build" first. Uses trial-output/fixture (created by "npm run trial").

import { _electron as electron } from "playwright";
import path from "node:path";
import fs from "node:fs";

const ROOT = path.resolve(import.meta.dirname, "..");
const FIXTURE = path.join(ROOT, "trial-output", "fixture");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function launch(env = {}) {
  const userData = fs.mkdtempSync(path.join(ROOT, "trial-output", "exp-"));
  const args = process.env.TRIAL_VISIBLE ? [ROOT] : ["--ozone-platform=headless", "--ozone-override-screen-size=1600,1000", ROOT];
  const app = await electron.launch({ args, cwd: ROOT, env: { ...process.env, SCRYNE_TRIAL_USER_DATA: userData, SCRYNE_TRIAL_FIXTURE: FIXTURE, ...env } });
  const page = await app.firstWindow();
  await page.waitForFunction(() => window.__trial?.ready);
  await sleep(800);
  return { app, page, done: async () => (await app.close(), fs.rmSync(userData, { recursive: true, force: true })) };
}

async function paste() {
  const text = "git@example.com:team/service-dto.git";
  for (const editContext of ["", "0"]) {
    const { app, page, done } = await launch({ SCRYNE_TRIAL_EDIT_CONTEXT: editContext });
    const spec = await page.evaluate(() => window.__trial.root + "/repo-000/docs/service-spec.md");
    const count = () => page.evaluate(({ p, s }) => window.__trial.documentText(p).split(s).length - 1, { p: spec, s: text });
    await app.evaluate(({ clipboard }, t) => clipboard.writeText(t), text);
    for (const gap of [0, 4, 8, 16, 50]) {
      await page.locator(`.editor-body[data-path="${spec}"] .view-lines`).click();
      const before = await count();
      for (let i = 0; i < 20; i++) {
        await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.paste());
        if (gap) await sleep(gap);
      }
      await sleep(1500);
      console.log(`monaco input=${editContext === "0" ? "textarea" : "EditContext"} gap=${gap}ms: ${(await count()) - before}/20 pastes landed`);
    }
    await done();
  }
}

async function redraw() {
  const { page, done } = await launch();
  await page.evaluate(() => window.__trial.terminalFocus("agent-1"));
  await page.keyboard.type("echo MARK-$((40+2))-A1\n");
  await sleep(400);
  const has = () => page.evaluate(() => window.__trial.terminalText("agent-1").includes("MARK-42-A1"));
  const cols = () => page.evaluate(() => document.querySelector('[data-session="agent-1"] .xterm-rows')?.firstElementChild?.textContent.length);
  console.log("prompt:", JSON.stringify((await page.evaluate(() => window.__trial.terminalText("agent-1"))).split("\n")[0]));
  console.log("baseline marker present:", await has());
  const t = (fn) => page.evaluate(fn);
  await t(() => { const x = window.__trial; x.model().doAction(x.Actions.moveNode("tab-agent-1", "ts-work", x.DockLocation.RIGHT, -1, true)); });
  await sleep(400);
  console.log(`after narrow split (~${await cols()} cols): marker present:`, await has());
  await t(() => window.__trial.setAreaOpen(true));
  await sleep(400);
  console.log("after opening the bottom area (height change): marker present:", await has());
  const replay = await t(async () => (await window.scryne.pty.ensure({ id: "agent-1" })).replay);
  console.log("main-process replay still contains marker:", replay.includes("MARK-42-A1"));
  console.log("cursor-up + erase-line sequences after marker:", (replay.slice(replay.indexOf("MARK-42-A1")).match(/\x1b\[A\x1b\[K/g) || []).length);
  await done();
}

const mode = process.argv[2];
if (mode === "paste") await paste();
else if (mode === "redraw") await redraw();
else console.log("usage: node scripts/experiments.mjs paste|redraw");
