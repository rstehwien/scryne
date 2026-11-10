#!/usr/bin/env bash
# The owner's check on the Ubuntu machine: builds the release binary and its
# desktop entry, runs the unit tests and the native preview checks (on
# scratch state), backs up Scryne's state, launches the app once, and prints
# what to try by hand. The headless trial covers what
# needs no display; this is for what does. Paste back anything that fails.
#
# Usage: scripts/linux-check.sh
set -euo pipefail

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$app_dir"

step() { printf '\n== %s\n' "$*"; }

# Two Scrynes would both write layout.json and workspace.json.
if pgrep -x scryne >/dev/null; then
    echo "linux-check.sh: Scryne is running; quit it (Ctrl+Q) first" >&2
    exit 1
fi

step "System"
if [[ -r /etc/os-release ]]; then
    # shellcheck source=/dev/null
    (. /etc/os-release && echo "$PRETTY_NAME")
fi
uname -sr
echo "session: ${XDG_SESSION_TYPE:-unknown}, desktop: ${XDG_CURRENT_DESKTOP:-unknown}"
rustc --version
cargo --version

step "Bundle"
start=$SECONDS
binary="$("$app_dir/scripts/linux-bundle.sh" --install | tail -n 1)"
echo "built $binary in $((SECONDS - start)) s"

step "Unit tests"
tests_ok=1
cargo test --lib || {
    tests_ok=0
    echo "UNIT TESTS FAILED: paste the output above" >&2
}

step "Native preview checks (scratch state; windows open and close by themselves)"
previews_ok=1
"$app_dir/scripts/preview-checks.sh" || {
    previews_ok=0
    echo "PREVIEW CHECKS FAILED: paste the summary above" >&2
}

