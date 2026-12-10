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
    document_in_source_preview_and_diff => "06-document",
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
}

#[test]
fn every_script_in_captures_is_a_test() {
    assert_eq!(capture::names(), SCRIPTS, "each script in captures/ is listed in tests/captures.rs");
}

/// The themes every widget state has review captures in (spec 017
/// acceptance 5).
const THEMES: [&str; 3] = ["tokyo-night", "catppuccin-latte", "terminal"];

/// A widget state and the script and capture that show it.
type Shown = (&'static str, &'static str, &'static str);

/// Each widget of spec 017's Values table, by its name there, with each of
/// its states and the script and capture that show it.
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
    ("Session footer", &[("free", "17-panels", "navigator-unfocused"), ("held here", "17-panels", "terminal-focused")]),
    (
        "Status line",
        &[
            ("notice", "16-documents-focused", "notice"),
            ("hover name", "08-hover", "row-hover"),
            ("input destination", "17-panels", "navigator-focused"),
            ("mode", "08-hover", "divider-drag"),
        ],
    ),
];

/// States no screen draws today, so no capture can show them, with why;
/// unit tests cover each.
const NOT_DRAWN: &[(&str, &str, &str)] = &[
    ("Button", "disabled", "no dialog has a button that cannot be chosen"),
    ("Session footer", "held elsewhere", "a capture script drives one client, and only a second one holds control"),
];

/// The first column of the Values table in spec 017.
fn values_table_widgets() -> Vec<String> {
    let path = scryne_integration_tests::programs::repo_root().join("specs").join("017-visual-design-spec.md");
    let spec = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let table = spec.split("## Values").nth(1).expect("the spec's Values section");
    table
        .lines()
        .skip_while(|line| !line.starts_with("| Element"))
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .map(|line| line.trim_start_matches('|').split('|').next().unwrap_or_default().trim().to_string())
        .collect()
}

#[test]
fn every_widget_state_has_review_captures_in_three_themes() {
    let widgets: Vec<&str> = WIDGETS.iter().map(|(widget, _)| *widget).collect();
    assert_eq!(values_table_widgets(), widgets, "each widget of 017's Values table is mapped to its captures");
    let mut missing = Vec::new();
    for (widget, states) in WIDGETS {
        for (state, name, shot) in *states {
            let script = capture::load(name);
            let themes: Vec<&str> =
                THEMES.iter().copied().filter(|theme| !script.setup.themes.iter().any(|t| t == theme)).collect();
            if !themes.is_empty() {
                missing.push(format!("{widget} {state}: {name} does not run under {}", themes.join(", ")));
            }
            if !script.captures().any(|taken| taken == *shot) {
                missing.push(format!("{widget} {state}: {name} has no capture {shot}"));
            }
        }
    }
    for (widget, state, _) in NOT_DRAWN {
        assert!(widgets.contains(widget), "{widget} is a Values-table widget");
        let captured = WIDGETS.iter().any(|(w, states)| w == widget && states.iter().any(|(s, ..)| s == state));
        assert!(!captured, "{widget} {state} is both captured and listed as not drawn");
    }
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
}
