#!/usr/bin/env bash
# Scryne Phase 14 rows, run from a Mac (any Unix client works). See
# docs/platform-testing.md, "macOS and Linux arm64 rows".
#
#   scripts/macos-rows.sh [--manual] [--keep] [--agent <cmd>] [--dir <dir>] [route] <directory with scry and scryned>
#
#   route   (none)                  an isolated local daemon from <directory>
#           --ssh <[user@]host> --remote-scry <path>
#           --podman <container> [--remote-scry <path>] [--published <host:port>]
#
# --dir is where the run makes its directory on the daemon's host: the
# scratch directory here by default, your home there on other routes.
#
# Drives the daemon through `scry` and writes every command, its output, a
# PASS, FAIL or SKIP per check, and the result to
# ./scryne-rows-<route>-<time>.log. --manual adds the checks a person makes:
# vim, less, an agent CLI and resizing in an interactive attach, and sleep
# and wake. --keep leaves the scratch directories.

# Single-quoted text with $ in it is meant: typed into a session, run on
# the daemon's host, or run by `check ... eval` when the check runs.
# shellcheck disable=SC2016
set -u
trap '' PIPE

manual=0 keep=0 bin="" route=local dest="" container="" remote_scry="" published="" dir=""
agent=${ROWS_AGENT:-claude}
usage() { sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'; }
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
[ "$route" = podman ] && remote_scry=${remote_scry:-/opt/scryne/scry}
case "$dir" in *"'"* | *" "*) echo "--dir must not hold quotes or spaces" >&2; exit 2 ;; esac
B=$(cd "$bin" && pwd -P)
before=" $(pgrep -f "$B/scryned serve" | tr '\n' ' ')"
# The client's scratch: profiles, the token (in a file, never the
# Keychain), screens and edited copies. Under HOME, with links resolved.
W=$(mktemp -d "$HOME/scryne-rows.XXXXXX") && W=$(cd "$W" && pwd -P)
RUN=${W##*.}
LOG="$PWD/scryne-rows-$route-$(date +%Y%m%d-%H%M%S).log"
exec > >(tee -a "$LOG") 2>&1

export SCRYNE_CLIENT_DIR="$W/client" SCRYNE_CREDENTIAL_STORE=file
unset SCRYNED_RUNTIME_DIR
if [ "$route" = local ]; then
    export SCRYNED_STATE_DIR="$W/state" SCRYNED_CONFIG="$W/settings.jsonc"
else
    unset SCRYNED_STATE_DIR SCRYNED_CONFIG
fi
PROFILE="rows-$RUN" LABEL="rows-$RUN"
passed=0 failed=0 skipped=0 completed=0
S="" ROOT="" D="" attach_pid="" mine=""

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
sha() { (shasum -a 256 2>/dev/null || sha256sum) | cut -c1-64; }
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
# `scryned start` as a script whose output is read through a pipe runs it,
# with its own output in a file and the pipe passed through as descriptor 9
# (as a shell, make or a CI runner may pass one): the pipe must close once
# start returns, or the script's reader waits for the daemon to exit.
start_through_a_pipe() {
    echo "\$ { scryned start 9>&1 >start.out 2>&1; } | cat   (in the background)"
    { "$B/scryned" start 9>&1 >"$W/start.out" 2>&1; } | cat >"$W/start.pipe" &
    local reader=$!
    if until_ok 15 gone "$reader"; then
        pass "a pipe passed to scryned start closes once it returns"
    else
        fail "a pipe passed to scryned start closes once it returns" "the daemon holds it open"
        kill "$reader" 2>/dev/null
    fi
    wait "$reader" 2>/dev/null
    sed 's/^/  /' "$W/start.out"
    check "daemon starts" grep -q "scryned started" "$W/start.out"
}
# How many different texts on the attached screen match the ERE $1: a
# repaint repeats output, a command run again makes a new one.
distinct() { bare "$attached" | grep -oE "$1" | sort -u | wc -l | tr -d ' '; }
# The raw screen matches the Perl regex $1.
raw_has() { perl -0777 -e '$_ = <STDIN> // ""; exit(/$ARGV[0]/ ? 0 : 1)' "$1" <"$attached"; }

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

# --- attaching through pipes (as scripts/smoke.sh) -------------------------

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
ready() {
    local i
    for ((i = 0; i < 100; i++)); do
        [ -n "$(bare "$attached")" ] && { sleep 1.5; return 0; }
        alive "$attach_pid" || return 1
        sleep 0.1
    done
    return 1
}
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

ours() {
    local pid
    for pid in $(pgrep -f "$B/scryned serve"); do
        case "$before" in *" $pid "*) ;; *) echo "$pid" ;; esac
    done
}
# The running state and revision of session $1, from a fresh `scry ls`.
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
            # The daemon answers, then closes this connection. Older
            # daemons closed first, leaving the outcome unknown, so the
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
    if [ -n "$D" ] && [ "$keep" != 1 ]; then
        host_sh "chmod -R u+w '$D' 2>/dev/null; rm -rf '$D'"
    elif [ -n "$D" ]; then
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
        echo
        echo "-- daemon log ($W/state/scryned.log), last 40 lines"
        tail -n 40 "$W/state/scryned.log" 2>/dev/null | sed 's/^/  /'
    fi
    chmod -R u+w "$W" 2>/dev/null
    if [ "$keep" = 1 ]; then echo "  kept $W"; else rm -rf "$W"; fi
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
trap cleanup EXIT
trap 'exit 130' INT TERM

