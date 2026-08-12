//! Dynamic obstacle observation + carving system. Per spec §5 it runs in
//! `Phase::FixedUpdate` in set `"NavObstacleCarve"`, before the agent and
//! RVO systems. Each tick:
//!
//! 1. Refresh the RVO static-obstacle list from every present obstacle.
//! 2. Mark the navmesh dirty when an obstacle has moved more than its
//!    `carve_move_threshold` since the previous tick.
//! 3. For each dirty agent type, re-carve the base navmesh against the
//!    full set of present `carve: true` obstacles and install the result
//!    as the carved variant. If no carving obstacles exist for that agent
//!    type, drop the carved variant entirely.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, GlobalTransform2D, GlobalTransform3D};
use glam::{Vec2, Vec3};

use crate::components::{NavMeshObstacle2D, NavMeshObstacle3D, ObstacleShape2D};
use crate::obstacle::{obstacle_footprint, ObstacleShape3D, ObstacleVolume};
use crate::resources::NavigationWorld;
use crate::rvo::RvoSimulation;

/// Observe `NavMeshObstacle3D` movement: refresh the RVO static-obstacle list,
/// flag the navmesh dirty when an obstacle has moved beyond its
/// `carve_move_threshold`, and re-carve every dirty agent-type variant
/// against the current obstacle set.
pub fn nav_mesh_obstacle_system(
    obstacles: Query<(Entity, &NavMeshObstacle3D, &GlobalTransform3D), Active>,
    obstacles_2d: Query<(Entity, &NavMeshObstacle2D, &GlobalTransform2D), Active>,
    mut nav_world: ResMut<NavigationWorld>,
    mut rvo: ResMut<RvoSimulation>,
) {
    // Rebuild the RVO static obstacle list every tick. Cheap when the
    // obstacle set is small; carving below is rate-limited by the dirty
    // flag so its cost is independent of the RVO refresh.
    rvo.clear_static_obstacles();

    let mut seen: Vec<Entity> = Vec::new();
    let mut any_moved = false;
    // Collected per-entity obstacle records (carving-relevant only).
    let mut present_carving: Vec<(NavMeshObstacle3D, Vec3, glam::Quat)> = Vec::new();
    let mut present_carving_2d: Vec<(NavMeshObstacle2D, Vec2)> = Vec::new();

    for (entity, obstacle, transform) in obstacles.iter() {
        seen.push(entity);

        // Push obstacle footprint segments into RVO. Box obstacles become
        // four XZ-axis-aligned wall segments; cylinders become a square
        // bounding box. Carving below uses a more accurate convex polygon.
        for segment in footprint_segments(transform.position, &obstacle.shape) {
            rvo.add_static_obstacle(segment.0, segment.1);
        }

        if obstacle.carve {
            present_carving.push((obstacle.clone(), transform.position, transform.rotation));
        }

        // Check movement since the previous tick. The very first tick
        // initializes the cache without flagging the navmesh dirty -- a
        // freshly-spawned obstacle is "where it was" the first time we
        // see it.
        let previous = nav_world
            .obstacle_last_positions
            .insert(entity, transform.position);
        if let Some(prev_pos) = previous {
            let moved = transform.position.distance(prev_pos);
            if moved > obstacle.carve_move_threshold {
                any_moved = true;
                if !obstacle.carve {
                    tracing::debug!(
                        "obstacle {:?} moved {:.3} m but carve is disabled; skipping navmesh dirty flag",
                        entity,
                        moved
                    );
                } else {
                    tracing::debug!(
                        "obstacle {:?} moved {:.3} m (> {:.3}); marking navmesh dirty",
                        entity,
                        moved,
                        obstacle.carve_move_threshold
                    );
                }
            }
        } else if obstacle.carve {
            // First time we see this obstacle: a freshly-spawned obstacle
            // must dirty the mesh so it actually carves out walkable space.
            any_moved = true;
        }
    }

    for (entity, obstacle, transform) in obstacles_2d.iter() {
        seen.push(entity);

        for segment in footprint_segments_2d(transform.position, &obstacle.shape) {
            rvo.add_static_obstacle(segment.0, segment.1);
        }

        if obstacle.carve {
            present_carving_2d.push((obstacle.clone(), transform.position));
        }

        let pos = Vec3::new(transform.position.x, 0.0, transform.position.y);
        let previous = nav_world.obstacle_last_positions.insert(entity, pos);
        if let Some(prev_pos) = previous {
            let moved = pos.distance(prev_pos);
            if moved > obstacle.carve_move_threshold {
                any_moved = true;
                if !obstacle.carve {
                    tracing::debug!(
                        "2D obstacle {:?} moved {:.3} m but carve is disabled; skipping navmesh dirty flag",
                        entity,
                        moved
                    );
                } else {
                    tracing::debug!(
                        "2D obstacle {:?} moved {:.3} m (> {:.3}); marking navmesh dirty",
                        entity,
                        moved,
                        obstacle.carve_move_threshold
                    );
                }
            }
        } else if obstacle.carve {
            any_moved = true;
        }
    }

    // Garbage-collect entries for obstacles that no longer exist (entity
    // destroyed). Their removal also dirties the navmesh because the
    // carved variant must restore the navmesh under them.
    let stale: Vec<Entity> = nav_world
        .obstacle_last_positions
        .keys()
        .copied()
        .filter(|e| !seen.contains(e))
        .collect();
    if !stale.is_empty() {
        any_moved = true;
    }
    for entity in stale {
        nav_world.obstacle_last_positions.remove(&entity);
    }

    if any_moved {
        nav_world.mark_all_navmeshes_dirty();
    }

    // Drain the dirty set and re-carve each affected agent type. We snapshot
    // the agent types first so we can borrow the radius lookup without
    // contending with the recarve mutable borrow.
    let dirty = nav_world.take_dirty_navmeshes();
    if dirty.is_empty() {
        return;
    }
    let radius_lookup: Vec<(u32, f32)> = nav_world
        .agent_types()
        .iter()
        .map(|a| (a.id, a.radius))
        .collect();

    for agent_type_id in dirty {
        let agent_radius = radius_lookup
            .iter()
            .find(|(id, _)| *id == agent_type_id)
            .map(|(_, r)| *r)
            .unwrap_or(0.5);

        // Collect every carving obstacle's volume (XZ footprint + Y
        // extent), expanded by this agent type's radius. Box obstacles
        // produce one rounded rectangle; cylinders produce a 16-gon. Each
        // shape becomes one or more convex volumes -- box/cylinder both
        // return exactly one.
        let mut volumes: Vec<ObstacleVolume> =
            Vec::with_capacity(present_carving.len() + present_carving_2d.len());
        for (obstacle, pos, rot) in &present_carving {
            for vol in obstacle_footprint(&obstacle.shape, *pos, *rot, agent_radius) {
                if vol.footprint_xz.len() >= 3 {
                    volumes.push(vol);
                }
            }
        }
        for (obstacle, pos) in &present_carving_2d {
            let shape = obstacle_shape_2d_to_3d(&obstacle.shape);
            let pos3 = Vec3::new(pos.x, 0.0, pos.y);
            for vol in obstacle_footprint(&shape, pos3, glam::Quat::IDENTITY, agent_radius) {
                if vol.footprint_xz.len() >= 3 {
                    volumes.push(vol);
                }
            }
        }

        if volumes.is_empty() {
            nav_world.clear_carved(agent_type_id);
        } else {
            nav_world.recarve(agent_type_id, &volumes);
        }
    }
}

