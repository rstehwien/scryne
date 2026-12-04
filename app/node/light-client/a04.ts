// Scenario A04: a light client run against a live scryned.
// This client was written from docs/scryned-protocol.md alone, by an author
// who saw no other part of the repository (013 Phase 15). Keep it that way:
// change it only for what the protocol reference says.
import { appendFileSync, mkdirSync, readFileSync, readdirSync, unlinkSync, writeFileSync } from "node:fs";
import {
  Connection,
  fileReadWhole,
  fileRef,
  fileStat,
  lightSave,
  newId,
  PendingStore,
  RpcError,
  sha256Hex,
  sleep,
  StateView,
  TerminalView,
  waitUntil,
} from "./scryne.ts";
import type { ClientIdentity, FileVersion, Location, Obj, Operation, Row, Run } from "./scryne.ts";

// Where the observations and pending-save records go.
const HERE = env("A04_OUT");
const OBS = `${HERE}/observations.jsonl`;

function env(name: string): string {
  const v = process.env[name];
  if (!v) {
    process.stderr.write(`missing environment variable ${name}\n`);
    process.exit(2);
  }
  return v;
}

const URL_ = env("SCRYNE_URL");
const WORKSPACE = env("SCRYNE_WORKSPACE");
const TOKEN_FILE = env("SCRYNE_TOKEN_FILE");
const ROOT = env("SCRYNE_ROOT");

const log = (m: string): void => {
  process.stderr.write(`[${new Date().toISOString()}] ${m}\n`);
};

writeFileSync(OBS, "");
function obs(o: Obj): void {
  const line = JSON.stringify(o);
  process.stdout.write(`${line}\n`);
  appendFileSync(OBS, `${line}\n`);
}
function failed(step: string, e: unknown): void {
  const msg = e instanceof Error ? e.message : String(e);
  log(`step ${step} failed: ${e instanceof Error ? (e.stack ?? msg) : msg}`);
  obs({ step, failed: msg });
}

const secret = readFileSync(TOKEN_FILE, "utf8").trim();
const identity: ClientIdentity = { installationId: newId(), instanceId: newId(), name: "a04-ts", version: "0.1", kind: "cli" };
const store = new PendingStore(`${HERE}/pending-saves`, { writeFileSync, readFileSync, readdirSync, unlinkSync, mkdirSync });
const KINDS = ["project", "root", "session", "attention"];
const enc = new TextEncoder();
const dec = new TextDecoder();

function screenLine(phase: string, t: TerminalView): Obj {
  const s = t.screen;
  if (!s) throw new Error("no reconstructed screen");
  const active = s.active === "alternate" ? s.alternate : s.primary;
  const row0 = active[0];
  const runs0 = (row0 ? row0.runs : []).map((r: Run) => ({
    text: r.text ?? null,
    n: r.n,
    width: r.width ?? null,
    fg: r.fg ?? null,
    bg: r.bg ?? null,
    flags: r.flags ?? null,
  }));
  return {
    step: "screen",
    phase,
    rows: t.rows(),
    cursor: { row: s.cursor.row, col: s.cursor.col },
    title: s.title,
    active: s.active,
    runs0,
  };
}

function rowsContaining(t: TerminalView, text: string): number {
  return t.rows().filter((r) => r.includes(text)).length;
}

async function connect(): Promise<{ conn: Connection; init: Obj }> {
  const conn = await Connection.open(URL_, log);
  const init = await conn.initialize(WORKSPACE, secret, identity);
  log(`initialized: connection ${init.connectionId}, daemon ${init.daemonVersion}, capabilities ${JSON.stringify(init.capabilities)}`);
  return { conn, init: init as unknown as Obj };
}

function findRoot(state: StateView): Row | undefined {
  return state.ofKind("root").find((r) => r.value.displayPath === ROOT);
}

