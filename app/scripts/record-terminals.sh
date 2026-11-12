#!/usr/bin/env bash
# Records the raw PTY output of the programs the checkpoint fidelity test
# replays (spec 011 R10): a shell with more than a screen of scrollback, vim,
# less, Claude Code and Codex. Each run goes through scripts/ptyprobe.py,
# which answers terminal queries the way Scryne does, and writes NAME.pty
# (the bytes) and NAME.size (COLSxROWS) to the recordings directory.
#
# Usage: scripts/record-terminals.sh [NAME...]   (default: all five)
#
# Claude Code and Codex record in an empty scratch directory and send no
# prompt. UUIDs are blanked; still check their recordings for anything
# personal (a name or an email in a banner) before committing them.
set -euo pipefail

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$app_dir/crates/scryned/tests/recordings"
probe="$app_dir/scripts/ptyprobe.py"
size=100x30
mkdir -p "$out"

scratch="$(mktemp -d /tmp/scryne-record.XXXXXX)"
trap 'rm -rf "$scratch"' EXIT
seq -f 'line %g of a file longer than the screen' 1 200 >"$scratch/long.txt"

# A plain bash with a fixed prompt, so nothing of this machine's shell setup
# is recorded.
shell=(env -i "HOME=$scratch" "PATH=/usr/bin:/bin" "PS1=$ " "LANG=C.UTF-8" "TERM=xterm-256color" "COLORTERM=truecolor" bash --norc --noprofile -i)

record() {
    local name=$1
    shift
    echo "== $name"
    # Run from inside an agent, the agent's own markers would change what
    # Claude Code shows.
    local scrub=()
    for var in $(compgen -e | grep '^CLAUDE' || true); do
        scrub+=(--scrub "$var")
    done
    (cd "$scratch" && python3 "$probe" --size "$size" --timeout 90 --quiet 2 \
        "${scrub[@]}" --log "$out/$name.pty" "$@")
    # Codex prints its session ID: blank every UUID, keeping its length so
    # the screen lays out the same.
    python3 -c 'import re, sys
path = sys.argv[1]
data = open(path, "rb").read()
uuid = rb"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"
data = re.sub(uuid, lambda m: re.sub(rb"[0-9a-f]", b"0", m.group(0)), data)
open(path, "wb").write(data)' "$out/$name.pty"
    echo "$size" >"$out/$name.size"
}

record_shell() {
    # Scrollback, colours and SGR attributes, wide and combining characters,
    # a hyperlink, line drawing, a title, a cwd report, and changed tab stops.
    record shell \
        --step '\$ =>seq 1 120\r' \
        --step '\$ =>printf '"'"'\033]2;fidelity\007\033]7;file://example/tmp\007\033[1;31mred\033[0m \033[4:3;58;5;196mcurl\033[0m \033[38;2;10;20;30;48;5;100mrgb\033[0m \xe6\xbc\xa2\xe5\xad\x97 e\xcc\x81 \033]8;;https://example.com\007link\033]8;;\007 \033(0lqqk\033(B\033[7m inv \033[0m\012'"'"'\r' \
        --step '\$ =>tabs 4; printf '"'"'a\011b\011c\012'"'"'\r' \
        --step '\$ =>ls --color=always -l /usr/bin | head -70\r' \
        --step '\$ =>printf '"'"'%0150d\012'"'"' 0\r' \
        --step '\$ =>exit\r' \
        -- "${shell[@]}"
}

record_vim() {
    record vim \
        --step '\$ =>seq 1 50\r' \
        --step '\$ =>vi -N -u NONE -c "syntax on" long.txt\r' \
        --step $'=>\x06' \
        --step '=>/line 77\r' \
        --step '=>ofrom vim: 漢字 and more\e' \
        --step '=>:set number\r' \
        --step '=>:q!\r' \
        --step '=>exit\r' \
        -- "${shell[@]}"
}

record_less() {
    record less \
        --step '\$ =>seq 1 50\r' \
        --step '\$ =>less long.txt\r' \
        --step '=> ' \
        --step '=>/line 1[0-9]5\r' \
        --step '=>n' \
        --step '=>q' \
        --step '=>exit\r' \
        -- "${shell[@]}"
}

record_claude() {
    # The scratch directory is new, so Claude Code first asks to trust it.
    record claude \
        --step '=>' \
        --step '=>\e[B' \
        --step '=>\r' \
        --step '=>hello from the fidelity recording' \
        --step $'=>\x15' \
        --step '=>/exit' \
        --step '=>\r' \
        -- claude
}

record_codex() {
    # Esc first skips an "Update available" prompt, when Codex shows one.
    record codex \
        --step '=>' \
        --step '=>\e' \
        --step '=>/' \
        --step '=>\e' \
        --step '=>hello from the fidelity recording' \
        --step $'=>\x03' \
        --step $'=>\x03' \
        -- codex
}

names=("$@")
[[ ${#names[@]} -gt 0 ]] || names=(shell vim less claude codex)
for name in "${names[@]}"; do
    "record_$name"
done
