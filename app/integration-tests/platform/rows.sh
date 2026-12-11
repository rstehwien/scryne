#!/usr/bin/env bash
# Scryne's platform rows for macOS and Linux: the steps no integration test
# reaches. See docs/platform-testing.md, "The rows scripts".
#
#   rows.sh [--manual] [--keep] [--agent <cmd>] [--dir <dir>] [--suite <program> | --skip-suite] [route] <bin>
#   rows.sh --restart start|check [--launchd] <bin>
#
#   <bin>   the directory holding scry and scryned
#   route   (none)                  an isolated local daemon from <bin>
#           --ssh <[user@]host> --remote-scry <path>
#           --podman <container> [--remote-scry <path>] [--published <host:port>]
#
# First it runs the integration suite against <bin> (SCRYNE_TEST_BIN): from
# a checkout, `cargo test -p scryne-integration-tests`; --suite names
# another runner, run with no arguments. Then it drives one daemon through
# `scry` and writes every command, its output, a PASS, FAIL or SKIP per
# check, and the result to ./scryne-rows-<route>-<time>.log.
#
# --manual adds the steps a person does: colour, vim, less, an agent CLI
# (--agent, `claude` by default), resizing and Unicode in an interactive
# attach, and sleep and wake. --dir is where the run makes its directory on
# the daemon's host. --keep leaves the scratch directories, which are made
# under ROWS_SCRATCH ($HOME by default).
#
# --restart is A21 across a sign-out or a reboot, in two runs: `start`
# leaves an isolated daemon running a session (with --launchd, started by a
# launchd user agent), and `check`, run afterwards, records what survived,
# resumes the session and cleans up.

# Single-quoted text with $ in it is meant: typed into a session, run on
# the daemon's host, or run by `check ... eval` when the check runs.
# shellcheck disable=SC2016
set -u
trap '' PIPE

here=$(cd "$(dirname "$0")" && pwd -P)
manual=0 keep=0 bin="" route=local dest="" container="" remote_scry="" published="" dir=""
suite="" skip_suite=0 restart="" launchd=0
agent=${ROWS_AGENT:-claude}
usage() { sed -n '2,28p' "$0" | sed 's/^# \{0,1\}//'; }
while [ $# -gt 0 ]; do
    case "$1" in
        --manual) manual=1; shift ;;
        --keep) keep=1; shift ;;
        --agent) agent=$2; shift 2 ;;
        --ssh) route=ssh; dest=$2; shift 2 ;;
        --podman) route=podman; container=$2; shift 2 ;;
        --remote-scry) remote_scry=$2; shift 2 ;;
        --published) published=$2; shift 2 ;;
        --dir) dir=$2; shift 2 ;;
        --suite) suite=$2; shift 2 ;;
        --skip-suite) skip_suite=1; shift ;;
        --restart) restart=$2; shift 2 ;;
        --launchd) launchd=1; shift ;;
        -h | --help) usage; exit 0 ;;
        -*) usage >&2; exit 2 ;;
        *) bin=$1; shift ;;
    esac
done
if [ -z "$bin" ] || [ ! -x "$bin/scry" ] || { [ "$route" = local ] && [ ! -x "$bin/scryned" ]; }; then
    usage >&2
    exit 2
fi
if [ "$route" = ssh ] && [ -z "$remote_scry" ]; then
    echo "--ssh needs --remote-scry: the path of scry on that host, beside its scryned" >&2
    exit 2
fi
case "$restart" in
    "" | start | check) ;;
    *) echo "--restart takes start or check" >&2; exit 2 ;;
esac
if [ -n "$restart" ] && [ "$route" != local ]; then
    echo "--restart runs on the local route only" >&2
    exit 2
fi
if [ "$launchd" = 1 ] && [ "$(uname)" != Darwin ]; then
    echo "--launchd is for macOS" >&2
    exit 2
fi
[ "$route" = podman ] && remote_scry=${remote_scry:-/opt/scryne/scry}
case "$dir" in *"'"* | *" "*) echo "--dir must not hold quotes or spaces" >&2; exit 2 ;; esac
B=$(cd "$bin" && pwd -P)
scratch=${ROWS_SCRATCH:-$HOME}
# Daemons this binary was already running: the run stops only those it
# starts, so a daemon of your own from the same directory keeps running.
before=" $(pgrep -f "$B/scryned serve" | tr '\n' ' ')"
passed=0 failed=0 skipped=0 completed=0
S="" ROOT="" D="" W="" attach_pid="" mine=""

