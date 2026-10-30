// Terminal sessions are owned here, not by React panels. Each session has one
// xterm.js instance rendered into a detached host element; a panel only borrows
// that element while mounted. The PTY itself lives in the main process.

import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { attention } from "./attention";

// Trial-only watcher. A real watcher would be configurable per launch profile.
const ATTENTION_PATTERN = /NEEDS_INPUT|[Pp]assword:\s*$/m;

export class TerminalSession {
  readonly term: Terminal;
  readonly fit = new FitAddon();
  readonly host = document.createElement("div");
  pid: number | undefined;
  createdPty = false;
  exited = false;
  private opened = false;
  private ready = false;
  private early: string[] = [];

  constructor(readonly id: string, cwd?: string) {
    this.host.className = "terminal-host";
    this.term = new Terminal({ scrollback: 5000, fontSize: 13, allowProposedApi: false });
    this.term.loadAddon(this.fit);
    this.term.onData((d) => window.scryne.pty.write(id, d));
    this.term.onResize(({ cols, rows }) => window.scryne.pty.resize(id, cols, rows));
    window.scryne.pty.ensure({ id, cwd, cols: 80, rows: 24 }).then((r) => {
      this.pid = r.pid;
      this.createdPty = r.created;
      if (r.replay) this.term.write(r.replay); // renderer reload: show recent output of the live PTY
      for (const d of this.early) this.term.write(d);
      this.early = [];
      this.ready = true;
    });
  }

  receive(data: string) {
    if (!this.ready) this.early.push(data);
    else this.term.write(data);
    if (ATTENTION_PATTERN.test(data)) attention.raise(`terminal:${this.id}`, "output matched watcher");
  }

  attach(container: HTMLElement) {
    if (this.host.parentElement !== container) container.appendChild(this.host);
    if (!this.opened) {
      this.term.open(this.host);
      this.opened = true;
    }
    this.refit();
  }

  detach(container: HTMLElement) {
    if (this.host.parentElement === container) container.removeChild(this.host);
  }

  refit() {
    if (!this.host.isConnected || this.host.clientWidth === 0) return;
    try {
      this.fit.fit();
    } catch {
      /* not measurable while hidden */
    }
  }

  /** Plain text of the whole buffer, for trial assertions. */
  text() {
    const b = this.term.buffer.active;
    const out: string[] = [];
    for (let i = 0; i < b.length; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
    return out.join("\n");
  }
}

const sessions = new Map<string, TerminalSession>();

window.scryne.pty.onData((id, data) => sessions.get(id)?.receive(data));
window.scryne.pty.onExit((id) => {
  const s = sessions.get(id);
  if (s) s.exited = true;
});

export const terminals = {
  get(id: string, cwd?: string) {
    let s = sessions.get(id);
    if (!s) {
      s = new TerminalSession(id, cwd);
      sessions.set(id, s);
    }
    return s;
  },
  peek: (id: string) => sessions.get(id),
  all: () => [...sessions.values()],
};
