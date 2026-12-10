//! Style roles and the one place colours are named.
//!
//! Every cell `scry tui` draws is styled through a [`Role`]; widgets ask
//! [`Styles::of`] for a role's style and never name a colour. A [`Theme`]
//! gives each role a foreground, background and modifiers; a role a theme
//! leaves out takes its group's first role. [`Styles`] is the active theme
//! plus `NO_COLOR`: without colour a role keeps its modifiers, and its
//! [`Role::mono`] modifiers stand in for what its colour said, so muted
//! text stays dim and a needed input stays bold.
//!
//! Content that brings its own colours goes through here too: syntax
//! highlighting ([`syntax`]), a session's runs ([`Styles::session`]) and
//! the background diagrams are drawn on ([`diagram_background`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use ratatui::style::{Color, Modifier, Style};
use scryne_protocol::screen::{Color as Ink, Run, flags};

/// A named style. The groups and their order follow the spec's role table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Surface,
    SurfaceNavigation,
    SurfaceRaised,
    SurfaceStrip,
    SurfaceHover,
    SurfaceSelected,
    Text,
    TextSoft,
    TextMuted,
    TextDisabled,
    TextAccent,
    TextOnAccent,
    Border,
    BorderFocused,
    Divider,
    DividerHover,
    Title,
    TitleFocused,
    TabActive,
    TabActiveUnfocused,
    TabInactive,
    TabHover,
    TabCloseHover,
    TabModified,
    Button,
    ButtonHover,
    ButtonDefault,
    Input,
    InputSelection,
    Match,
    ScrollbarTrack,
    ScrollbarThumb,
    ScrollbarThumbHover,
    Dropzone,
    DropzoneBorder,
    Cursor,
    Selection,
    SearchMatch,
    Gutter,
    LineCurrent,
    GitAdded,
    GitModified,
    GitDeleted,
    GitRenamed,
    GitUntracked,
    GitConflict,
    GitIgnored,
    DiffAdded,
    DiffRemoved,
    DiffWord,
    AttentionInput,
    AttentionError,
    AttentionFinished,
    AttentionReview,
    AttentionRunning,
    AttentionStale,
    WorkspaceConnected,
    WorkspaceDisconnected,
    WorkspaceRoute,
}

/// The role groups, each in the spec's order; a group's first role is
/// what the others fall back to.
const GROUPS: [&[Role]; 10] = [
    &[
        Role::Surface,
        Role::SurfaceNavigation,
        Role::SurfaceRaised,
        Role::SurfaceStrip,
        Role::SurfaceHover,
        Role::SurfaceSelected,
    ],
    &[Role::Text, Role::TextSoft, Role::TextMuted, Role::TextDisabled, Role::TextAccent, Role::TextOnAccent],
    &[Role::Border, Role::BorderFocused, Role::Divider, Role::DividerHover, Role::Title, Role::TitleFocused],
    &[
        Role::TabActive,
        Role::TabActiveUnfocused,
        Role::TabInactive,
        Role::TabHover,
        Role::TabCloseHover,
        Role::TabModified,
    ],
    &[Role::Button, Role::ButtonHover, Role::ButtonDefault, Role::Input, Role::InputSelection, Role::Match],
    &[Role::ScrollbarTrack, Role::ScrollbarThumb, Role::ScrollbarThumbHover, Role::Dropzone, Role::DropzoneBorder],
    &[Role::Cursor, Role::Selection, Role::SearchMatch, Role::Gutter, Role::LineCurrent],
    &[
        Role::GitAdded,
        Role::GitModified,
        Role::GitDeleted,
        Role::GitRenamed,
        Role::GitUntracked,
        Role::GitConflict,
        Role::GitIgnored,
        Role::DiffAdded,
        Role::DiffRemoved,
        Role::DiffWord,
    ],
    &[
        Role::AttentionInput,
        Role::AttentionError,
        Role::AttentionFinished,
        Role::AttentionReview,
        Role::AttentionRunning,
        Role::AttentionStale,
    ],
    &[Role::WorkspaceConnected, Role::WorkspaceDisconnected, Role::WorkspaceRoute],
];

impl Role {
    /// Every role, group by group.
    pub fn all() -> impl Iterator<Item = Self> {
        GROUPS.into_iter().flatten().copied()
    }

