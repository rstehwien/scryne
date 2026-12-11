// A Node host of the WebAssembly client core (`scryne-client` built for
// wasm32-unknown-unknown). The core does the protocol; this host supplies
// what the core does not own: the WebSocket, the clock, randomness, storage
// for pending-save records and the screen output. It uses only Node's
// standard library: the global WebSocket and WebAssembly APIs.
//
// It connects, synchronizes, attaches to a session, types into it, and
// resolves a save conflict against a real daemon: the file is changed
// behind the observed revision, the save conflicts, the core shows both
// texts, and the user's text is saved over the current revision.
//
// Environment: SCRYNE_WASM (the module), SCRYNE_URL, SCRYNE_WORKSPACE,
// SCRYNE_TOKEN_FILE, SCRYNE_SESSION (a running session showing `ready`),
// SCRYNE_FILE (a file under a root; it is changed and saved), SCRYNE_PENDING
// (a directory for pending-save records). Trust the daemon's certificate
// with NODE_EXTRA_CA_CERTS. The conformance tests
// (`app/integration-tests/tests/conformance.rs`) set all of this up. Exit
// status 0 when every step passed.

import { randomBytes } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const env = (name) => {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is not set`);
  return value;
};

// SCRYNE_TRACE=1 prints every message and effect on standard error.
const trace = Boolean(process.env.SCRYNE_TRACE);
const id = () => randomBytes(16).toString("base64url");
const now = () => Math.floor(performance.now());

class Core {
  constructor(bytes) {
    const module = new WebAssembly.Module(bytes);
    this.exports = new WebAssembly.Instance(module, {}).exports;
  }

  #call(fn, bytes) {
    const at = this.exports.scryne_input(bytes.length);
    new Uint8Array(this.exports.memory.buffer, at, bytes.length).set(bytes);
    const length = fn(bytes.length);
    const out = new Uint8Array(this.exports.memory.buffer, this.exports.scryne_output(), length).slice();
    const json = new DataView(out.buffer).getUint32(0, true);
    const effects = JSON.parse(new TextDecoder().decode(out.subarray(4, 4 + json)));
    const blob = out.subarray(4 + json);
    return effects.map((effect) =>
      effect.type === "binary" ? { type: "binary", bytes: blob.slice(effect.at, effect.at + effect.length) } : effect,
    );
  }

  start(config) {
    return this.#call(this.exports.scryne_start, new TextEncoder().encode(JSON.stringify(config)));
  }

  event(event) {
    return this.#call(this.exports.scryne_event, new TextEncoder().encode(JSON.stringify(event)));
  }

  binary(bytes) {
    return this.#call(this.exports.scryne_binary, bytes);
  }
}

/// The host adapter: carries out the core's effects and feeds it events.
class Host {
  constructor(core, url, pending) {
    this.core = core;
    this.url = url;
    this.pending = pending;
    this.socket = null;
    this.timer = null;
    this.waiters = [];
    this.seen = [];
  }

  feed(effects) {
    for (const effect of effects) {
      if (trace) console.error("effect:", JSON.stringify(effect).slice(0, 300));
      switch (effect.type) {
        case "open":
          this.open();
          break;
        case "send":
          this.socket.send(effect.text);
          break;
        case "binary":
          this.socket.send(effect.bytes);
          break;
        case "close":
          this.socket?.close(effect.code === 1000 ? 1000 : 4000 + (effect.code % 1000), effect.reason.slice(0, 120));
          break;
        case "wake":
          clearTimeout(this.timer);
          this.timer = setTimeout(() => this.feed(this.core.event({ type: "tick", now: now() })), Math.max(0, effect.at - now()));
          break;
        case "store":
          try {
            writeFileSync(join(this.pending, `${effect.record.operationId}.json`), JSON.stringify(effect.record), { mode: 0o600 });
          } catch (error) {
            this.feed(this.core.event({ type: "storeRefused", operationId: effect.record.operationId, reason: String(error) }));
          }
          break;
        case "forget":
          rmSync(join(this.pending, `${effect.operationId}.json`), { force: true });
          break;
        default:
          this.seen.push(effect);
          if (effect.type === "failed" || effect.type === "lost" || effect.type === "notice" || effect.type === "unknown") {
            console.error("core:", JSON.stringify(effect));
          }
      }
    }
    this.waiters = this.waiters.filter((waiter) => !waiter());
  }

  open() {
    const socket = new WebSocket(this.url, "scryne.rpc");
    socket.binaryType = "arraybuffer";
    socket.onopen = () => this.feed(this.core.event({ type: "opened", now: now() }));
    socket.onmessage = (message) => {
      const binary = typeof message.data !== "string";
      if (trace) console.error(binary ? `binary ${message.data.byteLength} bytes` : `text ${message.data.slice(0, 300)}`);
      this.feed(
        binary
          ? this.core.binary(new Uint8Array(message.data))
          : this.core.event({ type: "text", data: message.data, now: now() }),
      );
    };
    socket.onclose = (close) => {
      if (this.socket === socket) this.feed(this.core.event({ type: "closed", code: close.code }));
    };
    this.socket = socket;
  }

  /// Resolves with the first effect seen from now on that `test` accepts.
  until(what, test, ms = 15000) {
    return new Promise((resolve, reject) => {
      const start = this.seen.length;
      const timeout = setTimeout(() => reject(new Error(`timed out waiting for ${what}`)), ms);
      const check = () => {
        const found = this.seen.slice(start).find(test);
        if (found) {
          clearTimeout(timeout);
          resolve(found);
        }
        return Boolean(found);
      };
      if (!check()) this.waiters.push(check);
    });
  }

  send(event) {
    this.feed(this.core.event(event));
  }
}

const count = (rows, text) => rows.filter((row) => row.includes(text)).length;

async function main() {
  const pending = env("SCRYNE_PENDING");
  mkdirSync(pending, { recursive: true, mode: 0o700 });
  const core = new Core(readFileSync(env("SCRYNE_WASM")));
  const host = new Host(core, env("SCRYNE_URL"), pending);
  const ok = (step, detail) => console.log(`ok ${step}${detail ? ` ${detail}` : ""}`);

  host.feed(
    core.start({
      workspaceId: env("SCRYNE_WORKSPACE"),
      secret: readFileSync(env("SCRYNE_TOKEN_FILE"), "utf8").trim(),
      installationId: id(),
      instanceId: id(),
      name: "scryne-node-host",
      version: "0",
    }),
  );
  const synced = host.until("synced", (e) => e.type === "synced");
  // A refused upgrade, such as the daemon's HTTP 429 when this machine has
  // used up its authentication attempts, reaches a WebSocket host only as a
  // close: retry with the protocol's backoff while the core says it may help.
  // A refusal it cannot help, such as a daemon of another protocol version
  // (the core speaks exactly one), ends the run with its reason.
  let connected = null;
  for (const delay of [1, 2, 4, 8, 16]) {
    const outcome = host.until("connected", (e) => e.type === "connected" || e.type === "lost", 20000);
    host.send({ type: "connect", now: now() });
    const seen = await outcome;
    if (seen.type === "connected") {
      connected = seen;
      break;
    }
    if (!seen.retryable) throw new Error(`could not connect: ${seen.reason}`);
    await new Promise((resolve) => setTimeout(resolve, delay * (500 + Math.random() * 1000)));
  }
  if (!connected) throw new Error("could not connect");
  ok("connect", `connection ${connected.connectionId}`);
  const sync = await synced;
  ok("sync", `sequence ${sync.sequence}, ${sync.roots.length} roots, ${sync.sessions} sessions`);

  const session = env("SCRYNE_SESSION");
  const first = host.until("the checkpoint", (e) => e.type === "screen" && count(e.rows, "ready") > 0);
  host.send({ type: "attach", sessionId: session });
  const screen = await first;
  ok("attach", `screen ${JSON.stringify(screen.rows.filter((row) => row))}`);

  const typed = "wasm-typed";
  const echoed = host.until("the echo", (e) => e.type === "screen" && count(e.rows, typed) >= 2);
  const delivered = host.until("delivery", (e) => e.type === "delivered");
  host.send({ type: "type", text: `${typed}\r` });
  const outcome = await delivered;
  const after = await echoed;
  ok("input", `${outcome.bytes} bytes delivered; screen ${JSON.stringify(after.rows.filter((row) => row))}`);

  const file = env("SCRYNE_FILE");
  const observed = host.until("stat", (e) => e.type === "stat");
  host.send({ type: "stat", path: file });
  const stat = await observed;
  ok("stat", `revision ${stat.revision}, ${stat.length} bytes`);

  // Another writer changes the file after the user observed it.
  const theirs = "changed by another writer\n";
  writeFileSync(file, theirs);
  const mine = "saved from the wasm core\n";
  const conflicted = host.until("the conflict", (e) => e.type === "conflict" || e.type === "saved" || e.type === "failed");
  host.send({ type: "save", path: file, expectedRevision: stat.revision, text: mine, operationId: id(), now: Date.now() });
  const conflict = await conflicted;
  if (conflict.type !== "conflict") throw new Error(`expected a conflict, got ${JSON.stringify(conflict)}`);
  if (conflict.mine !== mine || conflict.theirs !== theirs) throw new Error(`wrong sides: ${JSON.stringify(conflict)}`);
  ok("conflict", `current revision ${conflict.current}`);
  process.stdout.write(conflict.sideBySide);

  const saved = host.until("the save", (e) => e.type === "saved" || e.type === "failed" || e.type === "conflict");
  host.send({ type: "choose", choice: "mine", operationId: id(), now: Date.now() });
  const result = await saved;
  if (result.type !== "saved") throw new Error(`expected a save, got ${JSON.stringify(result)}`);
  const onDisk = readFileSync(file, "utf8");
  if (onDisk !== mine) throw new Error(`the file holds ${JSON.stringify(onDisk)}`);
  const left = readdirSync(pending);
  if (left.length !== 0) throw new Error(`pending records left: ${left}`);
  ok("resolve", `kept mine: ${result.effect} at revision ${result.revision}; no pending record left`);

  host.send({ type: "close" });
  clearTimeout(host.timer);
}

main().then(
  () => process.exit(0),
  (error) => {
    console.error(`FAIL ${error.message}`);
    process.exit(1);
  },
);