# --- the run -------------------------------------------------------------------

section "Host"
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
    [ -x "$B/$exe" ] && echo "sha256    $exe $( (shasum -a 256 "$B/$exe" 2>/dev/null || sha256sum "$B/$exe") | cut -c1-16)"
done
echo "scratch   $W"
echo "log       $LOG"
echo "daemon host:"
host_sh 'uname -srm; (. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME") || sw_vers -productVersion; id -un' | sed 's/^/  /'
host_uid=$(host_sh 'id -u' 2>/dev/null | tail -1)

section "1. Start and connect (A03)"
case "$route" in
    local)
        run "$B/scryned" version
        start_through_a_pipe
        run "$B/scryned" start
        check "a second start finds it running and returns" has "already running"
        echo "\$ scryned token new --label $LABEL | tail -1 | scry login $PROFILE"
        out=$("$B/scryned" token new --label "$LABEL" 2>&1 | tail -1 | "$B/scry" login "$PROFILE" 2>&1)
        printf '%s\n' "$out" | sed 's/^/  /'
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
run "$B/scry" version
check "version: protocol 0.2, the same workspace" has "protocol 0.2.*workspace $WORKSPACE"

section "2. Tokens (A03, A07)"
if run "$B/scry" token issue --label "$LABEL-extra"; then
    extra=$(nth 1 1) secret=$(nth 2 1)
    pass "token issue prints an ID and a secret once"
    run "$B/scry" token list
    if [ "$(field "$extra" 5)" = live ] && ! has "$secret"; then pass "token list shows it live, never its secret"; else fail "token list"; fi
    check "token revoke" run "$B/scry" token revoke "$extra"
    run "$B/scry" token list
    check "the revoked token is listed revoked" [ "$(field "$extra" 5)" = revoked ]
    check "this run's own token still works" [ "$code" -eq 0 ]
else
    fail "token issue"
fi

