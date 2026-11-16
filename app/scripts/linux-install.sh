#!/usr/bin/env bash
# Installs a stable copy of Scryne on Linux, apart from the build tree, so
# later builds (and a broken one) leave the copy you work in alone. It builds
# the release binary with web and media previews (WebKitGTK: see README.md)
# and static scryned and scry for this machine (scripts/static-build.sh),
# copies them to <prefix>/bin/, keeps each copy it replaces as
# <name>.previous, and writes a desktop entry that starts the installed copy.
# A running Scryne, or scryned, keeps running the copy it started from; a
# scryned of another protocol level is offered for retiring when the new
# Scryne starts.
#
# Usage: scripts/linux-install.sh [--prefix DIR] [--rollback]   (from app/ or anywhere)
#   --prefix DIR  install under DIR instead of ~/.local
#   --rollback    put scryne.previous back in place; builds nothing
# The desktop entry goes to $XDG_DATA_HOME/applications (~/.local/share/...),
# the icon to $XDG_DATA_HOME/icons/hicolor/scalable/apps/scryne.svg, and
# what was installed to $XDG_DATA_HOME/scryne/installed.txt.
# Prints the installed binary's path on success.
set -euo pipefail

readonly NAME="Scryne"
readonly APP_ID="scryne"

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

prefix="$HOME/.local"
rollback=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix)
            [[ $# -ge 2 ]] || { echo "linux-install.sh: --prefix needs a directory" >&2; exit 2; }
            prefix="$2"
            shift 2
            ;;
        --rollback) rollback=1; shift ;;
        *)
            echo "usage: scripts/linux-install.sh [--prefix DIR] [--rollback]" >&2
            exit 2
            ;;
    esac
done

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "linux-install.sh: installs only on Linux (this is $(uname -s))" >&2
    exit 1
fi

bin_dir="$prefix/bin"
dest="$bin_dir/scryne"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
applications="$data/applications"
stamp="$data/$APP_ID/installed.txt"

readonly BINARIES=(scryne scryned scry)

if [[ $rollback == 1 ]]; then
    if [[ ! -x "$dest.previous" ]]; then
        echo "linux-install.sh: no $dest.previous to roll back to" >&2
        exit 1
    fi
    # Swap each with its previous copy, so a second rollback undoes the first.
    for name in "${BINARIES[@]}"; do
        file="$bin_dir/$name"
        [[ -e "$file.previous" ]] || continue
        mv -f "$file" "$file.rollback"
        mv -f "$file.previous" "$file"
        mv -f "$file.rollback" "$file.previous"
    done
    echo "rolled back: $dest is the previous copy again (restart Scryne to use it)" >&2
    echo "$dest"
    exit 0
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
    echo "linux-install.sh: no package version in Cargo.toml" >&2
    exit 1
fi
commit="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
if [[ -n "$(git status --porcelain 2>/dev/null)" ]]; then
    commit="$commit+uncommitted"
    echo "linux-install.sh: the tree has uncommitted changes; they are installed too" >&2
fi

if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
    echo "linux-install.sh: WebKitGTK 4.1 development files are missing; install them with" >&2
    echo "  sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev" >&2
    exit 1
fi
cargo build --release --features previews --bin scryne
release="${CARGO_TARGET_DIR:-target}/release"
case "$release" in
    /*) ;;
    *) release="$app_dir/$release" ;;
esac

static="$("$app_dir/scripts/static-build.sh" "$(uname -m)" | head -n 1)"
static="${static%/*}"

# Copy beside the destination, then rename over it: a rename never touches
# the file a running Scryne or scryned was started from.
mkdir -p "$bin_dir"
for name in "${BINARIES[@]}"; do
    case "$name" in
        scryne) source="$release/scryne" ;;
        *) source="$static/$name" ;;
    esac
    file="$bin_dir/$name"
    cp "$source" "$file.new"
    chmod 755 "$file.new"
    if [[ -e "$file" ]]; then
        mv -f "$file" "$file.previous"
    fi
    mv -f "$file.new" "$file"
done

# Install the icon in the user's fallback theme, including custom XDG homes.
icons="$data/icons/hicolor"
mkdir -p "$icons/scalable/apps"
cp "$app_dir/assets/icons/app/scryne.svg" "$icons/scalable/apps/$APP_ID.svg"
touch "$icons"
if command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache --force --ignore-theme-index "$icons" >/dev/null 2>&1 || true
fi
mkdir -p "$applications"
entry="$applications/$APP_ID.desktop"
cat > "$entry.new" <<DESKTOP
[Desktop Entry]
Type=Application
Version=1.5
Name=$NAME
Comment=Agentic development environment ($version, $commit)
Exec="$dest" %f
Icon=$APP_ID
Terminal=false
Categories=Development;
StartupWMClass=$APP_ID
StartupNotify=true
DESKTOP
mv -f "$entry.new" "$entry"
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$entry" || echo "linux-install.sh: the desktop entry has problems (above)" >&2
fi
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$applications" >/dev/null 2>&1 || true
fi

mkdir -p "$(dirname "$stamp")"
printf 'version %s\ncommit %s\ninstalled %s\nbinary %s\n' "$version" "$commit" "$(date -Iseconds)" "$dest" > "$stamp"

echo "installed $version ($commit); restart Scryne to use it" >&2
echo "$dest"
