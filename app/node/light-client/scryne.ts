// Light-profile client library for the scryned application protocol 0.2.
// Built from scryned-protocol.md only. U64 values are BigInt in memory and
// canonical decimal strings on the wire; they never pass through a JS number.

import { createHash, randomBytes } from "node:crypto";

// ---------------------------------------------------------------- types

export type Obj = Record<string, unknown>;

export const U64_MAX = 18446744073709551615n;
/** The one protocol version this client speaks; the daemon's must match exactly. */
export const PROTOCOL = { major: 0, minor: 3 } as const;
const U64_RE = /^(0|[1-9][0-9]*)$/;

export class ProtocolViolation extends Error {}

export function u64(v: unknown, what: string): bigint {
  if (typeof v !== "string" || !U64_RE.test(v)) {
    throw new ProtocolViolation(`${what}: not a canonical U64 string: ${JSON.stringify(v)}`);
  }
  const b = BigInt(v);
  if (b > U64_MAX) throw new ProtocolViolation(`${what}: U64 out of range: ${v}`);
  return b;
}

export function count(v: unknown, what: string): number {
  if (typeof v !== "number" || !Number.isInteger(v) || v < 0 || v > 4294967295) {
    throw new ProtocolViolation(`${what}: not a Count: ${JSON.stringify(v)}`);
  }
  return v;
}

/** A limit value as a BigInt; limits are Counts unless a U64 string is sent. */
export function limitValue(limits: Obj, key: string, fallback: bigint): bigint {
  const v = limits[key];
  if (typeof v === "number" && Number.isInteger(v) && v >= 0) return BigInt(v);
  if (typeof v === "string" && U64_RE.test(v)) return BigInt(v);
  return fallback;
}

/** BigInt to a Count for a field typed Count; fails rather than losing precision. */
export function toCount(b: bigint, what: string): number {
  if (b < 0n || b > 4294967295n) throw new Error(`${what}: ${b} does not fit a Count`);
  return Number(b);
}

export function newId(): string {
  return randomBytes(16).toString("base64url");
}

export function sha256Hex(b: Uint8Array | string): string {
  return createHash("sha256").update(b).digest("hex");
}

export interface ErrorData {
  kind: string;
  retry: string;
  operationId?: string;
  details?: Obj;
}

export class RpcError extends Error {
  code: number;
  data: ErrorData | undefined;
  constructor(code: number, message: string, data: ErrorData | undefined) {
    super(`${code} ${message}${data ? ` (${data.kind})` : ""}`);
    this.code = code;
    this.data = data;
  }
}

export interface Operation {
  operationId: string;
  method: string;
  state: "accepted" | "running" | "succeeded" | "failed" | "cancelled" | "unknown";
  disposition: "none" | "committed" | "partial" | "unknown";
  acceptedAt: string;
  retainUntil: string | null;
  value?: Obj;
  error?: { code: number; message: string; data?: ErrorData };
}

export const TERMINAL_OP_STATES = new Set(["succeeded", "failed", "cancelled", "unknown"]);

export interface StreamDesc {
  stream: number;
  direction: "download" | "upload";
  kind: string;
  length: string | null;
  sha256: string | null;
  owner: string;
}

export interface Row {
  kind: string;
  id: string;
  revision: string;
  value: Obj;
}

export interface Name {
  encoding: "utf8" | "unix-bytes" | "windows-utf16le";
  value: string;
}

export interface Location {
  workspaceId: string;
  rootId: string;
  segments: Name[];
}

export interface FileVersion {
  file: Location;
  revision: string;
  length: string;
  sha256: string;
  modifiedAt: string | null;
  mediaType: string;
  kind: string;
  encodingHint: string;
  lineEndings: string | null;
  nativeId: string | null;
  consistency: string;
}

export interface Frame {
  stream: number;
  flags: number;
  offset: bigint;
  payload: Uint8Array;
}

export interface RecordedEvent {
  method: string;
  params: Obj;
}

export type Log = (msg: string) => void;

export function sleep(ms: number): Promise<void> {
  return new Promise((r) => setTimeout(r, ms));
}

export async function waitUntil(pred: () => boolean, timeoutMs: number, pollMs = 50): Promise<boolean> {
  const end = Date.now() + timeoutMs;
  for (;;) {
    if (pred()) return true;
    if (Date.now() >= end) return false;
    await sleep(pollMs);
  }
}

// ---------------------------------------------------------------- frames

const HEADER = 16;

export function encodeFrame(stream: number, offset: bigint, final: boolean, payload: Uint8Array): Uint8Array {
  const out = new Uint8Array(HEADER + payload.length);
  const dv = new DataView(out.buffer);
  dv.setUint8(0, 1);
  dv.setUint8(1, final ? 1 : 0);
  dv.setUint16(2, 0);
  dv.setUint32(4, stream);
  dv.setBigUint64(8, offset);
  out.set(payload, HEADER);
  return out;
}

export function decodeFrame(buf: ArrayBuffer): Frame {
  if (buf.byteLength < HEADER) throw new ProtocolViolation(`binary frame shorter than header (${buf.byteLength})`);
  const dv = new DataView(buf);
  const version = dv.getUint8(0);
  const flags = dv.getUint8(1);
  const reserved = dv.getUint16(2);
  const stream = dv.getUint32(4);
  const offset = dv.getBigUint64(8);
  if (version !== 1) throw new ProtocolViolation(`frame envelope version ${version}`);
  if (flags !== 0 && flags !== 1) throw new ProtocolViolation(`frame flags ${flags}`);
  if (reserved !== 0) throw new ProtocolViolation(`frame reserved ${reserved}`);
  if (stream === 0) throw new ProtocolViolation("frame stream 0");
  const payload = new Uint8Array(buf, HEADER);
  if (payload.length > 65536) throw new ProtocolViolation(`frame payload ${payload.length} > 65536`);
  return { stream, flags, offset, payload };
}