pass() { echo "PASS  $1"; passed=$((passed + 1)); }
fail() { echo "FAIL  $1${2:+: $2}"; failed=$((failed + 1)); }
skip() { echo "SKIP  $1${2:+: $2}"; skipped=$((skipped + 1)); }
check() { local what=$1; shift; if "$@"; then pass "$what"; else fail "$what"; fi; }
section() { printf '\n== %s\n' "$1"; }
run() {
    echo "\$ $*"
    out=$("$@" 2>&1)
    code=$?
    [ -n "$out" ] && printf '%s\n' "$out" | sed 's/^/  /'
    [ "$code" -ne 0 ] && echo "  (exit $code)"
    return "$code"
}
# Field $2 of the tab-separated line of $out whose first field is $1.
field() { printf '%s\n' "$out" | awk -F'\t' -v id="$1" -v n="$2" '$1 == id { print $n }'; }
# Field $2 of line $1 of $out.
nth() { printf '%s\n' "$out" | awk -F'\t' -v l="$1" -v n="$2" 'NR == l { print $n }'; }
has() { printf '%s' "$out" | grep -q -- "$1"; }
# Waits up to $1 seconds for a command to succeed.
until_ok() {
    local tenths=$(($1 * 10))
    shift
    while [ "$tenths" -gt 0 ]; do
        "$@" && return 0
        sleep 0.1
        tenths=$((tenths - 1))
    done
    "$@"
}
alive() { kill -0 "$1" 2>/dev/null; }
gone() { ! alive "$1"; }
ours() {
    local pid
    for pid in $(pgrep -f "$B/scryned serve"); do
        case "$before" in *" $pid "*) ;; *) echo "$pid" ;; esac
    done
}
session_state() { "$B/scry" ls 2>/dev/null | awk -F'\t' -v id="$1" '$1 == id { print $3 }'; }
session_rev() { "$B/scry" ls 2>/dev/null | awk -F'\t' -v id="$1" '$1 == id { print $2 }'; }
is_running() { [ "$(session_state "$1")" = running ]; }
is_running_free() { [ "$("$B/scry" ls 2>/dev/null | awk -F'\t' -v id="$1" '$1 == id { print $3 " " $4 }')" = "running free" ]; }
is_exited() { case "$(session_state "$1")" in exited:*) return 0 ;; esac; return 1; }
new_session() {
    if run "$B/scry" new --cwd "$D/work" --label "$LABEL" -- "$@" >&2; then
        printf '%s' "$out" | tail -1
    fi
}
sha_of() { (shasum -a 256 "$1" 2>/dev/null || sha256sum "$1") | cut -c1-64; }
host_info() {
    echo "date      $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    if [ "$(uname)" = Darwin ]; then
        echo "client    macOS $(sw_vers -productVersion) ($(sw_vers -buildVersion)), $(uname -m), $(sysctl -n hw.model)"
    else
        # shellcheck source=/dev/null
        echo "client    $(. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m)"
    fi
    echo "route     $route${dest:+ $dest}${container:+ $container}${published:+ published $published}"
    echo "binaries  $B"
    for exe in scryned scry; do
        [ -x "$B/$exe" ] && echo "sha256    $exe $(sha_of "$B/$exe")"
    done
    echo "scratch   $W"
    echo "log       $LOG"
}
result() {
    echo
    local status
    if [ "$completed" != 1 ]; then
        echo "RESULT  INTERRUPTED ($passed passed, $failed failed, $skipped skipped before it stopped)"
        status=130
    elif [ "$failed" -eq 0 ]; then
        echo "RESULT  PASSED ($passed checks, $skipped skipped)"
        status=0
    else
        echo "RESULT  FAILED ($failed of $((passed + failed)) checks, $skipped skipped)"
        status=1
    fi
    echo "Log: $LOG"
    exit "$status"
}
# The token of a new `scryned token new`, logged in as profile $1.
connect_local() {
    echo "\$ scryned token new --label $LABEL | tail -1 | scry login $1"
    out=$("$B/scryned" token new --label "$LABEL" 2>&1 | tail -1 | "$B/scry" login "$1" 2>&1)
    printf '%s\n' "$out" | sed 's/^/  /'
}
incarnation() { sed -n 's/.*"incarnation":"\([^"]*\)".*/\1/p' "$1" 2>/dev/null; }
boot_id() {
    if [ "$(uname)" = Darwin ]; then
        sysctl -n kern.boottime | sed 's/ usec.*//'
    else
        cat /proc/sys/kernel/random/boot_id
    fi
}

