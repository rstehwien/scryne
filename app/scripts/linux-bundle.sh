#!/usr/bin/env bash
# Builds the release binary on Linux, with web and media previews (the
# `previews` feature, which needs WebKitGTK: see README.md), and writes a
# desktop entry for it, target/release/scryne-dev.desktop, named "Scryne
# (dev)". Its window class matches the window's app_id ("scryne"), so the
# desktop can start the development build from Activities. It runs the
# binary in the build tree, which every release build replaces;
# scripts/linux-install.sh installs a stable copy instead.
#
# Usage: scripts/linux-bundle.sh [--install]   (from app/ or anywhere)
#   --install  also copies the entry to ~/.local/share/applications
#              (remove it with: rm ~/.local/share/applications/scryne-dev.desktop)
# Prints the binary's path on success.
set -euo pipefail

readonly NAME="Scryne"
readonly APP_ID="scryne"

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

install=0
case "${1:-}" in
    "") ;;
    --install) install=1 ;;
    *)
        echo "usage: scripts/linux-bundle.sh [--install]" >&2
        exit 2
        ;;
esac

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "linux-bundle.sh: builds only on Linux (this is $(uname -s))" >&2
    exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
    echo "linux-bundle.sh: no package version in Cargo.toml" >&2
    exit 1
fi
if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
    echo "linux-bundle.sh: WebKitGTK 4.1 development files are missing; install them with" >&2
    echo "  sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev" >&2
    exit 1
fi
cargo build --release --features previews --bin scryne
# The UI starts the scryned beside it (spec 011 R7.1).
cargo build --release -p scryned --bin scryned --bin scry

release="${CARGO_TARGET_DIR:-target}/release"
case "$release" in
    /*) ;;
    *) release="$app_dir/$release" ;;
esac
binary="$release/scryne"
entry="$release/$APP_ID-dev.desktop"

# An uninstalled desktop entry can resolve its icon directly from the build.
cp "$app_dir/assets/icons/app/scryne.svg" "$release/$APP_ID.svg"
icon="$release/$APP_ID.svg"
if [[ $install == 1 ]]; then
    icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
    mkdir -p "$icons/scalable/apps"
    cp "$release/$APP_ID.svg" "$icons/scalable/apps/$APP_ID.svg"
    touch "$icons"
    if command -v gtk-update-icon-cache >/dev/null; then
        gtk-update-icon-cache --force --ignore-theme-index "$icons" >/dev/null 2>&1 || true
    fi
    icon="$APP_ID"
fi
cat > "$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Version=1.5
Name=$NAME (dev)
Comment=Agentic development environment ($version, development build)
Exec="$binary" %f
Icon=$icon
Terminal=false
Categories=Development;
StartupWMClass=$APP_ID
StartupNotify=true
DESKTOP

if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$entry" || echo "linux-bundle.sh: the desktop entry has problems (above)" >&2
fi

if [[ $install == 1 ]]; then
    applications="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    mkdir -p "$applications"
    cp "$entry" "$applications/$APP_ID-dev.desktop"
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database "$applications" >/dev/null 2>&1 || true
    fi
    echo "installed $applications/$APP_ID-dev.desktop" >&2
fi

echo "$binary"