function concat(a: Uint8Array, b: Uint8Array): Uint8Array {
  const out = new Uint8Array(a.length + b.length);
  out.set(a, 0);
  out.set(b, a.length);
  return out;
}

// ---------------------------------------------------------------- connection

interface Pending {
  resolve: (v: Obj) => void;
  reject: (e: Error) => void;
  timer: ReturnType<typeof setTimeout>;
  method: string;
}

export interface InitResult {
  version: { major: number; minor: number };
  workspaceId: string;
  incarnation: string;
  connectionId: string;
  credentialId: string;
  daemonVersion: string;
  platform: string;
  state: string;
  limits: Obj;
}

export interface ClientIdentity {
  installationId: string;
  instanceId: string;
  name: string;
  version: string;
  kind: "native" | "browser" | "cli";
}

export class Connection {
  ws: WebSocket;
  log: Log;
  init: InitResult | null = null;
  limits: Obj = {};
  violations: string[] = [];
  eventLog: RecordedEvent[] = [];
  operations = new Map<string, Operation>();
  closeInfo: { code: number; reason: string } | null = null;
  closed: Promise<{ code: number; reason: string }>;

  private nextReq = 1;
  private pending = new Map<string, Pending>();
  private handlers = new Set<(e: RecordedEvent) => void>();
  private sinks = new Map<number, (f: Frame) => void>();
  private orphanFrames = new Map<number, Frame[]>();
  private sendCredit = new Map<number, bigint>();
  private heartbeat: ReturnType<typeof setInterval> | null = null;
  private lastPingReply = Date.now();
  pings = 0;
  pongs = 0;

  private constructor(ws: WebSocket, log: Log) {
    this.ws = ws;
    this.log = log;
    this.closed = new Promise((resolve) => {
      ws.addEventListener("close", (ev) => {
        const ce = ev as CloseEvent;
        this.closeInfo = { code: ce.code, reason: ce.reason };
        this.stopHeartbeat();
        for (const [, p] of this.pending) {
          clearTimeout(p.timer);
          p.reject(new Error(`connection closed ${ce.code} ${ce.reason} before reply to ${p.method}`));
        }
        this.pending.clear();
        resolve(this.closeInfo);
      });
    });
    ws.addEventListener("message", (ev) => this.onMessage((ev as MessageEvent).data));
  }

  static open(url: string, log: Log): Promise<Connection> {
    return new Promise((resolve, reject) => {
      const ws = new WebSocket(url, ["scryne.rpc"]);
      ws.binaryType = "arraybuffer";
      const timer = setTimeout(() => {
        ws.close();
        reject(new Error("WSS connect timed out after 10 s"));
      }, 10000);
      const conn = new Connection(ws, log);
      ws.addEventListener("open", () => {
        clearTimeout(timer);
        if (ws.protocol !== "scryne.rpc") {
          ws.close(1002);
          reject(new Error(`server selected subprotocol ${JSON.stringify(ws.protocol)}`));
          return;
        }
        resolve(conn);
      });
      ws.addEventListener("error", (ev) => {
        clearTimeout(timer);
        const msg = (ev as Event & { message?: string }).message ?? "WebSocket error";
        reject(new Error(msg));
      });
    });
  }

  violation(msg: string): void {
    this.violations.push(msg);
    this.log(`PROTOCOL VIOLATION: ${msg}`);
  }

  // ---- incoming

  private onMessage(data: unknown): void {
    if (typeof data === "string") {
      let msg: unknown;
      try {
        msg = JSON.parse(data);
      } catch {
        this.violation(`daemon sent invalid JSON: ${data.slice(0, 200)}`);
        return;
      }
      if (Array.isArray(msg)) {
        for (const m of msg) this.onJson(m);
      } else {
        this.onJson(msg);
      }
      return;
    }
    if (data instanceof ArrayBuffer) {
      let f: Frame;
      try {
        f = decodeFrame(data);
      } catch (e) {
        this.violation((e as Error).message);
        this.ws.close(1002);
        return;
      }
      const sink = this.sinks.get(f.stream);
      if (sink) {
        sink(f);
      } else {
        const q = this.orphanFrames.get(f.stream) ?? [];
        q.push(f);
        this.orphanFrames.set(f.stream, q);
      }
      return;
    }
    this.violation(`unexpected message data type ${typeof data}`);
  }

  private onJson(m: unknown): void {
    if (typeof m !== "object" || m === null) {
      this.violation(`non-object JSON-RPC message`);
      return;
    }
    const msg = m as Obj;
    if (msg.jsonrpc !== "2.0") this.violation(`message without jsonrpc 2.0: ${JSON.stringify(msg).slice(0, 200)}`);
    if (typeof msg.method === "string") {
      if ("id" in msg) {
        this.violation(`daemon sent a request ${msg.method}`);
        return;
      }
      if (!msg.method.startsWith("event.")) this.violation(`notification not under event.*: ${msg.method}`);
      const ev: RecordedEvent = { method: msg.method, params: (msg.params ?? {}) as Obj };
      this.onEvent(ev);
      return;
    }
    const id = msg.id;
    if (typeof id !== "string") {
      this.log(`response with id ${JSON.stringify(id)}: ${JSON.stringify(msg).slice(0, 300)}`);
      return;
    }
    const p = this.pending.get(id);
    if (!p) {
      this.violation(`response for unknown request id ${id}`);
      return;
    }
    this.pending.delete(id);
    clearTimeout(p.timer);
    const hasResult = "result" in msg;
    const hasError = "error" in msg;
    if (hasResult === hasError) this.violation(`response ${id} has ${hasResult ? "both" : "neither"} result and error`);
    if (hasError) {
      const e = msg.error as { code: number; message: string; data?: ErrorData };
      p.reject(new RpcError(e.code, e.message, e.data));
    } else {
      p.resolve(msg.result as Obj);
    }
  }

