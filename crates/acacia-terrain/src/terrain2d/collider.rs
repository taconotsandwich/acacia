use acacia_core::Entity;
use acacia_ecs::{Active, Component, World};
use acacia_physics2d::Collider2D;
use glam::Vec2;

use super::mesh::{mitre, outer_normal};
use super::{Terrain2D, outline};

#[derive(Component)]
pub(super) struct ShapeColliderWarning;

pub fn sync_terrain2d_collider_system(world: &mut World) {
    let mut candidates = Vec::new();
    world.query_each::<(Entity, &Terrain2D, &Collider2D), Active, ()>(
        |(entity, terrain, collider)| {
            if terrain.update_collider && terrain.validate().is_ok() {
                candidates.push((entity, terrain.clone(), collider.clone()));
            }
        },
    );
    for (entity, terrain, current) in candidates {
        let supported = matches!(current, Collider2D::Edge { .. })
            || (!terrain.is_open_ended && matches!(current, Collider2D::Polygon { .. }));
        if !supported {
            if world
                .get_component::<ShapeColliderWarning>(entity)
                .is_none()
            {
                tracing::warn!(
                    "Terrain2D requires a polygon collider for a closed shape or an edge collider"
                );
                world.add_component(entity, ShapeColliderWarning);
            }
            continue;
        }
        let mut points = Vec::new();
        outline::compute(
            terrain.points(),
            terrain.is_open_ended,
            terrain.collider_detail,
            &mut points,
        );
        points.dedup_by(|a, b| a.distance_squared(*b) <= 1e-12);
        if !terrain.is_open_ended
            && points.len() > 1
            && points[0].distance_squared(points[points.len() - 1]) <= 1e-12
        {
            points.pop();
        }
        offset_outline(&mut points, !terrain.is_open_ended, terrain.collider_offset);
        let replacement = match current {
            Collider2D::Polygon { .. } => Collider2D::polygon(points),
            Collider2D::Edge { .. } => {
                if !terrain.is_open_ended {
                    if let Some(&first) = points.first() {
                        points.push(first);
                    }
                }
                Collider2D::edge(points)
            }
            _ => unreachable!("unsupported collider handled above"),
        };
        if replacement != current {
            world.add_component(entity, replacement);
        }
    }
}

fn offset_outline(points: &mut [Vec2], closed: bool, offset: f32) {
    if offset == 0.0 || points.len() < 2 {
        return;
    }
    let count = points.len();
    let normals: Vec<_> = (0..count - usize::from(!closed))
        .map(|index| outer_normal(points[(index + 1) % count] - points[index], closed))
        .collect();
    for (index, point) in points.iter_mut().enumerate() {
        let normal = if !closed && index == 0 {
            normals[0]
        } else if !closed && index + 1 == count {
            normals[count - 2]
        } else {
            mitre(normals[(index + count - 1) % count], normals[index])
        };
        *point += normal * offset;
    }
}

#[cfg(test)]
#[path = "../tests/terrain2d_collider/mod.rs"]
mod tests;
