#!/usr/bin/env bash
# Spec 009's preview fixtures, generated rather than committed:
#   scripts/preview-fixtures.sh [OUT_DIR]   (default: target/preview-fixtures)
# Writes probe.html and three-second decoding fixtures: MP4 (H.264/AAC),
# MKV (VP9/Opus), WAV (PCM), plus corrupt.mp4 (random bytes, must fail).
# Needs ffmpeg with libx264, libvpx-vp9, libopus and its native AAC encoder.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$here/target/preview-fixtures}"
mkdir -p "$out"

ff() { ffmpeg -hide_banner -loglevel error -y "$@"; }
video=(-f lavfi -i "testsrc2=size=320x240:rate=25:duration=3")
audio=(-f lavfi -i "sine=frequency=440:sample_rate=48000:duration=3")

cp "$here/fixtures/previews/probe.html" "$out/probe.html"
ff "${video[@]}" "${audio[@]}" -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest "$out/h264-aac.mp4"
ff "${video[@]}" "${audio[@]}" -c:v libvpx-vp9 -b:v 300k -c:a libopus -shortest "$out/vp9-opus.mkv"
ff "${audio[@]}" -c:a pcm_s16le "$out/pcm.wav"
head -c 65536 /dev/urandom > "$out/corrupt.mp4"

echo "$out"
