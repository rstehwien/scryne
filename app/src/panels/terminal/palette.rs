//! Terminal colors derived from the active GPUI Kit theme.
//!
//! The 16 ANSI colors take their hues from the theme's named colors and get
//! their lightness clamped into a band that stays readable on the theme's
//! background (lighter bands for dark themes, darker for light ones), so
//! `ls --color` output matches the rest of the window instead of looking
//! pasted in from xterm.

use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color, NamedColor, Rgb},
};
use gpui_kit::component::Theme;
use gpui_kit::{Hsla, Rgba};

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub foreground: Hsla,
    pub background: Hsla,
    pub cursor: Hsla,
    /// Text drawn on top of a filled block cursor.
    pub cursor_text: Hsla,
    pub selection: Hsla,
    pub ansi: [Hsla; 16],
}

impl Palette {
    pub fn from_theme(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let fg = opaque(theme.foreground);
        let bg = opaque(theme.background);
        let hue = |c: Hsla, fallback_h: f32, bright: bool| {
            let base = if c.s < 0.12 { Hsla { h: fallback_h, s: 0.65, l: 0.55, a: 1.0 } } else { c };
            tune(base, dark, bright)
        };
        let red = theme.red;
        let green = theme.green;
        let yellow = theme.yellow;
        let blue = theme.blue;
        let magenta = theme.magenta;
        let cyan = theme.cyan;
        let (black, white, bright_black, bright_white) = if dark {
            (mix(bg, fg, 0.22), mix(fg, bg, 0.18), mix(fg, bg, 0.48), fg)
        } else {
            (mix(fg, bg, 0.08), mix(fg, bg, 0.52), mix(fg, bg, 0.42), mix(fg, bg, 0.64))
        };
        let ansi = [
            black,
            hue(red, 0.0, false),
            hue(green, 0.36, false),
            hue(yellow, 0.12, false),
            hue(blue, 0.6, false),
            hue(magenta, 0.83, false),
            hue(cyan, 0.5, false),
            white,
            bright_black,
            hue(red, 0.0, true),
            hue(green, 0.36, true),
            hue(yellow, 0.12, true),
            hue(blue, 0.6, true),
            hue(magenta, 0.83, true),
            hue(cyan, 0.5, true),
            bright_white,
        ];
        let cursor = if theme.caret.a > 0.1 { opaque(theme.caret) } else { fg };
        let selection = Hsla { a: if dark { 0.38 } else { 0.28 }, ..opaque(theme.selection) };
        Self { foreground: fg, background: bg, cursor, cursor_text: bg, selection, ansi }
    }

    /// Resolve a cell color, honoring colors the program redefined (OSC 4/10/11).
    pub fn resolve(&self, color: Color, overrides: &Colors) -> Hsla {
        match color {
            Color::Spec(rgb) => rgb_to_hsla(rgb),
            Color::Indexed(i) => match overrides[i as usize] {
                Some(rgb) => rgb_to_hsla(rgb),
                None => self.indexed(i),
            },
            Color::Named(name) => {
                if let Some(rgb) = overrides[name] {
                    return rgb_to_hsla(rgb);
                }
                self.named(name)
            }
        }
    }

    fn named(&self, name: NamedColor) -> Hsla {
        use NamedColor::{
            Background, BrightForeground, Cursor, DimBlack, DimBlue, DimCyan, DimForeground, DimGreen, DimMagenta,
            DimRed, DimWhite, DimYellow, Foreground,
        };
        match name {
            Foreground | BrightForeground => self.foreground,
            Background => self.background,
            Cursor => self.cursor,
            DimForeground => self.dim(self.foreground),
            DimBlack | DimRed | DimGreen | DimYellow | DimBlue | DimMagenta | DimCyan | DimWhite => {
                let ix = name as usize - DimBlack as usize;
                self.dim(self.ansi[ix])
            }
            other => self.ansi[(other as usize).min(15)],
        }
    }

    /// xterm 256-color table: 16 themed colors, a 6x6x6 cube, 24 grays.
    pub fn indexed(&self, i: u8) -> Hsla {
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let i = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                rgb_to_hsla(Rgb { r: level(i / 36), g: level((i / 6) % 6), b: level(i % 6) })
            }
            232..=255 => {
                let v = 8 + (i - 232) * 10;
                rgb_to_hsla(Rgb { r: v, g: v, b: v })
            }
        }
    }

    /// Faint text (SGR 2): pulled toward the background rather than made
    /// transparent, so overlapping glyph edges stay crisp.
    pub fn dim(&self, c: Hsla) -> Hsla {
        mix(c, self.background, 0.4)
    }

    /// The full alacritty color table, for answering OSC color queries.
    pub fn rgb_table(&self) -> [Rgb; 269] {
        let mut table = [Rgb { r: 0, g: 0, b: 0 }; 269];
        for (i, slot) in table.iter_mut().enumerate().take(256) {
            *slot = hsla_to_rgb(self.indexed(u8::try_from(i).expect("the first 256 entries")));
        }
        table[NamedColor::Foreground as usize] = hsla_to_rgb(self.foreground);
        table[NamedColor::Background as usize] = hsla_to_rgb(self.background);
        table[NamedColor::Cursor as usize] = hsla_to_rgb(self.cursor);
        for i in 0..8 {
            table[NamedColor::DimBlack as usize + i] = hsla_to_rgb(self.dim(self.ansi[i]));
        }
        table[NamedColor::BrightForeground as usize] = hsla_to_rgb(self.foreground);
        table[NamedColor::DimForeground as usize] = hsla_to_rgb(self.dim(self.foreground));
        table
    }
}

fn tune(c: Hsla, dark: bool, bright: bool) -> Hsla {
    let (lo, hi) = match (dark, bright) {
        (true, false) => (0.60, 0.68),
        (true, true) => (0.72, 0.80),
        (false, false) => (0.34, 0.42),
        (false, true) => (0.44, 0.52),
    };
    Hsla { h: c.h, s: c.s.clamp(0.45, 0.80), l: c.l.clamp(lo, hi), a: 1.0 }
}

fn opaque(c: Hsla) -> Hsla {
    Hsla { a: 1.0, ..c }
}

/// Linear mix in sRGB: `t = 0` is `a`, `t = 1` is `b`.
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: 1.0 }.into()
}

pub fn rgb_to_hsla(c: Rgb) -> Hsla {
    Rgba { r: f32::from(c.r) / 255.0, g: f32::from(c.g) / 255.0, b: f32::from(c.b) / 255.0, a: 1.0 }.into()
}

fn hsla_to_rgb(c: Hsla) -> Rgb {
    let c = c.to_rgb();
    let u = |v: f32| crate::convert::to_u8((v.clamp(0.0, 1.0) * 255.0).round());
    Rgb { r: u(c.r), g: u(c.g), b: u(c.b) }
}
