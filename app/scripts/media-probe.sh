#!/usr/bin/env bash
# Spec 009 Phase 05's native check of video and audio in the Browser
# Preview, on scratch state only:
#   scripts/media-probe.sh [SCRATCH_DIR]
# Writes the decoding fixtures (scripts/preview-fixtures.sh), a saved page
# that plays two of them (fixtures/previews/media-page.html), a copy of the
# MP4 with unknown codec tags and a large 1080p video (LARGE_SECONDS, 90 by
# default, about 330 MB) into SCRATCH_DIR/project/media, then runs the
# `media-probe` binary (feature `previews`) with a scratch config, state
# directory and a recording opener (nothing real is launched). Playback is
# muted. Set PROBE_SHOT to a screenshot command (OUT TITLE) to save a
# picture of each step. Needs ffmpeg (see preview-fixtures.sh).
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
scratch="${1:-$(mktemp -d)}"
media="$scratch/project/media"

rm -rf "$scratch/state" "$scratch/shots"
mkdir -p "$media" "$scratch/state" "$scratch/shots"
"$here/scripts/preview-fixtures.sh" "$media" > /dev/null
rm -f "$media/probe.html"
cp "$here/fixtures/previews/media-page.html" "$media/media-page.html"
# The same file with codec tags no decoder knows.
python3 -c 'import sys; d = open(sys.argv[1], "rb").read(); open(sys.argv[2], "wb").write(d.replace(b"avc1", b"zzz1").replace(b"mp4a", b"zzz2"))' \
  "$media/h264-aac.mp4" "$media/unknown-codec.mp4"
if [ ! -s "$media/large.mp4" ]; then
  ffmpeg -hide_banner -loglevel error -y -f lavfi -i "testsrc2=size=1920x1080:rate=30:duration=${LARGE_SECONDS:-90}" \
    -f lavfi -i "sine=frequency=330:sample_rate=48000:duration=${LARGE_SECONDS:-90}" \
    -c:v libx264 -preset ultrafast -b:v 30M -maxrate 30M -bufsize 60M -pix_fmt yuv420p -c:a aac -shortest "$media/large.mp4"
fi
printf '#!/bin/sh\nprintf "%%s\\n" "$#" "$@" >> "%s/opened.log"\n' "$scratch" > "$scratch/opener"
chmod +x "$scratch/opener"

cd "$here"
cargo build --features previews --bin media-probe
SCRYNE_CONFIG="$scratch/settings.jsonc" SCRYNE_STATE_DIR="$scratch/state" SCRYNE_OPENER="$scratch/opener" \
  target/debug/media-probe "$scratch/project" "$scratch/shots"
echo "scratch: $scratch"
