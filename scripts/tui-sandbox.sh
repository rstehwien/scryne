#!/usr/bin/env bash
# The Scry TUI sandbox for Linux and macOS (spec 014). See
# specs/014-tui-prototype-plan.md.
#
#   scripts/tui-sandbox.sh [--reset] [--empty] [--no-tui] [--keep] [--dir DIR] [--bin DIR] [-- <scry tui options>]
#   scripts/tui-sandbox.sh --stop [alpha|beta]
#
# Two daemons, alpha and beta, each with its own state, settings and runtime
# directories, a fixture repository and projects, and a shell and a fixture
# agent launch profile. Scry connection profiles for both live in the
# sandbox's own client directory: alpha on the local route, beta on a pinned
# WSS route, as a remote workspace is reached. Then `scry tui` runs, and the
# daemons stop when it exits.
#
#   --reset     stop the daemons and rebuild the sandbox from the fixtures
#   --empty     the daemons, their launch profiles and the fixture folders
#               under work/, but no connection profiles, projects or roots
#               (spec 018), so `scry tui` opens on its empty states. A
#               sandbox set up the other way is rebuilt, as is an empty one
#               run without --empty.
#   --no-tui    set up and start the daemons, print how to run `scry tui`
#               against them, and leave them running (--stop stops them)
#   --keep      leave the daemons running after `scry tui` exits
#   --stop      stop both daemons, or the one named; another terminal can
#               stop one while `scry tui` runs
#   --dir DIR   the sandbox directory (default: app/target/tui-sandbox)
#   --bin DIR   take scry and scryned from DIR instead of building them
#
# Nothing here reads or changes your own daemon, settings, workspaces,
# connection profiles, credentials or Trash: each daemon's Trash is a folder
# in the sandbox, alpha/trash and beta/trash.

set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd -P)
repo=$(dirname "$here")
fixtures="$repo/app/integration-tests/fixtures"
dir="$repo/app/target/tui-sandbox" dir_given=0 bin="" reset=0 empty=0 tui=1 keep=0 stop="" stopping=0
args=()
while [ $# -gt 0 ]; do
    case "$1" in
        --reset) reset=1 ;;
        --empty) empty=1 ;;
        --no-tui) tui=0 ;;
        --keep) keep=1 ;;
        --stop)
            stopping=1
            case "${2:-}" in alpha | beta) stop=$2; shift ;; esac
            ;;
        --dir) dir=$2; dir_given=1; shift ;;
        --bin) bin=$2; shift ;;
        --) shift; args=("$@"); break ;;
        -h | --help) sed -n '2,31p' "$0"; exit 0 ;;
        *) echo "tui-sandbox: unknown option $1 (see --help)" >&2; exit 2 ;;
    esac
    shift
done

mkdir -p "$dir"
dir=$(cd "$dir" && pwd -P)
say() { printf 'tui-sandbox: %s\n' "$*"; }

# Whether process $2 is a scryned holding sandbox workspace $1's writer
# lock, so the daemon serving it: never another workspace's daemon whose
# process ID came round again.
serves() {
    local pid=$2 lock="$dir/$1/state/scryned.lock" fd
    kill -0 "$pid" 2>/dev/null || return 1
    ps -p "$pid" -o command= 2>/dev/null | grep -q scryned || return 1
    if [ -d "/proc/$pid/fd" ]; then
        for fd in "/proc/$pid/fd"/*; do
            [ "$(readlink "$fd" 2>/dev/null)" = "$lock" ] && return 0
        done
        return 1
    fi
    lsof -a -p "$pid" -Fn 2>/dev/null | grep -qxF "n$lock"
}
# The daemon serving one sandbox workspace: by its PID file, else by the
# process IDs its log names, since a daemon `scry tui` or Reconnect started
# has no PID file.
pid_of() {
    local pid
    for pid in $(cat "$dir/$1/pid" 2>/dev/null) \
        $(sed -n 's/.* scryned\[\([0-9][0-9]*\)\]: .*/\1/p' "$dir/$1/state/scryned.log" 2>/dev/null | sort -un); do
        if serves "$1" "$pid"; then
            echo "$pid"
            return 0
        fi
    done
}
stop_daemon() {
    local pid i
    pid=$(pid_of "$1")
    if [ -n "$pid" ]; then
        kill "$pid"
        for ((i = 0; i < 50; i++)); do
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
        done
        say "stopped $1 ($pid)"
    fi
    rm -f "$dir/$1/pid"
}

if [ "$stopping" = 1 ]; then
    for name in ${stop:-alpha beta}; do stop_daemon "$name"; done
    exit 0
fi

if [ -z "$bin" ]; then
    say "building scry and scryned"
    (cd "$repo/app" && cargo build -q -p scry -p scryned)
    bin="$repo/app/target/debug"
