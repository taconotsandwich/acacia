use crate::clip::ClipShape;

/// One clip shape; polygon vertices live in the frame's shared storage buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiClipMaskUniform {
    pub rect: [f32; 4],
    pub radii_x: [f32; 4],
    pub radii_y: [f32; 4],
    /// Kind, polygon vertex count, even-odd flag, first vertex.
    pub params: [u32; 4],
}

impl UiClipMaskUniform {
    pub fn of(shape: &ClipShape, point_offset: u32) -> Option<Self> {
        let mut mask = Self {
            rect: [0.0; 4],
            radii_x: [0.0; 4],
            radii_y: [0.0; 4],
            params: [0; 4],
        };
        match shape {
            ClipShape::Everything | ClipShape::Rect(_) => return None,
            ClipShape::RoundedRect { rect, radii } => {
                mask.rect = *rect;
                mask.radii_x = radii.map(|radius| radius[0]);
                mask.radii_y = radii.map(|radius| radius[1]);
                mask.params[0] = 1;
            }
            ClipShape::Ellipse { center, radii } => {
                mask.rect = [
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
                    return None;
                }
                let [mut left, mut top, mut right, mut bottom] = [
                    f32::INFINITY,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::NEG_INFINITY,
                ];
                for &[x, y] in points {
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x);
                    bottom = bottom.max(y);
                }
                mask.rect = [left, top, right - left, bottom - top];
                mask.params = [3, points.len() as u32, u32::from(*even_odd), point_offset];
            }
        }
        Some(mask)
    }
}

pub fn is_maskable(shape: &ClipShape) -> bool {
    match shape {
        ClipShape::Everything | ClipShape::Rect(_) => false,
        ClipShape::RoundedRect { .. } | ClipShape::Ellipse { .. } => true,
        ClipShape::Polygon { points, .. } => points.len() >= 3,
    }
}
