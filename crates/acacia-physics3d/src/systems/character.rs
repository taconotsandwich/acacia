use acacia_core::Entity;
use acacia_ecs::system::param::ResMut;
use acacia_ecs::Resource;
use glam::{Quat, Vec3};
use hashbrown::HashMap;

use crate::components::character::{CharacterController3D, CharacterShape3D, CollisionFlags3D};
use crate::queries::QueryShape3D;
use crate::resources::PhysicsWorld3D;

#[derive(Default)]
pub struct CharacterMotionBuffer3D {
    pub(crate) motions: Vec<(Entity, Vec3)>,
    motion_map: HashMap<Entity, Vec3>,
}

impl CharacterMotionBuffer3D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_motion(&mut self, entity: Entity, motion: Vec3) {
        self.motions.push((entity, motion));
    }

    pub fn drain(&mut self) -> Vec<(Entity, Vec3)> {
        let mut drained = Vec::with_capacity(self.motions.len());
        drained.extend(self.motions.drain(..));
        drained
    }

    pub fn len(&self) -> usize {
        self.motions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.motions.is_empty()
    }
}

impl Resource for CharacterMotionBuffer3D {}

fn aggregate_character_motions(buffer: &mut CharacterMotionBuffer3D) {
    buffer.motion_map.clear();
    for (entity, motion) in buffer.motions.drain(..) {
        let entry = buffer.motion_map.entry(entity).or_insert(Vec3::ZERO);
        *entry += motion;
    }
}

#[doc(hidden)]
pub fn shape_to_query(shape: &CharacterShape3D) -> QueryShape3D {
    match shape {
        CharacterShape3D::Capsule {
            half_height,
            radius,
        } => QueryShape3D::Capsule {
            half_height: *half_height,
            radius: *radius,
        },
        CharacterShape3D::Box { half_extents } => QueryShape3D::Box {
            half_extents: *half_extents,
        },
    }
}

/// Maximum distance the character is pushed out of an initial overlap in a
/// single frame. A deep penetration (e.g. a spawn several metres inside the
/// world) is resolved over several frames rather than snapped out violently,
/// which keeps the correction visually smooth and avoids tunnelling past thin
/// geometry on the far side.
#[doc(hidden)]
pub const MAX_DEPENETRATION_PER_FRAME: f32 = 2.0;

/// Resolve a single character's motion against the physics world.
///
/// Returns the new position, collision flags, and optional ground hit entity/normal.
#[doc(hidden)]
pub fn resolve_motion(
    controller: &CharacterController3D,
    start_position: Vec3,
    motion: Vec3,
    physics_world: &PhysicsWorld3D,
) -> (Vec3, CollisionFlags3D, Option<Entity>, Vec3) {
    let query_shape = shape_to_query(&controller.shape);
    let mut remaining = motion;
    let mut position = start_position;
    let mut flags = CollisionFlags3D::NONE;
    let mut ground_entity: Option<Entity> = None;
    let mut ground_normal = Vec3::ZERO;

    // If the shape starts the frame penetrating world geometry, the swept casts
    // below return a time-of-impact of 0 in every direction and the character
    // freezes. Push it back out along the contact normal first so the slide
    // loop has room to move. The push is capped per frame so a deep overlap
    // resolves over a few frames instead of teleporting; an overlap within the
    // skin width is treated as resting contact and left untouched (no jitter).
    let push = physics_world.depenetration(
        &query_shape,
        position,
        Quat::IDENTITY,
        controller.skin_width,
        controller.layers,
    );
    if push != Vec3::ZERO {
        let push_dist = push.length();
        let capped = push_dist.min(MAX_DEPENETRATION_PER_FRAME);
        position += push / push_dist * capped;
    }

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
                flags |= CollisionFlags3D::BELOW;
            } else if up_dot < -0.7 {
                flags |= CollisionFlags3D::ABOVE;
            } else {
                flags |= CollisionFlags3D::SIDES;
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

            if flags.contains(CollisionFlags3D::SIDES) && controller.step_height > 0.0 {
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
                        flags |= CollisionFlags3D::BELOW;
                    }
                }
            }

            if flags.contains(CollisionFlags3D::BELOW) {
                ground_entity = Some(hit.entity);
                ground_normal = hit.normal;
            }
        } else {
            position += remaining;
            remaining = Vec3::ZERO;
        }
    }

    // Only snap down to the ground when the requested motion is not rising.
    // Snapping during an upward motion (e.g. the first frame of a jump) would
    // yank the character back to the floor it is trying to leave. A jump escapes
    // today only because its launch speed happens to exceed the snap cast
    // distance; gating on motion.y makes that correctness explicit, not
    // incidental. Lateral motion (y == 0) still snaps so the character stays
    // glued while walking over ledges and small dips.
    if controller.snap_to_ground > 0.0
        && motion.y <= 0.0
        && !flags.contains(CollisionFlags3D::BELOW)
    {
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
            flags |= CollisionFlags3D::BELOW;
            ground_entity = Some(ground_hit.entity);
            ground_normal = ground_hit.normal;
        }
    }

    (position, flags, ground_entity, ground_normal)
}

