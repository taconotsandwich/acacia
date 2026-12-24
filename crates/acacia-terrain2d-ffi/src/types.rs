use std::mem::MaybeUninit;

use acacia_ffi_abi::copy_exact;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_ffi::ffi::spline::{FfiSplinePoint2D, read_spline2d};
use acacia_terrain::terrain2d::ShapePointStyle;
use glam::Vec2;

/// The wire form of a [`ShapePointStyle`]: `corner` is zero or one, and the padding
/// is written as zero.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FfiShapePointStyle {
    pub height: f32,
    pub sprite_variant: i32,
    pub corner: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

impl FfiShapePointStyle {
    /// The style this wire value carries; refused with the last error set when the
    /// corner flag is not zero or one or the height is not finite and non-negative.
    pub fn decode(self) -> Result<ShapePointStyle, StatusCode> {
        if self.corner > 1 {
            return Err(invalid("shape corner must be zero or one"));
        }
        let style = ShapePointStyle {
            height: self.height,
            sprite_variant: self.sprite_variant,
            corner: self.corner != 0,
        };
        acacia_terrain::engine::terrain2d::validate_shape_point_style(&style)
            .map_err(|error| invalid(error.to_string()))?;
        Ok(style)
    }

    /// The wire value of `style`.
    pub fn encode(style: &ShapePointStyle) -> Self {
        Self {
            height: style.height,
            sprite_variant: style.sprite_variant,
            corner: u8::from(style.corner),
            ..Self::default()
        }
    }
}

pub(super) fn invalid(message: impl AsRef<str>) -> StatusCode {
    set_last_error(message.as_ref());
    StatusCode::InvalidArgument
}

/// Refuses a closed flag other than zero or one.
pub(super) fn closed_flag(closed: u8) -> Result<u8, StatusCode> {
    if closed > 1 {
        Err(invalid("closed must be zero or one"))
    } else {
        Ok(closed)
    }
}

/// The spline through `count` borrowed wire points, refusing a closed flag other than
/// zero or one.
///
/// # Safety
/// `points` addresses `count` readable values when `count > 0`.
pub(super) unsafe fn spline(
    points: *const FfiSplinePoint2D,
    count: u32,
    closed: u8,
) -> Result<acacia_spline::Spline2D, StatusCode> {
    let closed = closed_flag(closed)?;
    // SAFETY: forwarded caller contract.
    unsafe { read_spline2d(points, count, closed) }
}

/// The `count` borrowed wire styles, validated.
///
/// # Safety
/// `styles` addresses `count` readable values when `count > 0`.
pub(super) unsafe fn point_styles(
    styles: *const FfiShapePointStyle,
    count: u32,
) -> Result<acacia_spline::SplineData<ShapePointStyle>, StatusCode> {
    // SAFETY: forwarded caller contract.
    let raw = unsafe { acacia_ffi_abi::slice(styles, count) }
        .map_err(|error| acacia_scripting_core::report("styles", error))?;
    raw.iter()
        .map(|style| style.decode())
        .collect::<Result<Vec<_>, _>>()
        .map(acacia_spline::SplineData::new)
}

/// Writes `outline` as packed (x, y) pairs when all of it fits in `output`,
/// and returns the required vector count, or -1 when it exceeds `i32`.
pub(super) fn copy_outline(outline: &[Vec2], output: &mut [MaybeUninit<[f32; 2]>]) -> i32 {
    let Ok(count) = i32::try_from(outline.len()) else {
        return -1;
    };
    let xy: Vec<[f32; 2]> = outline.iter().map(|point| point.to_array()).collect();
    let _ = copy_exact(output, &xy);
    count
}