fi
bin=$(cd "$bin" && pwd -P)
[ -x "$bin/scry" ] && [ -x "$bin/scryned" ] || { echo "tui-sandbox: no scry and scryned in $bin" >&2; exit 2; }

# Each command sees only the sandbox's directories.
unset SCRYNED_RUNTIME_DIR SCRYNE_SESSION_ID
export SCRYNE_CLIENT_DIR="$dir/client" SCRYNE_CREDENTIAL_STORE=file SCRYNED_BIN="$bin/scryned"
daemon_env() {
    export SCRYNED_STATE_DIR="$dir/$1/state" SCRYNED_CONFIG="$dir/$1/settings.toml" \
        SCRYNED_TEST_TRASH_DIR="$dir/$1/trash"
}

# A field of a daemon's endpoint descriptor.
descriptor() { sed -n "s/.*\"$2\" *: *\"\\([^\"]*\\)\".*/\\1/p" "$dir/$1/state/run/endpoint.json"; }

start_daemon() {
    local i pid started
    pid=$(pid_of "$1")
    if [ -n "$pid" ]; then
        # Kept in its PID file, as one this script started is.
        echo "$pid" >"$dir/$1/pid"
        return 0
    fi
    daemon_env "$1"
    rm -f "$dir/$1/state/run/endpoint.json"
    "$bin/scryned" serve --detached </dev/null >/dev/null 2>&1 &
    started=$!
    echo "$started" >"$dir/$1/pid"
    # Until it writes its descriptor, the process started is waited for
    # while it lives: `pid_of` needs the writer lock, which it may not
    # hold yet.
    for ((i = 0; i < 150; i++)); do
        [ -s "$dir/$1/state/run/endpoint.json" ] && { say "started $1 ($(pid_of "$1"))"; return 0; }
        kill -0 "$started" 2>/dev/null || break
        sleep 0.1
    done
    echo "tui-sandbox: $1 did not start; see $dir/$1/state/scryned.log" >&2
    exit 1
}

# Settings with a shell and the fixture agent; beta's listener keeps the
# port its first start chose, so its WSS profile stays valid.
write_settings() {
    local address=$2
    cat >"$dir/$1/settings.toml" <<EOF
# Written by scripts/tui-sandbox.sh for the $1 sandbox workspace.
# Only the sandbox's own launch profiles: no agent or shell detected on
# this machine's PATH, so a run lists what the tests' sandbox lists.
profileDetection.enabled = false

[[listeners]]
address = "$address"

[profiles.shell]
name = "Shell"
kind = "shell"
icon = "shell"

[profiles.fixture-agent]
name = "Fixture agent"
kind = "program"
program = ["/bin/sh", '$dir/fixtures/fixture-agent.sh']
agent = true
restore = "resume"
resumeFallback = "resumed"
icon = "agent"
EOF
}

fixture_git() {
    git -C "$1" -c init.defaultBranch=main -c commit.gpgsign=false -c core.autocrlf=false \
        -c user.name="Sandbox" -c user.email="sandbox@example.invalid" "${@:2}" >/dev/null
}

# The fixture repository, with the files of fixtures/<name> when there is
# such a folder (beacon's release.zip): committed and pushed, then an
# unpushed commit, a staged change, an unstaged change and an untracked file.
make_repository() {
    local work=$1 name=$2
    mkdir -p "$work"
    cp -R "$fixtures/repo" "$work/$name"
    if [ -d "$fixtures/$name" ]; then
        cp -R "$fixtures/$name/." "$work/$name"
    fi
    git init -q --bare "$work/$name-remote.git"
    fixture_git "$work/$name" init -q
    fixture_git "$work/$name" add -A
    fixture_git "$work/$name" commit -q -m "Fixture documents"
    fixture_git "$work/$name" remote add origin "$work/$name-remote.git"
    fixture_git "$work/$name" push -q -u origin main
    printf '# Changelog\n\n- Unpushed: the sandbox fixtures.\n' >"$work/$name/CHANGELOG.md"
    fixture_git "$work/$name" add CHANGELOG.md
    fixture_git "$work/$name" commit -q -m "Add a changelog (unpushed)"
    printf '\n- [ ] A staged task\n' >>"$work/$name/docs/design.md"
    fixture_git "$work/$name" add docs/design.md
    printf '\nAn unstaged line.\n' >>"$work/$name/README.md"
    printf '# To do\n\nUntracked.\n' >"$work/$name/TODO.md"
}

scry() { "$bin/scry" "$@"; }
# Registers a folder as a root, discovers its repository and makes a project.
add_project() {
    local connection=$1 name=$2 path=$3 root
    root=$(scry --connection "$connection" root add "$path" | cut -f1)
    scry --connection "$connection" git discover "$root" >/dev/null
    scry --connection "$connection" project add "$name" --root "$root" >/dev/null
    say "$connection: project $name at $path"
}

