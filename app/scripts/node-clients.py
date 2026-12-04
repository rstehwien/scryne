#!/usr/bin/env python3
"""Runs the Node clients against a real, isolated scryned (Linux and macOS).

  node-clients.py a04    the independent TypeScript light client
                         (app/node/light-client) and the same scenario
                         through scry; their observations are compared
  node-clients.py wasm   the Node host of the WebAssembly client core
                         (app/node/wasm-host.mjs)
  node-clients.py        both

The daemon gets its own state, settings and a private WSS listener on
localhost with a throwaway CA, which Node trusts through
NODE_EXTRA_CA_CERTS; nothing touches your own daemon or profiles. It needs
cargo, node (24 or newer) and openssl. --keep leaves the daemon running and
its directory in place, and prints where. Exit status 0 when everything
passed.
"""

import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
DEBUG = APP / "target" / "debug"
WASM = APP / "target" / "wasm32-unknown-unknown" / "release" / "scryne_client.wasm"

FIXTURE = r"""#!/bin/sh
printf '\033]0;a04-fixture\007'
printf 'plain \033[1;31mbold-red\033[0m \033[38;2;10;20;30mrgb\033[0m \346\274\242\345\255\227 end\n'
printf 'line two\n'
exec cat
"""
NOTES = "first line\nsecond line\n"
SAVED = "first line\nsecond line\nthird line\n"


def run(args, env=None, stdin=None, check=True):
    done = subprocess.run(args, env=env, input=stdin, capture_output=True, text=True, check=False)
    if check and done.returncode != 0:
        sys.exit(f"{' '.join(map(str, args))} failed ({done.returncode}): {done.stderr.strip()}")
    return done


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Daemon:
    """An isolated daemon with a private WSS listener and a scry profile."""

    def __init__(self, keep):
        self.keep = keep
        self.dir = Path(tempfile.mkdtemp(prefix="scryne-node-clients-"))
        self.port = free_port()
        self.url = f"wss://localhost:{self.port}/rpc"
        self.env = {k: v for k, v in os.environ.items() if k != "SCRYNED_RUNTIME_DIR"}
        self.env.update(
            PATH=f"{DEBUG}{os.pathsep}{os.environ['PATH']}",
            SCRYNED_STATE_DIR=str(self.dir / "state"),
            SCRYNED_CONFIG=str(self.dir / "settings.jsonc"),
            SCRYNE_CLIENT_DIR=str(self.dir / "client"),
            SCRYNE_CREDENTIAL_STORE="file",
        )
        tls = self.dir / "tls"
        tls.mkdir(mode=0o700)
        ssl = ["openssl", "req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes"]
        run([*ssl, "-x509", "-days", "2", "-subj", "/CN=scryne-node-clients", "-keyout", tls / "ca.key", "-out", tls / "ca.pem"])
        run([*ssl, "-subj", "/CN=localhost", "-keyout", tls / "node.key", "-out", tls / "node.csr"])
        (tls / "node.ext").write_text("subjectAltName=DNS:localhost,IP:127.0.0.1\nextendedKeyUsage=serverAuth\n")
        run(["openssl", "x509", "-req", "-in", tls / "node.csr", "-CA", tls / "ca.pem", "-CAkey", tls / "ca.key",
             "-CAcreateserial", "-days", "2", "-extfile", tls / "node.ext", "-out", tls / "node.pem"])
        for key in ("ca.key", "node.key"):
            (tls / key).chmod(0o600)
        self.ca = tls / "ca.pem"
        listeners = [{"address": "127.0.0.1:0"},
                     {"address": f"127.0.0.1:{self.port}", "certificateFile": str(tls / "node.pem"),
                      "keyFile": str(tls / "node.key")}]
        (self.dir / "settings.jsonc").write_text(json.dumps({"listeners": listeners}))
        run(["scryned", "start"], env=self.env)
        descriptor = json.loads((self.dir / "state" / "run" / "endpoint.json").read_text())
        self.workspace = descriptor["workspaceId"]
        secret = self.mint("scry")
        run(["scry", "login", "nodes", "--url", self.url, "--workspace", self.workspace, "--ca", self.ca],
            env=self.env, stdin=secret + "\n")
        self.token = self.dir / "token"
        self.token.write_text(self.mint("node") + "\n")
        self.token.chmod(0o600)

    def mint(self, label):
        return run(["scryned", "token", "new", "--label", label], env=self.env).stdout.strip().splitlines()[-1]

    def scry(self, *args, stdin=None, check=True):
        return run(["scry", *map(str, args)], env=self.env, stdin=stdin, check=check)

    def root(self, name):
        work = self.dir / name
        work.mkdir(mode=0o700)
        self.scry("root", "add", work)
        return work

    def node_env(self, **extra):
        env = dict(self.env, NODE_EXTRA_CA_CERTS=str(self.ca), SCRYNE_URL=self.url,
                   SCRYNE_WORKSPACE=self.workspace, SCRYNE_TOKEN_FILE=str(self.token))
        env.update({key: str(value) for key, value in extra.items()})
        return env

    def stop(self):
        if self.keep:
            print(f"kept: the daemon runs with SCRYNED_STATE_DIR={self.env['SCRYNED_STATE_DIR']} "
                  f"SCRYNED_CONFIG={self.env['SCRYNED_CONFIG']} SCRYNE_CLIENT_DIR={self.env['SCRYNE_CLIENT_DIR']}")
            return
        inspect = self.scry("daemon", "inspect", check=False).stdout
        revision = re.search(r"^revision\t(\S+)", inspect, re.MULTILINE)
        sessions = [line.split("\t")[0] for line in self.scry("ls", check=False).stdout.splitlines()
                    if line.split("\t")[2:3] == ["running"]]
        if revision:
            self.scry("daemon", "stop", "--rev", revision.group(1), *[a for s in sessions for a in ("--session", s)],
                      check=False)
        shutil.rmtree(self.dir, ignore_errors=True)


