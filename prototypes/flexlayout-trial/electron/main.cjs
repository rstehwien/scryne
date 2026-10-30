// Main process for the FlexLayout component trial.
//
// Terminal processes, filesystem enumeration, and layout persistence live here so
// that their lifetime is independent of any renderer panel. The renderer can move,
// hide, remount, or reload panels and reattach to the same PTY by session id.

const { app, BrowserWindow, ipcMain, Menu } = require("electron");
const path = require("node:path");
const fs = require("node:fs");
const os = require("node:os");
const pty = require("node-pty");

const ROOT = path.resolve(__dirname, "..");
const FIXTURE_ROOT = path.resolve(process.env.SCRYNE_TRIAL_FIXTURE || path.join(ROOT, ".fixture"));
if (process.env.SCRYNE_TRIAL_USER_DATA) app.setPath("userData", path.resolve(process.env.SCRYNE_TRIAL_USER_DATA));
const LAYOUT_FILE = () => path.join(app.getPath("userData"), "trial-layout.json");

// Bounded replay so a reloaded renderer can show recent output of a still-running PTY.
const REPLAY_LIMIT = 256 * 1024;
// Coalesce PTY output per session before crossing IPC.
const FLUSH_MS = 8;

/** @type {Map<string, {proc: import('node-pty').IPty, replay: string, pending: string, timer: NodeJS.Timeout|null, exit: null|{exitCode:number, signal?:number}, createdAt: number}>} */
const sessions = new Map();
let win = null;

function send(channel, ...args) {
  if (win && !win.isDestroyed()) win.webContents.send(channel, ...args);
}

function flush(id) {
  const s = sessions.get(id);
  if (!s) return;
  s.timer = null;
  if (!s.pending) return;
  const chunk = s.pending;
  s.pending = "";
  send("pty:data", id, chunk);
}

ipcMain.handle("pty:ensure", (_e, opts) => {
  const existing = sessions.get(opts.id);
  if (existing) {
    return { id: opts.id, pid: existing.proc.pid, created: false, replay: existing.replay, exit: existing.exit };
  }
  const shell = opts.command || process.env.SHELL || (os.platform() === "win32" ? "powershell.exe" : "bash");
  // The automated trial uses a plain bash with a short prompt: a long prompt that wraps in a
  // narrow split is redrawn by readline on every resize and can erase lines above it.
  const args = process.env.SCRYNE_TRIAL_NORC ? ["--norc", "--noprofile"] : opts.args || [];
  const proc = pty.spawn(process.env.SCRYNE_TRIAL_NORC ? "bash" : shell, args, {
    name: "xterm-256color",
    cols: opts.cols || 80,
    rows: opts.rows || 24,
    cwd: opts.cwd || FIXTURE_ROOT,
    env: { ...process.env, SCRYNE_SESSION_ID: opts.id, PS1: `[${opts.id}] \\W$ ` },
  });
  const s = { proc, replay: "", pending: "", timer: null, exit: null, createdAt: Date.now() };
  sessions.set(opts.id, s);
  proc.onData((d) => {
    s.replay = (s.replay + d).slice(-REPLAY_LIMIT);
    s.pending += d;
    if (!s.timer) s.timer = setTimeout(() => flush(opts.id), FLUSH_MS);
  });
  proc.onExit((ev) => {
    flush(opts.id);
    s.exit = ev;
    send("pty:exit", opts.id, ev);
  });
  return { id: opts.id, pid: proc.pid, created: true, replay: "", exit: null };
});

ipcMain.on("pty:write", (_e, id, data) => sessions.get(id)?.proc.write(data));
ipcMain.on("pty:resize", (_e, id, cols, rows) => {
  const s = sessions.get(id);
  if (s && !s.exit && cols > 0 && rows > 0) s.proc.resize(cols, rows);
});
ipcMain.handle("pty:list", () =>
  [...sessions.entries()].map(([id, s]) => ({ id, pid: s.proc.pid, exited: !!s.exit, createdAt: s.createdAt })),
);

// ---- Filesystem: on-demand enumeration with request accounting ----

const fsStats = { listCalls: 0, entriesReturned: 0, byDir: {}, watchers: 0 };
const watchers = new Map();