setup() {
    say "setting up $dir"
    mkdir -p "$dir/alpha/state" "$dir/beta/state" "$dir/client" "$dir/fixtures"
    cp "$fixtures/fixture-agent.sh" "$dir/fixtures/"
    make_repository "$dir/work/alpha" atlas
    cp -R "$fixtures/notes" "$dir/work/alpha/notes"
    make_repository "$dir/work/beta" beacon
    write_settings alpha "127.0.0.1:0"
    write_settings beta "127.0.0.1:0"
    start_daemon alpha
    start_daemon beta
    local url port workspace pin secret
    url=$(descriptor beta url)
    port=${url##*:}
    port=${port%/rpc}
    write_settings beta "127.0.0.1:$port"
    if [ "$empty" = 1 ]; then
        echo empty >"$dir/ready"
        say "no connection profiles, projects or roots; the fixture folders are in $dir/work"
        return 0
    fi

    daemon_env alpha
    secret=$("$bin/scryned" token new --label tui-sandbox | tail -1)
    printf '%s\n' "$secret" | scry login alpha >/dev/null
    daemon_env beta
    secret=$("$bin/scryned" token new --label tui-sandbox | tail -1)
    workspace=$(descriptor beta workspaceId)
    pin=$(descriptor beta spkiSha256)
    printf '%s\n' "$secret" | scry login beta --url "$url" --workspace "$workspace" --pin "sha256:$pin" >/dev/null
    daemon_env alpha
    scry use alpha >/dev/null
    say "profiles: alpha (local route), beta (WSS route $url)"

    add_project alpha atlas "$dir/work/alpha/atlas"
    add_project alpha notes "$dir/work/alpha/notes"
    add_project beta beacon "$dir/work/beta/beacon"
    touch "$dir/ready"
}

# Only a directory this script made, or an empty one, is ever cleared.
if [ -n "$(ls -A "$dir")" ] && [ ! -f "$dir/.tui-sandbox" ]; then
    echo "tui-sandbox: $dir is not empty and not a sandbox; give another --dir" >&2
    exit 2
fi
# `ready` holds `empty` for an --empty sandbox; another kind is rebuilt.
wanted=full made=""
[ "$empty" = 1 ] && wanted=empty
if [ -f "$dir/ready" ]; then
    made=full
    [ "$(cat "$dir/ready")" = empty ] && made=empty
fi
if [ -n "$made" ] && [ "$made" != "$wanted" ] && [ "$reset" = 0 ]; then
    say "$dir was set up $made; rebuilding it $wanted"
    reset=1
fi
if [ "$reset" = 1 ]; then
    stop_daemon alpha
    stop_daemon beta
    rm -f "$dir/ready"
fi
if [ -f "$dir/ready" ]; then
    start_daemon alpha
    start_daemon beta
else
    find "$dir" -mindepth 1 -maxdepth 1 -exec rm -rf {} +
    touch "$dir/.tui-sandbox"
    setup
fi

# `scry` reads the local route's descriptor from alpha's directories.
daemon_env alpha
if [ "$tui" = 0 ]; then
    # The hints stop this sandbox's daemons: with the --dir it was given.
    stop_with="$0 --stop"
    [ "$dir_given" = 1 ] && stop_with="$0 --dir '$dir' --stop"
    cat <<EOF
tui-sandbox: ready. Run the TUI against it with:

  SCRYNE_CLIENT_DIR='$dir/client' SCRYNE_CREDENTIAL_STORE=file \\
  SCRYNED_STATE_DIR='$dir/alpha/state' SCRYNED_CONFIG='$dir/alpha/settings.toml' \\
  SCRYNED_TEST_TRASH_DIR='$dir/alpha/trash' SCRYNED_BIN='$bin/scryned' '$bin/scry' tui

Stop one daemon with \`$stop_with beta\`, both with \`$stop_with\`.
EOF
    if [ "$empty" = 1 ]; then
        cat <<EOF

Beta, for the WSS URL route of Add workspace: URL $(descriptor beta url),
workspace ID $(descriptor beta workspaceId), pin sha256:$(descriptor beta spkiSha256).
Mint its token secret with:

  SCRYNED_STATE_DIR='$dir/beta/state' SCRYNED_CONFIG='$dir/beta/settings.toml' \\
  '$bin/scryned' token new --label tui-sandbox
EOF
    fi
    exit 0
fi

status=0
"$bin/scry" tui ${args[@]+"${args[@]}"} || status=$?
if [ "$keep" = 0 ]; then
    stop_daemon alpha
    stop_daemon beta
fi
exit "$status"
