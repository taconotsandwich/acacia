//! 3D ECS collection helpers for the shared navmesh baker.

use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Active, Parent, With, World, WorldTransform3D};
use acacia_navigation::area::NavAreaId;
use acacia_navigation::engine::stored_area;
use glam::{Affine3A, Quat, Vec3};

use crate::bake::{BakeAreaModifier, BakeObstacle, BakeSurface, NavMeshBuilder3D};
use crate::components::{NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
use crate::obstacle::ObstacleShape3D;
use crate::off_mesh_link::OffMeshLink;
use crate::source::{NavMeshSource3D, SourceSurface3D};

pub(crate) fn scene_builder(world: &World) -> NavMeshBuilder3D {
    let mut builder = NavMeshBuilder3D::new();
    collect_world_into_builder(world, &mut builder);
    builder
}

pub(crate) fn collect_world_into_builder(world: &World, builder: &mut NavMeshBuilder3D) {
    let mut entities = Vec::new();
    world.query_each::<Entity, Active, With<NavMeshSurface3D>>(|entity| entities.push(entity));
    world.query_each::<Entity, Active, With<NavMeshSource3D>>(|entity| entities.push(entity));
    world.query_each::<Entity, Active, With<NavMeshObstacle3D>>(|entity| entities.push(entity));
    world.query_each::<Entity, Active, With<OffMeshLink>>(|entity| entities.push(entity));
    world.query_each::<Entity, Active, With<NavMeshAreaModifier>>(|entity| entities.push(entity));
    add_entities(world, entities, builder);
}

pub(crate) fn add_sources(world: &World, root: Entity, builder: &mut NavMeshBuilder3D) {
    let mut entities = world.collect_descendants(root);
    entities.push(root);
    add_entities(world, entities, builder);
}

/// Collect 3D area-modifier components and append their world-space volumes
/// to the shared builder.
pub fn add_area_modifiers_from_world(builder: &mut NavMeshBuilder3D, world: &World) {
    let mut entities = Vec::new();
    world.query_each::<Entity, Active, With<NavMeshAreaModifier>>(|entity| entities.push(entity));
    entities.sort_unstable();
    entities.dedup();
    for entity in entities {
        add_entity_area_modifier(world, entity, builder);
    }
}

fn add_entities(world: &World, mut entities: Vec<Entity>, builder: &mut NavMeshBuilder3D) {
    entities.sort_unstable();
    entities.dedup();
    for entity in entities {
        let world_transform = world.get_component::<WorldTransform3D>(entity).map(|wt| *wt);
        let affine = world_transform.map_or(Affine3A::IDENTITY, |wt| {
            Affine3A::from_scale_rotation_translation(
                wt.scale().to_glam(),
                wt.rotation().to_glam(),
                wt.position().to_glam(),
            )
        });
        if let Some(source) = world.query_one::<&NavMeshSource3D, Active, ()>(entity) {
            let source = source.get();
            let surface = owning_surface(world, entity);
            if surface
                .as_ref()
                .is_none_or(|(owner, surface)| *owner == entity || surface.collect_children)
            {
                let agents = surface
                    .as_ref()
                    .map_or(&[][..], |(_, surface)| &surface.agent_type_ids[..]);
                let surface_area = surface.as_ref().and_then(|(_, surface)| surface.area_override);
                for part in &source.surfaces {
                    if let Some(baked) = transform_source_surface(part, affine, surface_area) {
                        builder.add_filtered_surface(baked, agents);
                    }
                }
            }
        }
        if let Some(obstacle) = world.query_one::<&NavMeshObstacle3D, Active, ()>(entity) {
            let obstacle = obstacle.get();
            if !obstacle.carve {
                let (pos, rot, scale) = world_transform.map_or((Vec3::ZERO, Quat::IDENTITY, Vec3::ONE), |wt| {
                    (wt.position().to_glam(), wt.rotation().to_glam(), wt.scale().to_glam())
                });
                builder.add_obstacle(BakeObstacle::new(
                    scale_obstacle_shape(&obstacle.shape, scale),
                    pos.to_script(),
                    rot.to_script(),
                ));
            }
        }
        if let Some(link) = world.query_one::<&OffMeshLink, Active, ()>(entity) {
            builder.add_off_mesh_link(link.get().clone());
        }
        add_entity_area_modifier(world, entity, builder);
    }
}

fn add_entity_area_modifier(world: &World, entity: Entity, builder: &mut NavMeshBuilder3D) {
    if let Some(modifier) = world.query_one::<&NavMeshAreaModifier, Active, ()>(entity) {
        let modifier = modifier.get();
        let (position, rotation) = world
            .get_component::<WorldTransform3D>(entity)
            .map_or((Vec3::ZERO, Quat::IDENTITY), |wt| {
                (wt.position().to_glam(), wt.rotation().to_glam())
            });
        builder.add_area_modifier(BakeAreaModifier::new(
            modifier.area,
            modifier.shape.clone(),
            position.to_script(),
            rotation.to_script(),
        ));
    }
}

pub(crate) fn transform_source_surface(
    part: &SourceSurface3D,
    affine: Affine3A,
    area_override: Option<NavAreaId>,
) -> Option<BakeSurface> {
    if part.vertices.is_empty() || part.indices.len() < 3 {
        return None;
    }
    let vertices: Vec<Vec3> = part
        .vertices
        .iter()
        .map(|vertex| affine.transform_point3(*vertex))
        .collect();
    let mirrored = affine.matrix3.determinant() < 0.0;
    let tri_end = part.indices.len() - (part.indices.len() % 3);
    let mut indices = Vec::with_capacity(tri_end);
    for tri in part.indices[..tri_end].as_chunks::<3>().0 {
        if mirrored {
            indices.extend_from_slice(&[tri[0], tri[2], tri[1]]);
        } else {
            indices.extend_from_slice(tri);
        }
    }
    Some(BakeSurface {
        vertices: vertices.to_script(),
        indices,
        area_override: area_override.or_else(|| part.area.map(stored_area)),
    })
}

fn scale_obstacle_shape(shape: &ObstacleShape3D, scale: Vec3) -> ObstacleShape3D {
    let abs = scale.abs();
    match *shape {
        ObstacleShape3D::Box { half_extents } => ObstacleShape3D::Box {
            half_extents: (half_extents.to_glam() * abs).to_script(),
        },
        ObstacleShape3D::Cylinder { radius, height } => ObstacleShape3D::Cylinder {
            radius: radius * abs.x.max(abs.z),
            height: height * abs.y,
        },
    }
}

pub(crate) fn active_surface(world: &World, entity: Entity) -> Option<NavMeshSurface3D> {
    world
        .query_one::<&NavMeshSurface3D, Active, ()>(entity)
        .map(|query| query.get().clone())
}

pub(crate) fn owning_surface(world: &World, mut entity: Entity) -> Option<(Entity, NavMeshSurface3D)> {
    loop {
        if let Some(surface) = active_surface(world, entity) {
            return Some((entity, surface));
        }
        entity = world.get_component::<Parent>(entity)?.0;
    }
}