    /// The role's name in theme files, such as `surface.navigation`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Surface => "surface",
            Self::SurfaceNavigation => "surface.navigation",
            Self::SurfaceRaised => "surface.raised",
            Self::SurfaceStrip => "surface.strip",
            Self::SurfaceHover => "surface.hover",
            Self::SurfaceSelected => "surface.selected",
            Self::Text => "text",
            Self::TextSoft => "text.soft",
            Self::TextMuted => "text.muted",
            Self::TextDisabled => "text.disabled",
            Self::TextAccent => "text.accent",
            Self::TextOnAccent => "text.on-accent",
            Self::Border => "border",
            Self::BorderFocused => "border.focused",
            Self::Divider => "divider",
            Self::DividerHover => "divider.hover",
            Self::Title => "title",
            Self::TitleFocused => "title.focused",
            Self::TabActive => "tab.active",
            Self::TabActiveUnfocused => "tab.active.unfocused",
            Self::TabInactive => "tab.inactive",
            Self::TabHover => "tab.hover",
            Self::TabCloseHover => "tab.close.hover",
            Self::TabModified => "tab.modified",
            Self::Button => "button",
            Self::ButtonHover => "button.hover",
            Self::ButtonDefault => "button.default",
            Self::Input => "input",
            Self::InputSelection => "input.selection",
            Self::Match => "match",
            Self::ScrollbarTrack => "scrollbar.track",
            Self::ScrollbarThumb => "scrollbar.thumb",
            Self::ScrollbarThumbHover => "scrollbar.thumb.hover",
            Self::Dropzone => "dropzone",
            Self::DropzoneBorder => "dropzone.border",
            Self::Cursor => "cursor",
            Self::Selection => "selection",
            Self::SearchMatch => "search.match",
            Self::Gutter => "gutter",
            Self::LineCurrent => "line.current",
            Self::GitAdded => "git.added",
            Self::GitModified => "git.modified",
            Self::GitDeleted => "git.deleted",
            Self::GitRenamed => "git.renamed",
            Self::GitUntracked => "git.untracked",
            Self::GitConflict => "git.conflict",
            Self::GitIgnored => "git.ignored",
            Self::DiffAdded => "diff.added",
            Self::DiffRemoved => "diff.removed",
            Self::DiffWord => "diff.word",
            Self::AttentionInput => "attention.input",
            Self::AttentionError => "attention.error",
            Self::AttentionFinished => "attention.finished",
            Self::AttentionReview => "attention.review",
            Self::AttentionRunning => "attention.running",
            Self::AttentionStale => "attention.stale",
            Self::WorkspaceConnected => "workspace.connected",
            Self::WorkspaceDisconnected => "workspace.disconnected",
            Self::WorkspaceRoute => "workspace.route",
        }
    }

    /// The role a name in a theme file stands for.
    pub fn parse(name: &str) -> Option<Self> {
        Self::all().find(|role| role.name() == name)
    }

    /// The first role of this role's group: what it takes when a theme
    /// leaves it out.
    #[must_use]
    pub fn first(self) -> Self {
        GROUPS.into_iter().find(|group| group.contains(&self)).map_or(self, |group| group[0])
    }

    /// What stands in for the role's colour when there is none: dim for
    /// what is quiet, bold for what must be seen, reversed for what is
    /// chosen or hovered.
    pub fn mono(self) -> Modifier {
        match self {
            Self::TextMuted
            | Self::TextDisabled
            | Self::Border
            | Self::Divider
            | Self::Gutter
            | Self::GitIgnored
            | Self::AttentionStale
            | Self::WorkspaceDisconnected => Modifier::DIM,
            Self::TextAccent
            | Self::BorderFocused
            | Self::TitleFocused
            | Self::TabCloseHover
            | Self::DropzoneBorder
            | Self::GitConflict
            | Self::AttentionInput
            | Self::AttentionError => Modifier::BOLD,
            Self::SurfaceHover | Self::TabHover => Modifier::UNDERLINED,
            Self::DividerHover | Self::InputSelection | Self::Selection | Self::SearchMatch => Modifier::REVERSED,
            _ => Modifier::empty(),
        }
    }
}

/// A theme: a style for each role it names.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    name: String,
    roles: BTreeMap<Role, Style>,
}

