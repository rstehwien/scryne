#!/bin/sh
# Builds scry and scryned for Linux on this machine's architecture inside a
# container, and with --test runs the workspace tests there first. On an
# Apple silicon Mac, Podman's machine is Linux arm64, so this gives the
# arm64 binaries that scripts/scryned-container.sh --bin takes, and the
# Linux arm64 test run. See docs/platform-testing.md.
#
#   scripts/linux-in-container.sh [--engine podman|docker] [--image <rust image>] [--test] <out dir>
#
# The repository is mounted read-only, and its app/ (without the target
# directory) and docs/ (the protocol reference the golden tests read) are
# copied into the container, so the host's own build is neither used nor
# changed. Tests and build run as an ordinary user, as a daemon would. The
# container is removed when it ends; only <out dir> is written.
set -eu

usage() {
    echo "usage: scripts/linux-in-container.sh [--engine podman|docker] [--image <rust image>] [--test] <out dir>"
}

engine=podman
# The Debian release of rust:1 matches debian:stable-slim, the image
# scryned-container.sh runs, so the binaries find the same C library.
image=docker.io/library/rust:1
test=0
out=
while [ $# -gt 0 ]; do
    case $1 in
        --engine) engine=$2; shift 2 ;;
        --image) image=$2; shift 2 ;;
        --test) test=1; shift ;;
        -h | --help) usage; exit 0 ;;
        -*) usage >&2; exit 2 ;;
        *) out=$1; shift ;;
    esac
done
if [ -z "$out" ]; then
    usage >&2
    exit 2
fi
repo=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$out"
out=$(cd "$out" && pwd)

# The script below runs in the container: its $ are the container's.
# shellcheck disable=SC2016
exec "$engine" run --rm --env TEST="$test" \
    --volume "$repo:/mnt/repo:ro" --volume "$out:/out" "$image" sh -euc '
    useradd --create-home builder
    mkdir /home/builder/scryne
    tar -C /mnt/repo --exclude=app/target -cf - app docs | tar -C /home/builder/scryne -xf -
    chown -R builder /home/builder/scryne
    su builder -c "
        set -eu
        export PATH=/usr/local/cargo/bin:\$PATH RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/home/builder/.cargo
        cd /home/builder/scryne/app
        echo \"host: \$(uname -srm); \$(rustc --version)\"
        if [ $TEST = 1 ]; then cargo test --workspace --no-fail-fast; fi
        cargo build --release --bins
    "
    cp /home/builder/scryne/app/target/release/scry /home/builder/scryne/app/target/release/scryned /out/
    ls -l /out/scry /out/scryned
'
