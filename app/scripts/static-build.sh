#!/usr/bin/env bash
# Builds static (musl) release binaries of the workspace's programs for x86-64 and
# arm64 Linux (spec 011 R1.2), so the same files run on a host and in a
# container. Adds the two Rust targets if they are missing. arm64 links with
# the toolchain's own rust-lld, so no cross C toolchain is needed.
#
# Usage: scripts/static-build.sh [x86_64|aarch64]...   (from app/ or anywhere)
#   With no architecture, builds both.
# Writes target/static/<arch>/<program> for each, and prints its path.
set -euo pipefail

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

# The programs that ship.
bins=(scryned scry)

arches=("$@")
[[ ${#arches[@]} -gt 0 ]] || arches=(x86_64 aarch64)
for arch in "${arches[@]}"; do
    case "$arch" in
        x86_64 | aarch64) ;;
        *)
            echo "usage: scripts/static-build.sh [x86_64|aarch64]..." >&2
            exit 2
            ;;
    esac
done

for arch in "${arches[@]}"; do
    target="$arch-unknown-linux-musl"
    if ! rustup target list --installed | grep -qx "$target"; then
        rustup target add "$target" >&2
    fi
    # The binaries ship stripped; the build tree's other profiles are
    # left alone.
    CARGO_PROFILE_RELEASE_STRIP=symbols \
        CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
        cargo build --release --locked --target "$target" "${bins[@]/#/--bin=}" >&2
    out="target/static/$arch"
    mkdir -p "$out"
    for bin in "${bins[@]}"; do
        cp "target/$target/release/$bin" "$out/$bin"
        echo "$app_dir/$out/$bin"
    done
done
