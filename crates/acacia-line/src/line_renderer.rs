use std::borrow::Cow;

use acacia_core::{Color, Entity};
use acacia_ecs::{Active, Component, WorldTransform3D};
use glam::{Affine3A, Vec3};

use crate::engine::LineRendererState;
use crate::ribbon::RibbonShape;
use crate::types::{LineAlignment, TextureMode};

/// Line renderer component. Renders a camera-facing ribbon from a list of
/// user-supplied points. Supports width/color gradients and UV texture mapping.
#[derive(Debug, Clone, Component)]
#[component(name = "LineRenderer", enableable)]
pub struct LineRenderer {
    /// Ordered list of polyline points.
    pub(crate) points: Vec<Vec3>,
    /// Width at the start of the line.
    pub(crate) start_width: f32,
    /// Width at the end of the line.
    pub(crate) end_width: f32,
    /// RGBA color at the start of the line.
    pub(crate) start_color: Color,
    /// RGBA color at the end of the line.
    pub(crate) end_color: Color,
    /// Number of smoothing subdivisions at corners (0 = sharp).
    pub(crate) corner_vertices: u32,
    /// Number of rounded end cap subdivisions (0 = flat).
    pub(crate) end_cap_vertices: u32,
    /// If true, points are in world space; if false, in local space.
    pub(crate) use_world_space: bool,
    /// How the ribbon is oriented relative to the camera.
    pub(crate) alignment: LineAlignment,
    /// How UV.x coordinates are computed along the ribbon.
    pub(crate) texture_mode: TextureMode,
    /// Whether the line loops (last point connects to first).
    pub(crate) loop_line: bool,
    pub(crate) state: LineRendererState,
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
            state: LineRendererState::default(),
        }
    }
}

impl LineRenderer {
    pub fn points(&self) -> &[Vec3] {
        &self.points
    }

    #[must_use]
    pub fn with_points(mut self, points: Vec<Vec3>) -> Self {
        self.points = points;
        self.state.dirty = true;
        self
    }

    pub fn start_width(&self) -> f32 {
        self.start_width
    }

