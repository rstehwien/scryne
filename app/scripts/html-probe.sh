#!/usr/bin/env bash
# Spec 009 Phase 04's native check of saved HTML in the Browser Preview,
# on scratch state only:
#   scripts/html-probe.sh [SCRATCH_DIR]
# Copies fixtures/previews/site into a scratch project (with escape.txt, a
# symlink out of it), serves fixtures/previews/web on a free 127.0.0.1 port,
# runs the `html-probe` binary (feature `previews`) with a scratch config,
# state directory and a recording opener (nothing real is launched), then
# stops the server. Set PROBE_SHOT to a screenshot command (OUT TITLE) to
# save a picture of each step.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
scratch="${1:-$(mktemp -d)}"
port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
serve="$(port)"

rm -rf "$scratch/project" "$scratch/outside" "$scratch/state" "$scratch/shots"
mkdir -p "$scratch/project" "$scratch/outside" "$scratch/state" "$scratch/shots"
cp -r "$here/fixtures/previews/site" "$scratch/project/site"
echo "secret outside the project" > "$scratch/outside/secret.txt"
ln -s ../../outside/secret.txt "$scratch/project/site/escape.txt"
printf '#!/bin/sh\nprintf "%%s\\n" "$#" "$@" >> "%s/opened.log"\n' "$scratch" > "$scratch/opener"
chmod +x "$scratch/opener"

python3 -m http.server "$serve" --bind 127.0.0.1 --directory "$here/fixtures/previews/web" > "$scratch/server.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
sleep 1

cd "$here"
cargo build --features previews --bin html-probe
SCRYNE_CONFIG="$scratch/settings.jsonc" SCRYNE_STATE_DIR="$scratch/state" SCRYNE_OPENER="$scratch/opener" \
  target/debug/html-probe "$scratch/project" "http://127.0.0.1:$serve/" "$scratch/shots"
echo "scratch: $scratch"