  private onEvent(ev: RecordedEvent): void {
    if (process.env.SCRYNE_DEBUG) this.log(`event ${ev.method} ${JSON.stringify(ev.params).slice(0, 400)}`);
    this.eventLog.push(ev);
    if (this.eventLog.length > 5000) this.eventLog.splice(0, 1000);
    if (ev.method === "event.streamCredit") {
      try {
        const s = count(ev.params.stream, "streamCredit.stream");
        const t = u64(ev.params.through, "streamCredit.through");
        const cur = this.sendCredit.get(s) ?? 0n;
        if (t > cur) this.sendCredit.set(s, t);
      } catch (e) {
        this.violation((e as Error).message);
      }
    } else if (ev.method === "event.operation") {
      const op = ev.params.operation as Operation;
      if (op && typeof op.operationId === "string") this.operations.set(op.operationId, op);
    }
    for (const h of this.handlers) {
      try {
        h(ev);
      } catch (e) {
        this.log(`event handler error: ${(e as Error).stack ?? e}`);
      }
    }
  }

  onEvents(h: (e: RecordedEvent) => void): () => void {
    this.handlers.add(h);
    return () => this.handlers.delete(h);
  }

  async waitEvent(pred: (e: RecordedEvent) => boolean, timeoutMs: number, since = 0): Promise<RecordedEvent | null> {
    let idx = since;
    let found: RecordedEvent | null = null;
    await waitUntil(() => {
      for (; idx < this.eventLog.length; idx++) {
        const e = this.eventLog[idx];
        if (e && pred(e)) {
          found = e;
          return true;
        }
      }
      return false;
    }, timeoutMs, 20);
    return found;
  }

  // ---- binary streams

  setSink(stream: number, sink: (f: Frame) => void): void {
    this.sinks.set(stream, sink);
    const q = this.orphanFrames.get(stream);
    if (q) {
      this.orphanFrames.delete(stream);
      for (const f of q) sink(f);
    }
  }

  dropSink(stream: number): void {
    this.sinks.delete(stream);
    this.orphanFrames.delete(stream);
  }

  creditOf(stream: number): bigint | undefined {
    return this.sendCredit.get(stream);
  }

  grantSendCredit(stream: number, through: bigint): void {
    const cur = this.sendCredit.get(stream) ?? 0n;
    if (through > cur) this.sendCredit.set(stream, through);
  }

  async sendFrame(stream: number, offset: bigint, final: boolean, payload: Uint8Array, timeoutMs = 10000): Promise<void> {
    const need = offset + BigInt(payload.length);
    const ok = await waitUntil(() => (this.sendCredit.get(stream) ?? 0n) >= need, timeoutMs, 10);
    if (!ok) throw new Error(`no send credit on stream ${stream} through ${need}`);
    this.ws.send(encodeFrame(stream, offset, final, payload));
  }

  // ---- requests

  request(method: string, params: Obj, timeoutMs = 30000): Promise<Obj> {
    const id = `r${this.nextReq++}`;
    return new Promise((resolve, reject) => {
      if (this.ws.readyState !== WebSocket.OPEN) {
        reject(new Error(`connection not open for ${method}`));
        return;
      }
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`no reply to ${method} within ${timeoutMs} ms`));
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer, method });
      this.ws.send(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    });
  }

  async initialize(workspaceId: string, secret: string, client: ClientIdentity, opts: { heartbeat?: boolean } = {}): Promise<InitResult> {
    const r = (await this.request(
      "connection.initialize",
      {
        version: PROTOCOL,
        workspaceId,
        client: { ...client, profile: "light" },
        auth: { kind: "token", secret },
      },
      10000,
    )) as unknown as InitResult;
    if (r.workspaceId !== workspaceId) throw new Error(`initialize returned workspace ${r.workspaceId}, expected ${workspaceId}`);
    if (r.version?.major !== PROTOCOL.major || r.version?.minor !== PROTOCOL.minor) {
      throw new Error(`the daemon speaks protocol ${JSON.stringify(r.version)}, this client ${JSON.stringify(PROTOCOL)}`);
    }
    this.init = r;
    this.limits = r.limits ?? {};
    if (opts.heartbeat !== false) this.startHeartbeat();
    return r;
  }

  /** Application heartbeat: a ping at most every 10 s, a reply within 10 s. */
  private startHeartbeat(): void {
    this.lastPingReply = Date.now();
    const ping = (): void => {
      const nonce = newId();
      this.pings++;
      this.request("connection.ping", { nonce }, 10000).then(
        (r) => {
          if (r.nonce !== nonce) this.violation(`ping nonce echoed ${JSON.stringify(r.nonce)}, sent ${nonce}`);
          this.pongs++;
          this.lastPingReply = Date.now();
        },
        (e) => {
          if (this.ws.readyState === WebSocket.OPEN) {
            this.log(`heartbeat failed (${(e as Error).message}); closing`);
            this.ws.close(1000, "heartbeat");
          }
        },
      );
    };
    ping();
    this.heartbeat = setInterval(ping, 5000);
  }

  private stopHeartbeat(): void {
    if (this.heartbeat) clearInterval(this.heartbeat);
    this.heartbeat = null;
  }

  async close(): Promise<{ code: number; reason: string }> {
    this.stopHeartbeat();
    if (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING) this.ws.close(1000);
    const t = sleep(5000).then(() => ({ code: -1, reason: "close timed out" }));
    return Promise.race([this.closed, t]);
  }

  // ---- operations

  async operationGet(operationId: string): Promise<Operation | null> {
    const r = await this.request("operation.get", { operationId });
    return (r.operation ?? null) as Operation | null;
  }

  async waitOperation(operationId: string, timeoutMs: number): Promise<Operation> {
    const end = Date.now() + timeoutMs;
    let last: Operation | null = this.operations.get(operationId) ?? null;
    let nextPoll = Date.now() + 300;
    while (Date.now() < end) {
      const ev = this.operations.get(operationId);
      if (ev) last = ev;
      if (last && TERMINAL_OP_STATES.has(last.state)) return last;
      if (Date.now() >= nextPoll) {
        nextPoll = Date.now() + 300;
        const g = await this.operationGet(operationId);
        if (g) last = g;
        if (last && TERMINAL_OP_STATES.has(last.state)) return last;
      }
      await sleep(30);
    }
    if (last) return last;
    throw new Error(`operation ${operationId} not settled within ${timeoutMs} ms`);
  }

  /** Sends a mutation; resolves with its settled Operation; rejects with RpcError on a direct error. */
  async mutate(method: string, params: Obj, opts: { operationId?: string; deadlineMs?: number; onAdmitted?: (op: Operation) => void } = {}): Promise<Operation> {
    const operationId = opts.operationId ?? newId();
    const deadlineMs = opts.deadlineMs ?? 10000;
    const r = await this.request(method, { operationId, deadlineMs, ...params }, deadlineMs + 20000);
    const op = r.operation as Operation | undefined;
    if (!op || op.operationId !== operationId) {
      this.violation(`${method} result is not {operation} for ${operationId}: ${JSON.stringify(r).slice(0, 300)}`);
      throw new Error(`${method}: malformed mutation result`);
    }
    opts.onAdmitted?.(op);
    if (TERMINAL_OP_STATES.has(op.state)) return op;
    return this.waitOperation(operationId, deadlineMs + 20000);
  }
}