# --- A21 across a sign-out or a reboot ---------------------------------------

# A start that does not finish leaves nothing running.
abandon_start() {
    trap - EXIT INT TERM
    if [ "$completed" != 1 ]; then
        printf '\n== Interrupted\n'
        section "Clean up"
        if [ "$launchd" = 1 ]; then
            launchctl bootout "gui/$(id -u)/$agent_label" 2>/dev/null
            rm -f "$plist"
        fi
        local daemons
        daemons=$(ours)
        # shellcheck disable=SC2086 # one PID per word
        [ -n "$daemons" ] && kill $daemons 2>/dev/null
        rm -rf "$W"
        echo "  stopped the daemons this run started and removed $W"
    fi
    result
}

# The check's clean up: what the start left, and what the check made.
cleanup_restart() {
    trap - EXIT INT TERM
    [ "$completed" = 1 ] || printf '\n== Interrupted\n'
    section "Clean up"
    local s
    for s in $mine; do
        [ -z "$(session_state "$s")" ] && continue
        is_running "$s" && run "$B/scry" end "$s" --rev "$(session_rev "$s")" --force
        run "$B/scry" remove "$s" --rev "$(session_rev "$s")"
    done
    if [ "$launchd" = 1 ]; then
        run launchctl bootout "gui/$(id -u)/$agent_label"
        rm -f "$plist" && echo "  removed $plist"
    else
        run "$B/scry" daemon inspect
        [ "$code" -eq 0 ] && run "$B/scry" daemon stop --rev "$(field revision 2)"
    fi
    if [ "$keep" = 1 ]; then echo "  kept $W"; else rm -rf "$W"; fi
    result
}

if [ -n "$restart" ]; then
    W="$scratch/scryne-rows-restart"
    saved="$W/saved"
    LABEL=rows-restart PROFILE=rows-restart
    agent_label=dev.scryne.rows-restart
    plist="$HOME/Library/LaunchAgents/$agent_label.plist"
    LOG="$PWD/scryne-rows-restart-$restart-$(date +%Y%m%d-%H%M%S).log"
    if [ "$restart" = start ] && [ -e "$saved" ]; then
        echo "$saved is from an earlier start; run --restart check first" >&2
        exit 2
    fi
    if [ "$restart" = check ] && [ ! -e "$saved" ]; then
        echo "no $saved: run --restart start first" >&2
        exit 2
    fi
    mkdir -p "$W/work"
    W=$(cd "$W" && pwd -P)
    D=$W
    exec > >(tee -a "$LOG") 2>&1
    export SCRYNED_STATE_DIR="$W/state" SCRYNED_CONFIG="$W/settings.toml" SCRYNE_CLIENT_DIR="$W/client" SCRYNE_CREDENTIAL_STORE=file
    unset SCRYNED_RUNTIME_DIR SCRYNED_BIN SCRYNE_SESSION_ID
    descriptor="$W/state/run/endpoint.json"
    trap 'exit 130' INT TERM

    if [ "$restart" = start ]; then
        trap abandon_start EXIT
        section "A21 before: a daemon running a session"
        host_info
        if [ "$(uname)" != Darwin ]; then
            echo "linger    $(loginctl show-user "$(id -un)" -p Linger 2>/dev/null)"
            echo "logind    KillUserProcesses $(busctl get-property org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager KillUserProcesses 2>/dev/null)"
        fi
        if [ "$launchd" = 1 ]; then
            mkdir -p "$(dirname "$plist")"
            cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$agent_label</string>
  <key>ProgramArguments</key><array><string>$B/scryned</string><string>serve</string></array>
  <key>EnvironmentVariables</key><dict>
    <key>SCRYNED_STATE_DIR</key><string>$SCRYNED_STATE_DIR</string>
    <key>SCRYNED_CONFIG</key><string>$SCRYNED_CONFIG</string>
  </dict>
  <key>RunAtLoad</key><true/>