section "3. Endpoint descriptor (A05)"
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
if [ "$route" = local ]; then
    desc="$W/state/run/endpoint.json"
    count=$(ours | wc -l | tr -d ' ')
    chmod 644 "$desc"
    run "$B/scry" token list
    if [ "$code" -eq 1 ] && has "not trusted" && [ "$(ours | wc -l | tr -d ' ')" = "$count" ]; then
        pass "a group- or world-readable descriptor is refused and starts nothing"
    else
        fail "a group- or world-readable descriptor is refused"
    fi
    chmod 600 "$desc"
    cp -p "$desc" "$W/descriptor.good"
    perl -pi -e 's/"workspaceId":"[^"]*"/"workspaceId":"wOther"/' "$desc" && chmod 600 "$desc"
    run "$B/scry" token list
    check "another workspace in the descriptor: refused, nothing sent" eval '[ "$code" -eq 1 ] && has "nothing was sent"'
    cp -p "$W/descriptor.good" "$desc"
    perl -pi -e 's/"spkiSha256":"[^"]*"/"spkiSha256":"'"$(printf x | sha)"'"/' "$desc" && chmod 600 "$desc"
    run "$B/scry" token list
    check "another key in the descriptor: refused at TLS" eval '[ "$code" -eq 1 ] && has "TLS"'
    cp -p "$W/descriptor.good" "$desc"
    check "the restored descriptor works" run "$B/scry" token list
else
    skip "unsafe descriptors" "only on the local route; the daemon here is yours"
fi

section "4. Register a directory and launch (A03)"
base=$dir
if [ -z "$base" ] && [ "$route" = local ]; then
    base="$W"
elif [ -z "$base" ]; then
    base=$(host_sh 'printf "%s\n" "$HOME"' | tail -1)
fi
D=$(host_sh "mkdir -p '$base/scryne-rows-$RUN/work' '$base/scryne-rows-$RUN/outside' && cd '$base/scryne-rows-$RUN' && pwd -P" | tail -1)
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

section "5. Type, leave and come back (A03, A19 shell)"
attach_start attach-1
check "attach shows the screen" ready
keys 'echo rows-$((6*7))\r'
if shows "rows-42" 10; then pass "typed input runs: rows-42"; else fail "typed input runs"; show_screen; fi
# Output only the command makes: a prompt can show the directory too.
keys 'echo cwd=$PWD\r'
if shows "cwd=$D/work" 10; then pass "the shell runs in the chosen directory"; else fail "the shell runs in the chosen directory"; show_screen; fi
keys "printf '\\\\033[31mrows-red\\\\033[0m\\\\n'\r"
shows "rows-red" 10 >/dev/null
# Red as SGR 31 or 91, or as 256-colour 1 or 9.
check "colour reaches the screen as SGR red" raw_has '\e\[(?:[0-9;]*;)?(?:31|91|38;5;1|38;5;9)mrows-red'
keys "printf 'u-\\\\303\\\\251 \\\\342\\\\234\\\\223 \\\\346\\\\227\\\\245\\\\346\\\\234\\\\254\\\\n'\r"
if shows "u-é✓日本" 10; then pass "Unicode output: an accented letter, a check mark and CJK"; else fail "Unicode output"; show_screen; fi
keys "printf %s 'é✓日' | od -An -tx1 | tr -d ' \\\\n'; echo\r"
if shows "c3a9e29c93e697a5" 10; then pass "Unicode input reaches the shell intact"; else fail "Unicode input reaches the shell intact"; show_screen; fi
case "${SHELL_ON_HOST##*/}" in
    sh | dash) skip "Up arrow" "$SHELL_ON_HOST may have no line editing" ;;
    *)
        # A new value each run.
        keys 'echo up-$(od -An -N4 -tu4 /dev/urandom | tr -d " ")\r'
        until_ok 10 eval '[ "$(distinct "up-[0-9]+")" -ge 1 ]'
        once=$(distinct 'up-[0-9]+')
        keys '\033[A'
        sleep 0.7
        keys '\r'
        until_ok 10 eval '[ "$(distinct "up-[0-9]+")" -gt "$once" ]'
        check "Up arrow recalls the last command, which runs again" [ "$once $(distinct 'up-[0-9]+')" = "1 2" ]
        ;;
esac
if host_sh 'ping -c 1 127.0.0.1 >/dev/null 2>&1'; then
    forever='ping 127.0.0.1' running=icmp_seq
else
    forever='while :; do echo tick-$((1+1)); sleep 1; done' running=tick-2
fi
keys "$forever\\r"
if shows "$running" 15; then
    pass "$forever runs"
    keys '\003'
    sleep 1
    keys 'echo after-$((3+4))\r'
    if shows "after-7" 10; then pass "Ctrl+C stops it and the shell takes the next command"; else fail "Ctrl+C stops it" "the next command never ran"; show_screen; fi
