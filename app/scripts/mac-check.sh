#!/usr/bin/env bash
# The owner's check after pulling on a Mac: builds the bundle, runs the unit
# tests and the native preview checks (on scratch state; they need ffmpeg
# from Homebrew for the media fixtures), launches the app once, and prints
# what to try by hand. Paste back
# anything that fails.
#
# Usage: scripts/mac-check.sh
set -euo pipefail

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

step() { printf '\n== %s\n' "$*"; }

# `open` would only bring a running Scryne forward, not start the new build.
if pgrep -x scryne >/dev/null; then
    echo "mac-check.sh: Scryne is running; quit it (Cmd+Q) first" >&2
    exit 1
fi

step "Toolchain"
sw_vers 2>/dev/null || uname -a
rustc --version
cargo --version

step "Bundle"
start=$SECONDS
bundle="$("$app_dir/scripts/mac-bundle.sh" | tail -n 1)"
echo "built $bundle in $((SECONDS - start)) s"

step "Unit tests"
tests_ok=1
cargo test --lib || {
    tests_ok=0
    echo "UNIT TESTS FAILED: paste the output above" >&2
}

step "Native preview checks (scratch state; windows open and close by themselves)"
# media-probe cannot measure memory or processes here (no /proc; it says
# so), and the MKV fixture must fail with the decode error.
previews_ok=1
"$app_dir/scripts/preview-checks.sh" || {
    previews_ok=0
    echo "PREVIEW CHECKS FAILED: paste the summary above" >&2
}

step "Launch"
# `open` starts the app the way the Dock does: with launchd's environment,
# not this terminal's, and in /.
open "$bundle"
echo "Scryne is starting. Quit it with Cmd+Q when the checks below are done."

cat <<'CHECKLIST'

== By hand (note any that fail)
[ ] The window opens with the title Scryne and a Projects panel (PROJECTS,
    with "No project yet" and New project… on a first run without `folders`
    in settings.jsonc), and Cmd+Q quits (asking about unsaved files and
    running agents).
