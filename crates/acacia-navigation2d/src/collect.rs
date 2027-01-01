use acacia_core::Entity;
use acacia_core::engine::{ToGlam, glam_slice, script_slice};
use acacia_ecs::{Active, Parent, With, World, WorldTransform2D};
use acacia_navigation::area::NavAreaId;
use acacia_navigation::geometry::circle_footprint;
use glam::{Affine2, Vec2};

use crate::bake::{NavMeshBuilder2D, transform_points};
use crate::{NavMeshObstacle2D, NavMeshSource2D, NavMeshSurface2D, ObstacleShape2D};

pub(crate) fn scene_builder(world: &World) -> NavMeshBuilder2D {
    let mut entities = Vec::new();
    world.query_each::<Entity, Active, With<NavMeshSurface2D>>(|entity| entities.push(entity));
    world.query_each::<Entity, Active, With<NavMeshSource2D>>(|entity| entities.push(entity));
    world.query_each::<Entity, Active, With<NavMeshObstacle2D>>(|entity| entities.push(entity));
    #[cfg(feature = "physics-2d")]
    world.query_each::<Entity, Active, With<acacia_physics2d::Collider2D>>(|entity| {
        entities.push(entity);
    });
    let mut builder = NavMeshBuilder2D::new();
    add_entities(world, entities, &mut builder);
    builder
}

pub(crate) fn add_sources(world: &World, root: Entity, builder: &mut NavMeshBuilder2D) {
    let mut entities = world.collect_descendants(root);
    entities.push(root);
    add_entities(world, entities, builder);
}

fn add_entities(world: &World, mut entities: Vec<Entity>, builder: &mut NavMeshBuilder2D) {
    entities.sort_unstable();
    entities.dedup();
    #[cfg(feature = "physics-2d")]
    let layers = world
        .get_resource::<crate::NavigationSettings2D>()
        .map_or(acacia_ecs::PhysicsLayerMask::ALL, |config| config.obstacle_layers);
    for entity in entities {
        #[cfg(feature = "physics-2d")]
        crate::physics::collect_entity(world, entity, layers, builder);
        let transform = world
            .get_component::<WorldTransform2D>(entity)
            .map_or(Affine2::IDENTITY, |transform| transform.to_matrix().to_glam());
        if let Some(surface) = active_surface(world, entity)
            && !surface.outline.is_empty()
        {
            builder.add_filtered_outline(
                &transform_points(glam_slice(&surface.outline), transform),
                surface.area_override.unwrap_or(NavAreaId::WALKABLE).value(),
                &surface.agent_type_ids,
            );
        }
        if let Some(source) = world.query_one::<&NavMeshSource2D, Active, ()>(entity) {
            let source = source.get();
            let surface = owning_surface(world, entity);
            if surface
                .as_ref()
                .is_none_or(|(owner, surface)| *owner == entity || surface.collect_children)
            {
                for outline in &source.outlines {
                    let area = surface
                        .as_ref()
                        .and_then(|(_, surface)| surface.area_override)
                        .map_or(outline.area, NavAreaId::value);
                    let agents = surface
                        .as_ref()
                        .map_or(&[][..], |(_, surface)| &surface.agent_type_ids[..]);
                    builder.add_filtered_outline(&transform_points(&outline.points, transform), area, agents);
                }
                for points in &source.obstructions {
                    builder.add_obstacle_polygon(script_slice(&transform_points(points, transform)));
                }
            }
        }
        if let Some(obstacle) = world.query_one::<&NavMeshObstacle2D, Active, ()>(entity) {
            let obstacle = obstacle.get();
            if !obstacle.carve {
                builder.add_obstacle_polygon(script_slice(&obstacle_points(obstacle, transform)));
            }
        }
    }
}

fn active_surface(world: &World, entity: Entity) -> Option<NavMeshSurface2D> {
    world
        .query_one::<&NavMeshSurface2D, Active, ()>(entity)
        .map(|query| query.get().clone())
}

fn owning_surface(world: &World, mut entity: Entity) -> Option<(Entity, NavMeshSurface2D)> {
    loop {
        if let Some(surface) = active_surface(world, entity) {
            return Some((entity, surface));
        }
        entity = world.get_component::<Parent>(entity)?.0;
    }
}

pub(crate) fn obstacle_points(obstacle: &NavMeshObstacle2D, transform: Affine2) -> Vec<Vec2> {
    let points = match obstacle.shape {
        ObstacleShape2D::Circle { radius } => circle_footprint(Vec2::ZERO, radius),
        ObstacleShape2D::Box { half_extents } => vec![
            Vec2::new(-half_extents.x, -half_extents.y),
            Vec2::new(half_extents.x, -half_extents.y),
            Vec2::new(half_extents.x, half_extents.y),
            Vec2::new(-half_extents.x, half_extents.y),
        ],
    };
    transform_points(&points, transform)
}
