#!/usr/bin/env bash
# Scryne platform smoke test for macOS and Linux. See docs/platform-testing.md.
#
#   scripts/smoke.sh [--manual] [--keep] <directory with scry and scryned>
#
# Runs an isolated daemon (its own state, settings and client directories),
# drives a real shell session through `scry`, and writes every command, its
# output, a PASS or FAIL per check, and the daemon log to
# ./scryne-smoke-<time>.log. --manual adds checks a person makes in an
# interactive `scry attach`. --keep leaves the scratch directory.

set -u
trap '' PIPE

manual=0 keep=0 bin=""
for arg in "$@"; do
    case "$arg" in
        --manual) manual=1 ;;
        --keep) keep=1 ;;
        -h | --help) sed -n '2,10p' "$0"; exit 0 ;;
        *) bin=$arg ;;
    esac
done
if [ -z "$bin" ] || [ ! -x "$bin/scry" ] || [ ! -x "$bin/scryned" ]; then
    echo "usage: $0 [--manual] [--keep] <directory with scry and scryned>" >&2
    exit 2
fi
B=$(cd "$bin" && pwd -P)
# Daemons this binary was already running. The run stops only those it
# starts, so a daemon of your own from the same directory keeps running.
before=" $(pgrep -f "$B/scryned serve" | tr '\n' ' ')"
# Under HOME and with links resolved, so the directory is the path the
# daemon reports for it.
W=$(mktemp -d "$HOME/scryne-smoke.XXXXXX") && W=$(cd "$W" && pwd -P)
mkdir -p "$W/work"
LOG="$PWD/scryne-smoke-$(date +%Y%m%d-%H%M%S).log"
exec > >(tee -a "$LOG") 2>&1

export SCRYNED_STATE_DIR="$W/state" SCRYNED_CONFIG="$W/settings.jsonc" SCRYNE_CLIENT_DIR="$W/client"
unset SCRYNED_RUNTIME_DIR SCRYNE_CREDENTIAL_STORE
# Its own profile, so its credential entry is not another run's.
PROFILE="smoke-${W##*.}"
SESSION_SHELL=${SMOKE_SHELL:-${SHELL:-/bin/sh}}
passed=0 failed=0 S="" attach_pid="" completed=0

pass() { echo "PASS  $1"; passed=$((passed + 1)); }
fail() { echo "FAIL  $1${2:+: $2}"; failed=$((failed + 1)); }
section() { printf '\n== %s\n' "$1"; }
# Runs a command, shows it and its output, and keeps the output in $out.
run() {
    echo "\$ $*"
    out=$("$@" 2>&1)
    code=$?
    [ -n "$out" ] && printf '%s\n' "$out" | sed 's/^/  /'
    [ "$code" -ne 0 ] && echo "  (exit $code)"
    return "$code"
}
field() { printf '%s\n' "$out" | awk -F'\t' -v id="$1" -v n="$2" '$1 == id { print $n }'; }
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
gone() { ! kill -0 "$1" 2>/dev/null; }
running_free() { [ "$("$B/scry" ls 2>/dev/null | awk -F'\t' -v id="$1" '$1 == id { print $3 " " $4 }')" = "running free" ]; }

# --- attaching through pipes -------------------------------------------------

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
# Typed text is single-quoted by callers: the session's shell expands it.
keys() { echo "  typed: $1"; printf '%b' "$1" >&3; }
# Waits up to $2 seconds for $1 on the attached screen.
shows() {
    local needle i
    needle=$(printf '%s' "$1" | tr -d '[:space:]')
    for ((i = 0; i < ${2:-10} * 10; i++)); do
        case "$(bare "$attached")" in *"$needle"*) return 0 ;; esac
        kill -0 "$attach_pid" 2>/dev/null || break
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
        kill -0 "$attach_pid" 2>/dev/null || return 1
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
    [ -s "$attached.err" ] && sed 's/^/  stderr: /' "$attached.err"
    return "$code"
}
show_screen() { echo "  screen text: $(bare "$attached" | tail -c 300)"; }

# The daemons from this binary that the run started.
ours() {
    local pid
    for pid in $(pgrep -f "$B/scryned serve"); do
        case "$before" in *" $pid "*) ;; *) echo "$pid" ;; esac
    done
}

