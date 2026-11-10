#!/usr/bin/env bash
# Spec 009 Phase 03's native Browser Preview check, on scratch state only:
#   scripts/browser-probe.sh [SCRATCH_DIR]
# Serves fixtures/browser-probe on a free 127.0.0.1 port, runs the
# `browser-probe` binary (feature `previews`) against it with a scratch
# config, state directory and a recording opener (nothing real is launched),
# then stops the server. Set PROBE_SHOT to a screenshot command (OUT TITLE)
# to save a picture of each step.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
scratch="${1:-$(mktemp -d)}"
port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
serve="$(port)"
closed="$(port)"

rm -rf "$scratch/state" "$scratch/shots" "$scratch/opened.log"
mkdir -p "$scratch/state" "$scratch/shots"
printf '#!/bin/sh\nprintf "%%s\\n" "$#" "$@" >> "%s/opened.log"\n' "$scratch" > "$scratch/opener"
chmod +x "$scratch/opener"

python3 -m http.server "$serve" --bind 127.0.0.1 --directory "$here/fixtures/browser-probe" > "$scratch/server.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
sleep 1

cd "$here"
cargo build --features previews --bin browser-probe
SCRYNE_CONFIG="$scratch/settings.jsonc" SCRYNE_STATE_DIR="$scratch/state" SCRYNE_OPENER="$scratch/opener" \
  PROBE_OPENED="$scratch/opened.log" \
  target/debug/browser-probe "http://127.0.0.1:$serve/" "http://127.0.0.1:$closed/" "$scratch/shots"
echo "scratch: $scratch"
