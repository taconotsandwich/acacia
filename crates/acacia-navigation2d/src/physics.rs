use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform2D, Parent, With, World};
use acacia_navigation::geometry::circle_footprint;
use acacia_physics2d::{BodyType2D, Collider2D, ColliderProps2D, Rigidbody2D};
use glam::{Affine2, Vec2};

use crate::NavMeshBuilder2D;
use crate::bake::transform_points;

pub fn collect_collider_obstacles(world: &World, layers: u32, builder: &mut NavMeshBuilder2D) {
    let mut entities = Vec::new();
    world.query_each::<Entity, Active, With<Collider2D>>(|entity| entities.push(entity));
    entities.sort_unstable();
    for entity in entities {
        collect_entity(world, entity, layers, builder);
    }
}

pub(crate) fn collect_entity(
    world: &World,
    entity: Entity,
    layers: u32,
    builder: &mut NavMeshBuilder2D,
) {
    let Some(collider) = world.query_one::<&Collider2D, Active, ()>(entity) else {
        return;
    };
    if !is_static(world, entity) {
        return;
    }
    let props = world
        .get_component::<ColliderProps2D>(entity)
        .map(|props| *props)
        .unwrap_or_default();
    if props.is_trigger || !props.filter.matches_query(layers) {
        return;
    }
    let transform = world
        .get_component::<GlobalTransform2D>(entity)
        .map_or(Affine2::IDENTITY, |transform| transform.affine())
        * Affine2::from_translation(props.offset);
    let points = match collider.get() {
        Collider2D::Circle { radius } => circle_footprint(Vec2::ZERO, *radius),
        Collider2D::Box { half_extents } => vec![
            Vec2::new(-half_extents.x, -half_extents.y),
            Vec2::new(half_extents.x, -half_extents.y),
            Vec2::new(half_extents.x, half_extents.y),
            Vec2::new(-half_extents.x, half_extents.y),
        ],
        Collider2D::Capsule {
            half_height,
            radius,
        } => capsule_points(*half_height, *radius),
        Collider2D::Polygon { vertices } => vertices.clone(),
        Collider2D::Edge { points } => {
            builder.add_obstacle_polyline(&transform_points(points, transform));
            return;
        }
    };
    builder.add_obstacle_polygon(&transform_points(&points, transform));
}

fn capsule_points(half_height: f32, radius: f32) -> Vec<Vec2> {
    if half_height == 0.0 {
        return circle_footprint(Vec2::ZERO, radius);
    }
    (0..2)
        .flat_map(|cap| {
            (0..=8).map(move |segment| {
                let angle = (cap as f32 + segment as f32 / 8.0) * std::f32::consts::PI;
                let center = Vec2::new(0.0, if cap == 0 { half_height } else { -half_height });
                center + Vec2::from_angle(angle) * radius
            })
        })
        .collect()
}

fn is_static(world: &World, mut entity: Entity) -> bool {
    loop {
        if world.get_component::<Rigidbody2D>(entity).is_some() {
            return world
                .query_one::<&Rigidbody2D, Active, ()>(entity)
                .is_some_and(|body| body.get().body_type == BodyType2D::Static);
        }
        let Some(parent) = world.get_component::<Parent>(entity) else {
            return true;
        };
        entity = parent.0;
    }
}
