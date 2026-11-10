#!/usr/bin/env bash
# Spec 009 Phase 06's native check of project launch and terminal
# inspection, on scratch state only:
#   scripts/inspect-probe.sh [SCRATCH_DIR]
# Writes a scratch settings.jsonc with a plain shell and a stub `claude`
# agent profile that only prints (no real agent runs), then runs the
# `inspect-probe` binary (feature `previews`), which makes its project
# folders under SCRATCH_DIR/projects. Set PROBE_SHOT to a screenshot command
# (OUT TITLE) to save a picture of each step.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
scratch="${1:-$(mktemp -d)}"

rm -rf "$scratch/projects" "$scratch/state" "$scratch/shots"
mkdir -p "$scratch/projects" "$scratch/state" "$scratch/shots"
cat > "$scratch/settings.jsonc" <<'SETTINGS'
{
  "default_profile": "shell",
  "profiles": {
    "shell": { "shell": ["bash", "--norc", "--noprofile"] },
    // A stub agent: prints a line, then the shell stays. No real agent CLI.
    "claude": { "shell": ["bash", "--norc", "--noprofile"], "command": "printf 'stub agent\\n'", "agent": true, "icon": "claude" },
  },
}
SETTINGS

cd "$here"
cargo build --features previews --bin inspect-probe
SCRYNE_CONFIG="$scratch/settings.jsonc" SCRYNE_STATE_DIR="$scratch/state" \
  target/debug/inspect-probe "$scratch/projects" "$scratch/shots"
echo "scratch: $scratch"