else
    fail "$forever runs" "never saw $running"
    show_screen
fi
keys 'sleep 3; echo back-$((1+1))\r'
sleep 0.5
check "Ctrl+] detaches with exit 0" attach_stop
check "running while nobody is attached" is_running "$S"
sleep 4
attach_start attach-2
if shows "back-2" 10; then pass "reattach shows output made while away"; else fail "reattach shows output made while away"; show_screen; fi
attach_stop >/dev/null

section "6. Lose the client or the route under an attach (A03, A10 helper loss, A21 client kill)"
attach_start attach-kill
ready || true
echo "  killing scry attach ($attach_pid) with SIGKILL"
kill -9 "$attach_pid"
wait "$attach_pid" 2>/dev/null
attach_pid=""
exec 3>&-
check "a killed client leaves the session running, free within 5 s" until_ok 5 is_running_free "$S"
if [ "$route" = local ] || [ -n "$published" ]; then
    skip "route loss" "no route helper on this route"
else
    attach_start attach-3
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
        attach_start attach-4
        ready || true
        keys 'echo after-$((2+2))\r'
        if shows "after-4" 10; then pass "a new attach through a new helper works"; else fail "a new attach after the cut"; show_screen; fi
        attach_stop >/dev/null
    else
        fail "route loss" "no helper process found under scry attach"
        attach_stop >/dev/null
    fi
fi

section "7. Attention (A20, A22)"
# The notifier keeps running, as an agent waiting for input does: where the
# shell marks commands (OSC 133, or the OSC 3008 that systemd's
# /etc/profile.d script sends on Ubuntu 26.04), what a command reported ends
# when the command does.
attach_start attach-5
ready || true
keys 'sleep 2; printf "\\033]9;rows-note\\007"; sleep 600\r'
sleep 0.3
attach_stop >/dev/null
sleep 4
run "$B/scry" inbox
if [ "$(field "$S" 4)" = unread ] && [ "$(field "$S" 7)" = rows-note ]; then
    pass "an OSC 9 notification with nobody attached is in the inbox, unread"
else
    fail "an OSC 9 notification is in the inbox"
fi
rev=$(field "$S" 2)
run "$B/scry" read "$S" --rev "$rev"
check "read marks it read" [ "$(nth 1 4)" = read ]
run "$B/scry" read "$S" --rev "$rev"
check "a revision no longer current is refused" [ "$code" -eq 1 ]
run "$B/scry" report 'done' --session "$S" --app rows --message "rows finished"
check "report done marks it done and unread" [ "$(nth 1 3) $(nth 1 4)" = "done unread" ]
run "$B/scry" dismiss "$S" --rev "$(nth 1 2)"
check "dismiss sets it idle" [ "$(nth 1 3)" = idle ]
run "$B/scry" inbox
check "the inbox no longer lists it" [ -z "$(field "$S" 1)" ]
attach_start attach-notifier
until_ok 10 eval '[ -n "$(bare "$attached")" ]'
keys '\003'
sleep 1
keys 'echo ready-$((5+5))\r'
check "Ctrl+C ends the notifier" shows "ready-10" 10
attach_stop >/dev/null

section "8. Files on the daemon's host (A23, A25, A26, A35, case aliases)"
F="$D/work/notes.md"
host_sh "printf 'one\r\ntwo\r\n' > '$F'"
want=$(printf 'one\r\ntwo\r\n' | sha)
run "$B/scry" stat "$F" --sha256 "$want"
check "stat: 10 bytes, CRLF, the exact SHA-256 matches" eval '[ "$(nth 1 2) $(nth 1 7) $(nth 2 1)" = "10 crlf matches" ]'
run "$B/scry" ls-files "$D/work"
check "ls-files lists it" has "notes.md"
check "cat gives the exact bytes" [ "$("$B/scry" cat "$F" | sha)" = "$want" ]
run "$B/scry" get "$F" "$W/copy.md"
check "get saves the exact bytes" [ "$(sha <"$W/copy.md")" = "$want" ]

