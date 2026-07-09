//! `character_move_2d` — kinematic character motion resolution, the 2D mirror
//! of `crates/acacia-physics/src/systems/character.rs`. Reads queued motions
//! from `CharacterMotionBuffer2D` and uses iterative shapecasts against the
//! per-world `PhysicsWorld2D` to translate the desired displacement into a
//! collision-aware effective motion (slide along surfaces, step over small
//! obstacles, optional snap-to-ground). 3D's `up` axis (`Vec3::Y`) becomes
//! `Vec2::Y` here.

use acacia_core::Entity;
use acacia_ecs::system::param::ResMut;
use acacia_ecs::Resource;
use glam::Vec2;
use hashbrown::HashMap;

use crate::components::character::{CharacterController2D, CharacterShape2D, CollisionFlags2D};
use crate::components::Rigidbody2D;
use crate::queries::{PhysicsQuery2D, QueryShape2D};
use crate::resources::PhysicsWorld2D;

// Note on self-collision: unlike the 3D analogue, where character entities
// typically carry no rapier body (the controller is pure shapecast over the
// world), 2D users may want to attach a Collider2D / Rigidbody2D to a
// character (e.g. for trigger detection on a Kinematic body). To avoid the
// shapecast self-hitting the character's own collider at t = 0, we pass the
// character entity through `PhysicsQuery2D.ignore`.

/// Pending motions queued by user code (typically from C# scripts via
/// `acacia_character_controller2d_move`). Drained each tick by
/// `character_move_2d`. 2D mirror of 3D's `CharacterMotionBuffer`.
#[derive(Default)]
pub struct CharacterMotionBuffer2D {
    pub(crate) motions: Vec<(Entity, Vec2)>,
    pub(crate) motion_map: HashMap<Entity, Vec2>,
}