# Runs however the script ends, Ctrl+C included: stops the daemon, removes
# the credential entry and the scratch directory, and gives the result.
cleanup() {
    trap - EXIT INT TERM
    [ "$completed" = 1 ] || printf '\n== Interrupted\n'
    section "8. Stop and clean up"
    if [ -n "$attach_pid" ] && kill -0 "$attach_pid" 2>/dev/null; then
        kill "$attach_pid" 2>/dev/null
        exec 3>&-
    fi
    local daemons
    daemons=$(ours)
    if [ -n "$daemons" ]; then
        kill $daemons 2>/dev/null
        sleep 1
    fi
    if [ -n "$daemons" ] && [ -z "$(ours)" ]; then
        pass "daemon stopped"
    else
        fail "daemon stopped" "$(echo $daemons | wc -w | tr -d ' ') found, $(ours | wc -l | tr -d ' ') left"
    fi
    # Unquoted, so the PIDs come out single-spaced.
    [ -n "${before// /}" ] && echo "  left running: scryned" $before ", which was running before the test" | sed 's/ ,/,/'
    if [ "$(uname)" = Darwin ]; then
        security delete-generic-password -s scryne -a "$PROFILE" >/dev/null 2>&1 && echo "  removed the Keychain entry scryne/$PROFILE"
    fi
    echo
    echo "-- daemon log ($W/state/scryned.log), last 60 lines"
    tail -n 60 "$W/state/scryned.log" 2>/dev/null | sed 's/^/  /'
    if [ "$keep" = 1 ]; then echo "  kept $W"; else rm -rf "$W"; fi

    echo
    local status
    if [ "$completed" != 1 ]; then
        echo "RESULT  INTERRUPTED ($passed passed, $failed failed before it stopped)"
        status=130
    elif [ "$failed" -eq 0 ]; then
        echo "RESULT  PASSED ($passed checks)"
        status=0
    else
        echo "RESULT  FAILED ($failed of $((passed + failed)) checks)"
        status=1
    fi
    echo "Log: $LOG"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# --- the run ---------------------------------------------------------------

section "Host"
echo "date      $(date -u +%Y-%m-%dT%H:%M:%SZ)"
if [ "$(uname)" = Darwin ]; then
    echo "os        macOS $(sw_vers -productVersion) ($(sw_vers -buildVersion)), $(uname -m), $(sysctl -n hw.model)"
else
    echo "os        $(. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m)"
fi
echo "shell     $SESSION_SHELL"
echo "binaries  $B"
for exe in scryned scry; do
    sum=$( (shasum -a 256 "$B/$exe" 2>/dev/null || sha256sum "$B/$exe") | cut -c1-16)
    echo "sha256    $exe $sum"
done
echo "scratch   $W"
echo "log       $LOG"

section "1. Start the daemon"
run "$B/scryned" version
# As a script whose output is read through a pipe runs it, with its own
# output in a file and the pipe passed through as descriptor 9 (as a shell,
# make or a CI runner may pass one): the pipe must close once start returns.
echo "\$ { scryned start 9>&1 >start.out 2>&1; } | cat   (in the background)"
{ "$B/scryned" start 9>&1 >"$W/start.out" 2>&1; } | cat >"$W/start.pipe" &
reader=$!
if until_ok 15 gone "$reader"; then
    pass "a pipe passed to scryned start closes once it returns"
else
    fail "a pipe passed to scryned start closes once it returns" "the daemon holds it open"
    kill "$reader" 2>/dev/null
fi
wait "$reader" 2>/dev/null
sed 's/^/  /' "$W/start.out"
if grep -q "scryned started" "$W/start.out"; then pass "daemon starts"; else fail "daemon starts"; fi
if run "$B/scryned" start && printf '%s' "$out" | grep -q "already running"; then pass "a second start finds it running"; else fail "a second start finds it running"; fi

section "2. Connect"
echo "\$ scryned token new --label smoke | tail -1 | scry login $PROFILE"
out=$("$B/scryned" token new --label smoke 2>&1 | tail -1 | "$B/scry" login "$PROFILE" 2>&1)
printf '%s\n' "$out" | sed 's/^/  /'
if printf '%s' "$out" | grep -q "^$PROFILE"$'\t'; then pass "login"; else fail "login"; fi
run "$B/scry" version

section "3. Register a directory and launch"
if run "$B/scry" root add "$W/work" && printf '%s' "$out" | grep -q "present$"; then pass "root add"; else fail "root add"; fi
if run "$B/scry" new --cwd "$W/work" -- "$SESSION_SHELL"; then
    S=$(printf '%s' "$out" | tail -1)
    pass "new session $S"
else
    fail "new session"
fi
run "$B/scry" ls
if [ "$(field "$S" 3) $(field "$S" 4)" = "running free" ]; then pass "ls shows it running and free"; else fail "ls shows it running and free"; fi

section "4. Type and leave"
attach_start attach-1
if ready; then pass "attach shows the screen"; else fail "attach shows the screen"; fi
keys 'echo smoke-$((40+2))\r'
if shows "smoke-42" 10; then pass "typed input runs: smoke-42"; else fail "typed input runs" "smoke-42 not seen"; show_screen; fi
# Output only the command makes: a prompt can show the directory too.
keys 'echo cwd=$PWD\r'
if shows "cwd=$W/work" 10; then pass "the shell runs in the chosen directory"; else fail "the shell runs in the chosen directory"; show_screen; fi
if ping -c 1 127.0.0.1 >/dev/null 2>&1; then
    forever='ping 127.0.0.1' running=icmp_seq
else
    forever='while :; do echo tick-$((1+1)); sleep 1; done' running=tick-2
fi
keys "$forever\\r"
if shows "$running" 15; then
    keys '\003'
    sleep 1
    keys 'echo after-$((3+4))\r'
    if shows "after-7" 10; then pass "Ctrl+C stops $forever"; else fail "Ctrl+C stops $forever" "the next command never ran"; show_screen; fi
else
    fail "$forever runs" "never saw $running"
    show_screen
fi
if attach_stop; then pass "Ctrl+] detaches with exit 0"; else fail "Ctrl+] detaches with exit 0"; fi
run "$B/scry" ls
if [ "$(field "$S" 3) $(field "$S" 4)" = "running free" ]; then pass "still running, control released"; else fail "still running, control released"; fi

section "5. Leave a command running and come back"
attach_start attach-2
ready || true
keys 'sleep 3; echo back-$((1+1))\r'
sleep 0.5
attach_stop || true
run "$B/scry" ls
if [ "$(field "$S" 3)" = running ]; then pass "running while nobody is attached"; else fail "running while nobody is attached"; fi
echo "  waiting 5 seconds"
sleep 5
attach_start attach-3
if shows "back-2" 10; then pass "reattach shows output made while away: back-2"; else fail "reattach shows output made while away"; show_screen; fi
attach_stop || true

section "5a. A client that goes away"
attach_start attach-kill
ready || true
echo "  killing scry attach ($attach_pid) with SIGKILL"
kill -9 "$attach_pid"
wait "$attach_pid" 2>/dev/null
attach_pid=""
exec 3>&-
if until_ok 5 running_free "$S"; then pass "a killed client leaves the session running, free within 5 s"; else fail "a killed client leaves the session running, free within 5 s"; fi

if [ "$manual" = 1 ]; then
    section "6. Manual checks"
    cat <<'EOF'
  The session opens in this terminal. Check, then press Ctrl+] to come back:
    colour       ls -G / (Linux: ls --color /) keeps the shell's colours
    full screen  vim draws and quits with :q
    resize       resizing the window redraws; tput cols prints the new width