echo "\$ scry watch $F --count 1   (in the background)"
"$B/scry" watch "$F" --count 1 >"$W/watch.out" 2>&1 &
watcher=$!
if until_ok 10 grep -q '^watching' "$W/watch.out"; then
    host_sh "printf 'agent\n' >> '$F'"
    until_ok 10 gone "$watcher"
    alive "$watcher" && kill "$watcher"
    wait "$watcher"
    sed 's/^/  /' "$W/watch.out"
    check "a change by another program is reported" grep -Eq '^(changed|replaced)' "$W/watch.out"
else
    kill "$watcher" 2>/dev/null
    fail "watch starts"
fi

printf 'mine\n' >"$W/mine.txt"
printf 'three\n' >"$W/three.txt"
run "$B/scry" stat "$F" && before_rev=$(nth 1 1)
host_sh "printf 'agent wrote\n' > '$F'"
run "$B/scry" put "$F" --rev "$before_rev" --from "$W/mine.txt"
check "a save over a revision another writer replaced conflicts" eval '[ "$code" -eq 1 ] && has "it is now at"'
check "and leaves the other writer's bytes" [ "$("$B/scry" cat "$F")" = "agent wrote" ]
run "$B/scry" stat "$F" && current=$(nth 1 1)
run "$B/scry" put "$F" --rev "$current" --from "$W/three.txt"
check "a save over the current revision is written" [ "$(nth 1 2)" = written ]
run "$B/scry" put "$F" --create --from "$W/mine.txt"
check "create over an existing file is refused" [ "$code" -eq 1 ]
run "$B/scry" put "$D/work/new.md" --create --from "$W/mine.txt"
check "create of an absent file" [ "$(nth 1 2)" = created ]
# shellcheck disable=SC2016 # $1 is the editor script's
printf '#!/bin/sh\nprintf "edited\\n" >> "$1"\n' >"$W/append-editor"
chmod +x "$W/append-editor"
echo "\$ VISUAL=$W/append-editor scry edit $F"
out=$(VISUAL="$W/append-editor" "$B/scry" edit "$F" 2>&1)
printf '%s\n' "$out" | sed 's/^/  /'
check "edit saves the edited copy at the revision it read" eval '[ "$(nth 1 2)" = written ] && [ "$("$B/scry" cat "$F")" = "$(printf "three\nedited")" ]'

# Another program writes the file while the editor is open, as an agent
# would: the save is refused and the edited copy kept.
printf '#!/bin/sh\n: > "%s/opened"\nwhile [ ! -e "%s/go" ]; do sleep 0.1; done\nprintf "mine\\n" >> "$1"\n' "$W" "$W" >"$W/waiting-editor"
chmod +x "$W/waiting-editor"
rm -f "$W/opened" "$W/go"
echo "\$ VISUAL=$W/waiting-editor scry edit $F   (in the background)"
VISUAL="$W/waiting-editor" "$B/scry" edit "$F" >"$W/edit.out" 2>&1 &
editing=$!
if until_ok 15 [ -e "$W/opened" ]; then
    host_sh "printf 'agent\n' >> '$F'"
    : >"$W/go"
    wait "$editing"
    code=$?
    sed 's/^/  /' "$W/edit.out"
    check "a save over a change made while the editor was open is refused" eval '[ "$code" -eq 1 ] && grep -q "kept" "$W/edit.out"'
    check "and the file keeps the other program's line" [ "$("$B/scry" cat "$F" | tail -1)" = agent ]
else
    kill "$editing" 2>/dev/null
    fail "the waiting editor opens"
fi
# Longer than the 30 seconds the daemon waits for a ping.
printf '#!/bin/sh\nsleep 35\nprintf "slow\\n" >> "$1"\n' >"$W/slow-editor"
chmod +x "$W/slow-editor"
echo "\$ VISUAL=$W/slow-editor scry edit $F   (the editor takes 35 seconds)"
out=$(VISUAL="$W/slow-editor" "$B/scry" edit "$F" 2>&1)
code=$?
printf '%s\n' "$out" | sed 's/^/  /'
check "an edit open longer than the daemon's ping deadline saves" eval '[ "$code" -eq 0 ] && [ "$(nth 1 2)" = written ] && [ "$("$B/scry" cat "$F" | tail -1)" = slow ]'

