//! Box-drawing and block-element characters drawn as quads.
//!
//! Font glyphs for these rarely fill a cell whose height includes extra
//! leading, so borders drawn by TUIs and agent CLIs (`╭─╮ │ ╰─╯`) show gaps
//! between rows. Drawing them from the cell geometry makes lines meet
//! exactly, at any line height.

use gpui_kit::{
    BorderStyle, Bounds, Corners, Edges, Hsla, PaintQuad, Pixels, fill, point, px, quad, transparent_black,
};

/// Line weight of one arm of a box-drawing character.
#[derive(Clone, Copy, PartialEq, Eq)]
enum W {
    None,
    Light,
    Heavy,
    Double,
}

/// Whether `c` is drawn here instead of by the font.
pub fn is_custom(c: char) -> bool {
    arms(c).is_some() || rounded(c).is_some() || matches!(c as u32, 0x2580..=0x259F)
}

/// Quads for `c` in `cell`, or empty if it is not a custom glyph.
pub fn quads(c: char, cell: Bounds<Pixels>, color: Hsla, out: &mut Vec<PaintQuad>) {
    let light = px(1.);
    let heavy = px(2.);
    // Snap the center to half pixels so 1px lines stay crisp at 2x.
    let snap = |v: Pixels| px((f32::from(v) * 2.).round() / 2.);
    let cx = snap(cell.origin.x + cell.size.width / 2.);
    let cy = snap(cell.origin.y + cell.size.height / 2.);
    let (left, right, top, bottom) = (cell.left(), cell.right(), cell.top(), cell.bottom());

    if let Some([l, r, u, d]) = arms(c) {
        let horiz = |out: &mut Vec<PaintQuad>, x0: Pixels, x1: Pixels, w: W| match w {
            W::None => {}
            W::Light | W::Heavy => {
                let t = if w == W::Heavy { heavy } else { light };
                out.push(fill(Bounds::from_corners(point(x0, cy - t / 2.), point(x1, cy + t / 2.)), color));
            }
            W::Double => {
                for dy in [px(-1.5), px(1.5)] {
                    out.push(fill(
                        Bounds::from_corners(point(x0, cy + dy - light / 2.), point(x1, cy + dy + light / 2.)),
                        color,
                    ));
                }
            }
        };
        let vert = |out: &mut Vec<PaintQuad>, y0: Pixels, y1: Pixels, w: W| match w {
            W::None => {}
            W::Light | W::Heavy => {
                let t = if w == W::Heavy { heavy } else { light };
                out.push(fill(Bounds::from_corners(point(cx - t / 2., y0), point(cx + t / 2., y1)), color));
            }
            W::Double => {
                for dx in [px(-1.5), px(1.5)] {
                    out.push(fill(
                        Bounds::from_corners(point(cx + dx - light / 2., y0), point(cx + dx + light / 2., y1)),
                        color,
                    ));
                }
            }
        };
        // Arms overlap the center by half a stroke so joints are solid.
        let reach = heavy;
        horiz(out, left, cx + reach / 2., l);
        horiz(out, cx - reach / 2., right, r);
        vert(out, top, cy + reach / 2., u);
        vert(out, cy - reach / 2., bottom, d);
        return;
    }

    if let Some(corner) = rounded(c) {
        let t = light;
        let radius = (cell.size.width.min(cell.size.height)) / 2.;
        let (bounds, radii, edges) = match corner {
            // ╭ arms right and down.
            Corner::TopLeft => (
                Bounds::from_corners(point(cx - t / 2., cy - t / 2.), point(right, bottom)),
                Corners { top_left: radius, ..Default::default() },
                Edges { top: t, left: t, ..Default::default() },
            ),
            // ╮ arms left and down.
            Corner::TopRight => (
                Bounds::from_corners(point(left, cy - t / 2.), point(cx + t / 2., bottom)),
                Corners { top_right: radius, ..Default::default() },
                Edges { top: t, right: t, ..Default::default() },
            ),
            // ╯ arms left and up.
            Corner::BottomRight => (
                Bounds::from_corners(point(left, top), point(cx + t / 2., cy + t / 2.)),
                Corners { bottom_right: radius, ..Default::default() },
                Edges { bottom: t, right: t, ..Default::default() },
            ),
            // ╰ arms right and up.
            Corner::BottomLeft => (
                Bounds::from_corners(point(cx - t / 2., top), point(right, cy + t / 2.)),
                Corners { bottom_left: radius, ..Default::default() },
                Edges { bottom: t, left: t, ..Default::default() },
            ),
        };
        out.push(quad(bounds, radii, transparent_black(), edges, color, BorderStyle::Solid));
        return;
    }

    let (w, h) = (cell.size.width, cell.size.height);
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Bounds::from_corners(point(left + w * x0, top + h * y0), point(left + w * x1, top + h * y1))
    };
    let code = c as u32;
    match code {
        // ▀ upper half, ▔ upper eighth.
        0x2580 => out.push(fill(rect(0., 0., 1., 0.5), color)),
        0x2594 => out.push(fill(rect(0., 0., 1., 0.125), color)),
        // ▁..█ lower eighths.
        0x2581..=0x2588 => {
            let f = (code - 0x2580) as f32 / 8.;
            out.push(fill(rect(0., 1. - f, 1., 1.), color));
        }
        // ▉..▏ left eighths (7/8 down to 1/8).
        0x2589..=0x258F => {
            let f = (8 - (code - 0x2588)) as f32 / 8.;
            out.push(fill(rect(0., 0., f, 1.), color));
        }
        // ▐ right half, ▕ right eighth.
        0x2590 => out.push(fill(rect(0.5, 0., 1., 1.), color)),
        0x2595 => out.push(fill(rect(0.875, 0., 1., 1.), color)),
        // ░ ▒ ▓ shades.
        0x2591..=0x2593 => {
            let a = (code - 0x2590) as f32 * 0.25;
            out.push(fill(rect(0., 0., 1., 1.), Hsla { a: color.a * a, ..color }));
        }
        // Quadrants ▖..▟: bits are upper-left, upper-right, lower-left, lower-right.
        0x2596..=0x259F => {
            let bits: u8 = match code {
                0x2596 => 0b0010,
                0x2597 => 0b0001,
                0x2598 => 0b1000,
                0x2599 => 0b1011,
                0x259A => 0b1001,
                0x259B => 0b1110,
                0x259C => 0b1101,
                0x259D => 0b0100,
                0x259E => 0b0110,
                _ => 0b0111,
            };
            let parts = [(0b1000, 0., 0.), (0b0100, 0.5, 0.), (0b0010, 0., 0.5), (0b0001, 0.5, 0.5)];
            for (bit, x, y) in parts {
                if bits & bit != 0 {
                    out.push(fill(rect(x, y, x + 0.5, y + 0.5), color));
                }
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
enum Corner {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
}

fn rounded(c: char) -> Option<Corner> {
    Some(match c {
        '╭' => Corner::TopLeft,
        '╮' => Corner::TopRight,
        '╯' => Corner::BottomRight,
        '╰' => Corner::BottomLeft,
        _ => return None,
    })
}

/// Arms (left, right, up, down) of the solid box-drawing characters.
fn arms(c: char) -> Option<[W; 4]> {
    use W::{Double as D, Heavy as H, Light as L, None as N};
    Some(match c {
        '─' => [L, L, N, N],
        '━' => [H, H, N, N],
        '│' => [N, N, L, L],
        '┃' => [N, N, H, H],
        '┌' => [N, L, N, L],
        '┏' => [N, H, N, H],
        '┐' => [L, N, N, L],
        '┓' => [H, N, N, H],
        '└' => [N, L, L, N],
        '┗' => [N, H, H, N],
        '┘' => [L, N, L, N],
        '┛' => [H, N, H, N],
        '├' => [N, L, L, L],
        '┣' => [N, H, H, H],
        '┤' => [L, N, L, L],
        '┫' => [H, N, H, H],
        '┬' => [L, L, N, L],
        '┳' => [H, H, N, H],
        '┴' => [L, L, L, N],
        '┻' => [H, H, H, N],
        '┼' => [L, L, L, L],
        '╋' => [H, H, H, H],
        '═' => [D, D, N, N],
        '║' => [N, N, D, D],
        '╔' => [N, D, N, D],
        '╗' => [D, N, N, D],
        '╚' => [N, D, D, N],
        '╝' => [D, N, D, N],
        '╠' => [N, D, D, D],
        '╣' => [D, N, D, D],
        '╦' => [D, D, N, D],
        '╩' => [D, D, D, N],
        '╬' => [D, D, D, D],
        '╴' => [L, N, N, N],
        '╵' => [N, N, L, N],
        '╶' => [N, L, N, N],
        '╷' => [N, N, N, L],
        '╸' => [H, N, N, N],
        '╹' => [N, N, H, N],
        '╺' => [N, H, N, N],
        '╻' => [N, N, N, H],
        _ => return None,
    })
}
