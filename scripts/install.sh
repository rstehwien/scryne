#!/usr/bin/env bash
# Installs scry and scryned from this checkout on Linux and macOS (spec 022,
# Install). scripts/install.ps1 does the same on Windows.
#
#   scripts/install.sh [--only scry|scryned] [--prefix DIR] [--bin DIR]
#
#   --only NAME   build and install one program: scry, the client, or
#                 scryned, the daemon (default: both)
#   --prefix DIR  where the programs go (default: ~/.local/bin)
#   --bin DIR     install the programs in DIR instead of building them with
#                 `cargo build --release`
#
# What is installed replaces the same program in the prefix; no older copies
# are kept, and with --only the other program there is left alone.
# A running daemon keeps running with its sessions. The script prints the
# installed versions, says when the prefix is not on PATH, and repeats what
# the installed `scry version` notes about the running daemon: `scry daemon
# retire` when it is older, and `scry daemon stop` too when it speaks another
# protocol.

set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd -P)
repo=$(dirname "$here")
prefix="" bin="" programs=(scry scryned)
while [ $# -gt 0 ]; do
    case "$1" in
        --only)
            case "${2:-}" in
                scry | scryned) programs=("$2") ;;
                *) echo "install: --only needs scry or scryned" >&2; exit 2 ;;
            esac
            shift ;;
        --prefix) prefix=${2:?--prefix needs a directory}; shift ;;
        --bin) bin=${2:?--bin needs a directory}; shift ;;
        -h | --help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "install: unknown option $1 (see --help)" >&2; exit 2 ;;
    esac
    shift
done
say() { printf 'install: %s\n' "$*"; }
named=${programs[0]}${programs[1]:+ and ${programs[1]}}

if [ -z "$prefix" ]; then
    prefix="${HOME:?install: HOME is not set; give --prefix}/.local/bin"
fi
if [ -z "$bin" ]; then
    say "building $named (release)"
    (cd "$repo/app" && cargo build --release "${programs[@]/#/--package=}")
    # CARGO_TARGET_DIR, when set, is where cargo built them, relative to app/.
    bin=$(cd "$repo/app" && cd "${CARGO_TARGET_DIR:-target}" && pwd -P)/release
fi
bin=$(cd "$bin" && pwd -P)
for program in "${programs[@]}"; do
    [ -x "$bin/$program" ] || { echo "install: no $program in $bin" >&2; exit 2; }
done

mkdir -p "$prefix"
prefix=$(cd "$prefix" && pwd -P)
# Each program is copied beside its old one and renamed over it, so a
# running scryned keeps its file and nothing is left half-written.
trap 'rm -f "$prefix/.scry.installing.$$" "$prefix/.scryned.installing.$$"' EXIT
for program in "${programs[@]}"; do
    new="$prefix/.$program.installing.$$"
    cp "$bin/$program" "$new"
    chmod 755 "$new"
    mv -f "$new" "$prefix/$program"
done
say "installed $named in $prefix"

for program in "${programs[@]}"; do
    case "$program" in
        scry) "$prefix/scry" --version ;;
        scryned) "$prefix/scryned" version ;;
    esac
done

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

# The scry in the prefix compares the scryned beside it with the running
# daemon; its notes say what to do about an older one. Without a scry there
# is nothing to ask, and without a scryned it looks for one as it always does.
version=""
if [ -x "$prefix/scry" ]; then
    [ ! -x "$prefix/scryned" ] || export SCRYNED_BIN="$prefix/scryned"
    version=$("$prefix/scry" version </dev/null 2>/dev/null || true)
fi
tab=$'\t'
while IFS= read -r line; do
    case "$line" in
        "note$tab"*) say "${line#"note$tab"}" ;;
    esac
done <<<"$version"