// ---------------------------------------------------------------- downloads

/** Receives a download stream, keeping it credited up to the stream window. */
export class Download {
  conn: Connection;
  desc: StreamDesc;
  window: bigint;
  consumed = 0n;
  granted: bigint;
  done = false;
  failed: string | null = null;
  private chunks: Uint8Array[] = [];
  private onData: ((b: Uint8Array) => void) | null;
  private finite: boolean;
  private length: bigint | null;

  constructor(conn: Connection, desc: StreamDesc, initialCredit: bigint, onData: ((b: Uint8Array) => void) | null) {
    this.conn = conn;
    this.desc = desc;
    this.window = limitValue(conn.limits, "streamWindowBytes", 1048576n);
    this.granted = initialCredit;
    this.onData = onData;
    this.finite = desc.length !== null;
    this.length = desc.length === null ? null : u64(desc.length, "stream.length");
    if (desc.direction !== "download") conn.violation(`stream ${desc.stream} direction ${desc.direction}, expected download`);
    if (this.finite !== (desc.sha256 !== null)) conn.violation(`stream ${desc.stream} length/sha256 nullness differ`);
    conn.setSink(desc.stream, (f) => this.onFrame(f));
  }

  private onFrame(f: Frame): void {
    if (this.done) {
      this.conn.violation(`frame on stream ${f.stream} after final`);
      return;
    }
    if (f.offset !== this.consumed) {
      this.conn.violation(`stream ${f.stream} offset ${f.offset}, expected ${this.consumed}`);
      this.failed = "offset";
      return;
    }
    const end = this.consumed + BigInt(f.payload.length);
    if (end > this.granted) this.conn.violation(`stream ${f.stream} sent through ${end} beyond credit ${this.granted}`);
    this.consumed = end;
    if (f.payload.length > 0) {
      const copy = f.payload.slice();
      if (this.onData) this.onData(copy);
      else this.chunks.push(copy);
    }
    if (f.flags === 1) {
      // An unbounded stream completes on detach/end; the final flag marks that.
      if (!this.finite) this.conn.log(`unbounded stream ${f.stream} completed at ${this.consumed}`);
      this.done = true;
      return;
    }
    this.maybeCredit();
  }

  /** Grants more credit once half the window has been used. */
  maybeCredit(): void {
    let target = this.consumed + this.window;
    if (this.length !== null && target > this.length) target = this.length;
    if (target <= this.granted) return;
    if (this.granted - this.consumed > this.window / 2n && this.granted !== 0n) return;
    this.grant(target);
  }

  grant(through: bigint): void {
    if (through <= this.granted && this.granted !== 0n) return;
    this.granted = through;
    this.conn
      .request("stream.credit", { stream: this.desc.stream, through: through.toString() })
      .then((r) => {
        try {
          u64(r.through, "stream.credit result through");
        } catch (e) {
          this.conn.violation((e as Error).message);
        }
      })
      .catch((e) => this.conn.log(`stream.credit ${this.desc.stream}: ${(e as Error).message}`));
  }

  /** For a finite stream: waits for the final frame, verifies length and digest, sends stream.finish. */
  async complete(timeoutMs: number): Promise<Uint8Array> {
    if (this.granted === 0n) this.maybeCredit();
    const ok = await waitUntil(() => this.done || this.failed !== null, timeoutMs, 10);
    this.conn.dropSink(this.desc.stream);
    if (this.failed) throw new Error(`stream ${this.desc.stream} failed: ${this.failed}`);
    if (!ok) throw new Error(`stream ${this.desc.stream} incomplete after ${timeoutMs} ms (${this.consumed} bytes)`);
    let total = 0;
    for (const c of this.chunks) total += c.length;
    const bytes = new Uint8Array(total);
    let at = 0;
    for (const c of this.chunks) {
      bytes.set(c, at);
      at += c.length;
    }
    const digest = sha256Hex(bytes);
    if (this.length !== null && BigInt(bytes.length) !== this.length) {
      throw new Error(`stream ${this.desc.stream} length ${bytes.length} != descriptor ${this.length}`);
    }
    if (this.desc.sha256 !== null && digest !== this.desc.sha256) {
      throw new Error(`stream ${this.desc.stream} digest ${digest} != descriptor ${this.desc.sha256}`);
    }
    const r = await this.conn.request("stream.finish", { stream: this.desc.stream, sha256: digest });
    if (r.complete !== true) this.conn.violation(`stream.finish result ${JSON.stringify(r)}`);
    return bytes;
  }
}

