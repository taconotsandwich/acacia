use acacia_core::Entity;
use acacia_ecs::{
    system::param::{Query, ResMut},
    GlobalTransform3D, Resource,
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
    lines: Query<'_, (Entity, &LineRendererData, Option<&GlobalTransform3D>)>,
    trails: Query<'_, (Entity, &TrailRendererData)>,
    cameras: Query<'_, (&acacia_render3d::Camera3D, &GlobalTransform3D)>,
    mut draw_lists: ResMut<'_, LineDrawLists>,
) {
    let camera_position = active_camera_position(cameras);
    draw_lists.clear();

    for (entity, line, transform) in lines.iter() {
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

    for (entity, trail) in trails.iter() {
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
mod tests {
    use acacia_ecs::{System, World};
    use glam::Vec3;

    use super::*;

    fn rebuild_line(
        points: &[Vec3],
        transform: Option<&GlobalTransform3D>,
        camera: Vec3,
    ) -> LineRendererData {
        let mut line = LineRendererData::default();
        line.set_positions(points);
        line.rebuild_mesh(transform, camera);
        line
    }

    #[test]
    fn collect_draws_skips_empty_meshes() {
        let mut world = World::new();
        world.register_component::<LineRendererData>("LineRenderer3D");
        world.insert_resource(LineDrawLists::new());
        let entity = world.spawn();
        world.add_component(entity, LineRendererData::default());

        let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
        system.initialize(&mut world);
        system.run(&mut world);

        assert!(world.resource::<LineDrawLists>().is_empty());
    }

    #[test]
    fn collect_draws_copies_cached_mesh() {
        let mut world = World::new();
        world.register_component::<LineRendererData>("LineRenderer3D");
        world.insert_resource(LineDrawLists::new());
        let entity = world.spawn();
        let line = rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::Z);
        let generation = line.mesh.generation;
        world.add_component(entity, line);

        let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
        system.initialize(&mut world);
        system.run(&mut world);

        let lists = world.resource::<LineDrawLists>();
        assert_eq!(lists.transparent.len(), 1);
        assert_eq!(lists.transparent[0].entity, entity);
        assert_eq!(lists.transparent[0].vertex_count(), 4);
        assert_eq!(lists.transparent[0].index_count(), 6);
        assert_eq!(lists.transparent[0].mesh_generation, generation);
        assert_eq!(
            lists.transparent[0].material,
            LineMaterialBinding::DefaultUnlitTransparent
        );
        assert_eq!(lists.transparent[0].sort_key.entity_index(), entity.index());
    }

    #[test]
    fn collect_draws_skips_disabled_lines() {
        let mut world = World::new();
        world.register_component::<LineRendererData>("LineRenderer3D");
        world.insert_resource(LineDrawLists::new());
        let entity = world.spawn();
        let mut line = rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::ZERO);
        line.enabled = false;
        world.add_component(entity, line);

        let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
        system.initialize(&mut world);
        system.run(&mut world);

        assert!(world.resource::<LineDrawLists>().is_empty());
    }

    #[test]
    fn collect_draws_sorts_back_to_front() {
        let mut world = World::new();
        world.register_component::<LineRendererData>("LineRenderer3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<acacia_render3d::Camera3D>("Camera3D");
        world.insert_resource(LineDrawLists::new());

        let camera = world.spawn();
        world.add_component(camera, acacia_render3d::Camera3D::default());
        world.add_component(camera, GlobalTransform3D::default());

        let near = world.spawn();
        world.add_component(near, rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::ZERO));
        world.add_component(
            near,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, 1.0),
                ..Default::default()
            },
        );

        let far = world.spawn();
        world.add_component(far, rebuild_line(&[Vec3::ZERO, Vec3::X], None, Vec3::ZERO));
        world.add_component(
            far,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, 5.0),
                ..Default::default()
            },
        );

        let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
        system.initialize(&mut world);
        system.run(&mut world);

        let lists = world.resource::<LineDrawLists>();
        assert_eq!(lists.transparent[0].entity, far);
        assert_eq!(lists.transparent[1].entity, near);
    }

    #[test]
    fn collect_draws_includes_trail_meshes() {
        let mut world = World::new();
        world.register_component::<LineRendererData>("LineRenderer3D");
        world.register_component::<TrailRendererData>("TrailRenderer3D");
        world.insert_resource(LineDrawLists::new());
        let entity = world.spawn();
        let mut trail = TrailRendererData::default();
        trail.ring_buffer.record(Vec3::ZERO, 0.0, 0.0);
        trail.ring_buffer.record(Vec3::X, 1.0, 0.0);
        trail.rebuild_mesh(Vec3::Z * 5.0, Vec3::Z);
        world.add_component(entity, trail);

        let mut system = acacia_ecs::IntoSystem::into_system(line_renderer_collect_draws);
        system.initialize(&mut world);
        system.run(&mut world);

        let lists = world.resource::<LineDrawLists>();
        assert_eq!(lists.transparent.len(), 1);
        assert_eq!(lists.transparent[0].entity, entity);
        assert_eq!(lists.transparent[0].vertex_count(), 4);
        assert_eq!(lists.transparent[0].index_count(), 6);
    }
}
