#!/usr/bin/env bash
# Installs scry and scryned from this checkout on Linux and macOS (spec 022,
# Install). scripts/install.ps1 does the same on Windows.
#
#   scripts/install.sh [--prefix DIR] [--bin DIR]
#
#   --prefix DIR  where both programs go (default: ~/.local/bin)
#   --bin DIR     install the scry and scryned in DIR instead of building
#                 them with `cargo build --release`
#
# Both programs are installed together, replacing the scry and scryned in
# the prefix; no older copies are kept. A running daemon keeps running with
# its sessions. The script prints the installed versions, says when the
# prefix is not on PATH, and repeats what the installed `scry version` notes
# about the running daemon: `scry daemon retire` when it is older, and
# `scry daemon stop` too when it speaks another protocol.

set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd -P)
repo=$(dirname "$here")
prefix="" bin=""
while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) prefix=${2:?--prefix needs a directory}; shift ;;
        --bin) bin=${2:?--bin needs a directory}; shift ;;
        -h | --help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "install: unknown option $1 (see --help)" >&2; exit 2 ;;
    esac
    shift
done
say() { printf 'install: %s\n' "$*"; }

if [ -z "$prefix" ]; then
    prefix="${HOME:?install: HOME is not set; give --prefix}/.local/bin"
fi
if [ -z "$bin" ]; then
    say "building scry and scryned (release)"
    (cd "$repo/app" && cargo build --release -p scry -p scryned)
    # CARGO_TARGET_DIR, when set, is where cargo built them, relative to app/.
    bin=$(cd "$repo/app" && cd "${CARGO_TARGET_DIR:-target}" && pwd -P)/release
fi
bin=$(cd "$bin" && pwd -P)
for program in scry scryned; do
    [ -x "$bin/$program" ] || { echo "install: no $program in $bin" >&2; exit 2; }
done

mkdir -p "$prefix"
prefix=$(cd "$prefix" && pwd -P)
# Each program is copied beside its old one and renamed over it, so a
# running scryned keeps its file and nothing is left half-written.
trap 'rm -f "$prefix/.scry.installing.$$" "$prefix/.scryned.installing.$$"' EXIT
for program in scry scryned; do
    new="$prefix/.$program.installing.$$"
    cp "$bin/$program" "$new"
    chmod 755 "$new"
    mv -f "$new" "$prefix/$program"
done
say "installed scry and scryned in $prefix"

"$prefix/scry" --version
"$prefix/scryned" version

on_path=0
IFS=: read -r -a entries <<<"${PATH:-}"
for entry in ${entries[@]+"${entries[@]}"}; do
    if [ -n "$entry" ] && [ -d "$entry" ] && [ "$(cd "$entry" 2>/dev/null && pwd -P)" = "$prefix" ]; then
        on_path=1
    fi
done
if [ "$on_path" = 0 ]; then
    say "$prefix is not on PATH; add it in your shell's profile, for example: export PATH=\"$prefix:\$PATH\""
fi

# The installed scry compares the scryned installed beside it with the
# running daemon; its notes say what to do about an older one.
version=$(SCRYNED_BIN="$prefix/scryned" "$prefix/scry" version </dev/null 2>/dev/null || true)
tab=$'\t'
while IFS= read -r line; do
    case "$line" in
        "note$tab"*) say "${line#"note$tab"}" ;;
    esac
done <<<"$version"