// ---------------------------------------------------------------- shared state

export class StateView {
  conn: Connection;
  kinds: string[];
  subscriptionId = "";
  snapshotSequence = 0n;
  sequence = 0n;
  rows = new Map<string, Row>();
  stale = false;
  ready = false;
  private queued: Obj[] = [];
  private unsub: () => void;

  constructor(conn: Connection, kinds: string[]) {
    this.conn = conn;
    this.kinds = kinds;
    this.unsub = conn.onEvents((e) => this.onEvent(e));
  }

  static async sync(conn: Connection, kinds: string[]): Promise<StateView> {
    const v = new StateView(conn, kinds);
    await v.snapshot();
    return v;
  }

  private onEvent(e: RecordedEvent): void {
    if (e.method === "event.resyncRequired" && e.params.subscriptionId === this.subscriptionId) {
      this.stale = true;
      this.conn.log(`state resync required: ${JSON.stringify(e.params.reason)}`);
      return;
    }
    if (e.method !== "event.state") return;
    if (!this.ready) {
      this.queued.push(e.params);
      return;
    }
    if (e.params.subscriptionId !== this.subscriptionId) return;
    this.apply(e.params);
  }

  private apply(p: Obj): void {
    let seq: bigint;
    try {
      seq = u64(p.sequence, "event.state.sequence");
    } catch (e) {
      this.conn.violation((e as Error).message);
      this.stale = true;
      return;
    }
    if (seq <= this.sequence) return;
    if (seq !== this.sequence + 1n) {
      this.conn.violation(`event.state sequence ${seq} after ${this.sequence}: gap`);
      this.stale = true;
      return;
    }
    const staged = new Map(this.rows);
    for (const c of (p.changes ?? []) as Obj[]) {
      const kind = c.kind as string;
      if (!this.kinds.includes(kind)) continue;
      const key = `${kind}/${c.id as string}`;
      if (c.action === "put") {
        const row = c.row as Row | undefined;
        if (!row) {
          this.conn.violation(`put without row for ${key}`);
          this.stale = true;
          return;
        }
        staged.set(key, row);
      } else if (c.action === "remove") {
        staged.delete(key);
      } else {
        this.conn.violation(`unknown state change action ${JSON.stringify(c.action)}`);
        this.stale = true;
        return;
      }
    }
    this.rows = staged;
    this.sequence = seq;
  }

  private async snapshot(): Promise<void> {
    const sub = await this.conn.request("state.subscribe", { kinds: this.kinds });
    this.subscriptionId = sub.subscriptionId as string;
    const s = u64(sub.sequence, "state.subscribe.sequence");
    if (sub.mode !== "snapshot") this.conn.violation(`subscribe without resume returned mode ${String(sub.mode)}`);
    const staged = new Map<string, Row>();
    let cursor: string | null = null;
    for (;;) {
      const params: Obj = { snapshotId: sub.snapshotId, limit: 200 };
      if (cursor !== null) params.cursor = cursor;
      const page = await this.conn.request("state.page", params);
      const ps = u64(page.sequence, "state.page.sequence");
      if (ps !== s) this.conn.violation(`state.page sequence ${ps} != snapshot ${s}`);
      for (const row of page.rows as Row[]) staged.set(`${row.kind}/${row.id}`, row);
      cursor = (page.nextCursor ?? null) as string | null;
      if (cursor === null) break;
    }
    this.rows = staged;
    this.snapshotSequence = s;
    this.sequence = s;
    const r = await this.conn.request("state.ready", { subscriptionId: this.subscriptionId, sequence: s.toString() });
    if (r.ready !== true) this.conn.violation(`state.ready result ${JSON.stringify(r)}`);
    this.ready = true;
    const q = this.queued;
    this.queued = [];
    for (const p of q) if (p.subscriptionId === this.subscriptionId) this.apply(p);
  }

  ofKind(kind: string): Row[] {
    const out: Row[] = [];
    for (const r of this.rows.values()) if (r.kind === kind) out.push(r);
    return out;
  }

  get(kind: string, id: string): Row | undefined {
    return this.rows.get(`${kind}/${id}`);
  }

  dispose(): void {
    this.unsub();
  }
}

// ---------------------------------------------------------------- terminal

export type Color = number | string;

export interface Run {
  n: number;
  text?: string;
  width?: number;
  fg?: Color;
  bg?: Color;
  flags?: number;
  link?: string;
}

export interface RowData {
  wrapped?: boolean;
  runs: Run[];
}

export interface Screen {
  format: string;
  size: { cols: number; rows: number };
  primary: RowData[];
  alternate: RowData[];
  scrollback: { base: string; total: number; rows: RowData[] };
  active: "primary" | "alternate";
  cursor: { row: number; col: number; visible: boolean; shape: string; blink: boolean };
  title: string;
  modes: Obj;
  palette: string[];
  defaultForeground: string;
  defaultBackground: string;
}

const STATE_FIELDS = ["cursor", "title", "modes", "active", "palette", "defaultForeground", "defaultBackground"];

