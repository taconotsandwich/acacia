//! The points a line or trail ribbon is drawn from.
//!
//! The CPU keeps only each point's position, width, colour and distance
//! along the line; the vertex shader in `shaders/line/ribbon.wgsl` expands
//! them into the ribbon for the camera of the view being drawn.

use std::sync::atomic::{AtomicU64, Ordering};

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::types::{LineAlignment, TextureMode};

/// The most sections a rounded corner or end cap is divided into.
const MAX_ROUND_SUBDIVISIONS: u32 = 64;

const FLAG_TRANSFORM_Z: u32 = 1;
const TEXTURE_MODE_SHIFT: u32 = 1;
const FLAG_CLOSED: u32 = 8;

/// Every rebuild takes a revision no ribbon has had, so a GPU copy kept by
/// revision is never mistaken for the points of a replaced component.
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

/// One point as the GPU reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct LinePoint {
    pub(crate) position: [f32; 3],
    /// Full width here, never negative.
    pub(crate) width: f32,
    pub(crate) color: [f32; 4],
    /// Distance from the first point, along the line.
    pub(crate) distance: f32,
}

/// How the GPU expands the points that follow it in a ribbon's buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct LineParams {
    /// The entity's Z axis, for [`LineAlignment::TransformZ`].
    pub(crate) transform_z: [f32; 3],
    /// Length along the points, back to the first one when closed.
    pub(crate) total_length: f32,
    pub(crate) point_count: u32,
    pub(crate) corner_vertices: u32,
    pub(crate) end_cap_vertices: u32,
    pub(crate) flags: u32,
}

/// What a ribbon is built from besides its positions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RibbonShape {
    pub(crate) start_width: f32,
    pub(crate) end_width: f32,
    pub(crate) start_color: [f32; 4],
    pub(crate) end_color: [f32; 4],
    /// Only read for [`LineAlignment::TransformZ`].
    pub(crate) transform_z: Vec3,
    pub(crate) alignment: LineAlignment,
    pub(crate) texture_mode: TextureMode,
    pub(crate) corner_vertices: u32,
    pub(crate) end_cap_vertices: u32,
    pub(crate) closed: bool,
}

/// The points and shape of a line or trail ribbon, rebuilt during
/// `PreRender` when they change, and the revision that tells the GPU copy
/// to follow.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineRibbon {
    params: LineParams,
    points: Vec<LinePoint>,
    revision: u64,
    source: Option<RibbonShape>,
}

impl LineRibbon {
    /// Changes whenever the ribbon is rebuilt or cleared.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// A ribbon of fewer than two points draws nothing.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The vertices the GPU expands the ribbon into: six for each quad
    /// between neighbouring sections, three for each triangle of the
    /// rounded end caps. Zero for an empty ribbon, or one too large to draw.
    pub fn vertex_count(&self) -> u32 {
        let count = self.points.len() as u64;
        if count < 2 {
            return 0;
        }
        let corners = u64::from(self.params.corner_vertices);
        let fan = if corners == 0 { 1 } else { corners + 2 };
        let sections = if self.params.flags & FLAG_CLOSED != 0 {
            1 + count * fan
        } else {
            2 + (count - 2) * fan
        };
        let caps = match u64::from(self.params.end_cap_vertices) {
            0 => 0,
            cap => 6 * (cap + 1),
        };
        u32::try_from(6 * (sections - 1) + caps).unwrap_or(0)
    }

    /// The average of the ribbon's points, `None` when it is empty.
    pub(crate) fn center(&self) -> Option<Vec3> {
        if self.points.is_empty() {
            return None;
        }
        let sum = self
            .points
            .iter()
            .fold(Vec3::ZERO, |sum, point| sum + Vec3::from(point.position));
        Some(sum / self.points.len() as f32)
    }

    /// Drop the points; the GPU copy is dropped with the draw.
    pub(crate) fn clear(&mut self) {
        self.points.clear();
        self.params = LineParams::default();
        self.source = None;
        self.revision = next_revision();
    }

    #[cfg(test)]
    pub(crate) fn params(&self) -> &LineParams {
        &self.params
    }

    #[cfg(test)]
    pub(crate) fn points(&self) -> &[LinePoint] {
        &self.points
    }

    /// Append what the GPU reads of the ribbon: its params, then its points.
    pub(crate) fn extend_gpu_bytes(&self, bytes: &mut Vec<u8>) {
        bytes.extend_from_slice(bytemuck::bytes_of(&self.params));
        bytes.extend_from_slice(bytemuck::cast_slice(&self.points));
    }

    /// Whether the last rebuild took these positions and this shape.
    pub(crate) fn built_from(&self, positions: &[Vec3], shape: &RibbonShape) -> bool {
        if self.source.as_ref() != Some(shape) {
            return false;
        }
        if positions.len() < 2 {
            return self.points.is_empty();
        }
        positions.len() == self.points.len()
            && positions
                .iter()
                .zip(&self.points)
                .all(|(position, point)| *position == Vec3::from(point.position))
    }

    /// Rebuild from world-space `positions`. Width and colour run from the
    /// shape's start to its end along the open line's length.
    pub(crate) fn rebuild(&mut self, positions: &[Vec3], shape: RibbonShape) {
        self.points.clear();
        self.params = LineParams::default();
        self.source = Some(shape);
        self.revision = next_revision();
        if positions.len() < 2 {
            return;
        }

        let mut distance = 0.0_f32;
        let mut previous = positions[0];
        self.points.extend(positions.iter().map(|&position| {
            distance += position.distance(previous);
            previous = position;
            LinePoint {
                position: position.into(),
                distance,
                ..LinePoint::default()
            }
        }));
        let open_length = distance;
        for point in &mut self.points {
            let t = if open_length > 0.0 {
                point.distance / open_length
            } else {
                0.0
            };
            point.width = (shape.start_width + (shape.end_width - shape.start_width) * t).max(0.0);
            point.color = std::array::from_fn(|channel| {
                let start = shape.start_color[channel];
                start + (shape.end_color[channel] - start) * t
            });
        }

        let closed = shape.closed && positions.len() > 2;
        let total_length = if closed {
            open_length + positions[positions.len() - 1].distance(positions[0])
        } else {
            open_length
        };
        let mut flags = (shape.texture_mode as u32) << TEXTURE_MODE_SHIFT;
        if shape.alignment == LineAlignment::TransformZ {
            flags |= FLAG_TRANSFORM_Z;
        }
        if closed {
            flags |= FLAG_CLOSED;
        }
        self.params = LineParams {
            transform_z: shape.transform_z.into(),
            total_length,
            point_count: u32::try_from(self.points.len()).unwrap_or(u32::MAX),
            corner_vertices: shape.corner_vertices.min(MAX_ROUND_SUBDIVISIONS),
            end_cap_vertices: if closed {
                0
            } else {
                shape.end_cap_vertices.min(MAX_ROUND_SUBDIVISIONS)
            },
            flags,
        };
    }
}

#[cfg(test)]
#[path = "tests/ribbon/mod.rs"]
mod tests;
