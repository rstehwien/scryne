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