</dict></plist>
EOF
            echo "  wrote $plist"
            run launchctl bootstrap "gui/$(id -u)" "$plist"
            check "launchd starts the daemon" until_ok 15 [ -f "$descriptor" ]
            run launchctl print "gui/$(id -u)/$agent_label"
            check "launchctl print shows it running" has "state = running"
        else
            run "$B/scryned" start
            check "daemon starts" has "scryned started"
        fi
        connect_local "$PROFILE"
        check "login" has "^$PROFILE"
        run "$B/scry" root add "$W/work"
        S=$(new_session /bin/sh -c 'while :; do date; sleep 5; done')
        check "session $S runs" is_running "$S"
        daemons=$(ours | tr '\n' ' ')
        check "one daemon runs" [ "$(ours | wc -l | tr -d ' ')" = 1 ]
        if [ "$(uname)" != Darwin ] && [ -n "$daemons" ]; then
            first=${daemons%% *}
            cgroup=$(cat "/proc/$first/cgroup" 2>/dev/null)
            echo "  the daemon's cgroup: $cgroup"
            if loginctl show-user "$(id -un)" -p Linger 2>/dev/null | grep -q '=yes'; then
                check "with linger on, the daemon runs in a systemd scope under user@" eval 'printf "%s" "$cgroup" | grep -q "user@.*/run-.*\.scope"'
            fi
        fi
        {
            echo "session=$S"
            echo "daemons=${daemons% }"
            echo "incarnation=$(incarnation "$descriptor")"
            echo "boot=$(boot_id)"
            echo "launchd=$launchd"
        } >"$saved"
        sed 's/^/  saved: /' "$saved"
        echo
        echo "Now sign out and in, or reboot. Then, from this directory:"
        echo "  $0 --restart check $B"
        echo "Run start and check once for a sign-out and once for a reboot."
        completed=1
        exit 0
    fi

    # check
    value() { sed -n "s/^$1=//p" "$saved"; }
    S=$(value session) launchd=$(value launchd)
    mine=$S
    trap cleanup_restart EXIT
    section "A21 after"
    host_info
    restarted=0
    [ "$(boot_id)" != "$(value boot)" ] && restarted=1
    if [ "$restarted" = 1 ]; then echo "  rebooted: booted $(boot_id), $(value boot) before"; else echo "  the same boot: a sign-out, or neither"; fi
    survivors=""
    for pid in $(value daemons); do
        case "$(ps -o command= -p "$pid" 2>/dev/null)" in "$B/scryned"*) survivors="$survivors $pid" ;; esac
    done
    daemon_was=gone daemon_now="a new daemon"
    [ -n "$survivors" ] && daemon_was=running daemon_now="the same daemon"
    echo "  the daemon from before ($(value daemons)): $daemon_was"
    now=$(incarnation "$descriptor")
    if [ "$launchd" = 1 ]; then
        run launchctl print "gui/$(id -u)/$agent_label"
        echo "  launchd started the daemon again at login: $([ -n "$now" ] && [ "$now" != "$(value incarnation)" ] && echo yes || echo no)"
    else
        check "nothing started a daemon for this state by itself" eval '[ -n "$survivors" ] || [ -z "$now" ] || [ "$now" = "$(value incarnation)" ]'
    fi
    [ "$restarted" = 1 ] && check "after a reboot, the daemon from before is gone" [ -z "$survivors" ]
    run "$B/scry" ls
    was=$(field "$S" 3)
    echo "  the session after the $([ "$restarted" = 1 ] && echo reboot || echo sign-out): $was, with $daemon_now"
    if [ "$restarted" = 1 ]; then
        check "after a reboot the session is lost" [ "$was" = lost ]
    else
        check "after a sign-out the session is lost or still running" eval '[ "$was" = lost ] || [ "$was" = running ]'
    fi
    if [ "$was" = lost ]; then
        run "$B/scry" resume "$S"
        S2=$(nth 1 1)
        mine="$mine $S2"
        check "resume starts a new session from the lost one" is_running "$S2"
    fi
    completed=1
    exit 0
fi

# --- the rows ------------------------------------------------------------------

# The client's scratch: profiles, the token, screens. Under ROWS_SCRATCH,
# with links resolved, so the directory is the path the daemon reports.
W=$(mktemp -d "$scratch/scryne-rows.XXXXXX") && W=$(cd "$W" && pwd -P)
RUN=${W##*.}
LOG="$PWD/scryne-rows-$route-$(date +%Y%m%d-%H%M%S).log"
exec > >(tee -a "$LOG") 2>&1

export SCRYNE_CLIENT_DIR="$W/client"
unset SCRYNED_RUNTIME_DIR SCRYNED_BIN SCRYNE_SESSION_ID
if [ "$route" = local ]; then
    # The platform's credential store: the Keychain on macOS.
    export SCRYNED_STATE_DIR="$W/state" SCRYNED_CONFIG="$W/settings.toml"
    unset SCRYNE_CREDENTIAL_STORE
else
    # The token in a file in the client's scratch, never the Keychain.
    export SCRYNE_CREDENTIAL_STORE=file
    unset SCRYNED_STATE_DIR SCRYNED_CONFIG
fi
PROFILE="rows-$RUN" LABEL="rows-$RUN"

# A script run by `sh` on the daemon's host: here, over ssh, or in the
# container. Paths in it are the host's.
host_sh() {
    printf '  host$ %s\n' "$(printf '%s\n' "$1" | head -1)" >&2
    case "$route" in
        local) printf '%s\n' "$1" | sh -s ;;
        ssh) printf '%s\n' "$1" | "${SCRY_SSH:-ssh}" -T -o BatchMode=yes "$dest" sh -s ;;
        podman) printf '%s\n' "$1" | podman exec -i "$container" sh -s ;;
    esac
}

