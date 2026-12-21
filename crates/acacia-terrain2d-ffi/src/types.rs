use std::mem::MaybeUninit;

use acacia_ffi_abi::copy_exact;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_terrain::terrain2d::{ShapePoint, ShapeTangentMode};
use glam::Vec2;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FfiShapePoint {
    pub position_x: f32,
    pub position_y: f32,
    pub left_tangent_x: f32,
    pub left_tangent_y: f32,
    pub right_tangent_x: f32,
    pub right_tangent_y: f32,
    pub height: f32,
    pub sprite_variant: i32,
    pub mode: u8,
    pub corner: u8,
    pub reserved0: u8,
    pub reserved1: u8,
}

impl TryFrom<FfiShapePoint> for ShapePoint {
    type Error = StatusCode;

    fn try_from(value: FfiShapePoint) -> Result<Self, StatusCode> {
        let mode = match value.mode {
            0 => ShapeTangentMode::Linear,
            1 => ShapeTangentMode::Continuous,
            2 => ShapeTangentMode::Broken,
            _ => return Err(invalid("invalid shape tangent mode")),
        };
        if value.corner > 1 {
            return Err(invalid("shape corner must be zero or one"));
        }
        let point = Self {
            position: Vec2::new(value.position_x, value.position_y),
            left_tangent: Vec2::new(value.left_tangent_x, value.left_tangent_y),
            right_tangent: Vec2::new(value.right_tangent_x, value.right_tangent_y),
            mode,
            height: value.height,
            sprite_variant: value.sprite_variant,
            corner: value.corner != 0,
        };
        acacia_terrain::engine::terrain2d::validate_shape_point(&point).map_err(|error| invalid(error.to_string()))?;
        Ok(point)
    }
}

impl From<ShapePoint> for FfiShapePoint {
    fn from(point: ShapePoint) -> Self {
        Self {
            position_x: point.position.x,
            position_y: point.position.y,
            left_tangent_x: point.left_tangent.x,
            left_tangent_y: point.left_tangent.y,
            right_tangent_x: point.right_tangent.x,
            right_tangent_y: point.right_tangent.y,
            height: point.height,
            sprite_variant: point.sprite_variant,
            mode: point.mode as u8,
            corner: u8::from(point.corner),
            reserved0: 0,
            reserved1: 0,
        }
    }
}

pub(super) fn invalid(message: impl AsRef<str>) -> StatusCode {
    set_last_error(message.as_ref());
    StatusCode::InvalidArgument
}

/// Validates borrowed C# shape points into engine points.
pub(super) fn shape_points(points: &[FfiShapePoint]) -> Result<Vec<ShapePoint>, StatusCode> {
    points.iter().copied().map(ShapePoint::try_from).collect()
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