host_sh "cd '$D/work' && printf real > real.md && ln -s real.md link.md && printf secret > '$D/outside/secret.md' && ln -s '$D/outside/secret.md' out.md && ln -s nowhere.md dangling.md"
printf 'real 2' >"$W/real2.txt"
run "$B/scry" stat "$D/work/link.md" && rev=$(nth 1 1)
run "$B/scry" put "$D/work/link.md" --rev "$rev" --from "$W/real2.txt"
check "a save through a link inside the root writes its target" eval '[ "$(nth 1 2)" = written ] && [ "$("$B/scry" cat "$D/work/real.md")" = "real 2" ]'
check "and keeps the link" host_sh "[ -L '$D/work/link.md' ]"
run "$B/scry" stat "$D/work/out.md" && rev=$(nth 1 1)
run "$B/scry" put "$D/work/out.md" --rev "$rev" --from "$W/mine.txt"
check "a save through a link out of every root is refused" [ "$code" -eq 1 ]
check "and the outside file is untouched" host_sh "[ \"\$(cat '$D/outside/secret.md')\" = secret ]"
run "$B/scry" put "$D/work/dangling.md" --create --from "$W/mine.txt"
check "create never follows a dangling link" [ "$code" -eq 1 ]
check "and makes nothing at its target" host_sh "[ ! -e '$D/work/nowhere.md' ]"

volume=$(host_sh "cd '$D/work' && printf one > ReadMe.md && if [ -e README.MD ]; then echo ignores-case; else echo case-sensitive; fi" | tail -1)
echo "  the volume holding $D/work: $volume"
if [ "$volume" = ignores-case ]; then
    run "$B/scry" stat "$D/work/ReadMe.md" && spelled=$(nth 1 1)
    run "$B/scry" locate "$D/work/README.MD"
    check "an alias locates the volume's own spelling at the same revision" eval '[ "$(nth 1 1)" = "$ROOT:/ReadMe.md" ] && [ "$(nth 1 2)" = "$spelled" ]'
    run "$B/scry" put "$D/work/readme.md" --rev "$spelled" --from "$W/three.txt"
    check "a save through an alias is written" [ "$(nth 1 2)" = written ]
    names=$(host_sh "cd '$D/work' && ls | grep -i '^readme\.md\$'" | tr '\n' ' ')
    check "to the one file, keeping its spelling: $names" [ "$names" = "ReadMe.md " ]
    run "$B/scry" put "$D/work/README.md" --create --from "$W/mine.txt"
    check "create through an alias of an existing file is refused" [ "$code" -eq 1 ]
else
    run "$B/scry" locate "$D/work/README.MD"
    check "on a case-sensitive volume another spelling is another, absent file" [ "$(nth 1 2)" = absent ]
fi

if [ "$host_uid" = 0 ]; then
    skip "a directory without write permission" "the daemon runs as root here"
else
    host_sh "mkdir '$D/work/locked' && chmod 555 '$D/work/locked'"
    run "$B/scry" put "$D/work/locked/new.md" --create --from "$W/mine.txt"
    check "a save into a directory without write permission fails" [ "$code" -eq 1 ]
    check "and leaves nothing behind" host_sh "[ -z \"\$(ls -A '$D/work/locked')\" ]"
    host_sh "chmod 755 '$D/work/locked'"
fi