# --- attaching through pipes ---------------------------------------------------

# The screen text without escape sequences or whitespace, so text wrapped
# across rows still matches.
bare() { perl -0777 -pe 's/\e\[[0-9;?]*[ -\/]*[@-~]//g; s/\e\][^\a\e]*(\a|\e\\)//g; s/\s//g' "$1" 2>/dev/null; }
attach_start() {
    attached="$W/$1.screen"
    rm -f "$W/keys" && mkfifo "$W/keys"
    echo "\$ scry attach $S   (through pipes; screen in $1.screen)"
    "$B/scry" attach "$S" <"$W/keys" >"$attached" 2>"$attached.err" &
    attach_pid=$!
    exec 3>"$W/keys"
}
keys() { echo "  typed: $1"; printf '%b' "$1" >&3; }
# Waits up to $2 seconds for $1 on the attached screen.
shows() {
    local needle i
    needle=$(printf '%s' "$1" | tr -d '[:space:]')
    for ((i = 0; i < ${2:-10} * 10; i++)); do
        case "$(bare "$attached")" in *"$needle"*) return 0 ;; esac
        alive "$attach_pid" || break
        sleep 0.1
    done
    case "$(bare "$attached")" in *"$needle"*) return 0 ;; esac
    return 1
}
# Waits for the first screen, then a moment for the shell's prompt.
ready() {
    local i
    for ((i = 0; i < 100; i++)); do
        [ -n "$(bare "$attached")" ] && { sleep 1.5; return 0; }
        alive "$attach_pid" || return 1
        sleep 0.1
    done
    return 1
}
# Ctrl+] detaches; returns scry's exit status.
attach_stop() {
    printf '\035' >&3
    exec 3>&-
    wait "$attach_pid"
    local code=$?
    attach_pid=""
    [ -s "$attached.err" ] && sed 's/^/  stderr: /' "$attached.err"
    return "$code"
}
show_screen() { echo "  screen text: $(bare "$attached" | tail -c 300)"; }

# --- cleanup, however the run ends -------------------------------------------

