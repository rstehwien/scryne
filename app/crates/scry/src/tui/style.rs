//! Style roles and the one place colours are named.
//!
//! Every cell `scry tui` draws is styled through a [`Role`]; widgets ask
//! [`Styles::of`] for a role's style and never name a colour. A [`Theme`]
//! gives each role a foreground, background and modifiers; a role a theme
//! leaves out takes its group's first role. [`Styles`] is the active theme
//! plus `NO_COLOR`: without colour a role keeps `terminal`'s modifiers, and its
//! [`Role::mono`] modifiers stand in for what its colour said, so muted
//! text stays dim and a needed input stays bold, in every theme alike.
//! Themes are TOML files; the built-in ones (`terminal`, `tokyo-night`,
//! `catppuccin-latte`, `high-contrast`) are in `style/themes/`; the user's
//! are files in `themes/` in the client configuration directory, which may
//! extend another theme, and `[theme.roles]` in `tui.toml` overrides single
//! roles ([`Catalogue`]). The setting or `COLORTERM` chooses one
//! ([`Catalogue::pick`]). Each names the syntax theme it pairs with and,
//! if RGB, the palette a session's colours draw in.
//!
//! Content that brings its own colours goes through here too: syntax
//! highlighting ([`syntax`]), a session's runs ([`Styles::session`]) and
//! the background diagrams are drawn on ([`diagram_background`]).

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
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
    /// chosen or hovered, and for `text.soft`, inline code's role, which
    /// colour alone sets apart from the prose around it.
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
            Self::TextSoft | Self::DividerHover | Self::InputSelection | Self::Selection | Self::SearchMatch => {
                Modifier::REVERSED
            }
            _ => Modifier::empty(),
        }
    }
}

/// A theme: a style for each role it names, the syntax theme it pairs
/// with, and in an RGB theme the colours a session's palette draws as.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    name: String,
    syntax: String,
    palette: Option<Palette>,
    roles: BTreeMap<Role, Style>,
}

/// An RGB theme's `[terminal]` colours: what a session's 16 ANSI colours
/// and its default foreground and background draw as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    ansi: [Color; 16],
    foreground: Color,
    background: Color,
}

impl Palette {
    /// ANSI colour `index` (0–15) as the theme draws it.
    pub fn ansi(&self, index: u8) -> Option<Color> {
        self.ansi.get(usize::from(index)).copied()
    }
}

