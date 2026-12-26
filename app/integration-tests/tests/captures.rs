//! Review captures: each script in `captures/` run as a test against the
//! TUI sandbox. With `SCRYNE_CAPTURES` naming a directory, every capture is
//! also written there as HTML, with an `index.html` that shows them all;
//! `captures/README.md` gives the command and the scripts' format.

use scryne_integration_tests::capture;

/// One test per script, and the list of them.
macro_rules! scripts {
    ($($test:ident => $name:literal,)*) => {
        $(
            #[test]
            fn $test() {
                capture::check($name);
            }
        )*

        const SCRIPTS: &[&str] = &[$($name),*];
    };
}

scripts! {
    first_screen => "01-first-screen",
    palette => "02-palette",
    ctrl_k_menu => "03-ctrl-k-menu",
    context_menu => "04-context-menu",
    about => "05-about",
    document_in_edit_source_and_diff => "06-document",
    terminal_panel => "07-terminal-panel",
    hover_over_a_control => "08-hover",
    tab_drag_in_progress => "09-tab-drag",
    keyboard_shortcuts => "10-keyboard-shortcuts",
    comment_and_review => "11-comment-and-review",
    highlighted_source => "12-highlighting",
    narrow_column => "13-narrow-column",
    file_commands => "14-file-commands",
    draft_recovery => "15-draft-recovery",
    documents_focused => "16-documents-focused",
    panels_dividers_and_status_line => "17-panels",
    tab_strip_and_presentation_row => "18-tab-strip",
    menus_palette_and_dialogs => "19-overlays",
    scrollbars => "20-scrollbars",
    sideways_scrolling => "21-sideways",
    navigator_workspaces_projects_and_groups => "22-navigator",
    files_filter_modes => "23-files-filter",
    navigator_empty_states => "24-empty-states",
    workspace_and_project_dialogs => "25-workspace-dialogs",
    session_dialogs => "26-session-dialogs",
    ascii_navigator => "27-ascii-navigator",
    context_menus => "28-context-menus",
    layout_button_menu_and_maximize => "29-layout",
    tab_overflow_and_tab_commands => "30-tab-overflow",
    selections_and_the_history_cursor => "31-selection",
    find_bar_replace_and_line_numbers => "32-find",
    find_in_files_dialog_and_results => "33-find-in-files",
    scratch_tabs_and_the_scratch_group => "34-scratches",
    save_as_location_browser_and_conflict => "35-save-as",
    protocol_mismatch_settings_error_and_pending_restart => "36-protocol",
    detected_profiles_and_copy_settings_entry => "37-profiles",
    edit_workspace_settings_and_the_no_profile_dialog => "38-settings",
    host_open_executable_and_no_desktop => "39-host-open",
    resize_refused_while_another_client_holds_control => "40-resize",
    first_start_glyph_and_image_check_and_startup_notices => "41-first-start",
    starting_the_local_daemon_and_connect_to_this_machine => "42-starting",
    about_and_keyboard_shortcuts_without_the_keyboard_protocol => "43-help",
    detect_profiles_in_the_no_profile_dialog_and_its_status_line => "44-detect",
    data_table_archive_pdf_video_and_audio_previews_and_the_fallback => "45-previews",
    edit_with_each_kind_of_block_open => "46-edit",
}

#[test]
fn every_script_in_captures_is_a_test() {
    assert_eq!(capture::names(), SCRIPTS, "each script in captures/ is listed in tests/captures.rs");
}

/// The themes every widget state has review captures in (spec 017
/// acceptance 5, spec 018 acceptance 6).
const THEMES: [&str; 3] = ["tokyo-night", "catppuccin-latte", "terminal"];

