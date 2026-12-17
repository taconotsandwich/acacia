use std::borrow::Cow;

use acacia_core::{Color, Entity};
use acacia_ecs::{Active, Component, WorldTransform3D};
use glam::{Affine3A, Vec3};

use crate::ribbon::{LineRibbon, RibbonShape};
use crate::types::{LineAlignment, TextureMode};

/// Line renderer component. Renders a camera-facing ribbon from a list of
/// user-supplied points. Supports width/color gradients and UV texture mapping.
#[derive(Debug, Clone, Component)]
#[component(name = "LineRenderer", enableable)]
pub struct LineRenderer {
    /// Ordered list of polyline points.
    pub points: Vec<Vec3>,
    /// Width at the start of the line.
    pub start_width: f32,
    /// Width at the end of the line.
    pub end_width: f32,
    /// RGBA color at the start of the line.
    pub start_color: Color,
    /// RGBA color at the end of the line.
    pub end_color: Color,
    /// Number of smoothing subdivisions at corners (0 = sharp).
    pub corner_vertices: u32,
    /// Number of rounded end cap subdivisions (0 = flat).
    pub end_cap_vertices: u32,
    /// If true, points are in world space; if false, in local space.
    pub use_world_space: bool,
    /// How the ribbon is oriented relative to the camera.
    pub alignment: LineAlignment,
    /// How UV.x coordinates are computed along the ribbon.
    pub texture_mode: TextureMode,
    /// Whether the line loops (last point connects to first).
    pub loop_line: bool,
    /// Internal dirty flag, set when any parameter changes.
    #[doc(hidden)]
    pub dirty: bool,
    /// The points the GPU expands into the ribbon, rebuilt during `PreRender`.
    #[doc(hidden)]
    pub ribbon: LineRibbon,
}

impl Default for LineRenderer {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            start_width: 1.0,
            end_width: 1.0,
            start_color: Color::WHITE,
            end_color: Color::WHITE,
            corner_vertices: 0,
            end_cap_vertices: 0,
            use_world_space: true,
            alignment: LineAlignment::View,
            texture_mode: TextureMode::Stretch,
            loop_line: false,
            dirty: true,
            ribbon: LineRibbon::default(),
        }
    }
}

impl LineRenderer {
    /// Set the number of points, zero-initializing new points or truncating.
    pub fn set_point_count(&mut self, count: usize) {
        self.points.resize(count, Vec3::ZERO);
        self.dirty = true;
    }

    /// Set a single point by index. Returns false if out of bounds.
    pub fn set_position(&mut self, index: usize, position: Vec3) -> bool {
        if index >= self.points.len() {
            return false;
        }
        self.points[index] = position;
        self.dirty = true;
        true
    }

    /// Get a single point by index. Returns None if out of bounds.
    pub fn get_position(&self, index: usize) -> Option<Vec3> {
        self.points.get(index).copied()
    }

    /// Replace all points at once.
    pub fn set_positions(&mut self, positions: &[Vec3]) {
        self.points.clear();
        self.points.extend_from_slice(positions);
        self.dirty = true;
    }

    /// Rebuild the ribbon's points when the line is dirty or its world
    /// points or shape changed. The camera plays no part: the GPU turns the
    /// ribbon to face each view it is drawn in.
    ///
    /// Returns true when the ribbon was rebuilt.
    #[doc(hidden)]
    pub fn rebuild_ribbon(&mut self, transform: Option<&WorldTransform3D>) -> bool {
        let shape = RibbonShape {
            start_width: self.start_width,
            end_width: self.end_width,
            start_color: [
                self.start_color.r,
                self.start_color.g,
                self.start_color.b,
                self.start_color.a,
            ],
            end_color: [self.end_color.r, self.end_color.g, self.end_color.b, self.end_color.a],
            transform_z: if self.alignment == LineAlignment::TransformZ {
                transform_z_axis(transform)
            } else {
                Vec3::Z
            },
            alignment: self.alignment,
            texture_mode: self.texture_mode,
            corner_vertices: self.corner_vertices,
            end_cap_vertices: self.end_cap_vertices,
            closed: self.loop_line,
        };
        let points = world_points(&self.points, self.use_world_space, transform);
        if !self.dirty && self.ribbon.built_from(&points, &shape) {
            return false;
        }
        self.ribbon.rebuild(&points, shape);
        self.dirty = false;
        true
    }
}

fn world_points<'a>(
    points: &'a [Vec3],
    use_world_space: bool,
    transform: Option<&WorldTransform3D>,
) -> Cow<'a, [Vec3]> {
    let Some(transform) = transform.filter(|_| !use_world_space) else {
        return Cow::Borrowed(points);
    };
    let affine = Affine3A::from_scale_rotation_translation(transform.scale, transform.rotation, transform.position);
    points.iter().map(|point| affine.transform_point3(*point)).collect()
}

fn transform_z_axis(transform: Option<&WorldTransform3D>) -> Vec3 {
    transform.map_or(Vec3::Z, |transform| (transform.rotation * Vec3::Z).normalize_or_zero())
}

/// Rebuild the ribbons of changed lines before rendering.
pub fn line_renderer_rebuild_meshes(
    mut lines: acacia_ecs::Query<(&mut LineRenderer, Option<&WorldTransform3D>), Active>,
) {
    for (line, transform) in lines.iter_mut() {
        line.rebuild_ribbon(transform);
    }
}

pub(crate) fn active_camera_position(
    cameras: acacia_ecs::Query<(Entity, &acacia_render3d::Camera3D, &WorldTransform3D), Active>,
    exclusive: Option<&acacia_render3d::ExclusiveCamera3D>,
) -> Vec3 {
    acacia_render3d::select_main_camera_3d(
        cameras
            .iter()
            .filter(|(entity, _, _)| acacia_render3d::ExclusiveCamera3D::admits(exclusive, *entity))
            .map(|(entity, camera, transform)| (entity, camera.clone(), transform.position)),
    )
    .map_or(Vec3::new(0.0, 0.0, 1.0), |(_, _, position)| position)
}

#[cfg(test)]
#[path = "tests/line_renderer/mod.rs"]
mod tests;
