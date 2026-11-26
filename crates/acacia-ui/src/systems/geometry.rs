//! The geometry paint and the pointer share: the shape a box is clipped to,
//! the boxes a background fills, where an image sits in its box and how
//! opaque it is there, and the one boundary where authored colours become
//! linear.
//!
//! Paint draws with these answers and hit testing reaches with them, so a box
//! is hit exactly where it is drawn.

use acacia_ui_style::{Color, LengthPercentage};

pub(crate) mod boxes;
pub(crate) mod clip_path;
pub(crate) mod coverage;
pub(crate) mod image_values;

// Computed styles and the public style ABI keep authored sRGB values. Paint
// instances and sampled images meet in linear RGB at this boundary.
pub(crate) fn linear_rgba(color: Color, opacity: f32) -> [f32; 4] {
    acacia_ui_paint::srgb_to_linear([color.r, color.g, color.b, color.a * opacity])
}

pub(crate) fn resolve_lp(lp: &LengthPercentage, reference: f32) -> f32 {
    match lp {
        LengthPercentage::Px(px) => *px,
        LengthPercentage::Percent(pct) => reference * pct / 100.0,
    }
}
