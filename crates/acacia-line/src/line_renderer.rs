use acacia_ecs::{Component, GlobalTransform3D};
use glam::{Affine3A, Vec3};

use crate::mesh_gen::{
    generate_ribbon_with_options, interpolate_colors, interpolate_widths, RibbonOptions,
    RibbonVertex,
};
use crate::types::{LineAlignment, TextureMode};

/// CPU-side mesh cache generated from a [`LineRendererData`] component.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineMeshCache {
    pub vertices: Vec<RibbonVertex>,
    pub indices: Vec<u32>,
    pub generation: u64,
    input_key: Option<LineMeshInputKey>,
}

impl LineMeshCache {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.input_key = None;
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty() || self.indices.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct LineMeshInputKey {
    points: Vec<Vec3>,
    start_width: f32,
    end_width: f32,
    start_color: [f32; 4],
    end_color: [f32; 4],
    alignment: LineAlignment,
    texture_mode: TextureMode,
    loop_line: bool,
    corner_vertices: u32,
    end_cap_vertices: u32,
    transform: Option<GlobalTransform3D>,
    camera_position: Vec3,
}

/// Line renderer component. Renders a camera-facing ribbon mesh from a list of
/// user-supplied points. Supports width/color gradients and UV texture mapping.
#[derive(Debug, Clone)]
pub struct LineRendererData {
    /// Whether this renderer emits draw commands.
    pub enabled: bool,
    /// Ordered list of polyline points.
    pub points: Vec<Vec3>,
    /// Width at the start of the line.
    pub start_width: f32,
    /// Width at the end of the line.
    pub end_width: f32,
    /// RGBA color at the start of the line.
    pub start_color: [f32; 4],
    /// RGBA color at the end of the line.
    pub end_color: [f32; 4],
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
    pub dirty: bool,
    /// Cached CPU ribbon mesh generated during `PreRender`.
    pub mesh: LineMeshCache,
}

impl Component for LineRendererData {
    fn name() -> &'static str {
        "LineRenderer3D"
    }
}

impl Default for LineRendererData {
    fn default() -> Self {
        Self {
            enabled: true,
            points: Vec::new(),
            start_width: 1.0,
            end_width: 1.0,
            start_color: [1.0, 1.0, 1.0, 1.0],
            end_color: [1.0, 1.0, 1.0, 1.0],
            corner_vertices: 0,
            end_cap_vertices: 0,
            use_world_space: true,
            alignment: LineAlignment::View,
            texture_mode: TextureMode::Stretch,
            loop_line: false,
            dirty: true,
            mesh: LineMeshCache::default(),
        }
    }
}

impl LineRendererData {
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

    /// Rebuild the cached CPU ribbon mesh when the line is dirty.
    ///
    /// Returns true when the cache was regenerated or cleared.
    pub fn rebuild_mesh(
        &mut self,
        transform: Option<&GlobalTransform3D>,
        camera_position: Vec3,
    ) -> bool {
        let points = self.world_points(transform);
        let input_key = self.mesh_input_key(&points, transform, camera_position);
        if !self.dirty && self.mesh.input_key.as_ref() == Some(&input_key) {
            return false;
        }

        if points.len() < 2 {
            self.mesh.clear();
            self.mesh.generation = self.mesh.generation.wrapping_add(1);
            self.mesh.input_key = Some(input_key);
            self.dirty = false;
            return true;
        }

        let widths = interpolate_widths(&points, self.start_width, self.end_width);
        let colors = interpolate_colors(&points, &self.start_color, &self.end_color);
        let (vertices, indices) = generate_ribbon_with_options(
            &points,
            &widths,
            &colors,
            camera_position,
            transform_z_axis(transform),
            self.alignment,
            self.texture_mode,
            RibbonOptions {
                corner_vertices: self.corner_vertices,
                end_cap_vertices: self.end_cap_vertices,
                closed: self.loop_line,
            },
        );

        self.mesh.vertices = vertices;
        self.mesh.indices = indices;
        self.mesh.generation = self.mesh.generation.wrapping_add(1);
        self.mesh.input_key = Some(input_key);
        self.dirty = false;
        true
    }

