#!/usr/bin/env bash
# Installs a stable copy of Scryne on macOS, apart from the build tree, so
# later builds (and a broken one) leave the copy you work in alone. It builds
# Scryne.app with mac-bundle.sh, copies it to <dir>/Scryne.app, and keeps the
# copy it replaces as <dir>/.Scryne.previous.app. A running Scryne keeps
# running the copy it started from.
#
# Usage: scripts/mac-install.sh [--dir DIR] [--rollback]   (from app/ or anywhere)
#   --dir DIR    install into DIR instead of ~/Applications
#   --rollback   put the previous copy back in place; builds nothing
# What was installed goes to <dir>/.Scryne.installed.txt.
# Prints the installed bundle's path on success.
set -euo pipefail

readonly NAME="Scryne"

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

dir="$HOME/Applications"
rollback=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --dir)
            [[ $# -ge 2 ]] || { echo "mac-install.sh: --dir needs a directory" >&2; exit 2; }
            dir="$2"
            shift 2
            ;;
        --rollback) rollback=1; shift ;;
        *)
            echo "usage: scripts/mac-install.sh [--dir DIR] [--rollback]" >&2
            exit 2
            ;;
    esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "mac-install.sh: installs only on macOS (this is $(uname -s))" >&2
    exit 1
fi

dest="$dir/$NAME.app"
previous="$dir/.$NAME.previous.app"
stamp="$dir/.$NAME.installed.txt"

if [[ $rollback == 1 ]]; then
    if [[ ! -d "$previous" ]]; then
        echo "mac-install.sh: no $previous to roll back to" >&2
        exit 1
    fi
    # Swap the two, so a second rollback undoes the first.
    mv "$dest" "$dir/.$NAME.rollback.app"
    mv "$previous" "$dest"
    mv "$dir/.$NAME.rollback.app" "$previous"
    echo "rolled back: $dest is the previous copy again (restart Scryne to use it)" >&2
    echo "$dest"
    exit 0
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
commit="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
if [[ -n "$(git status --porcelain 2>/dev/null)" ]]; then
    commit="$commit+uncommitted"
    echo "mac-install.sh: the tree has uncommitted changes; they are installed too" >&2
fi

bundle="$(scripts/mac-bundle.sh | tail -n 1)"

# Copy beside the destination, then rename over it: a rename leaves the
# bundle a running Scryne was started from in one piece.
mkdir -p "$dir"
rm -rf "$dir/.$NAME.new.app"
ditto "$bundle" "$dir/.$NAME.new.app"
if [[ -d "$dest" ]]; then
    rm -rf "$previous"
    mv "$dest" "$previous"
fi
mv "$dir/.$NAME.new.app" "$dest"

printf 'version %s\ncommit %s\ninstalled %s\nbundle %s\n' "$version" "$commit" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$dest" > "$stamp"

echo "installed $version ($commit); restart Scryne to use it" >&2
echo "$dest"