use acacia_ecs::system::param::Query;
use acacia_ecs::{Active, LocalTransform3D};

pub fn character_move(
    mut query: Query<
        '_,
        (
            Entity,
            &'static mut CharacterController3D,
            &'static mut LocalTransform3D,
        ),
        Active,
    >,
    mut motion_buffer: ResMut<CharacterMotionBuffer3D>,
    physics_world: ResMut<PhysicsWorld3D>,
) {
    aggregate_character_motions(&mut motion_buffer);

    for (entity, controller, transform) in query.iter_mut() {
        let motion = motion_buffer
            .motion_map
            .remove(&entity)
            .unwrap_or(Vec3::ZERO);

        let (new_position, flags, ground_entity, ground_normal) =
            resolve_motion(controller, transform.position, motion, &physics_world);

        controller.is_grounded = flags.contains(CollisionFlags3D::BELOW);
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
    motion_buffer.motion_map.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_buffer_empty_by_default() {
        let buffer = CharacterMotionBuffer3D::new();
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);
    }

    #[test]
    fn add_motion_entries() {
        let mut buffer = CharacterMotionBuffer3D::new();
        let e = Entity::new(1, 1);
        buffer.add_motion(e, Vec3::new(1.0, 0.0, 0.0));
        buffer.add_motion(e, Vec3::Y);
        assert_eq!(buffer.len(), 2);
    }

    #[test]
    fn aggregate_character_motions_reuses_scratch_map() {
        let mut buffer = CharacterMotionBuffer3D::new();
        let first = Entity::new(1, 1);
        let second = Entity::new(2, 1);
        buffer.add_motion(first, Vec3::X);
        buffer.add_motion(first, Vec3::Y);
        buffer.add_motion(second, Vec3::Z);

        aggregate_character_motions(&mut buffer);
        let capacity = buffer.motion_map.capacity();
        assert!(buffer.motions.is_empty());
        assert!(capacity >= 2);
        assert_eq!(buffer.motion_map.get(&first), Some(&(Vec3::X + Vec3::Y)));
        assert_eq!(buffer.motion_map.get(&second), Some(&Vec3::Z));

        buffer.motion_map.clear();
        buffer.add_motion(first, Vec3::NEG_X);
        buffer.add_motion(second, Vec3::NEG_Z);
        aggregate_character_motions(&mut buffer);
        assert_eq!(buffer.motion_map.capacity(), capacity);
        assert_eq!(buffer.motion_map.get(&first), Some(&Vec3::NEG_X));
        assert_eq!(buffer.motion_map.get(&second), Some(&Vec3::NEG_Z));
    }

    #[test]
    fn drain_clears_buffer() {
        let mut buffer = CharacterMotionBuffer3D::new();
        buffer.motions.reserve(4);
        let capacity = buffer.motions.capacity();
        let e = Entity::new(1, 1);
        buffer.add_motion(e, Vec3::X);
        let entries = buffer.drain();
        assert_eq!(entries.len(), 1);
        assert!(buffer.is_empty());
        assert_eq!(buffer.motions.capacity(), capacity);
    }

    #[test]
    fn collision_flags_below_set_correctly() {
        let mut flags = CollisionFlags3D::NONE;
        flags |= CollisionFlags3D::BELOW;
        assert!(flags.contains(CollisionFlags3D::BELOW));
    }

    #[test]
    fn shape_to_query_capsule() {
        let shape = CharacterShape3D::Capsule {
            half_height: 0.5,
            radius: 0.3,
        };
        let query = shape_to_query(&shape);
        assert!(matches!(
            query,
            QueryShape3D::Capsule {
                half_height,
                radius
            } if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6
        ));
    }

    #[test]
    fn shape_to_query_box() {
        let shape = CharacterShape3D::Box {
            half_extents: Vec3::ONE,
        };
        let query = shape_to_query(&shape);
        assert!(matches!(query, QueryShape3D::Box { half_extents } if half_extents == Vec3::ONE));
    }
}