impl Theme {
    /// A theme with no roles yet, the ANSI syntax theme and no palette.
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), syntax: "ansi".into(), palette: None, roles: BTreeMap::new() }
    }

    /// The theme's name, as the `theme` setting gives it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The syntax theme's name, as [`syntax_theme`] takes it.
    pub fn syntax(&self) -> &str {
        &self.syntax
    }

    /// The `[terminal]` colours; none in `terminal`, which passes a
    /// session's colours through.
    pub fn palette(&self) -> Option<&Palette> {
        self.palette.as_ref()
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
    /// follows the terminal's palette (`themes/terminal.toml`).
    pub fn terminal() -> Self {
        built_in("terminal").expect("terminal is a built-in theme")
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

    /// The syntax theme highlighting draws with.
    pub fn syntax_theme(&self) -> &'static syntect::highlighting::Theme {
        syntax_theme(self.theme.syntax()).or_else(|| syntax_theme("ansi")).expect("two-face has the ANSI syntax theme")
    }

    /// The role's style: the theme's, or under `NO_COLOR` the modifiers
    /// `terminal` gives it and the role's own [`Role::mono`] ones, whatever
    /// the theme, so that every theme draws alike without colour.
    pub fn of(&self, role: Role) -> Style {
        static TERMINAL: LazyLock<Theme> = LazyLock::new(Theme::terminal);
        if self.color {
            self.theme.lookup(role).unwrap_or_default()
        } else {
            let style = TERMINAL.lookup(role).unwrap_or_default();
            Style::new().add_modifier(style.add_modifier | role.mono())
        }
    }

    /// Only the role's background: a control's ground under text styled
    /// by another role. A role drawn by reversing, as `terminal`'s
    /// `surface.selected` is, gives none.
    pub fn ground(&self, role: Role) -> Style {
        match self.of(role).bg {
            Some(bg) => Style::new().bg(bg),
            None => Style::new(),
        }
    }

    /// A background drawn by a lower half block over `ground`: its colour
    /// as the block's. None where the style has no colour of its own to
    /// draw, as when it reverses.
    pub fn lower_half(&self, fill: Style, ground: Role) -> Option<Style> {
        let colour = fill.bg.filter(|_| !fill.add_modifier.contains(Modifier::REVERSED))?;
        Some(Style::new().fg(colour).bg(self.of(ground).bg.unwrap_or_default()))
    }

    /// The role's colour as a fill under `text.on-accent`, as the accent
    /// fills an active tab: its foreground becomes the background. Where
    /// `text.on-accent` reverses (`terminal`, `NO_COLOR`), the role's
    /// foreground is reversed instead.
    pub fn filled(&self, role: Role) -> Style {
        let (fill, ink) = (self.of(role), self.of(Role::TextOnAccent));
        match (fill.fg, ink.fg) {
            (Some(fill), Some(ink)) => Style::new().fg(ink).bg(fill),
            (fill, _) => {
                let style = Style::new().add_modifier(ink.add_modifier | Modifier::REVERSED);
                match fill {
                    Some(fill) => style.fg(fill),
                    None => style,
                }
            }
        }
    }

    /// `ink`'s text on `ground`'s background, whatever text was there:
    /// a hovered row's look, so that muted or disabled text never sits on
    /// a hover colour of its own (`terminal` draws both bright black).
    pub fn on(&self, ground: Role, ink: Role) -> Style {
        let (ground, ink) = (self.of(ground), self.of(ink));
        let mut style = ground.add_modifier(ink.add_modifier);
        if self.color {
            style = style.fg(ink.fg.unwrap_or(Color::Reset));
        }
        style
    }

    /// A control's pressed look: its hover style with reversing toggled,
    /// so a pill held down shows its colours swapped in every theme.
    pub fn pressed(&self, role: Role) -> Style {
        let style = self.of(role);
        if style.add_modifier.contains(Modifier::REVERSED) {
            style.remove_modifier(Modifier::REVERSED)
        } else {
            style.add_modifier(Modifier::REVERSED)
        }
    }

    /// Whether cells can be blended: colour is drawn and `surface` has an
    /// RGB background to blend toward.
    fn blends(&self) -> Option<(u8, u8, u8)> {
        match self.of(Role::Surface).bg {
            Some(Color::Rgb(r, g, b)) if self.color => Some((r, g, b)),
            _ => None,
        }
    }

    /// Dims everything in `area` behind a menu, the palette or a dialog:
    /// each RGB colour blends [`BEHIND`] % toward `surface`'s background;
    /// a cell whose foreground is not RGB (16 colours, the terminal's
    /// default, `NO_COLOR`) is drawn `DIM` instead. Text is unchanged.
    pub fn dim_behind(&self, area: Rect, buf: &mut Buffer) {
        let area = area.intersection(buf.area);
        let toward = self.blends();
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &mut buf[(x, y)];
                match (toward, cell.fg) {
                    (Some(to), Color::Rgb(r, g, b)) => cell.fg = blend((r, g, b), to, BEHIND),
                    _ => cell.modifier.insert(Modifier::DIM),
                }
                if let (Some(to), Color::Rgb(r, g, b)) = (toward, cell.bg) {
                    cell.bg = blend((r, g, b), to, BEHIND);
                }
            }
        }
    }

    /// A raised surface's shadow over `area`: its RGB colours darkened
    /// [`SHADOW`] % toward black, its text kept. Where nothing blends the
    /// cells are already dimmed behind the overlay and stay so.
    pub fn shadow(&self, area: Rect, buf: &mut Buffer) {
        let area = area.intersection(buf.area);
        if self.blends().is_none() {
            return;
        }
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &mut buf[(x, y)];
                for color in [&mut cell.fg, &mut cell.bg] {
                    if let Color::Rgb(r, g, b) = *color {
                        *color = blend((r, g, b), (0, 0, 0), SHADOW);
                    }
                }
            }
        }
    }

    /// Clears `area` to the theme's `surface`, as an overlay starts.
    pub fn clear(&self, area: Rect, buf: &mut Buffer) {
        use ratatui::widgets::Widget;
        ratatui::widgets::Clear.render(area, buf);
        buf.set_style(area, self.of(Role::Surface));
    }

    /// A content style, such as a highlighted span's, on the role's
    /// background when it has none of its own: a Diff line's text on
    /// `diff.added`.
    pub fn under(&self, role: Role, style: Style) -> Style {
        let content = self.content(style);
        match (content.bg, self.of(role).bg) {
            (None, Some(bg)) => content.bg(bg),
            _ => content,
        }
    }

    /// A content style, such as a highlighted span's, as drawn: unchanged,
    /// or under `NO_COLOR` its modifiers only.
    pub fn content(&self, style: Style) -> Style {
        if self.color { style } else { Style::new().add_modifier(style.add_modifier) }
    }

    /// A session's run: its attributes, and its colours unless `NO_COLOR`.
    /// In a theme with a palette, ANSI colours 0–15 and the default
    /// foreground and background draw as the theme's `[terminal]` colours;
    /// colours 16–255 and RGB colours pass through. Without a palette
    /// (`terminal`) every colour passes through, and a run without one
    /// takes the terminal's default.
    pub fn session(&self, run: &Run) -> Style {
        let palette = self.theme.palette();
        let ink = |color: Option<Ink>, default: Option<Color>| match color {
            _ if !self.color => Color::Reset,
            Some(Ink::Index(index)) => palette.and_then(|palette| palette.ansi(index)).unwrap_or(Color::Indexed(index)),
            Some(Ink::Rgb(r, g, b)) => Color::Rgb(r, g, b),
            None => default.unwrap_or(Color::Reset),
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
        let (foreground, background) = (palette.map(|p| p.foreground), palette.map(|p| p.background));
        Style::new().fg(ink(run.fg, foreground)).bg(ink(run.bg, background)).add_modifier(modifier)
    }
}

