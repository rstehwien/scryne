//! Window chrome: the title bar and the status bar.

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, TitleBar,
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    dock::DockPlacement,
    h_flex,
    kbd::Kbd,
    status_bar::StatusBar,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, App, Context, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};

use super::{
    PanelInfo, Workspace, area_name,
    skin::{kind_icon, relative_detail},
};
use crate::actions::{NextAttention, OpenPicker, ToggleExplorer, ToggleTheme, ToggleUtilities};

pub(super) fn title_bar(
    workspace: &Workspace,
    _panels: &[PanelInfo],
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let theme = cx.theme();
    // The first folder's name, and how many more are open.
    let folders = workspace.folders(cx);
    let folder = match folders.first() {
        Some(first) => {
            let name = first.file_name().map(|name| name.to_string_lossy().to_string());
            let name = name.unwrap_or_else(|| first.display().to_string());
            match folders.len() {
                1 => name,
                n => format!("{name} +{}", n - 1),
            }
        }
        None => "no folder".to_string(),
    };
    // Only sessions the person can get to: one nobody can show would leave a
    // count lit with nothing for Next attention to show.
    let counts = workspace.attention_counts(cx);
    // The picker shortcut that works where focus is: ctrl-k, or in a
    // terminal (which keeps ctrl-k for the shell) ctrl-shift-k. Focus outside
    // the workspace (a dialog) shows the workspace's own.
    let shortcut = window
        .focused(cx)
        .and_then(|focus| Kbd::binding_for_action_in(&OpenPicker, &focus, window))
        .or_else(|| Kbd::binding_for_action_in(&OpenPicker, &workspace.focus_handle, window));

    let brand = h_flex()
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(
            div()
                .size(px(16.))
                .rounded(px(5.))
                .bg(theme.primary)
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(6.)).rounded_full().bg(theme.primary_foreground)),
        )
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Scryne"))
        .child(div().text_sm().text_color(theme.muted_foreground).child("/"))
        .child(div().text_sm().text_color(theme.muted_foreground).truncate().child(folder));

    let search = h_flex()
        .id("open-picker")
        .w(px(420.))
        .flex_shrink(1.)
        .h(px(24.))
        .px_2()
        .gap_2()
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.border)
        .bg(theme.background.opacity(0.6))
        .text_xs()
        .text_color(theme.muted_foreground)
        .cursor_pointer()
        .hover(|this| this.border_color(theme.input).text_color(theme.foreground))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenPicker), cx))
        .child(Icon::new(IconName::Search).size_3p5())
        .child(div().flex_1().truncate().child("Go to panel or file"))
        .children(shortcut.map(|kbd| kbd.outline()));

    // The counts of sessions that wait for the owner or failed (amber), and
    // of finished ones not yet looked at (green); each hidden at zero, and
    // both run Next attention.
    let count_button = |id: &'static str, count: usize, color: Hsla, tooltip: &'static str| {
        Button::new(id)
            .label(count.to_string())
            .small()
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(color.opacity(0.16))
                    .foreground(color)
                    .hover(color.opacity(0.24))
                    .active(color.opacity(0.3)),
            )
            .tooltip_with_action(tooltip, &NextAttention, Some(super::KEY_CONTEXT))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(NextAttention), cx))
    };
    let counts_row = h_flex()
        .gap_1()
        .when(counts.needs > 0, |this| {
            this.child(count_button("count-needs", counts.needs, theme.warning, "Sessions that need you or failed"))
        })
        .when(counts.finished > 0, |this| {
            this.child(count_button(
                "count-done",
                counts.finished,
                theme.green,
                "Sessions that finished since you looked",
            ))
        });

    let theme_button = Button::new("toggle-theme")
        .icon(if theme.is_dark() { IconName::Sun } else { IconName::Moon })
        .small()
        .ghost()
        .tooltip(if theme.is_dark() { "Light theme" } else { "Dark theme" })
        .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleTheme), cx));

    // Linux draws its own close button, which removes the window without the
    // platform's should-close check; ask about unsaved documents here too.
    let workspace_entity = cx.weak_entity();
    TitleBar::new()
        .on_close_window(move |_, window, cx| {
            let close =
                workspace_entity.update(cx, |workspace, cx| workspace.should_close_window(window, cx)).unwrap_or(true);
            if close {
                window.remove_window();
            }
        })
        .child(brand)
        .child(search)
        .child(
            h_flex()
                .flex_1()
                .justify_end()
                .gap_1()
                .pr_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(counts_row)
                .child(theme_button),
        )
}

