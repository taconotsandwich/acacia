use acacia_core::Entity;
use acacia_ecs::{
    system::param::{Query, ResMut},
    GlobalTransform3D, IncludeInactive, Resource,
};
use acacia_material::SortKey;
use glam::Vec3;

use crate::line_renderer::{active_camera_position, LineRendererData};
use crate::mesh_gen::RibbonVertex;
use crate::trail_renderer::TrailRendererData;

const LINE_TRANSPARENT_SORT_LAYER: u8 = 128;

/// Material binding requested by a line draw command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineMaterialBinding {
    DefaultUnlitTransparent,
}

/// A frame-local draw command produced from a [`LineRendererData`] mesh cache.
#[derive(Debug, Clone, PartialEq)]
pub struct LineDrawCommand {
    pub entity: Entity,
    pub vertices: Vec<RibbonVertex>,
    pub indices: Vec<u32>,
    pub mesh_generation: u64,
    pub material: LineMaterialBinding,
    pub sort_key: SortKey,
    pub sort_distance_sq: f32,
}

impl LineDrawCommand {
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn index_count(&self) -> usize {
        self.indices.len()
    }
}

/// Frame-local transparent line draw commands.
#[derive(Debug, Clone, Default)]
pub struct LineDrawLists {
    pub transparent: Vec<LineDrawCommand>,
}

impl Resource for LineDrawLists {}

impl LineDrawLists {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.transparent.clear();
    }

    pub fn sort_back_to_front(&mut self) {
        self.transparent.sort_by(|a, b| {
            b.sort_distance_sq
                .total_cmp(&a.sort_distance_sq)
                .then_with(|| a.entity.index().cmp(&b.entity.index()))
        });
    }

    pub fn is_empty(&self) -> bool {
        self.transparent.is_empty()
    }
}

/// Collect line renderer mesh caches into frame-local transparent draw commands.
pub fn line_renderer_collect_draws(
    lines: Query<'_, (Entity, &LineRendererData, Option<&GlobalTransform3D>), IncludeInactive>,
    trails: Query<'_, (Entity, &TrailRendererData), IncludeInactive>,
    cameras: Query<'_, (&acacia_render3d::Camera3D, &GlobalTransform3D), IncludeInactive>,
    mut draw_lists: ResMut<'_, LineDrawLists>,
) {
    let camera_position = active_camera_position(cameras);
    draw_lists.clear();

    for (_, (entity, line, transform)) in lines.iter() {
        if !line.enabled {
            continue;
        }
        if line.mesh.is_empty() {
            continue;
        }

        let sort_position = transform.map_or_else(|| line_mesh_center(line), |t| t.position);
        push_mesh_draw(
            &mut draw_lists,
            entity,
            &line.mesh,
            sort_position,
            camera_position,
        );
    }

    for (_, (entity, trail)) in trails.iter() {
        if !trail.enabled || trail.mesh.is_empty() {
            continue;
        }
        push_mesh_draw(
            &mut draw_lists,
            entity,
            &trail.mesh,
            mesh_center(&trail.mesh.vertices),
            camera_position,
        );
    }

    draw_lists.sort_back_to_front();
}

fn line_mesh_center(line: &LineRendererData) -> Vec3 {
    mesh_center(&line.mesh.vertices)
}

fn mesh_center(vertices: &[RibbonVertex]) -> Vec3 {
    if vertices.is_empty() {
        return Vec3::ZERO;
    }

    let sum = vertices
        .iter()
        .fold(Vec3::ZERO, |acc, vertex| acc + Vec3::from(vertex.position));
    sum / vertices.len() as f32
}

fn push_mesh_draw(
    draw_lists: &mut LineDrawLists,
    entity: Entity,
    mesh: &crate::line_renderer::LineMeshCache,
    sort_position: Vec3,
    camera_position: Vec3,
) {
    draw_lists.transparent.push(LineDrawCommand {
        entity,
        vertices: mesh.vertices.clone(),
        indices: mesh.indices.clone(),
        mesh_generation: mesh.generation,
        material: LineMaterialBinding::DefaultUnlitTransparent,
        sort_key: SortKey::encode(LINE_TRANSPARENT_SORT_LAYER, 0, 0, entity.index()),
        sort_distance_sq: sort_position.distance_squared(camera_position),
    });
}

#[cfg(test)]
#[path = "tests/draw/mod.rs"]
mod tests;