section "9. Git and search (A46)"
if host_sh 'command -v git >/dev/null'; then
    host_sh "cd '$D/work' && git init -q && git -c user.name=rows -c user.email=rows@example.invalid add notes.md && git -c user.name=rows -c user.email=rows@example.invalid commit -q -m rows-commit && printf 'change\n' >> notes.md"
    run "$B/scry" git discover "$ROOT"
    check "discover finds the repository" [ "$(field found 2)" = 1 ]
    run "$B/scry" git repos
    repo=$(printf '%s\n' "$out" | awk -F'\t' -v p="$D/work" '$3 == p { print $1 }')
    check "repos lists it" [ -n "$repo" ]
    run "$B/scry" git status "$repo"
    check "status shows the change" has "modified.*notes.md"
    run "$B/scry" git log "$repo"
    check "log shows the commit" has "rows-commit"
    run "$B/scry" git diff "$repo" "$F"
    check "diff shows the added line" has "^+change"
else
    skip "git" "no git on the daemon's host"
fi
run "$B/scry" search names notes --root "$ROOT"
check "name search finds notes.md" has "$D/work/notes.md"
run "$B/scry" search text edited --root "$ROOT"
check "text search finds the line" has "notes.md:2:1:edited"

if [ "$manual" = 1 ]; then
    section "10. Manual: full-screen programs and an agent (A19)"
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

    section "11. Manual: sleep and wake (A10)"
    read -r -p "  Run the sleep check now? [y/n] " answer </dev/tty
    if [ "${answer#y}" != "$answer" ]; then
        attach_start attach-6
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
        attach_start attach-7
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

section "12. End and remove (A03, A20)"
if run "$B/scry" end "$S" --rev "$(session_rev "$S")"; then pass "end returns once the shell is gone"; else fail "end"; fi
check "ls shows it exited" is_exited "$S"
check "remove" run "$B/scry" remove "$S" --rev "$(session_rev "$S")"
check "ls no longer lists it" eval '[ -z "$(session_state "$S")" ] && "$B/scry" ls >/dev/null'

if [ "$route" = local ]; then
    section "13. Crash, stop and retire (A21)"
    S=$(new_session /bin/sh -c 'sleep 600')
    daemon=$(ours | head -1)
    run kill -9 "$daemon"
    until_ok 5 gone "$daemon"
    check "the killed daemon leaves its descriptor behind" [ -f "$W/state/run/endpoint.json" ]
    run "$B/scry" ls
    check "the next command starts a daemon over the stale descriptor" [ "$code" -eq 0 ]
    check "the session is lost, not running again" [ "$(field "$S" 3)" = lost ]
    check "one daemon runs" [ "$(ours | wc -l | tr -d ' ')" = 1 ]
    run "$B/scry" resume "$S"
    S2=$(nth 1 1)
    check "resume starts a new session from the lost one" is_running "$S2"
    run "$B/scry" daemon inspect
    rev=$(field revision 2)
    run "$B/scry" daemon stop --rev rvStale --session "$S2"
    check "stop at a revision not observed is refused" [ "$code" -eq 1 ]
    run "$B/scry" daemon stop --rev "$rev"
    check "stop without confirming the running session is refused" [ "$code" -eq 1 ]
    check "and the session still runs" is_running "$S2"
    daemon=$(ours | head -1)
    run "$B/scry" daemon stop --rev "$rev" --session "$S2"
    check "stop with the session confirmed" has "^stopped"
    check "the daemon exits" until_ok 10 gone "$daemon"
    check "and removes its descriptor" [ ! -f "$W/state/run/endpoint.json" ]
    S3=$(new_session /bin/sh -c 'sleep 600')
    check "the next command starts a new daemon" is_running "$S3"
    daemon=$(ours | head -1)
    run "$B/scry" daemon inspect
    run "$B/scry" daemon retire --rev "$(field revision 2)"
    check "retire" [ "$code" -eq 0 ]
    run "$B/scry" new --cwd "$D/work" -- /bin/sh
    check "a retiring daemon refuses new sessions" [ "$code" -eq 1 ]
    check "and keeps the running one" is_running "$S3"
    check "the daemon still runs while the session does" alive "$daemon"
    run "$B/scry" end "$S3" --rev "$(session_rev "$S3")"
    check "end works while retiring" [ "$code" -eq 0 ]
    check "the daemon exits once nothing runs" until_ok 15 gone "$daemon"
else
    skip "crash, stop and retire" "only on the local route; the daemon here is yours"
fi

completed=1