cleanup() {
    trap - EXIT INT TERM
    [ "$completed" = 1 ] || printf '\n== Interrupted\n'
    section "Clean up"
    if [ -n "$attach_pid" ] && alive "$attach_pid"; then
        kill "$attach_pid" 2>/dev/null
        exec 3>&-
    fi
    if [ "$route" != local ]; then
        # The daemon is yours: end and remove only what this run made.
        local s state rev
        for s in $mine; do
            state=$(session_state "$s")
            [ -z "$state" ] && continue
            if [ "$state" = running ]; then
                run "$B/scry" end "$s" --rev "$(session_rev "$s")" --force
            fi
            run "$B/scry" remove "$s" --rev "$(session_rev "$s")"
        done
        if [ -n "$ROOT" ]; then
            rev=$("$B/scry" root list 2>/dev/null | awk -F'\t' -v id="$ROOT" '$1 == id { print $2 }')
            [ -n "$rev" ] && run "$B/scry" root remove "$ROOT" --rev "$rev"
        fi
        # Last: this run's token, which the connection revoking it uses.
        local token
        token=$("$B/scry" token list 2>/dev/null | awk -F'\t' -v l="$LABEL" '$3 == l && $5 == "live" { print $1 }')
        if [ -n "$token" ]; then
            # The daemon answers, then closes this connection, so the
            # daemon's host has the last word.
            run "$B/scry" token revoke "$token"
            local scryned=scryned
            case "$remote_scry" in */*) scryned="${remote_scry%/*}/scryned" ;; esac
            if host_sh "'$scryned' token list" | awk -F'\t' -v id="$token" '$1 == id && $5 == "revoked" { f = 1 } END { exit !f }'; then
                echo "  the daemon's host lists token $token revoked"
            else
                fail "this run's token is revoked" "run \`scryned token revoke $token\` on the daemon's host"
            fi
        fi
    fi
    if [ -n "$D" ] && [ "$keep" != 1 ] && [ "$D" != "$W" ]; then
        host_sh "chmod -R u+w '$D' 2>/dev/null; rm -rf '$D'"
    elif [ -n "$D" ] && [ "$D" != "$W" ]; then
        echo "  kept $D on the daemon's host"
    fi
    if [ "$route" = local ]; then
        local daemons
        daemons=$(ours)
        if [ -n "$daemons" ]; then
            # shellcheck disable=SC2086 # one PID per word
            kill $daemons 2>/dev/null
            sleep 1
        fi
        if [ -z "$(ours)" ]; then echo "  stopped the daemons this run started"; else fail "daemon stopped" "$(ours | wc -l | tr -d ' ') left"; fi
        if [ "$(uname)" = Darwin ]; then
            security delete-generic-password -s scryne -a "$PROFILE" >/dev/null 2>&1 && echo "  removed the Keychain entry scryne/$PROFILE"
        fi
        echo
        echo "-- daemon log ($W/state/scryned.log), last 40 lines"
        tail -n 40 "$W/state/scryned.log" 2>/dev/null | sed 's/^/  /'
    fi
    chmod -R u+w "$W" 2>/dev/null
    if [ "$keep" = 1 ]; then echo "  kept $W"; else rm -rf "$W"; fi
    result
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# --- the run -------------------------------------------------------------------

section "Host"
host_info
echo "daemon host:"
host_sh 'uname -srm; (. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME") || sw_vers -productVersion; id -un' | sed 's/^/  /'

section "1. The integration suite (M1, A1)"
# The same binaries as the rows: every check a test reaches runs there.
app=""
[ -f "$here/../../Cargo.toml" ] && app=$(cd "$here/../.." && pwd -P)
echo "SCRYNE_TEST_REQUIRE=${SCRYNE_TEST_REQUIRE:-}"
if [ "$skip_suite" = 1 ]; then
    skip "the integration suite" "--skip-suite"
elif [ ! -x "$B/scryned" ]; then
    skip "the integration suite" "no scryned in $B"
elif [ -n "$suite" ]; then
    echo "\$ SCRYNE_TEST_BIN=$B $suite"
    SCRYNE_TEST_BIN="$B" "$suite" 2>&1 | sed 's/^/  /'
    status=${PIPESTATUS[0]}
    check "the integration suite passes against $B" [ "$status" -eq 0 ]
elif [ -n "$app" ] && command -v cargo >/dev/null; then
    echo "\$ cd $app && SCRYNE_TEST_BIN=$B cargo test -p scryne-integration-tests --no-fail-fast"
    (cd "$app" && SCRYNE_TEST_BIN="$B" cargo test -p scryne-integration-tests --no-fail-fast) 2>&1 | sed 's/^/  /'
    status=${PIPESTATUS[0]}
    check "the integration suite passes against $B" [ "$status" -eq 0 ]
else
    fail "the integration suite" "no runner: run this from a checkout with cargo on PATH, or name one with --suite"
fi

section "2. Start and connect (A03; M7, M9, L3, L4)"
case "$route" in
    local)
        run "$B/scryned" start
        check "daemon starts" has "scryned started"
        connect_local "$PROFILE"
        ;;
    ssh) run "$B/scry" login "$PROFILE" --ssh "$dest" --remote-scry "$remote_scry" --label "$LABEL" ;;
    podman)
        if [ -n "$published" ]; then
            run "$B/scry" login "$PROFILE" --podman "$container" --remote-scry "$remote_scry" --label "$LABEL" --published "$published"
        else
            run "$B/scry" login "$PROFILE" --podman "$container" --remote-scry "$remote_scry" --label "$LABEL"
        fi
        ;;
esac
WORKSPACE=$(field "$PROFILE" 2)
if [ -n "$WORKSPACE" ]; then pass "login: workspace $WORKSPACE"; else fail "login"; exit 1; fi
if [ "$route" = local ] && [ "$(uname)" = Darwin ]; then
    check "the token is in the Keychain" security find-generic-password -s scryne -a "$PROFILE"
fi
run "$B/scry" version
check "version: protocol 0.3 from scry" [ "$(field scry 3)" = "protocol 0.3" ]
check "version: protocol 0.3 from the daemon, the same workspace" [ "$(field scryned 3) $(field scryned 4)" = "protocol 0.3 workspace $WORKSPACE" ]

if [ "$route" != local ]; then
    section "3. The descriptor on the daemon's host (A05)"
    modes=$(host_sh 'st() { stat -c "%U %a" "$1" 2>/dev/null || stat -f "%Su %Lp" "$1"; }
if [ -n "${SCRYNED_STATE_DIR:-}" ]; then s=$SCRYNED_STATE_DIR
elif [ "$(uname)" = Darwin ]; then s="$HOME/Library/Application Support/scryned"
else s="${XDG_STATE_HOME:-$HOME/.local/state}/scryned"; fi
r=${SCRYNED_RUNTIME_DIR:-$s/run}
echo "me $(id -un)"; echo "state $(st "$s")"; echo "run $(st "$r")"; echo "descriptor $(st "$r/endpoint.json")"')
    printf '%s\n' "$modes" | sed 's/^/  /'
    me=$(printf '%s\n' "$modes" | awk '$1 == "me" { print $2 }')
    for entry in "state 700" "run 700" "descriptor 600"; do
        read -r name mode <<<"$entry"
        got=$(printf '%s\n' "$modes" | awk -v k="$name" '$1 == k { print $2 " " $3 }')
        check "$name: $me's, mode $mode" [ "$got" = "$me $mode" ]
    done
fi

section "4. A session on the daemon's host (A03, A19)"
base=$dir
if [ -z "$base" ] && [ "$route" = local ]; then
    base="$W"
elif [ -z "$base" ]; then
    base=$(host_sh 'printf "%s\n" "$HOME"' | tail -1)
fi
if [ "$base" = "$W" ]; then
    mkdir -p "$W/work"
    D=$W
else
    D=$(host_sh "mkdir -p '$base/scryne-rows-$RUN/work' && cd '$base/scryne-rows-$RUN' && pwd -P" | tail -1)
fi
echo "  directory on the daemon's host: $D"
if run "$B/scry" root add "$D/work" && [ "$(nth 1 4)" = present ]; then
    ROOT=$(nth 1 1)
    pass "root add reports the directory present"
else
    fail "root add"
    exit 1
fi
if [ "$route" = local ]; then
    SHELL_ON_HOST=${ROWS_SHELL:-${SHELL:-/bin/sh}}
else
    SHELL_ON_HOST=$(host_sh 'command -v bash || echo /bin/sh' | tail -1)
fi
S=$(new_session "$SHELL_ON_HOST")
mine="$mine $S"
check "new session $S" [ -n "$S" ]
run "$B/scry" ls
check "ls shows it running and free" [ "$(field "$S" 3) $(field "$S" 4)" = "running free" ]
attach_start attach-1
check "attach shows the screen" ready
keys 'echo rows-$((6*7))\r'
if shows "rows-42" 10; then pass "typed input runs: rows-42"; else fail "typed input runs"; show_screen; fi
if [ "$route" != local ]; then
    system=$(host_sh 'uname -s' | tail -1)
    keys 'echo os=$(uname -s)\r'
    if shows "os=$system" 10; then pass "the session runs on the daemon's host: $system"; else fail "the session runs on the daemon's host"; show_screen; fi
fi
check "Ctrl+] detaches with exit 0" attach_stop

if [ "$route" != local ] && [ -z "$published" ]; then
    section "5. Lose the route under an attach (A10)"
    attach_start attach-2
    ready || true
    helper=$(pgrep -P "$attach_pid" | head -1)
    if [ -n "$helper" ]; then
        echo "  killing the route helper $helper ($(ps -o comm= -p "$helper"))"
        kill "$helper"
        until_ok 15 gone "$attach_pid"
        wait "$attach_pid"
        lost_code=$?
        attach_pid=""
        exec 3>&-
        sed 's/^/  stderr: /' "$attached.err"
        check "the attach ends with exit 1 when its route is cut" [ "$lost_code" -eq 1 ]
        check "the session keeps running" is_running "$S"
        attach_start attach-3
        ready || true
        keys 'echo after-$((2+2))\r'
        if shows "after-4" 10; then pass "a new attach through a new helper works"; else fail "a new attach after the cut"; show_screen; fi
        attach_stop >/dev/null
    else
        fail "route loss" "no helper process found under scry attach"
        attach_stop >/dev/null
    fi
fi

if [ "$route" != local ] || [ -n "$dir" ]; then
    section "6. Case on the daemon's volume (A24 aliases; M13)"
    volume=$(host_sh "cd '$D/work' && printf one > ReadMe.md && if [ -e README.MD ]; then echo ignores-case; else echo case-sensitive; fi" | tail -1)
    echo "  the volume holding $D/work: $volume"
    run "$B/scry" stat "$D/work/ReadMe.md" && spelled=$(nth 1 1)
    run "$B/scry" locate "$D/work/README.MD"
    if [ "$volume" = ignores-case ]; then
        check "an alias locates the volume's own spelling at the same revision" [ "$(nth 1 1) $(nth 1 2)" = "$ROOT:/ReadMe.md $spelled" ]
        printf 'mine\n' >"$W/mine.txt"
        run "$B/scry" put "$D/work/README.md" --create --from "$W/mine.txt"
        check "create through an alias of an existing file is refused" [ "$code" -eq 1 ]
    else
        check "on a case-sensitive volume another spelling is another, absent file" [ "$(nth 1 2)" = absent ]
    fi
fi

if [ "$manual" = 1 ]; then
    section "7. Manual: full-screen programs and an agent (A19; M5, M8, L5)"
    cat <<EOF
  The session opens in this terminal. Check each, then press Ctrl+] to come back:
    colour     ls -G / (Linux: ls --color /) keeps the shell's colours
    vim        vim notes.md: draws the whole window; edit, :wq saves; cat shows it
    less       less /etc/services: scrolls with space and b, /tcp searches, q restores the screen
    agent      $agent: its interface draws, a typed prompt gets an answer, it quits cleanly
    resize     resize the window inside vim: it redraws to the new size; tput cols agrees after
    unicode    printf '\\342\\234\\223 caf\\303\\251 \\346\\227\\245\\346\\234\\254\\n' shows a check mark, café and 日本
EOF
    read -r -p "  Press Enter to attach. " _ </dev/tty
    "$B/scry" attach "$S" </dev/tty >/dev/tty 2>&1
    echo "  scry attach exited $?"
    for item in colour vim less agent resize unicode; do
        read -r -p "  $item passed? [y/n/s=skipped] " answer </dev/tty
        echo "  $item: $answer"
        case "$answer" in y*) pass "manual: $item" ;; s*) skip "manual: $item" ;; *) fail "manual: $item" ;; esac
    done

    section "8. Manual: sleep and wake (A10; M6, M8, A3-A5)"
    read -r -p "  Run the sleep check now? [y/n] " answer </dev/tty
    if [ "${answer#y}" != "$answer" ]; then
        attach_start attach-4
        ready || true
        keys 'while :; do echo tick-$(date +%s); sleep 1; done\r'
        echo "  Put this computer to sleep now (Apple menu > Sleep, or pmset sleepnow in"
        echo "  another terminal), leave it asleep at least 60 seconds, wake it, and come back."
        read -r -p "  Press Enter once it is awake. " _ </dev/tty
        woke=$(date +%s)
        echo "  awake at $woke"
        recent() {
            gone "$attach_pid" && return 0
            bare "$attached" | grep -o 'tick-[0-9]*' | tail -1 | awk -F- -v t="$woke" '$2 >= t - 5 { found = 1 } END { exit !found }'
        }
        if until_ok 25 recent; then
            if gone "$attach_pid"; then
                wait "$attach_pid"
                echo "  the attach ended with exit $? after the wake"
                attach_pid=""
                exec 3>&-
                sed 's/^/  stderr: /' "$attached.err"
            fi
            pass "within 25 s of the wake the attach shows new output or has ended; it does not hang"
        else
            fail "the attach neither shows new output nor ends within 25 s of the wake"
        fi
        [ -n "$attach_pid" ] && attach_stop >/dev/null
        check "the session survives the sleep" is_running "$S"
        attach_start attach-5
        if shows "tick-" 10; then pass "a new attach shows the session's output"; else fail "a new attach after the wake"; fi
        keys '\003'
        sleep 0.5
        keys 'echo woke-$((3+3))\r'
        if shows "woke-6" 10; then pass "typing works after the wake"; else fail "typing after the wake"; show_screen; fi
        attach_stop >/dev/null
    else
        skip "sleep and wake"
    fi
fi

section "9. End and remove (A03)"
if run "$B/scry" end "$S" --rev "$(session_rev "$S")"; then pass "end returns once the shell is gone"; else fail "end"; fi
check "ls shows it exited" is_exited "$S"
check "remove" run "$B/scry" remove "$S" --rev "$(session_rev "$S")"
check "ls no longer lists it" eval '[ -z "$(session_state "$S")" ] && "$B/scry" ls >/dev/null'

completed=1