EOF
    read -r -p "  Press Enter to attach. " _ </dev/tty
    "$B/scry" attach "$S" </dev/tty >/dev/tty 2>&1
    echo "  scry attach exited $?"
    for check in colour "full screen" resize; do
        read -r -p "  $check passed? [y/n/s=skipped] " answer </dev/tty
        echo "  $check: $answer"
        case "$answer" in y*) pass "manual: $check" ;; s*) echo "SKIP  manual: $check" ;; *) fail "manual: $check" ;; esac
    done
fi

section "7. End and remove"
run "$B/scry" ls
revision=$(field "$S" 2)
if run "$B/scry" end "$S" --rev "$revision"; then pass "end returns once the shell is gone"; else fail "end"; fi
run "$B/scry" ls
case "$(field "$S" 3)" in exited:*) pass "ls shows it exited" ;; *) fail "ls shows it exited" ;; esac
revision=$(field "$S" 2)
if run "$B/scry" remove "$S" --rev "$revision"; then pass "remove"; else fail "remove"; fi
# A failed ls lists nothing too.
if run "$B/scry" ls && [ -z "$(field "$S" 1)" ]; then pass "ls no longer lists it"; else fail "ls no longer lists it"; fi
run "$B/scry" daemon inspect
if printf '%s' "$out" | grep -q $'^state\trunning' && printf '%s' "$out" | grep -q $'^sessions\t0'; then
    pass "inspect: running with no sessions"
else
    fail "inspect: running with no sessions"
fi
completed=1
# The EXIT trap stops and cleans up.