export function rowText(row: RowData): string {
  let s = "";
  for (const r of row.runs) s += r.text === undefined ? " ".repeat(r.n) : r.text;
  return s.replace(/ +$/, "");
}

export function screenRows(screen: Screen): string[] {
  const rows = (screen.active === "alternate" ? screen.alternate : screen.primary).map(rowText);
  while (rows.length > 0 && rows[rows.length - 1] === "") rows.pop();
  return rows;
}

export class TerminalView {
  conn: Connection;
  sessionId: string;
  attachmentId = "";
  checkpointId = "";
  checkpointSequence = 0n;
  sequence = 0n;
  screen: Screen | null = null;
  ready = false;
  stale = true;
  mode = "";
  historyGap = false;
  control: unknown = null;
  features: string[] = [];
  limitations: string[] = [];
  inputStream = 0;
  inputOffset = 0n;
  outcomeOffset = 0n;
  delivered = 0n;
  refused = 0n;
  refusedReasons: string[] = [];
  bells = 0;
  resets: string[] = [];
  inputCreditFromEvent = false;
  private outBuf: Uint8Array = new Uint8Array(0);
  private output: Download | null = null;
  private unsub: () => void;
  private maxUpdate: bigint;

  constructor(conn: Connection, sessionId: string) {
    this.conn = conn;
    this.sessionId = sessionId;
    this.maxUpdate = limitValue(conn.limits, "terminalUpdateBytes", 1048576n);
    this.unsub = conn.onEvents((e) => this.onEvent(e));
  }

  static async attach(conn: Connection, sessionId: string): Promise<TerminalView> {
    const t = new TerminalView(conn, sessionId);
    await t.attach();
    return t;
  }

  private onEvent(e: RecordedEvent): void {
    const p = e.params;
    if (p.attachmentId !== this.attachmentId || this.attachmentId === "") return;
    try {
      if (e.method === "event.inputDelivered" || e.method === "event.inputRefused") {
        const off = u64(p.offset, `${e.method}.offset`);
        const len = BigInt(count(p.length, `${e.method}.length`));
        if (off !== this.outcomeOffset) this.conn.violation(`${e.method} offset ${off}, expected ${this.outcomeOffset}`);
        this.outcomeOffset = off + len;
        if (e.method === "event.inputDelivered") {
          this.delivered += len;
        } else {
          this.refused += len;
          this.refusedReasons.push(String(p.reason));
          if (p.control) this.control = p.control;
        }
      } else if (e.method === "event.terminalReset") {
        this.resets.push(String(p.reason));
        this.conn.log(`terminal reset: ${String(p.reason)}; reattaching`);
        this.stale = true;
        this.ready = false;
        this.attach().catch((err) => this.conn.log(`reattach failed: ${(err as Error).message}`));
      }
    } catch (err) {
      this.conn.violation((err as Error).message);
    }
  }

