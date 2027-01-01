use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Active, Component, World};
use acacia_physics2d::{Collider2D, ColliderShape2D};
use glam::Vec2;

use super::mesh::{mitre, outer_normal};
use super::{Terrain2D, outline};

/// Marks a terrain whose unsupported collider was reported. A clone leaves it
/// off, so the copy reports its own.
#[derive(Component)]
#[component(clone = skip)]
pub(super) struct ShapeColliderWarning;

pub fn sync_terrain_2d_collider_system(world: &mut World) {
    let mut candidates = Vec::new();
    world.query_each::<(Entity, &Terrain2D, &Collider2D), Active, ()>(|(entity, terrain, collider)| {
        if terrain.update_collider && terrain.validate_fields().is_ok() {
            candidates.push((entity, terrain.clone(), collider.shape().clone()));
        }
    });
    for (entity, terrain, current) in candidates {
        let closed = terrain.spline().closed();
        let edge = match current {
            ColliderShape2D::Edge { .. } => true,
            ColliderShape2D::Polygon { .. } if closed => false,
            _ => {
                if world.get_component::<ShapeColliderWarning>(entity).is_none() {
                    tracing::warn!("Terrain2D requires a polygon collider for a closed shape or an edge collider");
                    world.add_component(entity, ShapeColliderWarning);
                }
                continue;
            }
        };
        let mut outline = Vec::new();
        outline::compute(terrain.spline(), terrain.collider_detail, &mut outline);
        let mut points = outline.to_glam();
        points.dedup_by(|a, b| a.distance_squared(*b) <= 1e-12);
        if closed && points.len() > 1 && points[0].distance_squared(points[points.len() - 1]) <= 1e-12 {
            points.pop();
        }
        offset_outline(&mut points, closed, terrain.collider_offset);
        let replacement = if edge {
            if closed && let Some(&first) = points.first() {
                points.push(first);
            }
            ColliderShape2D::Edge {
                points: points.to_script(),
            }
        } else {
            ColliderShape2D::Polygon {
                vertices: points.to_script(),
            }
        };
        // Only the shape follows the outline; the collider's trigger flag,
        // surface, filter and other settings stay as authored.
        if replacement != current
            && let Some(mut collider) = world.get_component_mut::<Collider2D>(entity)
        {
            collider.set_shape(replacement);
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
#[path = "tests/terrain2d_collider/mod.rs"]
mod tests;
