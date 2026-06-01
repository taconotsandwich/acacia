use acacia_core::Entity;
use acacia_ecs::system::param::ResMut;
use acacia_ecs::Resource;
use glam::Vec3;
use hashbrown::HashMap;

use crate::components::character::{CharacterController3D, CharacterShape, CollisionFlags};
use crate::queries::QueryShape;
use crate::resources::PhysicsWorld;

#[derive(Default)]
pub struct CharacterMotionBuffer {
    pub(crate) motions: Vec<(Entity, Vec3)>,
}

impl CharacterMotionBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_motion(&mut self, entity: Entity, motion: Vec3) {
        self.motions.push((entity, motion));
    }

    pub fn drain(&mut self) -> Vec<(Entity, Vec3)> {
        std::mem::take(&mut self.motions)
    }

    pub fn len(&self) -> usize {
        self.motions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.motions.is_empty()
    }
}

impl Resource for CharacterMotionBuffer {}

fn shape_to_query(shape: &CharacterShape) -> QueryShape {
    match shape {
        CharacterShape::Capsule {
            half_height,
            radius,
        } => QueryShape::Capsule {
            half_height: *half_height,
            radius: *radius,
        },
        CharacterShape::Box { half_extents } => QueryShape::Box {
            half_extents: *half_extents,
        },
    }
}

/// Resolve a single character's motion against the physics world.
///
/// Returns the new position, collision flags, and optional ground hit entity/normal.
fn resolve_motion(
    controller: &CharacterController3D,
    start_position: Vec3,
    motion: Vec3,
    physics_world: &PhysicsWorld,
) -> (Vec3, CollisionFlags, Option<Entity>, Vec3) {
    let query_shape = shape_to_query(&controller.shape);
    let mut remaining = motion;
    let mut position = start_position;
    let mut flags = CollisionFlags::NONE;
    let mut ground_entity: Option<Entity> = None;
    let mut ground_normal = Vec3::ZERO;

    for _ in 0..controller.max_iterations {
        if remaining.length_squared() < 1e-8 {
            break;
        }

        let dir = remaining.normalize_or_zero();
        let dist = remaining.length();

        if let Some(hit) = physics_world.shapecast(
            &query_shape,
            position,
            dir,
            dist + controller.skin_width,
            controller.layers,
        ) {
            let safe_dist = (hit.distance - controller.skin_width).max(0.0);
            position += dir * safe_dist;

            let up_dot = hit.normal.dot(Vec3::Y);
            if up_dot > 0.7 {
                flags |= CollisionFlags::BELOW;
            } else if up_dot < -0.7 {
                flags |= CollisionFlags::ABOVE;
            } else {
                flags |= CollisionFlags::SIDES;
            }

            let slope_angle = up_dot.acos();
            if slope_angle > controller.slope_limit && up_dot > 0.0 {
                let slide = remaining - hit.normal * remaining.dot(hit.normal);
                remaining = slide;
            } else {
                let moved = dir * safe_dist;
                remaining -= moved;
                let slide = remaining - hit.normal * remaining.dot(hit.normal);
                remaining = slide;
            }

            if flags.contains(CollisionFlags::SIDES) && controller.step_height > 0.0 {
                let step_up = Vec3::Y * controller.step_height;
                let step_hit = physics_world.shapecast(
                    &query_shape,
                    position + step_up,
                    dir,
                    dist,
                    controller.layers,
                );
                if step_hit.is_none()
                    || step_hit
                        .as_ref()
                        .is_some_and(|h| h.distance > safe_dist + 0.01)
                {
                    let step_forward = position + step_up + dir * dist.min(0.5);
                    let ground_check = physics_world.shapecast(
                        &query_shape,
                        step_forward,
                        -Vec3::Y,
                        controller.step_height + 0.1,
                        controller.layers,
                    );
                    if let Some(ground) = ground_check {
                        position = step_forward - Vec3::Y * ground.distance;
                        remaining = Vec3::ZERO;
                        flags |= CollisionFlags::BELOW;
                    }
                }
            }

            if flags.contains(CollisionFlags::BELOW) {
                ground_entity = Some(hit.entity);
                ground_normal = hit.normal;
            }
        } else {
            position += remaining;
            remaining = Vec3::ZERO;
        }
    }

    if controller.snap_to_ground > 0.0 && !flags.contains(CollisionFlags::BELOW) {
        if let Some(ground_hit) = physics_world.shapecast(
            &query_shape,
            position,
            -Vec3::Y,
            controller.snap_to_ground,
            controller.layers,
        ) {
            let snap_dist = ground_hit.distance - controller.skin_width;
            if snap_dist > 0.0 {
                position -= Vec3::Y * snap_dist;
            }
            flags |= CollisionFlags::BELOW;
            ground_entity = Some(ground_hit.entity);
            ground_normal = ground_hit.normal;
        }
    }

    (position, flags, ground_entity, ground_normal)
}