impl Theme {
    /// A theme with no roles yet.
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), roles: BTreeMap::new() }
    }

    /// The theme's name, as the `theme` setting gives it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Sets one role's style.
    #[must_use]
    pub fn with(mut self, role: Role, style: Style) -> Self {
        self.roles.insert(role, style);
        self
    }

    /// The role's style, or its group's first role's; none when the theme
    /// names neither.
    pub fn lookup(&self, role: Role) -> Option<Style> {
        self.roles.get(&role).or_else(|| self.roles.get(&role.first())).copied()
    }

    /// `terminal`: the terminal's own 16 colours and modifiers, so chrome
    /// follows the terminal's palette. Values from the spec's theme
    /// colours table; roles it does not list follow Fresh's `terminal`
    /// theme. Roles it leaves out take their group's first.
    pub fn terminal() -> Self {
        let plain = Style::new();
        let fg = |color: Color| Style::new().fg(color);
        let bg = |color: Color| Style::new().bg(color);
        Self::new("terminal")
            .with(Role::Surface, plain)
            .with(Role::SurfaceHover, bg(Color::DarkGray))
            .with(Role::SurfaceSelected, fg(Color::Blue).add_modifier(Modifier::REVERSED))
            .with(Role::Text, plain)
            .with(Role::TextSoft, fg(Color::Gray))
            .with(Role::TextMuted, fg(Color::DarkGray))
            .with(Role::TextDisabled, fg(Color::DarkGray))
            .with(Role::TextAccent, fg(Color::Blue))
            .with(Role::TextOnAccent, plain.add_modifier(Modifier::REVERSED))
            .with(Role::Border, fg(Color::DarkGray))
            .with(Role::BorderFocused, fg(Color::Blue))
            .with(Role::Divider, fg(Color::DarkGray))
            .with(Role::DividerHover, fg(Color::Cyan))
            .with(Role::Title, plain.add_modifier(Modifier::BOLD))
            .with(Role::TitleFocused, fg(Color::Blue))
            .with(Role::TabActive, fg(Color::Blue).add_modifier(Modifier::REVERSED | Modifier::BOLD))
            .with(Role::TabActiveUnfocused, plain.add_modifier(Modifier::BOLD))
            .with(Role::TabInactive, fg(Color::DarkGray))
            .with(Role::TabHover, bg(Color::DarkGray))
            .with(Role::TabCloseHover, fg(Color::Red))
            .with(Role::TabModified, fg(Color::Yellow))
            .with(Role::Button, plain.add_modifier(Modifier::REVERSED))
            .with(Role::ButtonHover, plain.add_modifier(Modifier::REVERSED | Modifier::BOLD))
            .with(Role::ButtonDefault, fg(Color::Blue).add_modifier(Modifier::REVERSED | Modifier::BOLD))
            .with(Role::Input, plain.add_modifier(Modifier::BOLD))
            .with(Role::InputSelection, bg(Color::Blue))
            .with(Role::Match, fg(Color::Yellow).add_modifier(Modifier::BOLD))
            .with(Role::ScrollbarTrack, plain)
            .with(Role::ScrollbarThumb, fg(Color::DarkGray).add_modifier(Modifier::REVERSED))
            .with(Role::ScrollbarThumbHover, fg(Color::Gray).add_modifier(Modifier::REVERSED))
            .with(Role::Dropzone, bg(Color::Blue))
            .with(Role::DropzoneBorder, fg(Color::Cyan))
            .with(Role::Cursor, plain.add_modifier(Modifier::REVERSED))
            .with(Role::Selection, bg(Color::Blue))
            .with(Role::SearchMatch, fg(Color::Black).bg(Color::Yellow))
            .with(Role::Gutter, fg(Color::DarkGray))
            .with(Role::LineCurrent, plain)
            .with(Role::GitAdded, fg(Color::Green))
            .with(Role::GitModified, fg(Color::Yellow))
            .with(Role::GitDeleted, fg(Color::Red))
            .with(Role::GitRenamed, fg(Color::Cyan))
            .with(Role::GitUntracked, fg(Color::Green))
            .with(Role::GitConflict, fg(Color::Magenta))
            .with(Role::GitIgnored, fg(Color::DarkGray))
            .with(Role::DiffAdded, fg(Color::Green))
            .with(Role::DiffRemoved, fg(Color::Red))
            .with(Role::DiffWord, plain.add_modifier(Modifier::BOLD))
            .with(Role::AttentionInput, fg(Color::Yellow))
            .with(Role::AttentionError, fg(Color::Red))
            .with(Role::AttentionFinished, fg(Color::Green))
            .with(Role::AttentionReview, fg(Color::Magenta))
            .with(Role::AttentionRunning, fg(Color::Green))
            .with(Role::AttentionStale, fg(Color::DarkGray))
            .with(Role::WorkspaceConnected, fg(Color::Green))
            .with(Role::WorkspaceDisconnected, fg(Color::DarkGray))
            .with(Role::WorkspaceRoute, fg(Color::Cyan))
    }
}