function rel(p) {
  return path.relative(FIXTURE_ROOT, p) || ".";
}

function insideFixture(p) {
  const r = path.relative(FIXTURE_ROOT, p);
  return !r.startsWith("..") && !path.isAbsolute(r);
}

ipcMain.handle("fs:root", () => FIXTURE_ROOT);

ipcMain.handle("fs:list", async (_e, dir) => {
  const abs = path.resolve(dir);
  if (!insideFixture(abs)) throw new Error(`outside trial fixture: ${dir}`);
  fsStats.listCalls++;
  fsStats.byDir[rel(abs)] = (fsStats.byDir[rel(abs)] || 0) + 1;
  const dirents = await fs.promises.readdir(abs, { withFileTypes: true });
  const entries = dirents
    .filter((d) => d.name !== ".git")
    .map((d) => ({ name: d.name, path: path.join(abs, d.name), isDir: d.isDirectory() }))
    .sort((a, b) => (a.isDir === b.isDir ? a.name.localeCompare(b.name) : a.isDir ? -1 : 1));
  fsStats.entriesReturned += entries.length;
  return entries;
});

ipcMain.handle("fs:read", async (_e, file) => {
  const abs = path.resolve(file);
  if (!insideFixture(abs)) throw new Error(`outside trial fixture: ${file}`);
  return fs.promises.readFile(abs, "utf8");
});

// Non-recursive watch of directories a tree has actually loaded. Bounded for the trial.
const MAX_WATCHERS = 256;
ipcMain.handle("fs:watch", (_e, dir) => {
  const abs = path.resolve(dir);
  if (!insideFixture(abs) || watchers.has(abs) || watchers.size >= MAX_WATCHERS) return watchers.has(abs);
  try {
    let t = null;
    const w = fs.watch(abs, () => {
      clearTimeout(t);
      t = setTimeout(() => send("fs:changed", abs), 50);
    });
    watchers.set(abs, w);
    fsStats.watchers = watchers.size;
    return true;
  } catch {
    return false;
  }
});

ipcMain.handle("fs:stats", () => JSON.parse(JSON.stringify(fsStats)));
ipcMain.handle("fs:resetStats", () => {
  fsStats.listCalls = 0;
  fsStats.entriesReturned = 0;
  fsStats.byDir = {};
});

// ---- Layout persistence ----

ipcMain.handle("layout:load", async () => {
  try {
    return JSON.parse(await fs.promises.readFile(LAYOUT_FILE(), "utf8"));
  } catch {
    return null;
  }
});
ipcMain.handle("layout:save", async (_e, json) => {
  await fs.promises.mkdir(path.dirname(LAYOUT_FILE()), { recursive: true });
  const tmp = LAYOUT_FILE() + ".tmp";
  await fs.promises.writeFile(tmp, JSON.stringify(json, null, 2));
  await fs.promises.rename(tmp, LAYOUT_FILE());
  return LAYOUT_FILE();
});
ipcMain.handle("layout:clear", async () => fs.promises.rm(LAYOUT_FILE(), { force: true }));

// ---- Window ----

function createWindow() {
  win = new BrowserWindow({
    width: 1500,
    height: 950,
    title: "Scryne FlexLayout trial",
    webPreferences: {
      preload: path.join(__dirname, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });
  // Trial switch: SCRYNE_TRIAL_EDIT_CONTEXT=0 makes Monaco use its textarea input path.
  win.loadFile(path.join(ROOT, "dist", "index.html"), { query: { editContext: process.env.SCRYNE_TRIAL_EDIT_CONTEXT ?? "" } });
}

app.whenReady().then(() => {
  // Keep a standard Edit menu so Ctrl/Cmd+C/V reach xterm and Monaco as native clipboard events.
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      ...(process.platform === "darwin" ? [{ role: "appMenu" }] : []),
      { role: "editMenu" },
      { role: "viewMenu" },
    ]),
  );
  if (!fs.existsSync(FIXTURE_ROOT)) {
    console.error(`Fixture not found at ${FIXTURE_ROOT}. Run "npm run fixture" first.`);
  }
  createWindow();
});

app.on("window-all-closed", () => {
  for (const s of sessions.values()) if (!s.exit) s.proc.kill();
  for (const w of watchers.values()) w.close();
  app.quit();
});