  async attach(): Promise<void> {
    if (this.output) this.conn.dropSink(this.output.desc.stream);
    const window = limitValue(this.conn.limits, "streamWindowBytes", 1048576n);
    const r = await this.conn.request("terminal.attach", { sessionId: this.sessionId, credit: window.toString() });
    const cpDesc = r.checkpoint as StreamDesc | undefined;
    const outDesc = r.output as StreamDesc;
    const inDesc = r.input as StreamDesc;
    // Register the sinks before any further await so no frame is missed.
    const cp = cpDesc ? new Download(this.conn, cpDesc, window, null) : null;
    this.outBuf = new Uint8Array(0);
    this.output = new Download(this.conn, outDesc, 0n, (b) => {
      this.outBuf = concat(this.outBuf, b);
      this.drainOutput();
    });
    this.attachmentId = r.attachmentId as string;
    this.checkpointId = r.checkpointId as string;
    this.checkpointSequence = u64(r.sequence, "attach.sequence");
    this.mode = r.mode as string;
    this.historyGap = r.historyGap as boolean;
    this.control = r.control;
    this.features = (r.features ?? []) as string[];
    this.limitations = (r.limitations ?? []) as string[];
    this.inputStream = count(inDesc.stream, "input.stream");
    this.inputOffset = 0n;
    this.outcomeOffset = 0n;
    if (inDesc.direction !== "upload" || inDesc.kind !== "input") this.conn.violation(`input descriptor ${JSON.stringify(inDesc)}`);
    if (outDesc.kind !== "terminal" || outDesc.length !== null) this.conn.violation(`output descriptor ${JSON.stringify(outDesc)}`);
    if (this.mode !== "checkpoint" || !cp) throw new Error(`attach without resume returned mode ${this.mode} / checkpoint ${cpDesc ? "present" : "absent"}`);
    const bytes = await cp.complete(15000);
    const screen = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)) as Screen;
    this.validateScreen(screen);
    // Publish atomically, then ready, then credit output.
    this.screen = screen;
    this.sequence = this.checkpointSequence;
    const rr = await this.conn.request("terminal.ready", {
      attachmentId: this.attachmentId,
      checkpointId: this.checkpointId,
      sequence: this.checkpointSequence.toString(),
    });
    if (rr.ready !== true) this.conn.violation(`terminal.ready result ${JSON.stringify(rr)}`);
    this.ready = true;
    this.stale = false;
    this.output.grant(window);
    this.drainOutput();
    // Input credit: the descriptor carries an initial credit of terminalInputQueueBytes;
    // any event.streamCredit only raises it.
    this.inputCreditFromEvent = this.conn.creditOf(this.inputStream) !== undefined;
    this.conn.grantSendCredit(this.inputStream, limitValue(this.conn.limits, "terminalInputQueueBytes", 65536n));
  }

  private validateScreen(s: Screen): void {
    if (s.format !== "screen-v1") this.conn.violation(`checkpoint format ${s.format}`);
    const { cols, rows } = s.size;
    if (s.primary.length !== rows || s.alternate.length !== rows) this.conn.violation(`checkpoint row count != ${rows}`);
    if (!Array.isArray(s.palette) || s.palette.length !== 256) this.conn.violation(`palette length ${s.palette?.length}`);
    u64(s.scrollback.base, "scrollback.base");
    for (const [name, list] of [["primary", s.primary], ["alternate", s.alternate], ["scrollback", s.scrollback.rows]] as const) {
      list.forEach((row, i) => this.validateRow(row, cols, `${name}[${i}]`));
    }
  }

  private validateRow(row: RowData, cols: number, where: string): void {
    let sum = 0;
    for (const r of row.runs) {
      const w = r.width ?? 1;
      if (w !== 1 && w !== 2) this.conn.violation(`${where}: run width ${w}`);
      if (r.n > 1 && r.text !== undefined && [...r.text].length !== r.n) {
        this.conn.violation(`${where}: run n=${r.n} text has ${[...r.text].length} scalars`);
      }
      sum += r.n * w;
    }
    if (sum !== cols) this.conn.violation(`${where}: runs cover ${sum} columns, expected ${cols}`);
  }

  private drainOutput(): void {
    if (!this.ready || !this.screen) return;
    for (;;) {
      if (this.outBuf.length < 4) return;
      const len = new DataView(this.outBuf.buffer, this.outBuf.byteOffset, 4).getUint32(0);
      if (BigInt(len) > this.maxUpdate) {
        this.conn.violation(`update record ${len} bytes > terminalUpdateBytes`);
        this.stale = true;
        return;
      }
      if (this.outBuf.length < 4 + len) return;
      const body = this.outBuf.slice(4, 4 + len);
      this.outBuf = this.outBuf.slice(4 + len);
      let update: { sequence: string; changes: Obj[] };
      try {
        update = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(body));
      } catch (e) {
        this.conn.violation(`bad update record: ${(e as Error).message}`);
        this.stale = true;
        return;
      }
      this.applyUpdate(update);
    }
  }

  private applyUpdate(u: { sequence: string; changes: Obj[] }): void {
    const seq = u64(u.sequence, "update.sequence");
    if (seq !== this.sequence + 1n) {
      this.conn.violation(`update sequence ${seq} after ${this.sequence}`);
      this.stale = true;
      return;
    }
    const s = this.screen as Screen;
    const cols = s.size.cols;
    for (const c of u.changes) {
      switch (c.type) {
        case "row": {
          const which = c.screen === "alternate" ? s.alternate : s.primary;
          const idx = count(c.index, "row.index");
          if (idx >= which.length) {
            this.conn.violation(`row index ${idx} out of range`);
            break;
          }
          this.validateRow(c.row as RowData, cols, `update ${seq} row ${idx}`);
          which[idx] = c.row as RowData;
          break;
        }
        case "scrollback": {
          const drop = BigInt(count(c.drop, "scrollback.drop"));
          const append = c.append as RowData[];
          const sb = s.scrollback;
          const base = u64(sb.base, "scrollback.base");
          const firstLocal = base + BigInt(sb.total) - BigInt(sb.rows.length);
          const newBase = base + drop;
          const total = sb.total + append.length - Number(drop);
          let rows = sb.rows.concat(append);
          const firstAfter = firstLocal;
          const cut = newBase > firstAfter ? newBase - firstAfter : 0n;
          if (cut > 0n) rows = rows.slice(Number(cut));
          sb.base = newBase.toString();
          sb.total = total;
          sb.rows = rows;
          break;
        }
        case "state": {
          const rec = s as unknown as Obj;
          for (const k of Object.keys(c)) {
            if (k === "type") continue;
            if (STATE_FIELDS.includes(k)) rec[k] = c[k];
            else this.conn.log(`ignoring unknown state field ${k}`);
          }
          break;
        }
        case "bell":
          this.bells++;
          break;
        default:
          this.conn.violation(`unknown change type ${JSON.stringify(c.type)}`);
          this.stale = true;
          return;
      }
    }
    this.sequence = seq;
  }

  /** Sends bytes as user input, one frame per key. */
  async type(bytes: Uint8Array, framePerByte = true): Promise<void> {
    if (!this.ready) throw new Error("attachment not ready; input disabled");
    const max = Number(limitValue(this.conn.limits, "terminalInputBytes", 4096n));
    const step = framePerByte ? 1 : max;
    for (let i = 0; i < bytes.length; i += step) {
      const chunk = bytes.subarray(i, Math.min(bytes.length, i + step));
      await this.conn.sendFrame(this.inputStream, this.inputOffset, false, chunk);
      this.inputOffset += BigInt(chunk.length);
    }
  }

  get outcomesPending(): bigint {
    return this.inputOffset - this.outcomeOffset;
  }

  rows(): string[] {
    return this.screen ? screenRows(this.screen) : [];
  }

  async detach(): Promise<void> {
    if (this.attachmentId) await this.conn.request("terminal.detach", { attachmentId: this.attachmentId });
  }

  dispose(): void {
    this.unsub();
    if (this.output) this.conn.dropSink(this.output.desc.stream);
  }
}

// ---------------------------------------------------------------- files

export function fileRef(workspaceId: string, rootId: string, names: string[]): Location {
  return { workspaceId, rootId, segments: names.map((value) => ({ encoding: "utf8" as const, value })) };
}

export async function fileStat(conn: Connection, file: Location): Promise<{ version: FileVersion; hashMatches: boolean | null }> {
  const r = await conn.request("file.stat", { file });
  const version = r.version as FileVersion;
  u64(version.length, "FileVersion.length");
  return { version, hashMatches: (r.hashMatches ?? null) as boolean | null };
}