    pub fn set_start_width(&mut self, width: f32) {
        self.start_width = width;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_start_width(mut self, width: f32) -> Self {
        self.set_start_width(width);
        self
    }

    pub fn end_width(&self) -> f32 {
        self.end_width
    }

    pub fn set_end_width(&mut self, width: f32) {
        self.end_width = width;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_end_width(mut self, width: f32) -> Self {
        self.set_end_width(width);
        self
    }

    pub fn start_color(&self) -> Color {
        self.start_color
    }

    pub fn set_start_color(&mut self, color: Color) {
        self.start_color = color;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_start_color(mut self, color: Color) -> Self {
        self.set_start_color(color);
        self
    }

    pub fn end_color(&self) -> Color {
        self.end_color
    }

    pub fn set_end_color(&mut self, color: Color) {
        self.end_color = color;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_end_color(mut self, color: Color) -> Self {
        self.set_end_color(color);
        self
    }

    pub fn corner_vertices(&self) -> u32 {
        self.corner_vertices
    }

    pub fn set_corner_vertices(&mut self, count: u32) {
        self.corner_vertices = count;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_corner_vertices(mut self, count: u32) -> Self {
        self.set_corner_vertices(count);
        self
    }

    pub fn end_cap_vertices(&self) -> u32 {
        self.end_cap_vertices
    }

    pub fn set_end_cap_vertices(&mut self, count: u32) {
        self.end_cap_vertices = count;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_end_cap_vertices(mut self, count: u32) -> Self {
        self.set_end_cap_vertices(count);
        self
    }

    pub fn use_world_space(&self) -> bool {
        self.use_world_space
    }

    pub fn set_use_world_space(&mut self, use_world_space: bool) {
        self.use_world_space = use_world_space;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_use_world_space(mut self, use_world_space: bool) -> Self {
        self.set_use_world_space(use_world_space);
        self
    }

    pub fn alignment(&self) -> LineAlignment {
        self.alignment
    }

    pub fn set_alignment(&mut self, alignment: LineAlignment) {
        self.alignment = alignment;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_alignment(mut self, alignment: LineAlignment) -> Self {
        self.set_alignment(alignment);
        self
    }

    pub fn texture_mode(&self) -> TextureMode {
        self.texture_mode
    }

    pub fn set_texture_mode(&mut self, texture_mode: TextureMode) {
        self.texture_mode = texture_mode;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_texture_mode(mut self, texture_mode: TextureMode) -> Self {
        self.set_texture_mode(texture_mode);
        self
    }

    pub fn loop_line(&self) -> bool {
        self.loop_line
    }

    pub fn set_loop_line(&mut self, loop_line: bool) {
        self.loop_line = loop_line;
        self.state.dirty = true;
    }

    #[must_use]
    pub fn with_loop_line(mut self, loop_line: bool) -> Self {
        self.set_loop_line(loop_line);
        self
    }

    /// Set the number of points, zero-initializing new points or truncating.
    pub fn set_point_count(&mut self, count: usize) {
        self.points.resize(count, Vec3::ZERO);
        self.state.dirty = true;
    }

    /// Set a single point by index. Returns false if out of bounds.
    pub fn set_position(&mut self, index: usize, position: Vec3) -> bool {
        if index >= self.points.len() {
            return false;
        }
        self.points[index] = position;
        self.state.dirty = true;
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
        self.state.dirty = true;
    }

    /// Rebuild the ribbon's points when the line is dirty or its world
    /// points or shape changed. The camera plays no part: the GPU turns the
    /// ribbon to face each view it is drawn in.
    ///
    /// Returns true when the ribbon was rebuilt.
    pub(crate) fn rebuild_ribbon(&mut self, transform: Option<&WorldTransform3D>) -> bool {
        if self.ribbon_is_current(transform) {
            return false;
        }
        self.build_ribbon(transform);
        true
    }

    fn build_ribbon(&mut self, transform: Option<&WorldTransform3D>) {
        let shape = self.ribbon_shape(transform);
        let points = world_points(&self.points, self.use_world_space, transform);
        self.state.ribbon.rebuild(&points, shape);
        self.state.dirty = false;
    }

    /// Whether the ribbon was built from the line as it is now, placed by
    /// `transform`.
    fn ribbon_is_current(&self, transform: Option<&WorldTransform3D>) -> bool {
        !self.state.dirty
            && self.state.ribbon.built_from(
                &world_points(&self.points, self.use_world_space, transform),
                &self.ribbon_shape(transform),
            )
    }

    fn ribbon_shape(&self, transform: Option<&WorldTransform3D>) -> RibbonShape {
        RibbonShape {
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
        }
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
    let affine =
        Affine3A::from_scale_rotation_translation(transform.scale(), transform.rotation(), transform.position());
    points.iter().map(|point| affine.transform_point3(*point)).collect()
}

fn transform_z_axis(transform: Option<&WorldTransform3D>) -> Vec3 {
    transform.map_or(Vec3::Z, |transform| {
        (transform.rotation() * Vec3::Z).normalize_or_zero()
    })
}

/// Rebuild the ribbons of changed lines before rendering.
pub fn line_renderer_rebuild_meshes(
    mut lines: acacia_ecs::Query<(&mut LineRenderer, Option<&WorldTransform3D>), Active>,
) {
    for (mut line, transform) in lines.iter_mut() {
        if !line.ribbon_is_current(transform) {
            line.build_ribbon(transform);
        }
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
            .map(|(entity, camera, transform)| (entity, camera.clone(), transform.position())),
    )
    .map_or(Vec3::new(0.0, 0.0, 1.0), |(_, _, position)| position)
}

#[cfg(test)]
#[path = "tests/line_renderer/mod.rs"]
mod tests;