# ----- scry's side of A04 ---------------------------------------------------

SGR = re.compile(r"\x1b\[([0-9;]*)m")


def runs_of(segment):
    """A rendered row's runs: (text, fg, flags) from scry's SGR output."""
    runs = []
    attrs = (None, 0)
    for part in re.split(r"(\x1b\[[0-9;?]*[A-Za-z])", segment):
        match = SGR.fullmatch(part)
        if match:
            codes = [int(c) for c in match.group(1).split(";") if c]
            fg, flags, i = None, 0, 0
            bits = {1: 1, 2: 2, 3: 4, 4: 8, 21: 16, 5: 32, 7: 64, 8: 128, 9: 256}
            while i < len(codes):
                code = codes[i]
                if code == 38 and codes[i + 1] == 5:
                    fg, i = codes[i + 2], i + 3
                    continue
                if code == 38 and codes[i + 1] == 2:
                    fg, i = "#{:02x}{:02x}{:02x}".format(*codes[i + 2:i + 5]), i + 5
                    continue
                flags |= bits.get(code, 0)
                i += 1
            attrs = (fg, flags)
        elif part and not part.startswith("\x1b"):
            runs.append((part, *attrs))
    return runs


def last_screen(raw):
    """The last whole screen scry drew: rows, row-0 runs and the cursor."""
    frame = raw.split("\x1b[?25l")[-1]
    body, _, tail = frame.partition("\x1b[0m\x1b[J")
    rows = {}
    for index, segment in re.findall(r"\x1b\[(\d+);1H(.*?)(?=\x1b\[\d+;1H|$)", body, re.DOTALL):
        rows[int(index) - 1] = segment
    texts = [re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", rows[i]).rstrip() for i in sorted(rows)]
    while texts and not texts[-1]:
        texts.pop()
    cursor = re.search(r"\x1b\[(\d+);(\d+)H", tail)
    return {"rows": texts, "runs0": runs_of(rows.get(0, "")),
            "cursor": {"row": int(cursor.group(1)) - 1, "col": int(cursor.group(2)) - 1} if cursor else None}


class Attach:
    """`scry attach` through pipes, as a script would use it."""

    def __init__(self, daemon, session):
        self.process = subprocess.Popen(["scry", "attach", session], env=daemon.env, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.seen = b""
        self.thread = threading.Thread(target=self.read, daemon=True)
        self.thread.start()

    def read(self):
        while chunk := self.process.stdout.read1(65536):
            self.seen += chunk

    def wait_for(self, test):
        deadline = time.time() + 10
        while time.time() < deadline:
            screen = last_screen(self.seen.decode(errors="replace"))
            if test(screen):
                return screen
            time.sleep(0.1)
        sys.exit(f"scry attach never showed the expected screen: {self.seen[-2000:]!r}")

    def type(self, text):
        self.process.stdin.write(text.encode())
        self.process.stdin.flush()

    def detach(self):
        self.type("\x1d")
        self.process.wait(timeout=10)
        self.thread.join(timeout=5)
        return self.process.returncode, self.process.stderr.read().decode(errors="replace")


def scry_a04(daemon, work):
    """A04 through scry: the same steps, as observations of the same shape."""
    obs = {}
    version = daemon.scry("version").stdout
    obs["initialize"] = {"version": re.search(r"protocol (\S+)", version).group(1),
                         "workspaceId": re.search(r"workspace (\S+)", version).group(1)}
    roots = [line.split("\t")[2] for line in daemon.scry("root", "list").stdout.splitlines()]
    obs["sync"] = {"roots": sorted(roots)}
    session = daemon.scry("new", "--cwd", work, "--", "/bin/sh", work / "fixture.sh").stdout.strip()
    obs["create"] = {"created": bool(session)}
    attach = Attach(daemon, session)
    obs["screen:initial"] = attach.wait_for(lambda s: "line two" in s["rows"])
    attach.type("hello\r")
    obs["screen:afterInput"] = attach.wait_for(lambda s: s["rows"].count("hello") >= 2)
    code, notices = attach.detach()
    # scry reports refused or uncertain input on standard error.
    obs["input"] = {"detached": code, "notices": notices.strip()}

    notes = work / "notes.txt"
    notes.write_text(NOTES)
    fields = daemon.scry("stat", notes).stdout.split()
    revision = fields[0]
    obs["stat"] = dict(zip(["length", "sha256", "kind", "mediaType", "encodingHint", "lineEndings"], fields[1:]))
    read = subprocess.run(["scry", "cat", notes], env=daemon.env, capture_output=True, check=True).stdout
    obs["read"] = {"length": str(len(read)), "sha256": hashlib.sha256(read).hexdigest(), "text": read.decode()}
    saved = daemon.scry("put", notes, "--rev", revision, stdin=SAVED).stdout.split()
    after = daemon.scry("stat", notes).stdout.split()
    obs["save"] = {"effect": saved[1], "revision": saved[0] == after[0], "length": after[1], "sha256": after[2]}
    stale = daemon.scry("put", notes, "--rev", revision, stdin="stale\n", check=False)
    obs["staleSave"] = {"exit": stale.returncode, "conflict": "conflict" in stale.stderr}
    missing = daemon.scry("stat", work / "missing.txt", check=False)
    obs["error:missingFile"] = {"exit": missing.returncode, "message": missing.stderr.strip()}

    again = Attach(daemon, session)
    obs["screen:reattached"] = again.wait_for(lambda s: s["rows"].count("hello") >= 2)
    again.detach()
    line = next(line for line in daemon.scry("ls").stdout.splitlines() if line.startswith(session))
    ended = daemon.scry("end", session, "--rev", line.split("\t")[1], check=False)
    state = next(line for line in daemon.scry("ls").stdout.splitlines() if line.startswith(session)).split("\t")[2]
    obs["end"] = {"exit": ended.returncode, "state": state}
    return obs


def ts_runs(runs):
    """The TypeScript client's row-0 runs in scry's shape: blanks merge."""
    out = []
    for run in runs:
        text = run["text"] if run["text"] is not None else " " * run["n"]
        attrs = (run["fg"], run["flags"] or 0)
        if out and out[-1][1:] == attrs:
            out[-1] = (out[-1][0] + text, *attrs)
        else:
            out.append((text, *attrs))
    while out and out[-1][0].strip() == "" and out[-1][1:] == (None, 0):
        out.pop()
    return out


def scry_runs(runs):
    out = []
    for text, fg, flags in runs:
        if out and out[-1][1:] == (fg, flags):
            out[-1] = (out[-1][0] + text, fg, flags)
        else:
            out.append((text, fg, flags))
    while out and out[-1][0].strip() == "" and out[-1][1:] == (None, 0):
        out.pop()
    return out


def a04(daemon):
    work = daemon.root("a04")
    (work / "fixture.sh").write_text(FIXTURE)
    (work / "notes.txt").write_text(NOTES)
    out = daemon.dir / "a04-out"
    out.mkdir()
    client = APP / "node" / "light-client" / "a04.ts"
    done = run(["node", client], env=daemon.node_env(SCRYNE_ROOT=work, A04_OUT=out), check=False)
    if done.returncode != 0:
        print(done.stderr)
        sys.exit(f"the TypeScript client failed ({done.returncode})")
    ts = {}
    for line in (out / "observations.jsonl").read_text().splitlines():
        observation = json.loads(line)
        key = observation["step"] + (f":{observation.get('phase') or observation.get('case')}"
                                     if observation["step"] in ("screen", "error") else "")
        ts[key] = observation
    sc = scry_a04(daemon, work)

    pairs = [
        ("initialize: protocol and workspace", (f"{ts['initialize']['version']['major']}.{ts['initialize']['version']['minor']}",
                                                ts["initialize"]["workspaceId"]),
         (sc["initialize"]["version"], sc["initialize"]["workspaceId"])),
        ("sync: roots", sorted(ts["sync"]["roots"]), sc["sync"]["roots"]),
        ("create: a session", ts["create"]["operationState"] == "succeeded", sc["create"]["created"]),
    ]
    for phase in ("initial", "afterInput", "reattached"):
        t, s = ts[f"screen:{phase}"], sc[f"screen:{phase}"]
        pairs.append((f"screen {phase}: rows", t["rows"], s["rows"]))
        pairs.append((f"screen {phase}: cursor", t["cursor"], s["cursor"]))
        pairs.append((f"screen {phase}: row 0 text and attributes", ts_runs(t["runs0"]), scry_runs(s["runs0"])))
    pairs += [
        ("input: no byte refused or uncertain", (ts["input"]["refused"], 0),
         ("0" if not sc["input"]["notices"] else sc["input"]["notices"], sc["input"]["detached"])),
        ("stat", {k: ts["stat"][k] for k in sc["stat"]}, sc["stat"]),
        ("read", {k: ts["read"][k] for k in ("length", "sha256", "text")}, sc["read"]),
        ("save: effect, length, sha256", (ts["save"]["effect"], ts["save"]["length"], ts["save"]["sha256"]),
         (sc["save"]["effect"], sc["save"]["length"], sc["save"]["sha256"])),
        ("stale save: a conflict, nothing written", (ts["staleSave"]["kind"], ts["staleSave"]["disposition"]),
         ("conflict" if sc["staleSave"]["conflict"] and sc["staleSave"]["exit"] == 1 else "?", "none")),
        ("missing file: notFound, no effect", ts["error:missingFile"]["kind"],
         "notFound" if sc["error:missingFile"]["exit"] == 1 and "No such file" in sc["error:missingFile"]["message"] else "?"),
        ("end: the session exited", ts["end"]["state"], "exited" if sc["end"]["state"].startswith("exited") else sc["end"]["state"]),
    ]
    failed = 0
    for name, t, s in pairs:
        same = t == s
        failed += not same
        print(f"{'same' if same else 'DIFFERS'}\t{name}" + ("" if same else f"\n\tts:   {t}\n\tscry: {s}"))
    print("TypeScript only (scry cannot express it):")
    for key in ("error:unknownMethod", "error:unknownField", "reconnect", "lookup"):
        print(f"\t{key}: {json.dumps({k: v for k, v in ts[key].items() if k != 'step'})}")
    print(f"\ttitle: {ts['screen:initial']['title']!r} (scry attach does not show the title)")
    return failed == 0


def wasm(daemon):
    run(["cargo", "build", "-p", "scryne-client", "--target", "wasm32-unknown-unknown", "--release"], env=None)
    work = daemon.root("wasm")
    (work / "notes.txt").write_text("original\n")
    session = daemon.scry("new", "--cwd", work, "--", "/bin/sh", "-c", "echo ready; exec cat").stdout.strip()
    env = daemon.node_env(SCRYNE_WASM=WASM, SCRYNE_SESSION=session, SCRYNE_FILE=work / "notes.txt",
                          SCRYNE_PENDING=daemon.dir / "wasm-pending")
    done = subprocess.run(["node", APP / "node" / "wasm-host.mjs"], env=env, check=False, timeout=120)
    return done.returncode == 0


def main():
    args = [arg for arg in sys.argv[1:] if arg != "--keep"]
    which = args[0] if args else "all"
    if which not in ("a04", "wasm", "all"):
        sys.exit(__doc__)
    os.chdir(APP)
    sys.stdout.reconfigure(line_buffering=True)
    run(["cargo", "build", "-p", "scryned", "-p", "scry"])
    daemon = Daemon("--keep" in sys.argv)
    results = {}
    try:
        if which in ("a04", "all"):
            print("== A04: the TypeScript light client and scry")
            results["a04"] = a04(daemon)
        if which in ("wasm", "all"):
            print("== The Node host of the WebAssembly core")
            results["wasm"] = wasm(daemon)
    finally:
        daemon.stop()
    for name, ok in results.items():
        print(f"{name}: {'passed' if ok else 'FAILED'}")
    sys.exit(0 if all(results.values()) else 1)


if __name__ == "__main__":
    main()
