//! The one place `scry` turns floating-point sizes into pixel counts: an
//! SVG's size is a float, and rasterizing it needs whole pixels.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "Rust converts between floats and integers only with `as`; each value here is checked finite and clamped first"
)]

/// The largest raster side Scry makes, in pixels.
pub const MAX_SIDE: u32 = 4096;

/// A float rounded up to whole pixels, at least 1 and at most [`MAX_SIDE`];
/// `None` when it is not a finite positive number.
pub fn whole(value: f32) -> Option<u32> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let clamped = value.ceil().min(MAX_SIDE as f32);
    Some((clamped as u32).max(1))
}

/// The scale that fits a `width`×`height` SVG into `max_width`×`max_height`
/// pixels, never enlarging past `enlarge` times, and the raster's size.
pub fn fit_svg(width: f32, height: f32, max_width: u32, max_height: u32, enlarge: f32) -> Option<(f32, u32, u32)> {
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }
    let scale = (max_width as f32 / width).min(max_height as f32 / height).min(enlarge);
    Some((scale, whole(width * scale)?, whole(height * scale)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_up_and_stay_bounded() {
        assert_eq!(whole(1.2), Some(2));
        assert_eq!(whole(0.01), Some(1));
        assert_eq!(whole(1e9), Some(MAX_SIDE));
        assert_eq!(whole(f32::NAN), None);
        assert_eq!(whole(-3.0), None);
        assert_eq!(fit_svg(240.0, 120.0, 480, 480, 4.0), Some((2.0, 480, 240)));
        assert_eq!(fit_svg(240.0, 120.0, 120, 600, 4.0), Some((0.5, 120, 60)));
        assert_eq!(fit_svg(10.0, 10.0, 1000, 1000, 2.0), Some((2.0, 20, 20)), "enlarging is capped");
        assert_eq!(fit_svg(0.0, 10.0, 100, 100, 1.0), None);
    }
}