pub(super) fn status_bar(
    workspace: &Workspace,
    panels: &[PanelInfo],
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let theme = cx.theme();
    let dock_open = |placement| workspace.is_dock_open(placement, cx);
    let hidden_attention = |placement| {
        panels.iter().filter(|info| info.placement == placement && info.attention.is_some() && !info.visible).count()
    };

    let active = workspace.active_panel(window, cx);
    let folders = workspace.folders(cx);
    let active_element = active.map(|info| {
        let detail = relative_detail(&info.detail, &folders);
        h_flex()
            .gap_1p5()
            .min_w_0()
            .max_w(px(720.))
            .child(Icon::new(kind_icon(Some(info.kind))).size_3().flex_none())
            .child(div().flex_none().text_color(theme.foreground).child(info.label.clone()))
            .when(detail != info.label, |this| this.child(div().min_w_0().truncate().child(detail)))
            .child(
                div()
                    .flex_none()
                    .ml_1()
                    .px_1p5()
                    .rounded(theme.radius)
                    .bg(theme.secondary)
                    .text_color(theme.muted_foreground)
                    .child(area_name(info.placement)),
            )
    });

    // The Explorer's button follows the Explorer to whichever area holds it.
    let explorer_area = workspace.explorer_area(cx);
    StatusBar::new()
        .left(dock_toggle(
            "toggle-explorer",
            match explorer_area {
                DockPlacement::Right => IconName::PanelRight,
                DockPlacement::Bottom => IconName::PanelBottom,
                _ => IconName::PanelLeft,
            },
            "Projects",
            dock_open(explorer_area),
            hidden_attention(explorer_area),
            Box::new(ToggleExplorer),
            cx,
        ))
        .left(dock_toggle(
            "toggle-utilities",
            IconName::PanelBottom,
            "Utilities",
            dock_open(DockPlacement::Bottom),
            hidden_attention(DockPlacement::Bottom),
            Box::new(ToggleUtilities),
            cx,
        ))
        // A short message, such as Ctrl+Shift+I's with no Inbox rows.
        .when_some(workspace.message().cloned(), |bar, text| {
            bar.left(div().id("status-message").test_support().ml_2().text_color(theme.foreground).child(text))
        })
        .right(h_flex().min_w_0().child(super::daemon::indicator(cx.entity().downgrade(), cx)).children(active_element))
}

/// A status bar toggle for one dock, with a count of panels inside it that
/// need attention but are not on screen.
fn dock_toggle(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    open: bool,
    attention: usize,
    action: Box<dyn Action>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .id(id)
        .h(px(20.))
        .px_1p5()
        .gap_1p5()
        .rounded(theme.radius)
        .cursor_pointer()
        .text_color(if open { theme.foreground } else { theme.muted_foreground })
        .hover(|this| this.bg(theme.secondary_hover))
        .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        .child(Icon::new(icon).size_3p5())
        .child(label)
        .when(attention > 0, |this| {
            this.child(
                h_flex()
                    .h(px(15.))
                    .min_w(px(15.))
                    .px_1()
                    .justify_center()
                    .rounded_full()
                    .bg(theme.warning)
                    .text_color(theme.warning_foreground)
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .child(attention.to_string()),
            )
        })
}
