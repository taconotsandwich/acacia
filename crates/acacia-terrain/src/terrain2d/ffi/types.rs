use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use glam::Vec2;

use super::super::{ShapePoint, ShapeTangentMode};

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
        point
            .validate()
            .map_err(|error| invalid(error.to_string()))?;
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

pub(super) unsafe fn read_points(
    pointer: *const FfiShapePoint,
    count: i32,
) -> Result<Vec<ShapePoint>, StatusCode> {
    if count < 0
        || (count > 0 && pointer.is_null())
        || count as usize > isize::MAX as usize / std::mem::size_of::<FfiShapePoint>()
    {
        return Err(invalid(
            "shape points require a nonnegative count and readable storage",
        ));
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    unsafe { std::slice::from_raw_parts(pointer, count as usize) }
        .iter()
        .copied()
        .map(ShapePoint::try_from)
        .collect()
}

pub(super) unsafe fn copy_outline(outline: &[Vec2], output: *mut f32, capacity: i32) -> i32 {
    if capacity < 0 {
        return -1;
    }
    let Ok(count) = i32::try_from(outline.len()) else {
        return -1;
    };
    if !output.is_null() && capacity >= count {
        for (index, point) in outline.iter().enumerate() {
            unsafe {
                *output.add(index * 2) = point.x;
                *output.add(index * 2 + 1) = point.y;
            }
        }
    }
    count
}