use acacia_ecs::system::param::Query;
use acacia_ecs::LocalTransform3D;

pub fn character_move(
    mut query: Query<
        '_,
        (
            Entity,
            &'static mut CharacterController3D,
            &'static mut LocalTransform3D,
        ),
    >,
    mut motion_buffer: ResMut<CharacterMotionBuffer>,
    physics_world: ResMut<PhysicsWorld>,
) {
    let motions: Vec<(Entity, Vec3)> = motion_buffer.motions.drain(..).collect();

    let mut motion_map: HashMap<Entity, Vec3> = HashMap::new();
    for (entity, motion) in motions {
        let entry = motion_map.entry(entity).or_insert(Vec3::ZERO);
        *entry += motion;
    }

    for (entity, controller, transform) in query.iter_mut() {
        let motion = motion_map.remove(&entity).unwrap_or(Vec3::ZERO);

        let (new_position, flags, ground_entity, ground_normal) =
            resolve_motion(controller, transform.position, motion, &physics_world);

        controller.is_grounded = flags.contains(CollisionFlags::BELOW);
        if controller.is_grounded {
            controller.ground_normal = if ground_normal == Vec3::ZERO {
                Vec3::Y
            } else {
                ground_normal
            };
            controller.ground_entity = ground_entity;
        } else {
            controller.ground_normal = Vec3::ZERO;
            controller.ground_entity = None;
        }
        controller.velocity = new_position - transform.position;

        transform.position = new_position;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_buffer_empty_by_default() {
        let buffer = CharacterMotionBuffer::new();
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);
    }

    #[test]
    fn add_motion_entries() {
        let mut buffer = CharacterMotionBuffer::new();
        let e = Entity::new(1, 1);
        buffer.add_motion(e, Vec3::new(1.0, 0.0, 0.0));
        buffer.add_motion(e, Vec3::Y);
        assert_eq!(buffer.len(), 2);
    }

    #[test]
    fn drain_clears_buffer() {
        let mut buffer = CharacterMotionBuffer::new();
        let e = Entity::new(1, 1);
        buffer.add_motion(e, Vec3::X);
        let entries = buffer.drain();
        assert_eq!(entries.len(), 1);
        assert!(buffer.is_empty());
    }

    #[test]
    fn collision_flags_below_set_correctly() {
        let mut flags = CollisionFlags::NONE;
        flags |= CollisionFlags::BELOW;
        assert!(flags.contains(CollisionFlags::BELOW));
    }

    #[test]
    fn shape_to_query_capsule() {
        let shape = CharacterShape::Capsule {
            half_height: 0.5,
            radius: 0.3,
        };
        let query = shape_to_query(&shape);
        assert!(matches!(
            query,
            QueryShape::Capsule {
                half_height,
                radius
            } if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6
        ));
    }

    #[test]
    fn shape_to_query_box() {
        let shape = CharacterShape::Box {
            half_extents: Vec3::ONE,
        };
        let query = shape_to_query(&shape);
        assert!(matches!(query, QueryShape::Box { half_extents } if half_extents == Vec3::ONE));
    }

    #[test]
    fn resolve_motion_no_obstacles() {
        let controller = CharacterController3D::default();
        let physics_world = PhysicsWorld::new();
        let motion = Vec3::new(1.0, 0.0, 0.0);
        let start = Vec3::ZERO;

        let (new_pos, flags, ground_entity, _ground_normal) =
            resolve_motion(&controller, start, motion, &physics_world);

        assert!(
            (new_pos.x - 1.0).abs() < 1e-5,
            "x should be 1.0, was {}",
            new_pos.x
        );
        assert!(!flags.contains(CollisionFlags::BELOW));
        assert!(ground_entity.is_none());
    }
}
