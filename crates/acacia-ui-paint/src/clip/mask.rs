use crate::clip::ClipShape;

const IDENTITY_MATRIX: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, //
];

/// One clip shape; polygon vertices live in the frame's shared storage buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UIClipMaskUniform {
    pub rect: [f32; 4],
    pub shape_rect: [f32; 4],
    pub radii_x: [f32; 4],
    pub radii_y: [f32; 4],
    pub inverse: [f32; 16],
    /// Kind, polygon vertex count, even-odd flag, first vertex.
    pub params: [u32; 4],
}

impl UIClipMaskUniform {
    pub fn of(shape: &ClipShape, point_offset: u32) -> Option<Self> {
        let mut mask = Self {
            rect: [0.0; 4],
            shape_rect: [0.0; 4],
            radii_x: [0.0; 4],
            radii_y: [0.0; 4],
            inverse: IDENTITY_MATRIX,
            params: [0; 4],
        };
        match shape {
            ClipShape::Everything | ClipShape::Rect(_) => return None,
            ClipShape::Transformed {
                shape: inner,
                inverse,
                bounds,
                ..
            } => {
                if !fill_shape_fields(inner, point_offset, &mut mask) {
                    return None;
                }
                mask.rect = *bounds;
                mask.inverse = *inverse;
            }
            other => {
                if !fill_shape_fields(other, point_offset, &mut mask) {
                    return None;
                }
                mask.rect = mask.shape_rect;
            }
        }
        Some(mask)
    }
}

fn fill_shape_fields(shape: &ClipShape, point_offset: u32, mask: &mut UIClipMaskUniform) -> bool {
    match shape {
        ClipShape::Everything => return false,
        ClipShape::Rect(rect) => {
            mask.shape_rect = *rect;
            mask.params[0] = 0;
        }
        ClipShape::RoundedRect { rect, radii } => {
            mask.shape_rect = *rect;
            mask.radii_x = radii.map(|radius| radius[0]);
            mask.radii_y = radii.map(|radius| radius[1]);
            mask.params[0] = 1;
        }
        ClipShape::Ellipse { center, radii } => {
            mask.shape_rect = [
                center[0] - radii[0],
                center[1] - radii[1],
                radii[0] * 2.0,
                radii[1] * 2.0,
            ];
            mask.radii_x[0] = radii[0];
            mask.radii_y[0] = radii[1];
            mask.params[0] = 2;
        }
        ClipShape::Polygon { points, even_odd } => {
            if points.len() < 3 {
                return false;
            }
            let [mut left, mut top, mut right, mut bottom] =
                [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
            for &[x, y] in points {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
            mask.shape_rect = [left, top, right - left, bottom - top];
            mask.params = [3, points.len() as u32, u32::from(*even_odd), point_offset];
        }
        ClipShape::Transformed { shape: inner, .. } => {
            return fill_shape_fields(inner, point_offset, mask);
        }
    }
    true
}

pub fn is_maskable(shape: &ClipShape) -> bool {
    match shape {
        ClipShape::Everything | ClipShape::Rect(_) => false,
        ClipShape::RoundedRect { .. } | ClipShape::Ellipse { .. } => true,
        ClipShape::Polygon { points, .. } => points.len() >= 3,
        ClipShape::Transformed { shape: inner, .. } => match inner.as_ref() {
            ClipShape::Everything => false,
            ClipShape::Polygon { points, .. } => points.len() >= 3,
            ClipShape::Rect(_)
            | ClipShape::RoundedRect { .. }
            | ClipShape::Ellipse { .. }
            | ClipShape::Transformed { .. } => true,
        },
    }
}