impl CharacterMotionBuffer2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_motion(&mut self, entity: Entity, motion: Vec2) {
        self.motions.push((entity, motion));
    }

    pub fn drain(&mut self) -> Vec<(Entity, Vec2)> {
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

impl Resource for CharacterMotionBuffer2D {}

fn aggregate_character_motions_2d(buffer: &mut CharacterMotionBuffer2D) {
    buffer.motion_map.clear();
    for (entity, motion) in buffer.motions.drain(..) {
        let entry = buffer.motion_map.entry(entity).or_insert(Vec2::ZERO);
        *entry += motion;
    }
}

fn shape_to_query(shape: &CharacterShape2D) -> QueryShape2D {
    match shape {
        CharacterShape2D::Capsule {
            half_height,
            radius,
        } => QueryShape2D::Capsule {
            half_height: *half_height,
            radius: *radius,
        },
        CharacterShape2D::Box { half_extents } => QueryShape2D::Box {
            half_extents: *half_extents,
        },
    }
}

/// Maximum distance the character is pushed out of an initial overlap in a
/// single frame, so a deep penetration resolves over several frames rather than
/// snapping out violently. 2D mirror of the 3D constant of the same name.
const MAX_DEPENETRATION_PER_FRAME: f32 = 2.0;

/// Resolve a single character's motion against the supplied physics world.
///
/// 2D port of `crates/acacia-physics/src/systems/character.rs::resolve_motion`.
/// The "up" axis is `Vec2::Y`; the up-dot threshold (0.7) and slope-limit
/// branching are identical to the 3D version. Returns the new position,
/// collision flags, and an optional ground hit (entity + normal).
///
/// `self_entity` is excluded from every shapecast via `PhysicsQuery2D.ignore`
/// so a character with its own collider does not self-hit at t = 0. The 3D
/// analogue doesn't need this because 3D characters typically lack a rapier
/// body; in 2D the controller is happy to coexist with a Kinematic body.
fn resolve_motion(
    controller: &CharacterController2D,
    start_position: Vec2,
    motion: Vec2,
    physics_world: &PhysicsWorld2D,
    self_entity: Option<Entity>,
) -> (Vec2, CollisionFlags2D, Option<Entity>, Vec2) {
    let query_shape = shape_to_query(&controller.shape);
    let query = PhysicsQuery2D {
        layers: if controller.layers == u32::MAX {
            None
        } else {
            Some(controller.layers)
        },
        ignore: self_entity,
        ..PhysicsQuery2D::default()
    };

    let mut remaining = motion;
    let mut position = start_position;
    let mut flags = CollisionFlags2D::NONE;
    let mut ground_entity: Option<Entity> = None;
    let mut ground_normal = Vec2::ZERO;

    // If the shape starts the frame penetrating world geometry, the swept casts
    // below return a time-of-impact of 0 in every direction and the character
    // freezes. Push it back out along the contact normal first so the slide
    // loop has room to move. Capped per frame so a deep overlap resolves over a
    // few frames; an overlap within the skin width is left untouched (no jitter).
    // 2D mirror of the 3D depenetration in
    // `crates/acacia-physics/src/systems/character.rs`.
    let push =
        physics_world.depenetration(query_shape, position, 0.0, controller.skin_width, query);
    if push != Vec2::ZERO {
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
            query_shape,
            position,
            0.0,
            dir,
            dist + controller.skin_width,
            query,
        ) {
            let safe_dist = (hit.distance - controller.skin_width).max(0.0);
            position += dir * safe_dist;

            let up_dot = hit.normal.dot(Vec2::Y);
            if up_dot > 0.7 {
                flags |= CollisionFlags2D::BELOW;
            } else if up_dot < -0.7 {
                flags |= CollisionFlags2D::ABOVE;
            } else {
                flags |= CollisionFlags2D::SIDES;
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

            if flags.contains(CollisionFlags2D::SIDES) && controller.step_height > 0.0 {
                let step_up = Vec2::Y * controller.step_height;
                let step_hit =
                    physics_world.shapecast(query_shape, position + step_up, 0.0, dir, dist, query);
                if step_hit.is_none()
                    || step_hit
                        .as_ref()
                        .is_some_and(|h| h.distance > safe_dist + 0.01)
                {
                    let step_forward = position + step_up + dir * dist.min(0.5);
                    let ground_check = physics_world.shapecast(
                        query_shape,
                        step_forward,
                        0.0,
                        -Vec2::Y,
                        controller.step_height + 0.1,
                        query,
                    );
                    if let Some(ground) = ground_check {
                        position = step_forward - Vec2::Y * ground.distance;
                        remaining = Vec2::ZERO;
                        flags |= CollisionFlags2D::BELOW;
                    }
                }
            }

            if flags.contains(CollisionFlags2D::BELOW) {
                ground_entity = Some(hit.entity);
                ground_normal = hit.normal;
            }
        } else {
            position += remaining;
            remaining = Vec2::ZERO;
        }
    }

    if controller.snap_to_ground > 0.0 && !flags.contains(CollisionFlags2D::BELOW) {
        if let Some(ground_hit) = physics_world.shapecast(
            query_shape,
            position,
            0.0,
            -Vec2::Y,
            controller.snap_to_ground,
            query,
        ) {
            let snap_dist = ground_hit.distance - controller.skin_width;
            if snap_dist > 0.0 {
                position -= Vec2::Y * snap_dist;
            }
            flags |= CollisionFlags2D::BELOW;
            ground_entity = Some(ground_hit.entity);
            ground_normal = ground_hit.normal;
        }
    }

    (position, flags, ground_entity, ground_normal)
}

use acacia_ecs::system::param::Query;
use acacia_ecs::LocalTransform2D;

use crate::resources::PhysicsWorlds2D;

/// Drain `CharacterMotionBuffer2D`, fold per-entity displacements, and resolve
/// each character's motion against the rapier world it belongs to (via
/// `Rigidbody2D.world`). The corrected position is written back into the
/// entity's `LocalTransform2D` — the next FixedUpdate's `physics_sync_2d`
/// then pushes that position into the rapier body. Mirrors the 3D
/// `character_move` system.
pub fn character_move_2d(
    mut query: Query<
        '_,
        (
            Entity,
            &'static mut CharacterController2D,
            &'static mut LocalTransform2D,
            Option<&'static Rigidbody2D>,
        ),
    >,
    mut motion_buffer: ResMut<CharacterMotionBuffer2D>,
    physics_worlds: ResMut<PhysicsWorlds2D>,
) {
    aggregate_character_motions_2d(&mut motion_buffer);

    for (entity, controller, transform, rb) in query.iter_mut() {
        let motion = motion_buffer
            .motion_map
            .remove(&entity)
            .unwrap_or(Vec2::ZERO);

        // Route to the body's world. Default world 0 if no Rigidbody2D
        // (the controller can still resolve against an empty world).
        let world_id = rb.map(|r| r.world).unwrap_or_default();
        let Some(physics_world) = physics_worlds.get(world_id) else {
            // World may not exist yet (lazy creation); treat it as empty —
            // motion is unobstructed, no grounding.
            let new_position = transform.position + motion;
            controller.is_grounded = false;
            controller.ground_normal = Vec2::ZERO;
            controller.ground_entity = None;
            controller.velocity = new_position - transform.position;
            transform.position = new_position;
            continue;
        };

        let (new_position, flags, ground_entity, ground_normal) = resolve_motion(
            &controller,
            transform.position,
            motion,
            physics_world,
            Some(entity),
        );

        controller.is_grounded = flags.contains(CollisionFlags2D::BELOW);
        if controller.is_grounded {
            controller.ground_normal = if ground_normal == Vec2::ZERO {
                Vec2::Y
            } else {
                ground_normal
            };
            controller.ground_entity = ground_entity;
        } else {
            controller.ground_normal = Vec2::ZERO;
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
        let buffer = CharacterMotionBuffer2D::new();
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);
    }

    #[test]
    fn add_motion_entries() {
        let mut buffer = CharacterMotionBuffer2D::new();
        let e = Entity::new(1, 1);
        buffer.add_motion(e, Vec2::new(1.0, 0.0));
        buffer.add_motion(e, Vec2::Y);
        assert_eq!(buffer.len(), 2);
    }

    #[test]
    fn aggregate_character_motions_reuses_scratch_map() {
        let mut buffer = CharacterMotionBuffer2D::new();
        let first = Entity::new(1, 1);
        let second = Entity::new(2, 1);
        buffer.add_motion(first, Vec2::X);
        buffer.add_motion(first, Vec2::Y);
        buffer.add_motion(second, Vec2::NEG_X);

        aggregate_character_motions_2d(&mut buffer);
        let motions_capacity = buffer.motions.capacity();
        let map_capacity = buffer.motion_map.capacity();
        assert!(buffer.motions.is_empty());
        assert!(motions_capacity >= 3);
        assert!(map_capacity >= 2);
        assert_eq!(buffer.motion_map.get(&first), Some(&(Vec2::X + Vec2::Y)));
        assert_eq!(buffer.motion_map.get(&second), Some(&Vec2::NEG_X));

        buffer.motion_map.clear();
        buffer.add_motion(first, Vec2::NEG_Y);
        buffer.add_motion(second, Vec2::X);
        aggregate_character_motions_2d(&mut buffer);
        assert_eq!(buffer.motions.capacity(), motions_capacity);
        assert_eq!(buffer.motion_map.capacity(), map_capacity);
        assert_eq!(buffer.motion_map.get(&first), Some(&Vec2::NEG_Y));
        assert_eq!(buffer.motion_map.get(&second), Some(&Vec2::X));
    }

    #[test]
    fn drain_clears_buffer() {
        let mut buffer = CharacterMotionBuffer2D::new();
        buffer.motions.reserve(4);
        let capacity = buffer.motions.capacity();
        let e = Entity::new(1, 1);
        buffer.add_motion(e, Vec2::X);
        let entries = buffer.drain();
        assert_eq!(entries.len(), 1);
        assert!(buffer.is_empty());
        assert_eq!(buffer.motions.capacity(), capacity);
    }

    #[test]
    fn collision_flags_below_set_correctly() {
        let mut flags = CollisionFlags2D::NONE;
        flags |= CollisionFlags2D::BELOW;
        assert!(flags.contains(CollisionFlags2D::BELOW));
    }

    #[test]
    fn shape_to_query_capsule() {
        let shape = CharacterShape2D::Capsule {
            half_height: 0.5,
            radius: 0.3,
        };
        let query = shape_to_query(&shape);
        assert!(matches!(
            query,
            QueryShape2D::Capsule { half_height, radius }
                if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6
        ));
    }

    #[test]
    fn shape_to_query_box() {
        let shape = CharacterShape2D::Box {
            half_extents: Vec2::ONE,
        };
        let query = shape_to_query(&shape);
        assert!(matches!(query, QueryShape2D::Box { half_extents } if half_extents == Vec2::ONE));
    }

    #[test]
    fn resolve_motion_no_obstacles() {
        let controller = CharacterController2D::default();
        let physics_world = PhysicsWorld2D::new(Vec2::new(0.0, -9.81));
        let motion = Vec2::new(1.0, 0.0);
        let start = Vec2::ZERO;

        let (new_pos, flags, ground_entity, _ground_normal) =
            resolve_motion(&controller, start, motion, &physics_world, None);

        assert!(
            (new_pos.x - 1.0).abs() < 1e-5,
            "x should be 1.0, was {}",
            new_pos.x
        );
        assert!(!flags.contains(CollisionFlags2D::BELOW));
        assert!(ground_entity.is_none());
    }

    /// A flat box floor whose top edge is at y = 0.
    fn make_floor_world() -> (PhysicsWorld2D, Entity) {
        use rapier2d::prelude::*;

        let mut world = PhysicsWorld2D::new(Vec2::ZERO);
        let entity = Entity::new(5, 1);
        let body = RigidBodyBuilder::fixed()
            .translation(Vec2::new(0.0, -1.0))
            .build();
        let body_handle = world.rigid_body_set.insert(body);
        // Half-extents 10 x 1, centered at y = -1, so the top edge is at y = 0.
        let collider = ColliderBuilder::cuboid(10.0, 1.0).build();
        let ch =
            world
                .collider_set
                .insert_with_parent(collider, body_handle, &mut world.rigid_body_set);
        world.collider_to_entity.insert(ch, entity);
        world.step(1.0 / 60.0);
        (world, entity)
    }

    /// 2D mirror of the 3D `penetrating_box_escapes_and_walks`: a box that starts
    /// the frame penetrating the floor by 0.45 m escapes and then walks at full
    /// speed, instead of freezing in place (finding #52 in 2D).
    #[test]
    fn penetrating_box_escapes_and_walks_2d() {
        let (world, _floor) = make_floor_world();
        let half = Vec2::new(0.4, 0.9);
        let controller = CharacterController2D {
            shape: CharacterShape2D::Box { half_extents: half },
            step_height: 0.0,
            ..CharacterController2D::default()
        };
        let rest_y = half.y; // bottom edge rests on the floor at y = 0.
        let mut position = Vec2::new(0.0, rest_y - 0.45);
        let walk = Vec2::new(0.2, 0.0);

        let mut total_x = 0.0;
        let mut escaped = false;
        for _ in 0..16 {
            let (new_pos, _flags, _ge, _gn) =
                resolve_motion(&controller, position, walk, &world, None);
            total_x += new_pos.x - position.x;
            if new_pos.y - half.y >= -1e-4 {
                escaped = true;
            }
            position = new_pos;
        }

        assert!(escaped, "box never escaped the floor overlap");
        assert!(
            total_x > 3.0,
            "box should walk at full speed after escaping, advanced only {total_x}"
        );
    }

    /// 2D mirror of `resting_contact_does_not_jitter`: a character resting on the
    /// floor (within the skin) is not nudged vertically while walking laterally.
    #[test]
    fn resting_contact_does_not_jitter_2d() {
        let (world, _floor) = make_floor_world();
        let controller = CharacterController2D::default();
        let rest_y = 0.8;
        let mut position = Vec2::new(0.0, rest_y + controller.skin_width);
        let walk = Vec2::new(0.05, 0.0);

        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for _ in 0..32 {
            let (new_pos, _flags, _ge, _gn) =
                resolve_motion(&controller, position, walk, &world, None);
            min_y = min_y.min(new_pos.y);
            max_y = max_y.max(new_pos.y);
            position = new_pos;
        }

        assert!(
            max_y - min_y < 1e-3,
            "resting character pumped vertically: y span {}",
            max_y - min_y
        );
    }
}
