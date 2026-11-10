#!/usr/bin/env bash
# Spec 009's native checks, on scratch state only, in real windows:
#   scripts/preview-checks.sh [SCRATCH_DIR]
# Prints the web engine's versions, writes the decoding fixtures and (on
# Linux, with gst-launch-1.0) has GStreamer decode each one, naming any
# missing decoder; then runs each probe in turn: preview-probe --auto
# (engine, codecs), browser-probe.sh, html-probe.sh, media-probe.sh (muted)
# and inspect-probe.sh. Each probe's output goes to SCRATCH_DIR/<probe>.log
# and its scratch files under SCRATCH_DIR/<probe>/; a summary line per probe
# follows. Nothing external is launched and the installed Scryne's settings
# and state are not touched. Exits non-zero if a decoder is missing or any
# check fails. PROBE_SHOT (for example scripts/x11-shot.py on Linux) saves
# screenshots of each step.
set -uo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
scratch="${1:-$(mktemp -d)}"
mkdir -p "$scratch"
cd "$here" || exit 1
failed=0

echo "== Engine"
case "$(uname -s)" in
    Linux)
        echo "WebKitGTK $(pkg-config --modversion webkit2gtk-4.1 2>/dev/null || echo 'missing (libwebkit2gtk-4.1-dev)')"
        echo "GStreamer $(pkg-config --modversion gstreamer-1.0 2>/dev/null || echo unknown)"
        echo "display: DISPLAY=${DISPLAY:-unset}, session ${XDG_SESSION_TYPE:-unknown}"
        ;;
    Darwin)
        sw_vers 2>/dev/null
        echo "WKWebView (system); macOS does not play .mkv, .flv or .ogv"
        ;;
esac

fixtures="$scratch/preview-probe"
if ! scripts/preview-fixtures.sh "$fixtures" >/dev/null; then
    echo "preview-checks.sh: could not write the fixtures (ffmpeg with libx264, libvpx and libopus?)" >&2
    exit 1
fi
if [[ "$(uname -s)" == Linux ]]; then
    if command -v gst-launch-1.0 >/dev/null; then
        # WebKitGTK plays media through GStreamer, which picks any decoder it
        # has; decode each required fixture as WebKit would.
        for file in h264-aac.mp4 vp9-opus.mkv pcm.wav; do
            if ! out="$(timeout 30 gst-launch-1.0 -q playbin "uri=file://$fixtures/$file" video-sink=fakesink audio-sink=fakesink 2>&1)"; then
                echo "MISSING decoder for $file: $(grep -m1 Missing <<<"$out" || grep -m1 ERROR <<<"$out")"
                failed=1
            fi
        done
        if [[ $failed == 0 ]]; then
            echo "GStreamer decodes MP4 (H.264/AAC), MKV (VP9/Opus) and WAV"
        else
            echo "Install the decoders: sudo apt install gstreamer1.0-libav gstreamer1.0-plugins-good gstreamer1.0-plugins-base"
        fi
    else
        echo "gst-launch-1.0 not found (gstreamer1.0-tools); decoders checked only by the probes"
    fi
fi

# run NAME COMMAND...: runs a probe, keeps its output, and counts its lines.
run() {
    local name="$1"; shift
    echo
    echo "== $name"
    "$@" > "$scratch/$name.log" 2>&1
    local status=$?
    local pass fail
    pass="$(grep -c '^PASS' "$scratch/$name.log")"
    fail="$(grep -c '^FAIL' "$scratch/$name.log")"
    grep -E '^(FAIL|INFO)' "$scratch/$name.log"
    echo "$name: $pass passed, $fail failed, exit $status (log: $scratch/$name.log)"
    if [[ $status != 0 || $fail != 0 || $pass == 0 ]]; then
        failed=1
    fi
}

# shellcheck disable=SC2016  # $1 expands in the inner shell
run preview-probe bash -c 'cargo build --features previews --bin preview-probe && target/debug/preview-probe --auto "$1"' _ "$fixtures"
run browser-probe scripts/browser-probe.sh "$scratch/browser-probe"
run html-probe scripts/html-probe.sh "$scratch/html-probe"
run media-probe scripts/media-probe.sh "$scratch/media-probe"
run inspect-probe scripts/inspect-probe.sh "$scratch/inspect-probe"

echo
if [[ $failed == 0 ]]; then
    echo "preview-checks.sh: all passed (scratch: $scratch)"
else
    echo "preview-checks.sh: something failed (above); scratch: $scratch" >&2
fi
exit "$failed"