/// Whether `COLORTERM` reports truecolor.
pub fn truecolor_from_env() -> bool {
    truecolor(std::env::var_os("COLORTERM").as_deref())
}

/// Whether a `COLORTERM` value reports truecolor: `truecolor` or `24bit`.
pub fn truecolor(colorterm: Option<&std::ffi::OsStr>) -> bool {
    colorterm.is_some_and(|value| value == "truecolor" || value == "24bit")
}

/// False when `NO_COLOR` is set to anything but the empty string.
pub fn color_from_env() -> bool {
    std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
}

/// The active theme, and whether colour is drawn at all.
#[derive(Clone, Debug, PartialEq)]
pub struct Styles {
    theme: Arc<Theme>,
    color: bool,
}

impl Styles {
    pub fn new(theme: Theme, color: bool) -> Self {
        Self { theme: Arc::new(theme), color }
    }

    /// The `terminal` theme; `color` false for `NO_COLOR`.
    pub fn terminal(color: bool) -> Self {
        Self::new(Theme::terminal(), color)
    }

    /// False under `NO_COLOR`.
    pub fn color(&self) -> bool {
        self.color
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// What a cached rendering drawn with these styles depends on.
    pub fn stamp(&self) -> String {
        format!("{}/{}", self.theme.name(), if self.color { "color" } else { "mono" })
    }

    /// The role's style: the theme's, or under `NO_COLOR` its modifiers
    /// and the role's own [`Role::mono`] ones.
    pub fn of(&self, role: Role) -> Style {
        let style = self.theme.lookup(role).unwrap_or_default();
        if self.color { style } else { Style::new().add_modifier(style.add_modifier | role.mono()) }
    }

    /// A content style, such as a highlighted span's, as drawn: unchanged,
    /// or under `NO_COLOR` its modifiers only.
    pub fn content(&self, style: Style) -> Style {
        if self.color { style } else { Style::new().add_modifier(style.add_modifier) }
    }

    /// A session's run: its attributes, and its colours unless `NO_COLOR`.
    /// Palette indexes and RGB colours pass through; a run without a colour
    /// takes the terminal's default.
    pub fn session(&self, run: &Run) -> Style {
        let ink = |color: Option<Ink>| match color {
            Some(Ink::Index(index)) if self.color => Color::Indexed(index),
            Some(Ink::Rgb(r, g, b)) if self.color => Color::Rgb(r, g, b),
            _ => Color::Reset,
        };
        let bits = run.flags.unwrap_or(0);
        let mut modifier = Modifier::empty();
        for (bit, add) in [
            (flags::BOLD, Modifier::BOLD),
            (flags::DIM, Modifier::DIM),
            (flags::ITALIC, Modifier::ITALIC),
            (flags::UNDERLINE, Modifier::UNDERLINED),
            (flags::DOUBLE_UNDERLINE, Modifier::UNDERLINED),
            (flags::BLINK, Modifier::SLOW_BLINK),
            (flags::INVERSE, Modifier::REVERSED),
            (flags::HIDDEN, Modifier::HIDDEN),
            (flags::STRIKE, Modifier::CROSSED_OUT),
        ] {
            if bits & bit != 0 {
                modifier |= add;
            }
        }
        Style::new().fg(ink(run.fg)).bg(ink(run.bg)).add_modifier(modifier)
    }
}

/// A syntect style as a Ratatui one. The ANSI syntax theme carries a
/// palette index in red with alpha 0, and the terminal's default with
/// alpha 1; any other alpha is an RGB colour.
pub fn syntax(syntect: syntect::highlighting::Style) -> Style {
    use syntect::highlighting::FontStyle;
    let color = syntect.foreground;
    let fg = match color.a {
        0 => Some(Color::Indexed(color.r)),
        1 => None,
        _ => Some(Color::Rgb(color.r, color.g, color.b)),
    };
    let mut style = Style::new();
    if let Some(fg) = fg {
        style = style.fg(fg);
    }
    for (font, modifier) in [
        (FontStyle::BOLD, Modifier::BOLD),
        (FontStyle::ITALIC, Modifier::ITALIC),
        (FontStyle::UNDERLINE, Modifier::UNDERLINED),
    ] {
        if syntect.font_style.contains(font) {
            style = style.add_modifier(modifier);
        }
    }
    style
}

/// What a diagram is drawn on before it becomes cells: Mermaid's SVGs
/// assume a light page.
pub fn diagram_background() -> resvg::tiny_skia::Color {
    resvg::tiny_skia::Color::WHITE
}

#[cfg(test)]
mod tests;
