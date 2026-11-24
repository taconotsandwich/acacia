//! Where a gradient's colour line lies inside the box it paints.
//!
//! A ramp says what the colours are; this says where they go. The two are
//! deliberately apart -- the ramp is shared between every element drawing the
//! same colours, and only this depends on the box -- so resizing an element
//! moves its colour line and rasterizes nothing.
//!
//! One placement serves every geometry because each is read the same way: a
//! point's position along the line is a fraction of the extent from the
//! origin. For a linear gradient that fraction is a projection onto a vector;
//! for a radial one it is a distance in units of two radii; for a conic one it
//! is the share of a turn clockwise from a direction. Everything else --
//! resolving a stop written in pixels, and the shader that samples the ramp --
//! works from this and needs no second opinion about where the line runs.

use std::f32::consts::SQRT_2;

use acacia_ui_api::UiRadialGradientShape;

use super::GradientGeometry;

/// A gradient's colour line, placed in a box of a particular size.
///
/// Positions are in the box's own pixels, with the origin at its top-left
/// corner, which is the space a draw instance states its quad in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientLine {
    /// Position zero on the colour line: where the first stop's colour sits.
    pub origin: [f32; 2],
    /// Position one, relative to the origin. For a linear gradient this is the
    /// vector along the line; for a radial one it is the two radii of the
    /// ending shape, which the distance from the centre is measured in; for a
    /// conic one it is the unit direction the turn starts and ends in.
    pub extent: [f32; 2],
}

impl GradientGeometry {
    /// Where this gradient's colour line runs in a box of `size`.
    ///
    /// A radial gradient always ends at the farthest corner of the box, which
    /// is CSS's default extent: an ellipse keeps the proportions of the
    /// farthest sides and is scaled out to meet that corner, which is the same
    /// `sqrt(2)` in every box, and a circle simply reaches it.
    pub fn line(self, size: [f32; 2]) -> GradientLine {
        let width = size[0].max(0.0);
        let height = size[1].max(0.0);
        match self {
            Self::Linear { angle } => {
                // CSS measures the angle clockwise from up, while a box's own
                // pixels count downwards, so the vertical component is negated
                // rather than the angle.
                let (sin, cos) = angle.radians.sin_cos();
                let length = (width * sin).abs() + (height * cos).abs();
                let extent = [sin * length, -cos * length];
                GradientLine {
                    origin: [
                        width * 0.5 - extent[0] * 0.5,
                        height * 0.5 - extent[1] * 0.5,
                    ],
                    extent,
                }
            }
            Self::Radial { shape, center } => {
                let origin = [width * center[0], height * center[1]];
                let farthest = [
                    origin[0].max(width - origin[0]).max(0.0),
                    origin[1].max(height - origin[1]).max(0.0),
                ];
                let extent = match shape {
                    UiRadialGradientShape::Circle => {
                        let radius = farthest[0].hypot(farthest[1]);
                        [radius, radius]
                    }
                    UiRadialGradientShape::Ellipse => [farthest[0] * SQRT_2, farthest[1] * SQRT_2],
                };
                GradientLine { origin, extent }
            }
            Self::Conic { from, center } => {
                // Up and clockwise, in pixels that count downwards, exactly
                // as a linear gradient's direction is.
                let (sin, cos) = from.radians.sin_cos();
                GradientLine {
                    origin: [width * center[0], height * center[1]],
                    extent: [sin, -cos],
                }
            }
        }
    }

    /// How long that colour line is, which is what a stop written in pixels is
    /// a fraction of.
    ///
    /// A radial gradient measures along its horizontal ray, as CSS does: an
    /// ellipse has a different radius in every direction and a stop has one
    /// position, so the spec names one of them and this names the same one.
    ///
    /// A conic line is one turn in every box. Its stops are shares of that
    /// turn already, never pixels, so its length is the unit they are read in.
    pub fn line_length(self, size: [f32; 2]) -> f32 {
        let line = self.line(size);
        match self {
            Self::Linear { .. } => line.extent[0].hypot(line.extent[1]),
            Self::Radial { .. } => line.extent[0],
            Self::Conic { .. } => 1.0,
        }
    }
}