/// A widget state and the script and capture that show it.
type Shown = (&'static str, &'static str, &'static str);

/// Each widget of spec 017's Values table, then each row of spec 018's,
/// spec 019's and spec 020's, by its name there, with each of its states
/// and the script and capture that show it.
const WIDGETS: &[(&str, &[Shown])] = &[
    (
        "Panel",
        &[
            ("normal", "17-panels", "navigator-unfocused"),
            ("focused", "17-panels", "navigator-focused"),
            ("stale", "17-panels", "stale"),
        ],
    ),
    (
        "Group divider",
        &[
            ("normal", "17-panels", "terminal-focused"),
            ("focused edges heavy", "17-panels", "navigator-focused"),
            ("hover", "08-hover", "divider-hover"),
            ("dragging", "08-hover", "divider-drag"),
        ],
    ),
    ("Title row", &[("normal", "17-panels", "terminal-focused"), ("focused", "17-panels", "navigator-focused")]),
    (
        "Tab strip",
        &[
            ("active in the focused group", "18-tab-strip", "tabs"),
            ("active in an unfocused group", "18-tab-strip", "unfocused"),
            ("inactive", "18-tab-strip", "tabs"),
            ("hover", "18-tab-strip", "tab-hover"),
            ("temporary", "18-tab-strip", "tabs"),
            ("dragging", "09-tab-drag", "dragging"),
        ],
    ),
    (
        "Tab close",
        &[
            ("normal", "18-tab-strip", "tabs"),
            ("hover", "18-tab-strip", "close-hover"),
            ("pressed", "18-tab-strip", "close-pressed"),
            ("modified", "18-tab-strip", "modified"),
        ],
    ),
    ("Overflow", &[("shown", "18-tab-strip", "overflow"), ("hover", "18-tab-strip", "overflow-hover")]),
    (
        "Presentation row",
        &[
            ("active segment", "18-tab-strip", "source-and-unavailable"),
            ("hover", "18-tab-strip", "segment-hover"),
            ("unavailable", "18-tab-strip", "source-and-unavailable"),
            ("active segment unfocused", "18-tab-strip", "unfocused"),
        ],
    ),
    (
        "Line numbers",
        &[("normal", "18-tab-strip", "source-and-unavailable"), ("current", "18-tab-strip", "source-and-unavailable")],
    ),
    (
        "Scrollbar",
        &[
            ("vertical, thumb focused", "20-scrollbars", "focused"),
            ("thumb unfocused", "20-scrollbars", "unfocused"),
            ("thumb hover", "20-scrollbars", "thumb-hover"),
            ("track hover", "20-scrollbars", "track-hover"),
            ("dragging", "21-sideways", "thumb-drag"),
            ("horizontal", "21-sideways", "source"),
            ("in a raised surface", "20-scrollbars", "palette"),
            ("over a clipped live terminal", "21-sideways", "clipped-terminal"),
        ],
    ),
    (
        "Drop zone",
        &[
            ("edge band (split)", "09-tab-drag", "split-down"),
            ("centre (move)", "09-tab-drag", "dragging"),
            ("tab strip (insert mark)", "18-tab-strip", "insert"),
        ],
    ),
    (
        "Menu, palette, dialog",
        &[
            ("item normal", "19-overlays", "context-hover"),
            ("item hover", "19-overlays", "context-hover"),
            ("item selected", "19-overlays", "palette-match"),
            ("item disabled", "19-overlays", "menu-unavailable-hover"),
            ("dialog", "19-overlays", "dialog"),
        ],
    ),
    (
        "Button",
        &[
            ("normal", "19-overlays", "dialog"),
            ("default", "19-overlays", "dialog"),
            ("hover", "19-overlays", "button-hover"),
            ("pressed", "19-overlays", "button-pressed"),
        ],
    ),
    ("Keycap", &[("normal", "17-panels", "navigator-focused"), ("hover", "08-hover", "keycap-hover")]),
    (
        "Session footer",
        &[
            ("free", "17-panels", "navigator-unfocused"),
            ("held here", "17-panels", "terminal-focused"),
            ("held elsewhere", "40-resize", "held-elsewhere"),
        ],
    ),
    (
        "Status line",
        &[
            ("notice", "16-documents-focused", "notice"),
            ("hover name", "08-hover", "row-hover"),
            ("input destination", "17-panels", "navigator-focused"),
            ("mode", "08-hover", "divider-drag"),
        ],
    ),
    ("Title", &[("Focus mode on", "22-navigator", "workspaces"), ("Focus mode off", "22-navigator", "focus-mode-off")]),
    (
        "Workspace",
        &[
            ("connected", "22-navigator", "workspaces"),
            ("stale", "22-navigator", "stale"),
            ("unreachable", "22-navigator", "stale"),
        ],
    ),
    (
        "Project",
        &[
            ("collapsed, with its branch and badges", "22-navigator", "workspaces"),
            ("expanded and active", "22-navigator", "one-row-groups"),
            ("attention count", "22-navigator", "labelled-groups"),
            ("several folders, no branch", "23-files-filter", "several-folders"),
        ],
    ),
    ("Group", &[("label with +", "22-navigator", "labelled-groups")]),
    (
        "Agent, shell",
        &[
            ("in its group label's place", "22-navigator", "one-row-groups"),
            ("under its group label", "22-navigator", "labelled-groups"),
            ("running", "22-navigator", "labelled-groups"),
            ("input", "22-navigator", "labelled-groups"),
            ("error", "22-navigator", "labelled-groups"),
            ("in No project", "22-navigator", "no-project"),
        ],
    ),
    (
        "Filter bar",
        &[
            ("All in the focused group", "23-files-filter", "all"),
            ("Changed in the focused group", "23-files-filter", "changed"),
            ("name filter", "23-files-filter", "name-filter"),
            ("unfocused", "23-files-filter", "unfocused"),
        ],
    ),
    (
        "Project folder",
        &[
            ("collapsed, with its branch", "23-files-filter", "several-folders"),
            ("expanded", "23-files-filter", "many"),
        ],
    ),
    (
        "Folder, file",
        &[
            ("folders first, collapsed and expanded", "23-files-filter", "all"),
            ("an untracked folder", "23-files-filter", "all"),
            ("an untracked folder in Changed", "23-files-filter", "changed"),
            ("Git status letters and change marks", "23-files-filter", "all"),
            ("hidden", "23-files-filter", "all"),
            ("ignored", "23-files-filter", "all"),
            ("hidden left out", "23-files-filter", "hidden-off"),
            ("past 2000 entries", "23-files-filter", "many"),
        ],
    ),
    ("Add folder", &[("normal", "23-files-filter", "all")]),
    ("Selected row", &[("selected", "22-navigator", "one-row-groups")]),
    ("Navigator area", &[("normal", "22-navigator", "workspaces")]),
    (
        "Context menu",
        &[
            ("groups divided by muted lines, then More…", "28-context-menus", "file"),
            ("a tab's", "28-context-menus", "tab"),
            ("a document's text", "28-context-menus", "text"),
            ("an empty panel area's", "28-context-menus", "empty-area"),
        ],
    ),
    (
        "Menu and palette row",
        &[
            ("label and key, selected", "28-context-menus", "file"),
            ("disabled, hovered", "28-context-menus", "disabled-hover"),
            ("disabled, clicked", "28-context-menus", "disabled-clicked"),
            ("palette rows", "28-context-menus", "more"),
            ("Ctrl+K rows", "19-overlays", "menu-unavailable-hover"),
        ],
    ),
    (
        "Status line buttons",
        &[
            ("normal", "29-layout", "buttons"),
            ("Layout hover", "29-layout", "layout-hover"),
            ("keycap hover", "08-hover", "keycap-hover"),
        ],
    ),
    (
        "Tab overflow",
        &[
            ("caps, the active tab in view", "30-tab-overflow", "overflow"),
            ("cap hover", "30-tab-overflow", "cap-hover"),
            ("scrolled by a cap", "30-tab-overflow", "scrolled"),
        ],
    ),
    (
        "Maximized group",
        &[("restore mark", "29-layout", "maximized"), ("restore mark hover", "29-layout", "restore-hover")],
    ),
    (
        "Selection",
        &[
            ("in Source", "31-selection", "source"),
            ("in Edit", "31-selection", "edit"),
            ("in Preview", "31-selection", "preview"),
            ("in Diff", "31-selection", "diff"),
            ("on a terminal's screen", "31-selection", "terminal"),
            ("in a terminal's history view", "31-selection", "history-selection"),
        ],
    ),
    ("History view cursor", &[("on the bottom line shown", "31-selection", "history")]),
    (
        "Find bar",
        &[
            ("query, toggles, count and arrows", "32-find", "find"),
            ("with Replace", "32-find", "replace"),
            ("an invalid expression", "32-find", "invalid"),
            ("in Edit", "32-find", "edit"),
            ("in Preview, Replace unavailable", "32-find", "preview"),
        ],
    ),
    (
        "Line numbers",
        &[("on", "32-find", "find"), ("current", "32-find", "replace"), ("off", "32-find", "numbers-off")],
    ),
    ("Find in files results", &[("headers and hits", "33-find-in-files", "results")]),
    ("Scratch tab", &[("italic", "34-scratches", "scratches")]),
    ("Scratch group", &[("rows", "34-scratches", "scratches"), ("a hidden scratch listed", "34-scratches", "hidden")]),
    (
        "Location browser",
        &[
            ("workspace step", "35-save-as", "workspaces"),
            ("folder step", "35-save-as", "folder"),
            ("name step", "35-save-as", "name"),
        ],
    ),
];

/// What spec 018's acceptance 6 asks review captures to show, the navigator
/// with several workspaces, the filter modes and each empty state, and the
/// dialogs 018 adds, each with the script and capture that show it.
const NAVIGATOR: &[(&str, &[Shown])] = &[
    ("Several workspaces", &[("connected", "22-navigator", "workspaces"), ("one stale", "22-navigator", "stale")]),
    (
        "Filter modes",
        &[
            ("All", "23-files-filter", "all"),
            ("Changed", "23-files-filter", "changed"),
            ("name filter", "23-files-filter", "name-filter"),
            ("Show hidden files off", "23-files-filter", "hidden-off"),
        ],
    ),
    (
        "Empty states",
        &[
            ("no workspaces", "24-empty-states", "no-workspaces"),
            ("no workspaces, a local daemon answering", "24-empty-states", "daemon-answers"),
            ("a workspace with no projects", "24-empty-states", "no-projects"),
            ("a project without sessions", "24-empty-states", "project-without-sessions"),
        ],
    ),
    (
        "Workspace dialogs",
        &[
            ("Add workspace… for this machine", "25-workspace-dialogs", "add-this-machine"),
            ("Add workspace… over SSH", "25-workspace-dialogs", "add-ssh"),
            ("Add workspace… for a container", "25-workspace-dialogs", "add-container"),
            ("Add workspace… over WSS, failed", "25-workspace-dialogs", "add-wss-failed"),
            ("the band's menu", "25-workspace-dialogs", "workspace-menu"),
            ("Rename workspace…", "25-workspace-dialogs", "rename-workspace"),
            ("Remove workspace…", "25-workspace-dialogs", "remove-workspace"),
            ("Forget and revoke…", "25-workspace-dialogs", "forget-and-revoke"),
        ],
    ),
    (
        "Project dialogs",
        &[
            ("New project…", "25-workspace-dialogs", "new-project"),
            ("Add folder…", "25-workspace-dialogs", "add-folder"),
            ("Rename project…", "25-workspace-dialogs", "rename-project"),
            ("Remove project… with sessions", "25-workspace-dialogs", "remove-project-with-sessions"),
            ("Remove from project refused", "25-workspace-dialogs", "last-folder"),
        ],
    ),
    (
        "Agent and shell dialogs",
        &[
            ("New agent here", "26-session-dialogs", "new-agent"),
            ("Rename agent or shell…", "26-session-dialogs", "rename-session"),
            ("Move to project…", "26-session-dialogs", "move-to-project"),
            ("End agent or shell…", "26-session-dialogs", "end-session"),
            ("the row's menu", "26-session-dialogs", "session-menu"),
            ("an ended row", "26-session-dialogs", "ended"),
        ],
    ),
];

/// What spec 019's acceptance 5 asks review captures to show, a context
/// menu, the status line buttons, tab overflow and a maximized group, and
/// the menus, pickers and dialogs 019 adds, each with the script and capture
/// that show it.
const ARRANGEMENT: &[(&str, &[Shown])] = &[
    (
        "Context menus",
        &[
            ("a file's", "28-context-menus", "file"),
            ("a project's", "19-overlays", "context-hover"),
            ("an agent or shell's", "26-session-dialogs", "session-menu"),
            ("a tab's", "28-context-menus", "tab"),
            ("a Markdown file's text's", "28-context-menus", "text"),
            ("an empty panel area's", "28-context-menus", "empty-area"),
            ("More…, the palette on the target's commands", "28-context-menus", "more"),
            ("a disabled entry hovered", "28-context-menus", "disabled-hover"),
        ],
    ),
    (
        "Layout",
        &[
            ("the status line buttons", "29-layout", "buttons"),
            ("the Layout menu", "29-layout", "layout-menu"),
            ("Join disabled on the navigator", "29-layout", "join-disabled"),
            ("a maximized group", "29-layout", "maximized"),
            ("Close area", "29-layout", "close-area"),
        ],
    ),
    (
        "Tabs",
        &[
            ("overflow", "30-tab-overflow", "overflow"),
            ("Go to tab", "30-tab-overflow", "go-to-tab"),
            ("Close others asking about drafts", "30-tab-overflow", "close-drafts"),
        ],
    ),
    ("New agent and New shell", &[("no profile: how to add one", "19-overlays", "add-a-profile")]),
];

/// What spec 020's acceptance 4 asks review captures to show, a selection
/// in each view, the history view's cursor, the find bar with Replace,
/// line numbers, Find in files results, a scratch tab with the Scratch
/// group and the location browser; and the pickers, menus and dialogs 020
/// adds, each with the script and capture that show it.
const EDITING: &[(&str, &[Shown])] = &[
    (
        "A selection in each view",
        &[
            ("Source", "31-selection", "source"),
            ("Edit", "31-selection", "edit"),
            ("Preview", "31-selection", "preview"),
            ("Diff", "31-selection", "diff"),
            ("a terminal's screen", "31-selection", "terminal"),
            ("a terminal's history view", "31-selection", "history-selection"),
        ],
    ),
    ("The history view's cursor", &[("shown", "31-selection", "history")]),
    (
        "The find bar",
        &[("with Replace", "32-find", "replace"), ("in Edit", "32-find", "edit"), ("in Preview", "32-find", "preview")],
    ),
    ("Line numbers", &[("on", "32-find", "find"), ("off", "32-find", "numbers-off")]),
    ("Go to line and language", &[("Go to line…", "32-find", "go-to-line"), ("Set language…", "32-find", "languages")]),
    ("Find in files", &[("the dialog", "33-find-in-files", "dialog"), ("results", "33-find-in-files", "results")]),
    (
        "Scratches",
        &[
            ("a scratch tab with the Scratch group", "34-scratches", "scratches"),
            ("a Scratch row's menu", "34-scratches", "scratch-menu"),
            ("Discard scratch…", "34-scratches", "discard"),
        ],
    ),
    (
        "Save as",
        &[
            ("the location browser", "35-save-as", "folder"),
            ("its name step", "35-save-as", "name"),
            ("a name in use: Replace or Another name…", "35-save-as", "conflict"),
        ],
    ),
];

/// What spec 021 shows in `scry tui`, each with the script and capture
/// that show it: a band with both protocol versions, with a settings error
/// and its line and column, and with what waits for the next start; New
/// agent's settings and detected rows and a profile's menu; the settings
/// document, its invalid save and the no-profile dialog's offer; an
/// executable's confirmation and Open and Show disabled for `no-desktop`;
/// and a resize refused while another client holds control.
const PROTOCOL: &[(&str, &[Shown])] = &[
    (
        "Workspace band",
        &[
            ("both protocol versions", "36-protocol", "mismatch"),
            ("waiting for the next start", "36-protocol", "pending-restart"),
            ("a settings error with its line and column", "36-protocol", "settings-error"),
        ],
    ),
    (
        "Launch profiles",
        &[
            ("New agent's settings and detected rows with their paths", "37-profiles", "new-agent"),
            ("a profile's menu with Copy settings entry", "37-profiles", "profile-menu"),
        ],
    ),
    (
        "Daemon settings",
        &[
            ("the settings document", "38-settings", "document"),
            ("an invalid save's notice", "38-settings", "invalid-save"),
            ("the no-profile dialog's offer", "38-settings", "no-profile"),
        ],
    ),
    (
        "Host open",
        &[
            ("an executable's confirmation", "39-host-open", "executable"),
            ("Open and Show disabled for no-desktop", "39-host-open", "no-desktop"),
        ],
    ),
    (
        "Resize admission",
        &[
            ("held by another client", "40-resize", "held-elsewhere"),
            ("Sized by another client · Take control", "40-resize", "refused-resize"),
        ],
    ),
];

/// What spec 022 shows in `scry tui`, each with the script and capture
/// that show it: the first start's Glyph check with the image check and
/// its startup notices, the keyboard notice among them; the status line
/// when `scry tui` started the local daemon, and the empty state's Connect
/// to this machine; About's Keyboard and Images lines and Keyboard
/// shortcuts without the keyboard protocol; and Detect profiles.
const GETTING_STARTED: &[(&str, &[Shown])] = &[
    (
        "First start",
        &[
            ("the Glyph check with the image check and a startup notice", "41-first-start", "first-start"),
            ("the next startup notice after a key: the keyboard notice", "41-first-start", "next-notice"),
        ],
    ),
    (
        "Starting",
        &[
            ("Started scryned on this machine", "42-starting", "started"),
            ("the empty state with Connect to this machine", "42-starting", "connect"),
        ],
    ),
    (
        "Help",
        &[
            ("About with the Keyboard and Images lines", "43-help", "about"),
            ("Keyboard shortcuts without the keyboard protocol", "43-help", "shortcuts"),
        ],
    ),
    (
        "Detect profiles",
        &[
            ("the no-profile dialog with Detect profiles", "44-detect", "no-profile"),
            ("the status line after a detection", "44-detect", "detected"),
        ],
    ),
];

/// Each row of spec 023's Values table, and audio, which `PDF and media`
/// adds, with each state and the script and capture that show it.
const PREVIEWS: &[(&str, &[Shown])] = &[
    ("JSON, YAML, TOML", &[("formatted, with fold markers", "45-previews", "data")]),
    ("CSV, TSV", &[("a table", "45-previews", "table")]),
    ("CSV, TSV cut short", &[("the notice row at the table's end", "45-previews", "cut-short")]),
    ("Archive", &[("a tree of entries with size and date columns", "45-previews", "archive")]),
    (
        "PDF, video",
        &[
            ("a PDF's first page and details", "45-previews", "pdf"),
            ("a video's frame and details", "45-previews", "video"),
        ],
    ),
    ("Audio", &[("details and tags", "45-previews", "audio")]),
    ("Fallback", &[("a binary of no known type", "45-previews", "fallback")]),
];

/// Each row of spec 024's Values table, and the other states of Edit its
/// phases add, with the script and capture that show it.
const EDIT: &[(&str, &[Shown])] = &[
    ("Presentation switch", &[("a Markdown file's", "46-edit", "formatted")]),
    ("Open line", &[("a list item", "46-edit", "list-item")]),
    ("Opened paragraph", &[("of several source lines", "46-edit", "paragraph")]),
    ("Opened block", &[("a code block, fences included", "46-edit", "code-block")]),
    ("Table cell", &[("in the drawn table", "46-edit", "table-cell")]),
    ("Image", &[("its source over its picture", "46-edit", "image")]),
    ("List", &[("the next item, started with Enter", "46-edit", "next-item")]),
    ("Comment", &[("its label Decision in a questions file", "46-edit", "decision")]),
];

/// States no screen draws today, so no capture can show them, with why;
/// unit tests cover each.
const NOT_DRAWN: &[(&str, &str, &str)] = &[("Button", "disabled", "no dialog has a button that cannot be chosen")];

/// The first column of the Values table in `spec`, whose header starts
/// with `header`.
fn values_table(spec: &str, header: &str) -> Vec<String> {
    let path = scryne_integration_tests::programs::repo_root().join("specs").join(spec);
    let spec = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let table = spec.split("## Values").nth(1).expect("the spec's Values section");
    table
        .lines()
        .skip_while(|line| !line.starts_with(header))
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .map(|line| line.trim_start_matches('|').split('|').next().unwrap_or_default().trim().to_string())
        .collect()
}

/// Each state of `shown` whose script does not run under every theme of
/// [`THEMES`] or takes no such capture, said.
fn uncovered(shown: &[(&str, &[Shown])]) -> Vec<String> {
    let mut missing = Vec::new();
    for (what, states) in shown {
        for (state, name, shot) in *states {
            let script = capture::load(name);
            let themes: Vec<&str> =
                THEMES.iter().copied().filter(|theme| !script.setup.themes.iter().any(|t| t == theme)).collect();
            if !themes.is_empty() {
                missing.push(format!("{what} {state}: {name} does not run under {}", themes.join(", ")));
            }
            if !script.captures().any(|taken| taken == *shot) {
                missing.push(format!("{what} {state}: {name} has no capture {shot}"));
            }
        }
    }
    missing
}

#[test]
fn every_widget_state_has_review_captures_in_three_themes() {
    let widgets: Vec<&str> = WIDGETS.iter().map(|(widget, _)| *widget).collect();
    let mut tables = values_table("017-visual-design-spec.md", "| Element");
    tables.extend(values_table("018-navigator-spec.md", "| Row"));
    tables.extend(values_table("019-arrangement-spec.md", "| Element"));
    tables.extend(values_table("020-editing-spec.md", "| Element"));
    assert_eq!(tables, widgets, "each row of 017's to 020's Values tables is mapped to its captures");
    let missing = uncovered(WIDGETS);
    for (widget, state, _) in NOT_DRAWN {
        assert!(widgets.contains(widget), "{widget} is a Values-table widget");
        let captured = WIDGETS.iter().any(|(w, states)| w == widget && states.iter().any(|(s, ..)| s == state));
        assert!(!captured, "{widget} {state} is both captured and listed as not drawn");
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Spec 018 acceptance 6: review captures show the navigator with several
/// workspaces, the filter modes and each empty state, in three themes; so
/// do 018's dialogs.
#[test]
fn the_navigators_workspaces_filters_empty_states_and_dialogs_have_review_captures() {
    let missing = uncovered(NAVIGATOR);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Spec 019 acceptance 5: review captures show a context menu, the status
/// line buttons, tab overflow and a maximized group, in three themes; so do
/// 019's menus, pickers and dialogs.
#[test]
fn context_menus_the_layout_button_tab_overflow_and_a_maximized_group_have_review_captures() {
    let missing = uncovered(ARRANGEMENT);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Spec 020 acceptance 4: review captures show a selection in each view,
/// the history view's cursor, the find bar with Replace, line numbers, Find
/// in files results, a scratch tab with the Scratch group and the location
/// browser, in three themes; so do 020's pickers, menus and dialogs.
#[test]
fn selections_the_find_bar_line_numbers_find_in_files_scratches_and_save_as_have_review_captures() {
    let missing = uncovered(EDITING);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Spec 021: review captures show protocol 0.3's bands, detected profiles,
/// the settings document and dialogs, host open and resize admission, in
/// three themes; each script's runs check no RGB colour is drawn under 16
/// colours and `NO_COLOR`.
#[test]
fn protocol_settings_profiles_host_open_and_resize_have_review_captures() {
    let missing = uncovered(PROTOCOL);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Spec 022: review captures show the first start's checks and notices,
/// starting the local daemon, the help and Detect profiles, in three
/// themes; each script's runs check no RGB colour is drawn under 16
/// colours and `NO_COLOR`.
#[test]
fn first_start_starting_help_and_detect_profiles_have_review_captures() {
    let missing = uncovered(GETTING_STARTED);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    let first = capture::load("41-first-start");
    assert!(first.setup.first_start, "41-first-start starts as on a first start");
    assert_eq!(first.setup.env.get("COLORTERM").map(String::as_str), Some("truecolor"), "the image check's picture");
    assert!(capture::load("42-starting").setup.stopped, "42-starting stops alpha's daemon for scry tui to start");
}

/// Spec 023 acceptance 6: review captures show each preview, a cut-short
/// CSV table and a fallback, in three themes; each script's runs check no
/// RGB colour is drawn under 16 colours and `NO_COLOR`.
#[test]
fn each_preview_a_cut_short_table_and_a_fallback_have_review_captures() {
    let shown: Vec<&str> = PREVIEWS.iter().map(|(what, _)| *what).collect();
    for row in values_table("023-previews-spec.md", "| Preview") {
        assert!(shown.contains(&row.as_str()), "{row} of 023's Values table is mapped to its captures");
    }
    let missing = uncovered(PREVIEWS);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Spec 024 acceptance 7: review captures show a document with a paragraph,
/// a list item, a table cell and a code block open, in three themes, and
/// each row of its Values table; each script's runs check no RGB colour is
/// drawn under 16 colours and `NO_COLOR`.
#[test]
fn edit_with_a_paragraph_list_item_table_cell_and_code_block_open_has_review_captures() {
    let shown: Vec<&str> = EDIT.iter().map(|(what, _)| *what).collect();
    for row in values_table("024-markdown-spec.md", "| Element") {
        assert!(shown.contains(&row.as_str()), "{row} of 024's Values table is mapped to its captures");
    }
    let missing = uncovered(EDIT);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Each built-in theme has the 172 × 48 Documents-focused screen the v3.1
/// mockup draws.
#[test]
fn each_built_in_theme_has_the_documents_focused_screen() {
    let script = capture::load("16-documents-focused");
    assert_eq!(script.setup.size, (172, 48));
    assert_eq!(script.setup.themes, ["tokyo-night", "catppuccin-latte", "high-contrast", "terminal"]);
    assert!(script.captures().any(|taken| taken == "screen"));
    assert!(
        script.steps.iter().any(|step| matches!(step, capture::Step::Wait(text) if text.contains("⊞ Layout"))),
        "16-documents-focused waits for the status line's Layout button before its screen"
    );
}
