#!/usr/bin/env bash
# Builds target/release/Scryne.app on macOS: the release binary in a minimal
# bundle with its own CFBundleIdentifier. Notifications need a bundle, and
# starting from the Dock needs one too.
#
# Usage: scripts/bundle-mac.sh            (from app/ or anywhere)
# Prints the bundle's path on success.
set -euo pipefail

readonly BUNDLE_ID="io.github.rstehwien.scryne"
readonly NAME="Scryne"

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "bundle-mac.sh: builds only on macOS (this is $(uname -s))" >&2
    exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
    echo "bundle-mac.sh: no package version in Cargo.toml" >&2
    exit 1
fi
cargo build --release --bin scryne

release="${CARGO_TARGET_DIR:-target}/release"
bundle="$release/$NAME.app"
rm -rf "$bundle"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
cp "$release/scryne" "$bundle/Contents/MacOS/scryne"

cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleName</key>
    <string>$NAME</string>
    <key>CFBundleDisplayName</key>
    <string>$NAME</string>
    <key>CFBundleExecutable</key>
    <string>scryne</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

# An ad-hoc signature: Apple Silicon runs only signed code, and a stable
# signature may help macOS keep permissions between builds [unverified].
codesign --force --sign - "$bundle" >/dev/null || echo "bundle-mac.sh: codesign failed (above); the bundle is unsigned" >&2

case "$bundle" in
    /*) echo "$bundle" ;;
    *) echo "$app_dir/$bundle" ;;
esac