/** Reads a whole file bound to a revision and verifies it against the version digest. */
export async function fileReadWhole(conn: Connection, version: FileVersion): Promise<{ bytes: Uint8Array; verified: boolean; version: FileVersion }> {
  const length = u64(version.length, "FileVersion.length");
  const chunkMax = limitValue(conn.limits, "fileChunkBytes", 4194304n);
  if (length > chunkMax) throw new Error(`file length ${length} exceeds one range (${chunkMax}); ranged read not implemented`);
  const window = limitValue(conn.limits, "streamWindowBytes", 1048576n);
  const credit = length < window ? length : window;
  const r = await conn.request("file.read", {
    file: version.file,
    expectedRevision: version.revision,
    offset: "0",
    length: toCount(length, "file.read length"),
    credit: credit.toString(),
  });
  const desc = r.stream as StreamDesc;
  const dl = new Download(conn, desc, credit, null);
  const bytes = await dl.complete(15000);
  const rv = r.version as FileVersion;
  const verified = sha256Hex(bytes) === rv.sha256 && BigInt(bytes.length) === u64(rv.length, "read version length") && rv.revision === version.revision;
  return { bytes, verified, version: rv };
}

/** Uploads bytes for a file save and waits until the daemon reports the upload complete. */
export async function uploadBytes(conn: Connection, bytes: Uint8Array): Promise<string> {
  const sha256 = sha256Hex(bytes);
  const r = await conn.request("upload.open", { purpose: "file", length: BigInt(bytes.length).toString(), sha256 });
  const desc = r.stream as StreamDesc;
  const stream = count(desc.stream, "upload.stream");
  conn.grantSendCredit(stream, u64(r.through, "upload.open.through"));
  const mark = conn.eventLog.length;
  const max = Number(limitValue(conn.limits, "binaryPayloadBytes", 65536n));
  let off = 0;
  do {
    const end = Math.min(bytes.length, off + max);
    await conn.sendFrame(stream, BigInt(off), end === bytes.length, bytes.subarray(off, end));
    off = end;
  } while (off < bytes.length);
  const ev = await conn.waitEvent(
    (e) => (e.method === "event.streamComplete" || e.method === "event.streamFailed") && e.params.stream === stream,
    15000,
    mark,
  );
  if (!ev) throw new Error(`upload stream ${stream}: no event.streamComplete`);
  if (ev.method === "event.streamFailed") throw new Error(`upload failed: ${JSON.stringify(ev.params.error)}`);
  if (ev.params.sha256 !== sha256 || u64(ev.params.length, "streamComplete.length") !== BigInt(bytes.length)) {
    conn.violation(`streamComplete ${JSON.stringify(ev.params)} does not match upload`);
  }
  return r.uploadId as string;
}

// ---------------------------------------------------------------- light save

export interface PendingSave {
  operationId: string;
  target: Location;
  expectedRevision: string;
  sha256: string;
  length: string;
  submittedText: string;
}

/** The light client's pending-save record, one JSON file per operation. */
export class PendingStore {
  dir: string;
  fs: { writeFileSync: (p: string, d: string) => void; readFileSync: (p: string, e: "utf8") => string; readdirSync: (p: string) => string[]; unlinkSync: (p: string) => void; mkdirSync: (p: string, o: { recursive: boolean }) => void };
  constructor(dir: string, fs: PendingStore["fs"]) {
    this.dir = dir;
    this.fs = fs;
    fs.mkdirSync(dir, { recursive: true });
  }
  put(rec: PendingSave): boolean {
    try {
      this.fs.writeFileSync(`${this.dir}/${rec.operationId}.json`, JSON.stringify(rec));
      return true;
    } catch {
      return false;
    }
  }
  remove(operationId: string): void {
    try {
      this.fs.unlinkSync(`${this.dir}/${operationId}.json`);
    } catch {
      /* already gone */
    }
  }
  all(): PendingSave[] {
    return this.fs.readdirSync(this.dir).filter((n) => n.endsWith(".json")).map((n) => JSON.parse(this.fs.readFileSync(`${this.dir}/${n}`, "utf8")) as PendingSave);
  }
}

export interface SaveOutcome {
  operationId: string;
  operation: Operation | null;
  error: RpcError | null;
}

/** Light save: replace a whole text file bound to its observed revision. */
export async function lightSave(conn: Connection, store: PendingStore, target: Location, expectedRevision: string, text: string): Promise<SaveOutcome> {
  const bytes = new TextEncoder().encode(text);
  const uploadId = await uploadBytes(conn, bytes);
  const operationId = newId();
  const sha256 = sha256Hex(bytes);
  const length = BigInt(bytes.length).toString();
  if (!store.put({ operationId, target, expectedRevision, sha256, length, submittedText: text })) {
    conn.log("pending-save record refused by storage: this save's outcome will not survive a restart");
  }
  try {
    const op = await conn.mutate(
      "file.save",
      { target, mode: "replace", expectedRevision, uploadId, sha256, length },
      { operationId, onAdmitted: (o) => conn.log(`file.save ${operationId} reply state ${o.state}`) },
    );
    if (op.state !== "unknown") store.remove(operationId);
    return { operationId, operation: op, error: null };
  } catch (e) {
    if (e instanceof RpcError) {
      // Admission refusals with these kinds have no effects; anything else needs a lookup.
      const noEffect = ["conflict", "notFound", "limit", "operationMismatch", "permissionDenied", "unsupported", "draining", "unstable"];
      if (e.data && noEffect.includes(e.data.kind)) store.remove(operationId);
      else if (e.code === -32602 || e.code === -32601) store.remove(operationId);
      return { operationId, operation: null, error: e };
    }
    throw e;
  }
}