/// How far, in percent, what is behind an overlay blends toward `surface`.
pub const BEHIND: u16 = 40;

/// How far, in percent, a raised surface's shadow darkens what it falls on.
pub const SHADOW: u16 = 35;

/// `from` moved `percent` % of the way to `to`.
fn blend(from: (u8, u8, u8), to: (u8, u8, u8), percent: u16) -> Color {
    let mix = |a: u8, b: u8| {
        let mixed = (u16::from(a) * (100 - percent) + u16::from(b) * percent + 50) / 100;
        u8::try_from(mixed).expect("a mix of two channels is a channel")
    };
    Color::Rgb(mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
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

/// The colours across the image check's picture, left to right.
const SAMPLE_STOPS: [[u32; 3]; 6] =
    [[230, 57, 70], [244, 162, 97], [233, 196, 106], [42, 157, 143], [69, 123, 230], [155, 93, 229]];

/// A pixel of the image check's picture, `(x, y)` in a `(width, height)`
/// image: bands of colour across, darker downwards, the same in every
/// theme, so that a terminal drawing it shows something unmistakable.
pub fn sample_pixel((x, y): (u32, u32), (width, height): (u32, u32)) -> image::Rgb<u8> {
    let segments = u32::try_from(SAMPLE_STOPS.len() - 1).expect("a few stops");
    // Where `x` falls between two stops, in 256ths.
    let at = x.min(width) * segments * 256 / width.max(1);
    let stop = usize::try_from(at / 256).unwrap_or(0).min(SAMPLE_STOPS.len() - 1);
    let part = at % 256;
    let (from, to) = (SAMPLE_STOPS[stop], SAMPLE_STOPS[(stop + 1).min(SAMPLE_STOPS.len() - 1)]);
    let shade = 256 - y.min(height) * 128 / height.max(1);
    image::Rgb(std::array::from_fn(|channel| {
        let mixed = (from[channel] * (256 - part) + to[channel] * part) / 256;
        u8::try_from(mixed * shade / 256).unwrap_or(u8::MAX)
    }))
}

mod themes;

pub use themes::{Catalogue, Listed, Overrides, Problem, built_in, default_name, names, setting_name, syntax_theme};

#[cfg(test)]
mod tests;