/** The light profile: look up every recorded pending save before touching its file. */
async function reconcilePending(conn: Connection): Promise<void> {
  for (const rec of store.all()) {
    const op = await conn.operationGet(rec.operationId);
    log(`pending save ${rec.operationId}: ${op ? `${op.state}/${op.disposition}` : "no record"}`);
    if (op && op.state !== "unknown" && op.state !== "accepted" && op.state !== "running") {
      store.remove(rec.operationId);
      continue;
    }
    if (!op || op.state === "unknown") {
      try {
        const { version } = await fileStat(conn, rec.target);
        log(`reconciled pending save ${rec.operationId}: file ${version.sha256 === rec.sha256 ? "matches" : "differs from"} submitted bytes`);
      } catch (e) {
        log(`reconcile stat failed: ${(e as Error).message}`);
      }
      store.remove(rec.operationId);
    }
  }
}

async function main(): Promise<void> {
  let conn: Connection | null = null;
  let init: Obj | null = null;
  let state: StateView | null = null;
  let root: Row | undefined;
  let sessionId: string | null = null;
  let term: TerminalView | null = null;
  let observed: FileVersion | null = null;
  let saveOpId: string | null = null;

  // 1. initialize
  try {
    ({ conn, init } = await connect());
    obs({
      step: "initialize",
      version: init.version,
      workspaceId: init.workspaceId,
      incarnation: init.incarnation,
      connectionId: init.connectionId,
      platform: init.platform,
      state: init.state,
      limitKeys: Object.keys((init.limits ?? {}) as Obj).length,
    });
  } catch (e) {
    failed("initialize", e);
    return;
  }

  // 2. sync
  try {
    state = await StateView.sync(conn, KINDS);
    root = findRoot(state);
    obs({
      step: "sync",
      sequence: state.snapshotSequence.toString(),
      roots: state.ofKind("root").map((r) => r.value.displayPath),
      sessions: state.ofKind("session").length,
    });
    await reconcilePending(conn);
  } catch (e) {
    failed("sync", e);
  }

  // 3. create
  try {
    if (!state || !root) throw new Error(`no synchronized root with displayPath ${ROOT}`);
    const cwd: Location = { workspaceId: WORKSPACE, rootId: root.id, segments: [] };
    const op = await conn.mutate(
      "terminal.create",
      {
        projectId: null,
        cwd,
        size: { cols: 80, rows: 24 },
        meta: {},
        argv: ["/bin/sh", `${ROOT}/fixture.sh`],
      },
      { onAdmitted: (o) => log(`terminal.create reply state ${o.state}`) },
    );
    if (op.state !== "succeeded") throw new Error(`terminal.create ${op.state}: ${JSON.stringify(op.error)}`);
    sessionId = (op.value as Obj).sessionId as string;
    obs({ step: "create", sessionId, operationState: op.state });
  } catch (e) {
    failed("create", e);
  }

  // 4. attach and initial screen
  try {
    if (!sessionId) throw new Error("no session");
    term = await TerminalView.attach(conn, sessionId);
    log(`attached ${term.attachmentId} checkpoint ${term.checkpointId} at ${term.checkpointSequence}; features ${JSON.stringify(term.features)} limitations ${JSON.stringify(term.limitations)}`);
    const t = term;
    const ok = await waitUntil(() => rowsContaining(t, "line two") > 0, 10000);
    if (!ok) throw new Error(`screen never showed "line two": ${JSON.stringify(t.rows())}`);
    obs(screenLine("initial", t));
  } catch (e) {
    failed("screen", e);
  }

  // 5. input
  try {
    if (!term) throw new Error("no attachment");
    const t = term;
    const ctl = state && sessionId ? state.get("session", sessionId) : undefined;
    log(`control before input: ${JSON.stringify(ctl?.value.control)}`);
    const bytes = enc.encode("hello\r");
    await t.type(bytes, true);
    const settled = await waitUntil(() => t.outcomesPending === 0n, 10000);
    if (!settled) log(`input outcomes still pending: ${t.outcomesPending}`);
    obs({
      step: "input",
      delivered: t.delivered.toString(),
      refused: t.refused.toString(),
      refusedReasons: t.refusedReasons,
    });
    const shown = await waitUntil(() => rowsContaining(t, "hello") >= 2, 10000);
    if (!shown) log(`screen did not show hello twice: ${JSON.stringify(t.rows())}`);
    obs(screenLine("afterInput", t));
  } catch (e) {
    failed("input", e);
  }

  // Reset notes.txt if a previous run changed it, then 6. stat
  const expected = "first line\nsecond line\n";
  const notes = root ? fileRef(WORKSPACE, root.id, ["notes.txt"]) : null;
  try {
    if (!notes) throw new Error("no root");
    let { version } = await fileStat(conn, notes);
    if (version.sha256 !== sha256Hex(expected) || version.length !== String(enc.encode(expected).length)) {
      const before = await fileReadWhole(conn, version).catch(() => null);
      const out = await lightSave(conn, store, notes, version.revision, expected);
      obs({
        step: "reset",
        from: before ? dec.decode(before.bytes) : null,
        state: out.operation?.state ?? null,
        code: out.error?.code ?? null,
      });
      ({ version } = await fileStat(conn, notes));
    }
    observed = version;
    obs({
      step: "stat",
      revision: version.revision,
      length: version.length,
      sha256: version.sha256,
      kind: version.kind,
      mediaType: version.mediaType,
      encodingHint: version.encodingHint,
      lineEndings: version.lineEndings,
    });
  } catch (e) {
    failed("stat", e);
  }

  // 7. read
  try {
    if (!observed) throw new Error("no observed version");
    const r = await fileReadWhole(conn, observed);
    obs({
      step: "read",
      length: String(r.bytes.length),
      sha256: sha256Hex(r.bytes),
      verified: r.verified,
      text: new TextDecoder("utf-8", { fatal: true }).decode(r.bytes),
    });
  } catch (e) {
    failed("read", e);
  }

  // 8. save
  try {
    if (!observed || !notes) throw new Error("no observed version");
    const out = await lightSave(conn, store, notes, observed.revision, "first line\nsecond line\nthird line\n");
    saveOpId = out.operationId;
    if (out.error) throw out.error;
    const op = out.operation as Operation;
    const value = (op.value ?? {}) as Obj;
    const v = (value.version ?? null) as FileVersion | null;
    obs({
      step: "save",
      operationId: op.operationId,
      state: op.state,
      disposition: op.disposition,
      effect: value.effect ?? null,
      revision: v?.revision ?? null,
      length: v?.length ?? null,
      sha256: v?.sha256 ?? null,
    });
  } catch (e) {
    failed("save", e);
  }

  // 9. stale save
  try {
    if (!observed || !notes) throw new Error("no observed version");
    const out = await lightSave(conn, store, notes, observed.revision, "stale\n");
    const err = out.error
      ? { code: out.error.code, data: out.error.data }
      : out.operation?.error
        ? { code: out.operation.error.code, data: out.operation.error.data }
        : null;
    log(`stale save: ${JSON.stringify(out.error ? { directError: err } : { operation: out.operation })}`);
    obs({
      step: "staleSave",
      code: err?.code ?? null,
      kind: err?.data?.kind ?? null,
      retry: err?.data?.retry ?? null,
      state: out.operation?.state ?? null,
      disposition: out.operation?.disposition ?? null,
    });
  } catch (e) {
    failed("staleSave", e);
  }

  // 10. error exchanges
  const errorCase = async (name: string, method: string, params: Obj): Promise<void> => {
    try {
      const r = await (conn as Connection).request(method, params);
      obs({ step: "error", case: name, code: null, kind: null, unexpectedResult: r });
    } catch (e) {
      if (e instanceof RpcError) {
        log(`error case ${name}: ${e.message} data=${JSON.stringify(e.data)}`);
        obs({ step: "error", case: name, code: e.code, kind: e.data?.kind ?? null });
      } else {
        failed("error", e);
      }
    }
  };
  await errorCase("unknownMethod", "no.such.method", {});
  if (notes && root) {
    await errorCase("unknownField", "file.stat", { file: notes, bogus: true });
    await errorCase("missingFile", "file.stat", { file: fileRef(WORKSPACE, root.id, ["missing.txt"]) });
  } else {
    failed("error", new Error("no root"));
  }

  // Optional idle period (diagnostics): the heartbeat must keep the connection open.
  const idle = Number(process.env.A04_IDLE_MS ?? "0");
  if (idle > 0) {
    log(`idling ${idle} ms`);
    await sleep(idle);
    log(`after idle: connection ${conn.closeInfo ? `closed ${JSON.stringify(conn.closeInfo)}` : "open"}; pings ${conn.pings}/${conn.pongs}`);
  }

  // 11. reconnect
  try {
    if (term) term.dispose();
    state?.dispose();
    const closed = await conn.close();
    log(`first connection closed ${JSON.stringify(closed)}; pings ${conn.pings}/${conn.pongs}; violations so far ${conn.violations.length}`);
    const prev = init;
    const prevViolations = conn.violations;
    ({ conn, init } = await connect());
    conn.violations.push(...prevViolations);
    obs({
      step: "reconnect",
      sameIncarnation: init.incarnation === prev.incarnation,
      newConnectionId: init.connectionId !== prev.connectionId,
    });
    state = await StateView.sync(conn, KINDS);
    log(`resynchronized at ${state.snapshotSequence} with ${state.ofKind("session").length} sessions`);
  } catch (e) {
    failed("reconnect", e);
  }
  try {
    if (!sessionId) throw new Error("no session");
    term = await TerminalView.attach(conn, sessionId);
    const t = term;
    await waitUntil(() => rowsContaining(t, "hello") >= 2, 3000);
    obs(screenLine("reattached", t));
  } catch (e) {
    failed("screen", e);
  }
  try {
    if (!saveOpId) throw new Error("no save operation");
    const op = await conn.operationGet(saveOpId);
    obs({
      step: "lookup",
      operationId: saveOpId,
      state: op?.state ?? null,
      disposition: op?.disposition ?? null,
      effect: ((op?.value ?? {}) as Obj).effect ?? null,
    });
  } catch (e) {
    failed("lookup", e);
  }

  // 12. end
  try {
    if (!sessionId || !state) throw new Error("no session");
    const st = state;
    const sid = sessionId;
    let op: Operation | null = null;
    for (let attempt = 0; attempt < 3; attempt++) {
      const row = st.get("session", sid);
      if (!row) throw new Error("session row not synchronized");
      if (row.value.state === "exited" || row.value.state === "lost") {
        log(`session already ${String(row.value.state)} before terminal.end`);
        break;
      }
      try {
        op = await conn.mutate("terminal.end", { sessionId: sid, expectedRevision: row.revision, force: false }, { deadlineMs: 10000 });
        log(`terminal.end: ${op.state}/${op.disposition} ${JSON.stringify(op.value ?? op.error)}`);
        break;
      } catch (e) {
        if (e instanceof RpcError && e.data?.kind === "conflict") {
          log(`terminal.end conflict (${JSON.stringify(e.data.details)}); retrying with fresh revision`);
          await waitUntil(() => st.get("session", sid)?.revision !== row.revision, 2000);
          continue;
        }
        throw e;
      }
    }
    const exited = await waitUntil(() => {
      const s = st.get("session", sid)?.value.state;
      return s === "exited" || s === "lost";
    }, 15000);
    const row = st.get("session", sid);
    if (!exited) log(`session row state ${String(row?.value.state)} after waiting`);
    log(`session exit: ${JSON.stringify(row?.value.exit)}`);
    const exit = (row?.value.exit ?? null) as Obj | null;
    obs({ step: "end", state: row?.value.state ?? null, exitCode: exit ? (exit.code ?? null) : null });
  } catch (e) {
    failed("end", e);
  }

  term?.dispose();
  state?.dispose();
  const closed = await conn.close();
  log(`closed ${JSON.stringify(closed)}; pings ${conn.pings}/${conn.pongs}`);
  if (conn.violations.length) log(`protocol violations observed:\n  ${conn.violations.join("\n  ")}`);
  else log("no protocol violations observed");
}

main().then(
  () => process.exit(0),
  (e) => {
    log(`fatal: ${(e as Error).stack ?? e}`);
    process.exit(1);
  },
);
