#!/bin/sh
# Starts scryned in a new container, independently of any route: the daemon
# is the container's main process and lives as long as the container, not as
# long as an `exec` bridge. `scry login --podman <name>` (or `--docker`) then
# reads its descriptor and mints a token with one `exec`.
#
# The binaries are mounted read-only from --bin, which must hold `scry` and
# `scryned` built for the container's Linux and architecture. Daemon state
# (workspace identity, tokens, history) is kept in the volume <name>-state.
# With --publish, the daemon also listens on the container's 7701, published
# at that host address, and `scry login ... --published <host:port>` connects
# there directly.
set -eu

usage() {
    cat <<'EOF'
usage: scripts/scryned-container.sh --bin <dir> [--engine podman|docker]
                                    [--image <image>] [--publish <host:port>]
                                    <container-name>
EOF
}

engine=podman
image=docker.io/library/debian:stable-slim
publish=
bin=
name=
while [ $# -gt 0 ]; do
    case $1 in
        --engine) engine=$2; shift 2 ;;
        --image) image=$2; shift 2 ;;
        --publish) publish=$2; shift 2 ;;
        --bin) bin=$2; shift 2 ;;
        -h | --help) usage; exit 0 ;;
        -*) usage >&2; exit 2 ;;
        *) name=$1; shift ;;
    esac
done
if [ -z "$name" ] || [ -z "$bin" ]; then
    usage >&2
    exit 2
fi
if [ ! -x "$bin/scryned" ] || [ ! -x "$bin/scry" ]; then
    echo "scryned-container: $bin must hold scry and scryned" >&2
    exit 1
fi
bin=$(cd "$bin" && pwd)

listeners='{"address": "127.0.0.1:0"}'
set -- run --detach --init --name "$name" \
    --volume "$bin:/opt/scryne:ro" \
    --volume "$name-state:/var/lib/scryned" \
    --env SCRYNED_STATE_DIR=/var/lib/scryned/state \
    --env SCRYNED_CONFIG=/etc/scryned/settings.jsonc
if [ -n "$publish" ]; then
    set -- "$@" --publish "$publish:7701"
    listeners="$listeners, {\"address\": \"0.0.0.0:7701\"}"
fi

# The settings are this script's, written at each start; the state volume
# keeps everything the daemon owns.
exec "$engine" "$@" "$image" /bin/sh -c "
    mkdir -p /etc/scryned &&
    printf '%s\n' '{\"listeners\": [$listeners]}' > /etc/scryned/settings.jsonc &&
    exec /opt/scryne/scryned serve"
