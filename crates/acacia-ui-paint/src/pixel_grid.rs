//! Where canvas units land on the pixels they are drawn into.

/// How the units of a canvas map onto the pixels of the attachment they are
/// drawn into: a scale, then an offset, on each axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPixelGrid {
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

pub(crate) fn uniform_pixel_grid(map: [f32; 6]) -> Option<UiPixelGrid> {
    let [a, b, c, d, tx, ty] = map;
    let tolerance = a.abs().max(d.abs()) * 1.0e-6;
    (map.iter().all(|value| value.is_finite())
        && a > 0.0
        && d > 0.0
        && b == 0.0
        && c == 0.0
        && (a - d).abs() <= tolerance)
        .then_some(UiPixelGrid {
            scale: [a, d],
            offset: [tx, ty],
        })
}

impl UiPixelGrid {
    /// The canvas's own units, for a canvas no attachment is known to draw.
    pub const CANVAS: Self = Self {
        scale: [1.0; 2],
        offset: [0.0; 2],
    };

    /// The map from a batch's instances onto these pixels, through the
    /// batch's own `transform` first, or `None` when that transform tilts the
    /// plane or carries perspective and no row of pixels runs along the
    /// instances at all.
    pub(crate) fn through(self, transform: Option<[f32; 16]>) -> Option<[f32; 6]> {
        let [a, b, c, d, tx, ty] = match transform {
            None => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            Some(matrix) => planar(matrix)?,
        };
        let [sx, sy] = self.scale;
        let [ox, oy] = self.offset;
        Some([sx * a, sy * b, sx * c, sy * d, sx * tx + ox, sy * ty + oy])
    }
}

/// The `[a, b, c, d, tx, ty]` of a column-major 4x4 matrix that keeps the
/// plane where it is, or `None` for one that gives a point depth or a `w`.
fn planar(m: [f32; 16]) -> Option<[f32; 6]> {
    let flat = [m[2], m[3], m[6], m[7], m[8], m[9], m[11], m[14]] == [0.0; 8]
        && m[10] == 1.0
        && m[15] == 1.0;
    flat.then_some([m[0], m[1], m[4], m[5], m[12], m[13]])
}