step "State"
# This build migrates workspace.json to version 2, which older builds do not
# read; keep a copy to go back to.
state="${XDG_STATE_HOME:-$HOME/.local/state}/scryne"
if [[ -d "$state" ]] && compgen -G "$state/*.json" >/dev/null; then
    backup="$state/backup-$(date +%Y%m%d-%H%M%S)"
    mkdir -p "$backup"
    cp "$state"/*.json "$backup/"
    echo "backed up $state/*.json to $backup"
else
    echo "no state yet in $state (a first run)"
fi

step "Launch"
# `gio launch` starts the desktop entry the way Activities does, except that
# it keeps this terminal's environment; the checklist starts it from
# Activities too. Not gtk-launch: on Ubuntu 26.04 its GTK 3 aborts on a
# GNOME settings schema that no longer has the key it reads.
entry="${binary%/*}/scryne-dev.desktop"
if ! { command -v gio >/dev/null && gio launch "$entry"; }; then
    echo "linux-check.sh: gio launch failed; starting $binary directly" >&2
    nohup "$binary" >/dev/null 2>&1 &
fi
echo "Scryne is starting. Quit it with Ctrl+Q when the checks below are done."

cat <<'CHECKLIST'

== By hand (note any that fail, and whether over remote desktop)
In a terminal tab, Ctrl+K, Ctrl+B, Ctrl+W and Ctrl+Q go to the program; add
Shift (Ctrl+Shift+K and so on) for Scryne's.

Projects (spec 003)
[ ] The Projects panel is where the Explorer was. Its header reads PROJECTS
    with New project… (+), Collapse All and Refresh. A workspace.json from an
    earlier build became one project named after its first folder, holding
    those folders and the restored sessions.
[ ] Each project row is expanded, with its sessions under it (agents first,
    with their tab icons and labels), then its folders as file trees with Git
    status. Clicking a session row focuses its tab; with the tab closed and
    the session still running, the click opens the tab again.
[ ] New project… : Add folders or files… shows the system picker, and
    choosing a folder and a file lists both. Create stays disabled until
    there is a name and an item or a profile. Create with claude chosen shows
    the project, its items, and the Claude session under it, started in the
    first folder. Escape makes nothing.
[ ] A project row's right-click menu: New session… and New terminal start
    in that project (the tab tooltip names it after the profile and
    directory); Add folder… and Add file… add to it; Rename edits the name
    in the row (Enter keeps it, Escape cancels, empty is refused). Remove
    project is greyed out while one of its sessions runs.
[ ] Add the same folder to two projects, and a subfolder of it to a third:
    each shows it; a file saved in one shows its Git mark in all of them.
[ ] An item row's right-click menu: Copy path, then Remove from project;
    its open files and running terminals stay.
[ ] Right-click a file below an item: Copy path pastes its full path,
    Copy relative path its path from the item's folder.
[ ] Ctrl+K: New project… and Add folder… are offered; Open folder…, Close
    folder and Open recent are gone. Ctrl+Shift+N names the project the
    session will join.
[ ] `scryne SOME_FOLDER` from a shell (with no Scryne running) selects
    and reveals it in the first project holding it, or makes a project
    named after it.
[ ] Quit and relaunch: the projects, their names, items and order, each
    session's project, and which projects and folders were open are back.
    ~/.local/state/scryne/workspace.json says "version": 2.
[ ] Resize the window, quit and relaunch: it opens at that size (GNOME
    chooses where: Wayland lets no app place its window). Maximized comes
    back maximized.
[ ] A .png, .jpg or .svg opens in an image tab: shown whole, scaled down
    to fit and never up, with its type and size below it.

Repository status (spec 004), with a project holding a folder of Git
repositories (the fixture from make-fixture works)
[ ] Collapsed, a repository with changes shows its branch, then ↑ and the
    counts (+ green, ~ amber, ? grey), any operation in red, and the dot,
    in that order at the row's right. A clean repository shows nothing.
[ ] Hovering the counts shows them in words, such as "2 unstaged, 1
    untracked"; for a clone that is ahead, "1 ahead of origin/main".
[ ] Narrow the panel slowly: the branch shortens first, then the counts
    go, and the name shortens last. Nothing overlaps or jumps back.
[ ] A collapsed folder that is not a repository, such as work/ in the
    fixture, shows the dot of the strongest repository below it and no
    counts; expanding it moves the dot to the rows below.
[ ] `git add` and `git commit` in a terminal show on the row within 5 s.
[ ] Make 200 repositories:
      mkdir -p /tmp/many && for i in $(seq -w 1 200); do git init -q /tmp/many/r$i; touch /tmp/many/r$i/new; done
    Add /tmp/many to a project, expand it and scroll to the middle: the
    rows on screen fill first. Scrolling and the arrow keys stay smooth
    while the rest fill, and again after Refresh. rm -rf /tmp/many after.

Changed files (spec 007), with the fixture project
[ ] The Projects header's Changed only button (a file with a diff mark)
    shows as pressed while on. The tree then shows only repo-001's three
    changed files and the deep repository's scratch.txt, with M and U in
    their colours; Collapse All and the chevrons fold it; turning it off
    brings back the tree as you left it. A new project made while it is
    on, with only a clean folder, still shows until you turn it off.
[ ] Enter on a changed file opens it in Diff; `rm repo-001/pom.xml` shows a
    red D row, and Enter on it opens a Diff with no Source tab.
    `git checkout -- pom.xml` after.
[ ] In a Diff, the header's ↑ and ↓ buttons, and Alt+Up and Alt+Down, go
    to the previous and next changed file in the same tab group; ↑ is
    greyed out on the first file and ↓ on the last. Close the Projects
    panel (Ctrl+B to hide it is not enough: close its tab): both are greyed
    out and the keys do nothing.

Tabs (spec 008), with two projects each holding a terminal and a file
[ ] A terminal, file or image tab's X sits where the Kit X did, grey at
    rest and stronger on hover; it closes the tab. On a running terminal the
    session keeps running under its project. On an unsaved file it asks
    Save, Discard or Cancel; so does Ctrl+Shift+W.
[ ] Right-clicking a tab's title opens its menu: Close, Close others, Close
    to the right, Close saved, Close all (greyed out with nothing to close),
    Pin, Split right, Split down, and End session on a running session. A
    terminal's menu also has Rename….
[ ] A single click on a file row shows it in an italic tab; a second single
    click on another file replaces it. Typing in it, or a double click on
    its tab or row, makes the title upright and keeps it. Keep open in the
    menu does the same.
[ ] The Projects header's Focus button (a frame around a dot) and
    Ctrl+Shift+O turn focus mode on and off; the button shows as pressed
    while on, the header reads PROJECTS · FOCUS, and the current project's
    row has the same mark as the button, in the accent colour while on.
    With it on, a click on the other project's file leaves only that
    project's tabs; clicking a tab, or hiding and showing Utilities, does
    not change the project. Pin in a tab's menu puts a pin icon on
    the tab, and that tab stays in every project. A tab group with nothing
    of the current project shows its name and "Nothing open here".

Agent status (spec 006), in a plain terminal tab unless it says otherwise
[ ] `claude` typed into the terminal's login shell: within 2 s the tab shows
    Claude's sparkle and the tooltip starts "Idle (OSC 7501)"; the quit
    prompt (Ctrl+Q, then Cancel) lists it with "idle". After `/exit` the
    tab shows the terminal icon again and the quit prompt no longer lists it.
[ ] Send Claude a prompt that runs a command, then look away (another tab or
    another window): the tab shows working (a small grey ring), then a green
    check badge and a bold title when it finishes; the amber/green counts in
    the title bar follow, and Ctrl+Shift+A goes to it. A second of keyboard
    focus makes the check an outline and the title regular; typing in it
    goes back to idle.
[ ] A permission request (ask for something Claude must approve) shows an
    amber badge with a lock, and the amber count, whatever has the focus
    (the badge stays while the tab is focused); approving it changes it.
[ ] After `cd /tmp` in the login shell, Ctrl+Shift+N offers /tmp when that
    tab is focused; quit and relaunch: the shell comes back in /tmp.
[ ] A hand-typed `claude` running at quit comes back after a relaunch as a
    plain shell with the "agent not running" banner and a Resume button
    (when settings.jsonc has an agent profile with `"icon": "claude"`).
[ ] Codex, pi and Antigravity (`agy`), typed into plain terminals with no
    profile: each shows its icon and idle through OSC 7501 with no
    configuration; Codex shows no done before you send it a prompt.
[ ] A tunnel profile with a `Password:` watch rule: needs-auth (amber, with
    a key) holds until you press Enter in that tab; a rule with an `until`
    pattern clears when a line matches it. With `"monitor": true` on a
    terminal profile, a long command that finishes while you are in another
    tab gives a green check (exit 0) or a red ✕ (any other exit).

Previews (spec 009), with a project holding fixtures/previews/site and a
video, an audio file and a .blend file
[ ] An .html file from Projects shows its page in the right dock and its
    source in the center; the page's Source button and the file panel's
    Preview button move between them. An unsaved edit shows "Previewing saved
    file"; Ctrl+S refreshes the page. three.html: drag the model with the
    pointer.
[ ] Your own mockups (voice-studio-concept.html, palette-review.html) look
    right, read only.
[ ] Type a running dev server's address (such as localhost:5173): it loads.
    Type into a field on a page, then click a terminal and type: the keys go
    to the terminal only. A target=_blank link opens your browser.
[ ] Over the page, a tab's menu, Ctrl+Shift+K, a dialog and a notification
    each hide it while open; it comes back unchanged. Resize the window and
    drag the dock's edge: the page follows with no gap or overhang.
[ ] A video opens paused with controls: Play has sound, seek, volume and
    mute work, and the frame keeps its shape. Collapsing the right dock
    pauses it; showing it again stays paused. An audio file shows controls
    and no frame. Play in a Diff's asset tab plays it in the dock.
[ ] Focus mode: another project's file hides the page; back again shows it,
    not reloaded. Quit with a video open and relaunch: it is back, paused.
[ ] A .blend file opens an asset tab; Open in default app starts your
    default app; Copy path copies it.
[ ] At 200% display scaling (Settings, Displays), the page fills its panel
    exactly; note whether Scryne's own drawing is sharp.
[ ] Started from Activities, a video still plays (GStreamer found outside
    a terminal's environment).

Terminal (spec 009)
[ ] Drag a terminal's and an agent's scrollbar thumb while output streams:
    it stays where you leave it and follows again at the bottom; note how it
    feels.
[ ] Clear Terminal (the tab group's ⋯ menu) empties the screen and
    scrollback; the next output shows. In htop or vim it clears only that
    program's screen: say whether that is acceptable.
[ ] Focus mode: New project… makes the new project current. Claude in a
    project of one folder starts there unasked, even with a subfolder
    selected in Projects: say whether it should start in the subfolder.
[ ] Typing fast and streaming output now run under XWayland: note any
    horizontal drawing artifacts, as for the TODO comparison.

The desktop
[ ] Start Scryne from Activities (type Scryne): the window opens, and the
    dock shows it as Scryne, not as an unknown app. In a new terminal there,
    `command -v claude` finds claude.
[ ] Ctrl+K picker, Ctrl+B Projects panel, Ctrl+W close tab, Ctrl+Shift+T
    terminal, Ctrl+Shift+N new session, Ctrl+` Utilities, Shift+Esc zoom,
    from a file panel and (with Shift added) from a terminal.
[ ] In a terminal: Ctrl+Shift+C copies a selection, Ctrl+Shift+V and
    Shift+Insert paste, Ctrl+C interrupts, Shift+Enter starts a new line in
    Claude. Middle-click pastes the primary selection, or note that it
    does not.
[ ] Typing fast, and holding a key: no doubled or repeated characters. Do
    this at the machine and over remote desktop, and note which shows it.
[ ] Resize the window and drag panel splits: no stale or torn drawing. Again
    at the machine and over remote desktop.
[ ] Ctrl+Q with a running agent lists it; relaunch resumes it.

Not in this build yet: notifications (Phase 1a). Known: a closed Browser
Preview leaves two WebKit buffer descriptors; a saved page's own <video>
does not play; the page hides while any notification shows.
CHECKLIST

if [[ $tests_ok != 1 || $previews_ok != 1 ]]; then
    echo "linux-check.sh: the unit tests or the preview checks failed (see above)" >&2
    exit 1
fi
