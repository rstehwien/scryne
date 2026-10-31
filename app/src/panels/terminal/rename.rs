//! The Rename dialog: one input holding the session's label, selected.
//! Enter names the session; an empty name brings back the automatic label.

use std::{cell::Cell, rc::Rc};

use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::*;

use crate::sessions::TerminalSession;

pub fn open(session: Entity<TerminalSession>, window: &mut Window, cx: &mut App) {
    let label = session.read(cx).label();
    let input = cx.new(|cx| InputState::new(window, cx).default_value(label));
    input.update(cx, |input, cx| input.select_all(window, cx));
    // The subscription lives as long as the input, which the dialog owns.
    window
        .subscribe(&input, cx, move |input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let name = input.read(cx).value();
                session.update(cx, |session, cx| session.rename(&name, cx));
                window.close_dialog(cx);
            }
        })
        .detach();
    let focus = input.read(cx).focus_handle(cx);
    let focus_on_mount = Rc::new(Cell::new(true));
    window.open_dialog(cx, move |dialog, window, cx| {
        if focus_on_mount.replace(false) {
            let focus = focus.clone();
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
        let input = input.clone();
        dialog.title("Rename").w(px(360.)).content(move |content, _, cx| {
            content.child(
                v_flex()
                    .gap_2()
                    .child(Input::new(&input))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Enter to save; leave empty for the automatic name."),
                    ),
            )
        })
    });
}
