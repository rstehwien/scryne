#!/usr/bin/env bash
# Builds and runs the Scryne you are changing beside the installed copy, with
# a state directory of its own, so the two never overwrite each other's
# layout.json and workspace.json (README.md, "Using Scryne while developing
# it"), and a runtime directory of its own, so it runs its own scryned and
# never attaches to the installed copy's sessions. Settings are shared; set
# $SCRYNE_CONFIG to change that.
#
# Usage: scripts/scryne-dev.sh [--debug] [--fresh | --reseed] [-- ARGS...]   (from app/ or anywhere)
#   --debug   run a debug build instead of a release one
#   --fresh   empty the development state first
#   --reseed  copy the installed copy's layout and projects over the
#             development state first
#   ARGS      passed to scryne
# The first run copies the installed copy's layout and projects; later runs
# keep the development state as they left it. Saved state is kept beside it
# as a timestamped backup before --fresh or --reseed replace it.
# The development state lives in $SCRYNE_DEV_STATE_DIR, default
# $XDG_STATE_HOME/scryne-dev (~/.local/state/...) on Linux and
# ~/Library/Application Support/scryne-dev on macOS.
set -euo pipefail

readonly FILES=(layout.json workspace.json)

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

profile=(--release)
reset=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --debug) profile=(); shift ;;
        --fresh | --reseed)
            [[ -z "$reset" ]] || { echo "scryne-dev.sh: --fresh and --reseed exclude each other" >&2; exit 2; }
            reset="$1"
            shift
            ;;
        --) shift; break ;;
        *)
            echo "usage: scripts/scryne-dev.sh [--debug] [--fresh | --reseed] [-- ARGS...]" >&2
            exit 2
            ;;
    esac
done

# The installed copy's state, as app/src/paths.rs resolves it when started
# from the desktop. $SCRYNE_STATE_DIR is ignored: a terminal in a development
# copy has it set to the development state.
case "$(uname -s)" in
    Darwin) states="$HOME/Library/Application Support" ;;
    *) states="${XDG_STATE_HOME:-$HOME/.local/state}" ;;
esac
installed="$states/scryne"
dev="${SCRYNE_DEV_STATE_DIR:-$states/scryne-dev}"
if [[ "${dev%/}" == "${installed%/}" ]]; then
    echo "scryne-dev.sh: the development state would be the installed copy's ($installed)" >&2
    exit 1
fi

backup() {
    local saved=()
    for file in "${FILES[@]}"; do
        [[ -e "$dev/$file" ]] && saved+=("$dev/$file")
    done
    [[ ${#saved[@]} -gt 0 ]] || return 0
    local base dir n=1
    base="$dev/backup-$(date +%Y%m%d-%H%M%S)"
    dir="$base"
    while [[ -e "$dir" ]]; do
        n=$((n + 1))
        dir="$base-$n"
    done
    mkdir -p "$dir"
    mv -f "${saved[@]}" "$dir/"
    echo "scryne-dev.sh: kept the development state in $dir" >&2
}

seed() {
    mkdir -p "$dev"
    for file in "${FILES[@]}"; do
        [[ -e "$installed/$file" ]] && cp "$installed/$file" "$dev/$file"
    done
    echo "scryne-dev.sh: copied the installed layout and projects from $installed" >&2
}

case "$reset" in
    --fresh) backup; mkdir -p "$dev" ;;
    --reseed) backup; seed ;;
    *) [[ -d "$dev" ]] || seed ;;
esac

echo "scryne-dev.sh: state in $dev" >&2
# $SCRYNE_LAYOUT would point both copies at one layout file.
unset SCRYNE_LAYOUT
# The scryned the development copy starts, beside its binary.
cargo build "${profile[@]}" -p scryned --bin scryned --bin scry
SCRYNE_STATE_DIR="$dev" SCRYNE_RUNTIME_DIR="$dev/run" \
    exec cargo run "${profile[@]}" --features previews --bin scryne -- "$@"