[ ] In a new terminal, `command -v claude` finds claude (the Dock start has
    launchd's PATH; the login shell must fix it), and exiting claude leaves a
    live shell in the tab.
[ ] With a terminal focused, and again with a file focused: Cmd+K opens the
    picker; Cmd+B toggles the Projects panel; Cmd+W closes a tab; Cmd+Shift+T opens
    a terminal; Cmd+Shift+A goes to the next attention; Ctrl+` toggles
    Utilities; Shift+Esc zooms the group.
[ ] Drag the Projects panel to the right dock: Cmd+B now collapses and
    reveals the right dock, and the Inbox stays on the left. Quit and
    relaunch: the panel is still on the right. Reset layout (Cmd+K) puts it
    back.
[ ] Each terminal tab shows its profile's icon (Claude's is a sparkle) and a
    label: the program's own title when it sets one (Claude's title, or
    user@host: cwd for a shell), else the profile's label; hovering shows the
    profile and directory. Double-click a tab, F2,
    and the tab's right-click menu each open Rename; the name survives a
    quit and relaunch, and an empty name brings back the automatic label.
[ ] Cmd+Shift+N lists the profiles in settings.jsonc's order, then Edit
    profiles…; choosing claude asks for a directory and opens Claude in the
    center. Edit profiles…, change a label and save with Cmd+S: the next
    Cmd+Shift+N shows the new label.
[ ] Resume: with two Claude sessions, a devbox Claude session and a Codex
    session running, Cmd+Q lists all four with their icons and labels. Quit
    and relaunch: each Claude session is back in its own conversation and
    Codex in its most recent one; a second Codex tab in the same directory
    shows "agent not running" with Resume, which opens Codex's picker.
[ ] None of Cmd+Shift+3, 4, 5 (screenshots) or Cmd+Shift+/ (Help) is taken by Scryne.
[ ] In a terminal: Cmd+C copies a selection, Cmd+V pastes, Ctrl+C interrupts,
    Option+letter types its character, and Shift+Enter starts a new line in
    Claude and Codex.
[ ] Paste and multi-line paste into Claude; mouse selection and scrolling; resizing the window.
[ ] In a file panel: Cmd+1 / Cmd+2 / Cmd+3 switch Source / Preview / Diff;
    Cmd+S saves; a .java, .ts, .py or .yaml file is highlighted.
[ ] A .png, .jpg or .svg opens in an image tab: shown whole, scaled down
    to fit and never up, with its type and size below it.
[ ] Move and resize the window, quit and relaunch: it opens where and as
    big as it was; maximized (double-click the title bar) comes back
    maximized.
[ ] New project… (the + in the Projects header): Add folders or files…
    shows the native picker, and choosing a folder and a file lists both in
    the dialog; Create stays disabled until there is a name and an item or a
    profile; Create with claude chosen shows the project, its two items and
    the Claude session under it; Escape makes nothing.
[ ] A project row's right-click menu: Add folder… and Add file… show the
    native picker and add to that project; Rename edits the name in the row;
    Remove project is greyed out while one of its sessions runs. Cmd+K, Add
    folder… adds to the focused session's project.
[ ] Repository status (spec 004), with a project holding the fixture
    from make-fixture: collapsed, repo-001 shows main, ~2 ?1 (amber, grey)
    and an amber dot at the row's right; sandbox shows nothing; work/
    shows a dot and no counts. Hovering ~2 ?1 shows "2 unstaged, 1
    untracked". Narrowing the panel shortens the branch first, then the
    counts go, then the name shortens. `git add README.md` in repo-001
    shows +1 ~1 ?1 within 5 s.
[ ] Changed files (spec 007), with the fixture project: the Projects
    header's Changed only button shows as pressed while on, and the tree
    shows only repo-001's three changed files and the deep repository's
    scratch.txt; turning it off brings back the tree as you left it. Enter
    on a changed file opens it in Diff. In the Diff, the header's ↑ and ↓
    buttons show ⌥↑ and ⌥↓ in their tooltips, and Option+Up and
    Option+Down go to the previous and next changed file; ↑ is greyed out on
    the first and ↓ on the last. With the Projects panel's tab closed, both
    are greyed out.
[ ] Tabs (spec 008): a terminal, file or image tab's X sits where the Kit
    X did and closes it; on an unsaved file it asks Save, Discard or Cancel,
    and so does Cmd+Shift+W. Right-clicking a tab's title opens its menu
    (the Close items, Pin, Split right, Split down, End session). A single
    click on a file row shows it in an italic tab that the next single
    click replaces. The Projects header's Focus button and Cmd+Shift+O turn
    focus mode on and off, and its tooltip shows ⌘⇧O; while on, the header
    reads PROJECTS · FOCUS, and a click on another project's file leaves
    only that project's tabs and pinned ones, which have a pin icon.
[ ] Agent status (spec 006): `claude` typed into a plain terminal shows
    Claude's sparkle and "Idle (OSC 7501)" in the tab's tooltip within 2 s,
    and is listed, with its status, by Cmd+Q. `/exit` returns the tab to the
    terminal icon (the Mac has no OSC 3008 yet, so only Claude's own `clear`
    does this; quitting an agent in another way leaves the icon until a
    later report). A finished prompt in another tab shows a green check and a
    bold title, and the green count in the title bar; Cmd+Shift+A goes to
    it; a second of focus reads it. A permission request shows an amber lock
    badge whatever has the focus. Codex, pi and Antigravity (`agy`) typed
    into plain terminals reach idle with no configuration; Codex shows no
    done before a prompt. A `Password:` tunnel rule holds amber with a key
    until Enter.
[ ] Previews (spec 009), with a project holding fixtures/previews/site,
    an .mp4, a .wav, an .mkv and a .blend: an .html file shows its page in
    the right dock and its source in the center; Source and Preview move
    between them; an unsaved edit shows "Previewing saved file" and Cmd+S
    refreshes. three.html renders and the model drags with the pointer. A
    typed http://localhost dev-server address loads. Typing into a page
    field never reaches a terminal.
[ ] Over the page, a tab's menu, Cmd+K and a dialog each hide it while
    open, and it comes back unchanged. A notification shows top left and
    the page stays. A saved page's own <video> and <audio> play. Resize the window,
    drag the dock edge, and move between a Retina and a non-Retina display
    if you have one: the page fills its panel exactly.
[ ] The .mp4 and .wav open paused with controls; Play has sound; seek,
    volume and mute work; collapsing the right dock pauses and showing it
    stays paused. The .mkv shows the decode error with Retry and Open
    externally. The .blend opens an asset tab; Open in default app starts
    its app.
[ ] Focus mode: another project's file hides the page; back again shows it,
    not reloaded. Quit with a video open and relaunch: it is back, paused.
[ ] Started from the Dock (as above), pages and media work.
[ ] Terminal (spec 009): dragging a scrollbar thumb through streaming
    output stays put and follows at the bottom; Clear Terminal (⋯ menu)
    empties the screen and scrollback while the session runs on. New
    project… in focus mode makes it current; Claude in a one-folder project
    starts there unasked, with Choose directory still offered.
[ ] After quitting, layout.json and workspace.json (version 2, with the
    projects) are in the state directory:
    `ls ~/Library/Application\ Support/scryne/`.
[ ] ~/.config/scryne/settings.jsonc was written on first launch with the agents on your PATH.

Not in this build yet: notifications (Phase 1a).
CHECKLIST

if [[ $tests_ok != 1 || $previews_ok != 1 ]]; then
    echo "mac-check.sh: the unit tests or the preview checks failed (see above)" >&2
    exit 1
fi