/// Approximate the XZ footprint of an obstacle as a set of line segments
/// that RVO can use as static walls. Box obstacles become the four edges
/// of their axis-aligned rectangle; cylinders are approximated by the same
/// axis-aligned rectangle (radius is used as the half-extent on both axes).
fn footprint_segments(center: Vec3, shape: &ObstacleShape3D) -> Vec<(Vec2, Vec2)> {
    let (hx, hz) = match *shape {
        ObstacleShape3D::Box { half_extents } => (half_extents.x, half_extents.z),
        ObstacleShape3D::Cylinder { radius, .. } => (radius, radius),
    };
    let cx = center.x;
    let cz = center.z;
    let min = Vec2::new(cx - hx, cz - hz);
    let max = Vec2::new(cx + hx, cz + hz);
    vec![
        (Vec2::new(min.x, min.y), Vec2::new(max.x, min.y)),
        (Vec2::new(max.x, min.y), Vec2::new(max.x, max.y)),
        (Vec2::new(max.x, max.y), Vec2::new(min.x, max.y)),
        (Vec2::new(min.x, max.y), Vec2::new(min.x, min.y)),
    ]
}

fn footprint_segments_2d(center: Vec2, shape: &ObstacleShape2D) -> Vec<(Vec2, Vec2)> {
    let (hx, hy) = match *shape {
        ObstacleShape2D::Box { half_extents } => (half_extents.x, half_extents.y),
        ObstacleShape2D::Circle { radius } => (radius, radius),
    };
    let min = Vec2::new(center.x - hx, center.y - hy);
    let max = Vec2::new(center.x + hx, center.y + hy);
    vec![
        (Vec2::new(min.x, min.y), Vec2::new(max.x, min.y)),
        (Vec2::new(max.x, min.y), Vec2::new(max.x, max.y)),
        (Vec2::new(max.x, max.y), Vec2::new(min.x, max.y)),
        (Vec2::new(min.x, max.y), Vec2::new(min.x, min.y)),
    ]
}

fn obstacle_shape_2d_to_3d(shape: &ObstacleShape2D) -> ObstacleShape3D {
    match *shape {
        ObstacleShape2D::Box { half_extents } => ObstacleShape3D::Box {
            half_extents: Vec3::new(half_extents.x, 0.5, half_extents.y),
        },
        ObstacleShape2D::Circle { radius } => ObstacleShape3D::Cylinder {
            radius,
            height: 1.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_footprint_has_four_segments() {
        let segs = footprint_segments(
            Vec3::ZERO,
            &ObstacleShape3D::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        assert_eq!(segs.len(), 4);
    }

    #[test]
    fn cylinder_footprint_uses_radius_for_both_axes() {
        let segs = footprint_segments(
            Vec3::new(2.0, 0.0, 3.0),
            &ObstacleShape3D::Cylinder {
                radius: 0.5,
                height: 2.0,
            },
        );
        assert_eq!(segs.len(), 4);
        // Bottom edge: (1.5, 2.5) - (2.5, 2.5).
        let (a, b) = segs[0];
        assert!((a.x - 1.5).abs() < 1e-5);
        assert!((b.x - 2.5).abs() < 1e-5);
    }
}