    fn mesh_input_key(
        &self,
        points: &[Vec3],
        transform: Option<&GlobalTransform3D>,
        camera_position: Vec3,
    ) -> LineMeshInputKey {
        LineMeshInputKey {
            points: points.to_vec(),
            start_width: self.start_width,
            end_width: self.end_width,
            start_color: self.start_color,
            end_color: self.end_color,
            alignment: self.alignment,
            texture_mode: self.texture_mode,
            loop_line: self.loop_line,
            corner_vertices: self.corner_vertices,
            end_cap_vertices: self.end_cap_vertices,
            transform: if !self.use_world_space || self.alignment == LineAlignment::TransformZ {
                transform.copied()
            } else {
                None
            },
            camera_position: if self.alignment == LineAlignment::View {
                camera_position
            } else {
                Vec3::ZERO
            },
        }
    }

    fn world_points(&self, transform: Option<&GlobalTransform3D>) -> Vec<Vec3> {
        if self.use_world_space {
            return self.points.clone();
        }

        let Some(transform) = transform else {
            return self.points.clone();
        };
        let affine = Affine3A::from_scale_rotation_translation(
            transform.scale,
            transform.rotation,
            transform.position,
        );
        self.points
            .iter()
            .map(|point| affine.transform_point3(*point))
            .collect()
    }
}

fn transform_z_axis(transform: Option<&GlobalTransform3D>) -> Vec3 {
    transform.map_or(Vec3::Z, |transform| {
        (transform.rotation * Vec3::Z).normalize_or_zero()
    })
}

/// Rebuild dirty line renderer meshes before rendering.
pub fn line_renderer_rebuild_meshes(
    mut lines: acacia_ecs::Query<(&mut LineRendererData, Option<&GlobalTransform3D>)>,
    cameras: acacia_ecs::Query<(&acacia_render3d::Camera3D, &GlobalTransform3D)>,
) {
    let camera_position = active_camera_position(cameras);
    for (line, transform) in lines.iter_mut() {
        if !line.enabled {
            continue;
        }
        line.rebuild_mesh(transform, camera_position);
    }
}

