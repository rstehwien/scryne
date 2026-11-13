//! Conversions from pixel floats to grid and colour integers, and from grid
//! counts to alacritty's line index.
//!
//! Rust converts a float to an integer only with `as`, which saturates at the
//! integer type's bounds and maps NaN to 0: the conversion pixels want. This
//! module is the one place that casts a float to an integer, so the cast lints
//! stay on everywhere else.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a float-to-integer `as` saturates and maps NaN to 0, which is the conversion wanted here"
)]

/// `value` as a count or index: 0 when negative or NaN, rounded toward zero.
pub fn to_usize(value: f32) -> usize {
    value as usize
}

/// `value` as a colour channel or byte: clamped to 0..=255, rounded toward zero.
pub fn to_u8(value: f32) -> u8 {
    value as u8
}

/// `value` clamped to `u16`, rounded toward zero.
pub fn to_u16(value: f32) -> u16 {
    value as u16
}

/// `value` clamped to `i32`, rounded toward zero.
pub fn to_i32(value: f32) -> i32 {
    value as i32
}

/// `value` clamped to `i64`, rounded toward zero.
pub fn to_i64(value: f32) -> i64 {
    value as i64
}

/// `value` as the nearest `f32`, which is what GPUI's pixels hold.
pub fn to_f32(value: f64) -> f32 {
    value as f32
}

/// A count of grid lines as alacritty's `Line` index type.
pub fn line(lines: usize) -> i32 {
    i32::try_from(lines).expect("alacritty indexes grid lines with i32")
}
