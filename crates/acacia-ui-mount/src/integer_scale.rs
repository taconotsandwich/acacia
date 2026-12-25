//! Whole-number physical-pixel scaling for screen-space [`UICanvas`](crate::UICanvas)
//! instances using [`CanvasScaleMode::ScaleWithScreenSize`](crate::CanvasScaleMode::ScaleWithScreenSize).

use std::num::NonZeroU32;

use crate::canvas::CanvasScreenMatchMode;

/// Relative `f64` guard absorbing 1-2 `f64` ULPs of `ln`/`exp` rounding on
/// exact rational geometric-mean powers (such as `4^0.5 * 9^0.5 = 6`) while
/// remaining six orders of magnitude below one `f32` ULP (`~1.19e-7`), so any
/// `f32` ratio strictly below an integer still floors down.
const LOG_BLEND_ROUNDING_GUARD: f64 = 1.0e-13;

/// Smallest positive pixel scale factor accepted before falling back to `1.0`
/// or clamping, matching `WindowState` and `UIScreenCameraAuthoringTarget`.
const MIN_PIXEL_SCALE: f64 = 0.0001;

/// Resolved whole-number physical-pixel scale and CSS layout box for a
/// screen-space canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntegerCanvasScale {
    /// Whole physical target pixels per CSS layout pixel (`>= 1`).
    pub factor: NonZeroU32,
    /// Target surface extent in whole physical pixels (`>= 1.0` on each axis).
    pub physical_size: [f32; 2],
    /// Canvas layout viewport `(width, height)` in CSS layout pixels
    /// (`physical_size / factor`, `>= 1.0` on each axis).
    pub layout_size: (f32, f32),
}

impl IntegerCanvasScale {
    /// Whole physical target pixels per CSS layout pixel (`>= 1`).
    pub const fn scale_factor(self) -> u32 {
        self.factor.get()
    }
}

fn sanitize_extent(value: f32) -> f64 {
    if value.is_finite() {
        f64::from(value).max(1.0)
    } else {
        1.0
    }
}

fn sanitize_pixel_scale(scale: f32) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        f64::from(scale).max(MIN_PIXEL_SCALE)
    } else {
        1.0
    }
}

/// Resolve the whole-number physical-pixel scale factor and CSS layout size
/// for a `ScaleWithScreenSize` canvas drawn onto a logical target viewport of
/// `(viewport_width, viewport_height)` at `pixel_scale` physical pixels per
/// logical viewport unit.
///
/// Quantizing in physical target pixels rather than logical window units keeps
/// every CSS layout pixel mapped to an exact `k x k` block of physical pixels
/// across standard (`1.0x`) and fractional HiDPI (`1.25x`, `1.5x`, `1.75x`,
/// `2.0x`) displays alike. Targets smaller than `reference_resolution` clamp
/// `factor` to `1` (`1:1` physical pixels), and extreme sliver aspect ratios
/// cap `factor` at `min(physical_width, physical_height)` so both axes always
/// share the same square integer pixel scale without per-axis clamping.
pub fn resolve_integer_canvas_scale(
    viewport_width: f32,
    viewport_height: f32,
    pixel_scale: f32,
    reference_resolution: [f32; 2],
    screen_match_mode: CanvasScreenMatchMode,
    match_width_or_height: f32,
) -> IntegerCanvasScale {
    let vw = sanitize_extent(viewport_width);
    let vh = sanitize_extent(viewport_height);
    let ps = sanitize_pixel_scale(pixel_scale);
    let physical_width = (vw * ps).round().clamp(1.0, f64::from(u32::MAX));
    let physical_height = (vh * ps).round().clamp(1.0, f64::from(u32::MAX));

    let rw = sanitize_extent(reference_resolution[0]);
    let rh = sanitize_extent(reference_resolution[1]);
    let width_scale = physical_width / rw;
    let height_scale = physical_height / rh;
    let max_scale = (physical_width.min(physical_height) as u32).max(1);

    let raw_factor = match screen_match_mode {
        CanvasScreenMatchMode::Expand => width_scale.min(height_scale).floor(),
        CanvasScreenMatchMode::Shrink => width_scale.max(height_scale).ceil(),
        CanvasScreenMatchMode::MatchWidthOrHeight => {
            let match_height = if match_width_or_height.is_finite() {
                f64::from(match_width_or_height).clamp(0.0, 1.0)
            } else {
                0.5
            };
            if match_height <= 0.0 || (width_scale - height_scale).abs() == 0.0 {
                width_scale.floor()
            } else if match_height >= 1.0 {
                height_scale.floor()
            } else {
                let blended = ((1.0 - match_height) * width_scale.ln() + match_height * height_scale.ln()).exp();
                (blended * (1.0 + LOG_BLEND_ROUNDING_GUARD)).floor()
            }
        }
    };

    let factor_u32 = if raw_factor >= 1.0 {
        (raw_factor.min(f64::from(max_scale)) as u32).max(1)
    } else {
        1
    };
    let factor = NonZeroU32::new(factor_u32).expect("clamped to at least 1");
    let scale = f64::from(factor.get());
    let layout_width = (physical_width / scale) as f32;
    let layout_height = (physical_height / scale) as f32;

    IntegerCanvasScale {
        factor,
        physical_size: [physical_width as f32, physical_height as f32],
        layout_size: (layout_width, layout_height),
    }
}

#[cfg(test)]
#[path = "tests/integer_scale.rs"]
mod tests;