pub(crate) fn active_camera_position(
    cameras: acacia_ecs::Query<(&acacia_render3d::Camera3D, &GlobalTransform3D)>,
) -> Vec3 {
    cameras
        .iter()
        .filter(|(camera, _)| camera.enabled)
        .max_by_key(|(camera, _)| camera.priority)
        .map_or(Vec3::new(0.0, 0.0, 1.0), |(_, transform)| {
            transform.position
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_name_matches_3d_public_api() {
        assert_eq!(LineRendererData::name(), "LineRenderer3D");
    }

    #[test]
    fn rebuild_mesh_generates_cache_and_clears_dirty() {
        let mut line = LineRendererData::default();
        assert!(line.enabled);
        line.set_positions(&[Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)]);
        line.start_width = 0.5;
        line.end_width = 1.0;

        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

        assert!(!line.dirty);
        assert_eq!(line.mesh.vertices.len(), 6);
        assert_eq!(line.mesh.indices.len(), 12);
        assert_eq!(line.mesh.generation, 1);
    }

    #[test]
    fn rebuild_mesh_skips_when_clean() {
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);

        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
        let generation = line.mesh.generation;

        assert!(!line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
        assert_eq!(line.mesh.generation, generation);
    }

    #[test]
    fn rebuild_mesh_refreshes_after_direct_public_field_edit() {
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
        let first_generation = line.mesh.generation;
        let first_width = Vec3::from(line.mesh.vertices[0].position)
            .distance(Vec3::from(line.mesh.vertices[1].position));

        line.start_width = 3.0;
        line.end_width = 3.0;

        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

        assert_eq!(line.mesh.generation, first_generation + 1);
        let second_width = Vec3::from(line.mesh.vertices[0].position)
            .distance(Vec3::from(line.mesh.vertices[1].position));
        assert!(
            second_width > first_width,
            "expected direct width edit to rebuild wider mesh"
        );
    }

    #[test]
    fn rebuild_mesh_clears_cache_for_too_few_points() {
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

        line.set_point_count(1);
        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

        assert!(!line.dirty);
        assert!(line.mesh.vertices.is_empty());
        assert!(line.mesh.indices.is_empty());
    }

    #[test]
    fn rebuild_mesh_transforms_local_points() {
        let mut line = LineRendererData {
            use_world_space: false,
            ..Default::default()
        };
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        let transform = GlobalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            ..Default::default()
        };

        assert!(line.rebuild_mesh(Some(&transform), Vec3::new(0.0, 0.0, 5.0)));

        let first = Vec3::from(line.mesh.vertices[0].position);
        assert!(
            first.x >= 9.0,
            "expected transformed x near entity, got {first:?}"
        );
    }

    #[test]
    fn rebuild_mesh_refreshes_local_points_when_transform_changes() {
        let mut line = LineRendererData {
            use_world_space: false,
            ..Default::default()
        };
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        let first_transform = GlobalTransform3D {
            position: Vec3::ZERO,
            ..Default::default()
        };
        let second_transform = GlobalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            ..Default::default()
        };

        assert!(line.rebuild_mesh(Some(&first_transform), Vec3::new(0.0, 0.0, 5.0)));
        let first_generation = line.mesh.generation;

        assert!(line.rebuild_mesh(Some(&second_transform), Vec3::new(0.0, 0.0, 5.0)));

        assert_eq!(line.mesh.generation, first_generation + 1);
        let first = Vec3::from(line.mesh.vertices[0].position);
        assert!(
            first.x >= 9.0,
            "expected transformed x near entity, got {first:?}"
        );
    }

    #[test]
    fn rebuild_mesh_refreshes_when_camera_position_changes() {
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::ZERO, Vec3::X]);

        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
        let first_generation = line.mesh.generation;

        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 5.0, 0.0)));

        assert_eq!(line.mesh.generation, first_generation + 1);
    }

    #[test]
    fn rebuild_mesh_uses_transformed_z_axis_for_transform_z_alignment() {
        let mut line = LineRendererData {
            alignment: LineAlignment::TransformZ,
            ..Default::default()
        };
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        let transform = GlobalTransform3D {
            rotation: glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ..Default::default()
        };

        assert!(line.rebuild_mesh(Some(&transform), Vec3::new(0.0, 0.0, 5.0)));

        let first = Vec3::from(line.mesh.vertices[0].position);
        assert!(
            first.z.abs() > 0.0,
            "expected transformed local z to affect ribbon offset, got {first:?}"
        );
    }

    #[test]
    fn rebuild_mesh_refreshes_transform_z_world_space_when_transform_changes() {
        let mut line = LineRendererData {
            alignment: LineAlignment::TransformZ,
            use_world_space: true,
            ..Default::default()
        };
        line.set_positions(&[Vec3::ZERO, Vec3::X]);
        let first_transform = GlobalTransform3D::default();
        let second_transform = GlobalTransform3D {
            rotation: glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ..Default::default()
        };

        assert!(line.rebuild_mesh(Some(&first_transform), Vec3::new(0.0, 0.0, 5.0)));
        let first_generation = line.mesh.generation;

        assert!(line.rebuild_mesh(Some(&second_transform), Vec3::new(0.0, 0.0, 5.0)));

        assert_eq!(line.mesh.generation, first_generation + 1);
    }

    #[test]
    fn rebuild_mesh_closes_loop() {
        let mut line = LineRendererData {
            loop_line: true,
            ..Default::default()
        };
        line.set_positions(&[Vec3::ZERO, Vec3::X, Vec3::Y]);

        assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

        assert_eq!(line.mesh.vertices.len(), 8);
        assert_eq!(line.mesh.indices.len(), 18);
    }

    #[test]
    fn rebuild_mesh_honors_rounded_corners_and_caps() {
        let mut line = LineRendererData {
            corner_vertices: 2,
            end_cap_vertices: 2,
            ..Default::default()
        };
        line.set_positions(&[Vec3::NEG_X, Vec3::ZERO, Vec3::Y]);

        assert!(line.rebuild_mesh(None, Vec3::Z * 5.0));

        assert_eq!(line.mesh.vertices.len(), 22);
        assert_eq!(line.mesh.indices.len(), 48);
    }

    #[test]
    fn rebuild_mesh_refreshes_after_rounding_edit() {
        let mut line = LineRendererData::default();
        line.set_positions(&[Vec3::NEG_X, Vec3::ZERO, Vec3::Y]);
        assert!(line.rebuild_mesh(None, Vec3::Z * 5.0));
        let generation = line.mesh.generation;

        line.corner_vertices = 1;

        assert!(line.rebuild_mesh(None, Vec3::Z * 5.0));
        assert_eq!(line.mesh.generation, generation + 1);
    }
}
