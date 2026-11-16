#!/usr/bin/env bash
# Builds target/release/Scryne.app on macOS: the release binary, with web and
# media previews (the `previews` feature; WKWebView needs nothing extra), in
# a minimal bundle with its own CFBundleIdentifier. Notifications need a
# bundle, and starting from the Dock needs one too.
#
# Usage: scripts/mac-bundle.sh            (from app/ or anywhere)
# Prints the bundle's path on success.
set -euo pipefail

readonly BUNDLE_ID="io.github.rstehwien.scryne"
readonly NAME="Scryne"

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "mac-bundle.sh: builds only on macOS (this is $(uname -s))" >&2
    exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
    echo "mac-bundle.sh: no package version in Cargo.toml" >&2
    exit 1
fi
cargo build --release --features previews --bin scryne
# The daemon and its command-line client go beside the UI, which starts
# that scryned (spec 011 R1.2).
cargo build --release -p scryned --bin scryned --bin scry

release="${CARGO_TARGET_DIR:-target}/release"
bundle="$release/$NAME.app"
rm -rf "$bundle"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
for bin in scryne scryned scry; do
    cp "$release/$bin" "$bundle/Contents/MacOS/$bin"
done

# iconutil expects both standard and Retina representations in an iconset.
iconset="$(mktemp -d)/Scryne.iconset"
mkdir -p "$iconset"
trap 'rm -rf "${iconset%/*}"' EXIT
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$app_dir/assets/icons/app/scryne.png" \
        --out "$iconset/icon_${size}x${size}.png" >/dev/null
    retina=$((size * 2))
    sips -z "$retina" "$retina" "$app_dir/assets/icons/app/scryne.png" \
        --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns --output "$bundle/Contents/Resources/Scryne.icns" "$iconset"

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
    <key>CFBundleIconFile</key>
    <string>Scryne.icns</string>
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
codesign --force --sign - "$bundle" >/dev/null || echo "mac-bundle.sh: codesign failed (above); the bundle is unsigned" >&2

case "$bundle" in
    /*) echo "$bundle" ;;
    *) echo "$app_dir/$bundle" ;;
esac
