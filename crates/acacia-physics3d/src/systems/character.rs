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

fn shape_to_query(shape: &CharacterShape3D) -> QueryShape3D {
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
const MAX_DEPENETRATION_PER_FRAME: f32 = 2.0;

/// Resolve a single character's motion against the physics world.
///
/// Returns the new position, collision flags, and optional ground hit entity/normal.
fn resolve_motion(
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

    #[test]
    fn resolve_motion_no_obstacles() {
        let controller = CharacterController3D::default();
        let physics_world = PhysicsWorld3D::new();
        let motion = Vec3::new(1.0, 0.0, 0.0);
        let start = Vec3::ZERO;

        let (new_pos, flags, ground_entity, _ground_normal) =
            resolve_motion(&controller, start, motion, &physics_world);

        assert!(
            (new_pos.x - 1.0).abs() < 1e-5,
            "x should be 1.0, was {}",
            new_pos.x
        );
        assert!(!flags.contains(CollisionFlags3D::BELOW));
        assert!(ground_entity.is_none());
    }

    /// A flat cuboid floor at y = 0 (top face), big enough to stand on.
    fn make_floor_world() -> (PhysicsWorld3D, Entity) {
        use rapier3d::prelude::*;

        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(5, 1);
        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, -1.0, 0.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        // Half-extents 10 x 1 x 10, centered at y = -1, so the top face is at y = 0.
        let collider = ColliderBuilder::cuboid(10.0, 1.0, 10.0).build();
        world.insert_collider(entity, collider, body_handle);

        world.integration_parameters.dt = 1.0 / 60.0;
        world.step_simulation(&Vector::ZERO);
        (world, entity)
    }

    /// A small upward motion (slower than the snap-to-ground cast distance) must
    /// NOT be snapped back down to the floor: the character is trying to leave the
    /// ground (a slow rise / first jump frame) and snapping would cancel it.
    #[test]
    fn slow_rise_is_not_snapped_to_ground() {
        let (world, _floor) = make_floor_world();
        let controller = CharacterController3D::default();
        let rest_y = 0.8; // half_height + radius for the default capsule.

        // Rise by less than snap_to_ground (0.1) from rest. Pre-fix this would be
        // snapped straight back to the floor; post-fix it keeps the gained height.
        let rise = 0.05;
        let start = Vec3::new(0.0, rest_y, 0.0);
        let motion = Vec3::new(0.0, rise, 0.0);

        let (new_pos, flags, _ground_entity, _ground_normal) =
            resolve_motion(&controller, start, motion, &world);

        assert!(
            (new_pos.y - (rest_y + rise)).abs() < 1e-3,
            "slow rise was snapped back: y = {}, expected {}",
            new_pos.y,
            rest_y + rise
        );
        assert!(
            !flags.contains(CollisionFlags3D::BELOW),
            "rising character must not be reported grounded by the snap path"
        );
    }

    /// Lateral motion still snaps the character to the floor so it stays glued
    /// while walking (the snap path keeps it from floating a hair above ground).
    /// The snap intentionally leaves a skin_width gap, so the resting height is
    /// rest_y + skin_width.
    #[test]
    fn lateral_motion_still_snaps_to_ground() {
        let (world, floor) = make_floor_world();
        let controller = CharacterController3D::default();
        let rest_y = 0.8;
        let settle_y = rest_y + controller.skin_width;

        // Start above the snapped resting height (but within snap distance) and
        // move sideways: the snap path must pull the character back down.
        let start = Vec3::new(0.0, rest_y + 0.05, 0.0);
        let motion = Vec3::new(0.1, 0.0, 0.0);

        let (new_pos, flags, ground_entity, _ground_normal) =
            resolve_motion(&controller, start, motion, &world);

        assert!(
            (new_pos.y - settle_y).abs() < 1e-3,
            "lateral motion should snap to ground: y = {}, expected {}",
            new_pos.y,
            settle_y
        );
        assert!(new_pos.x > 0.0, "lateral motion should advance in x");
        assert!(
            flags.contains(CollisionFlags3D::BELOW),
            "lateral motion over ground must stay grounded"
        );
        assert_eq!(ground_entity, Some(floor));
    }

    /// A trimesh floor (two triangles) at y = 0, big enough to stand on.
    fn make_trimesh_floor_world() -> (PhysicsWorld3D, Entity) {
        use rapier3d::prelude::*;

        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(7, 1);
        let body = RigidBodyBuilder::fixed().build();
        let body_handle = world.insert_body(entity, body);
        // A 20x20 quad in the y = 0 plane, split into two triangles, winding so
        // the upward (+Y) face is the front.
        let collider = ColliderBuilder::trimesh(
            vec![
                Vector::new(-10.0, 0.0, -10.0),
                Vector::new(10.0, 0.0, -10.0),
                Vector::new(10.0, 0.0, 10.0),
                Vector::new(-10.0, 0.0, 10.0),
            ],
            vec![[0, 2, 1], [0, 3, 2]],
        )
        .expect("valid floor mesh")
        .build();
        world.insert_collider(entity, collider, body_handle);

        world.integration_parameters.dt = 1.0 / 60.0;
        world.step_simulation(&Vector::ZERO);
        (world, entity)
    }

    /// A Box character that starts the frame penetrating a trimesh floor by
    /// 0.45 m must escape the overlap and then walk horizontally at full speed.
    ///
    /// Before the depenetration fix the swept casts returned a zero time-of-
    /// impact in every direction from inside the geometry, so the box made no
    /// progress on any axis and stayed frozen forever. This is the
    /// blockfood dogfood finding #52 reproduction.
    #[test]
    fn penetrating_box_escapes_and_walks() {
        let (world, _floor) = make_trimesh_floor_world();
        let half = Vec3::new(0.4, 0.9, 0.4);
        let controller = CharacterController3D {
            shape: CharacterShape3D::Box { half_extents: half },
            // Boxes are not voxel steppers here; keep step disabled so the test
            // isolates depenetration + slide.
            step_height: 0.0,
            ..CharacterController3D::default()
        };
        let rest_y = half.y; // bottom face rests on the floor at y = 0.
        let mut position = Vec3::new(0.0, rest_y - 0.45, 0.0);
        let walk = Vec3::new(0.2, 0.0, 0.0);

        let mut total_x = 0.0;
        let mut escaped_frame = None;
        for frame in 0..16 {
            let (new_pos, _flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world);
            total_x += new_pos.x - position.x;
            // Escaped once the bottom face is at/above the floor (within skin).
            if escaped_frame.is_none() && new_pos.y - half.y >= -1e-4 {
                escaped_frame = Some(frame);
            }
            position = new_pos;
        }

        let escaped_frame = escaped_frame.expect("box never escaped the floor overlap");
        assert!(
            escaped_frame <= 1,
            "box took too long to escape: frame {escaped_frame}"
        );
        // 16 frames of full-speed 0.2 walk = 3.2 (minus the one frame consumed
        // mostly by the vertical pop-out, but x still advances that frame too).
        assert!(
            total_x > 3.0,
            "box should walk at full speed after escaping, advanced only {total_x}"
        );
        // Settled at rest height, not buried, not launched.
        assert!(
            (position.y - (half.y + controller.skin_width)).abs() < 0.05,
            "box should rest on the floor, y = {}",
            position.y
        );
    }

    /// The capsule analogue of the box test. A capsule penetrating a (cuboid)
    /// floor by 0.45 m degrades at HEAD; after the fix it pops out and walks at
    /// full speed. A cuboid floor is used because a capsule's rounded tip landing
    /// exactly on a trimesh's internal diagonal edge is a measure-zero degenerate
    /// contact; off that edge (or on any flat collider) the behaviour is clean.
    #[test]
    fn penetrating_capsule_escapes_and_walks() {
        let (world, _floor) = make_floor_world();
        let controller = CharacterController3D::default(); // capsule hh 0.5 r 0.3
        let rest_y = 0.8;
        let mut position = Vec3::new(0.0, rest_y - 0.45, 0.0);
        let walk = Vec3::new(0.2, 0.0, 0.0);

        let mut total_x = 0.0;
        let mut escaped_frame = None;
        for frame in 0..16 {
            let (new_pos, _flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world);
            total_x += new_pos.x - position.x;
            if escaped_frame.is_none() && new_pos.y >= rest_y - 1e-3 {
                escaped_frame = Some(frame);
            }
            position = new_pos;
        }

        let escaped_frame = escaped_frame.expect("capsule never escaped the floor overlap");
        assert!(
            escaped_frame <= 1,
            "capsule took too long to escape: frame {escaped_frame}"
        );
        assert!(
            total_x > 3.0,
            "capsule should walk at full speed after escaping, advanced only {total_x}"
        );
        assert!(
            (position.y - (rest_y + controller.skin_width)).abs() < 0.05,
            "capsule should rest on the floor, y = {}",
            position.y
        );
    }

    /// A character that is already resting on the floor (separation within the
    /// skin width, the steady state the snap path settles into) must not be
    /// nudged vertically by the depenetration gate while walking laterally:
    /// the gate only fires on real penetration deeper than the skin.
    #[test]
    fn resting_contact_does_not_jitter() {
        let (world, _floor) = make_floor_world();
        let controller = CharacterController3D::default();
        let rest_y = 0.8;
        // The lateral-snap steady state sits a skin_width above rest.
        let mut position = Vec3::new(0.0, rest_y + controller.skin_width, 0.0);
        let walk = Vec3::new(0.05, 0.0, 0.0);

        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for _ in 0..32 {
            let (new_pos, flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world);
            assert!(
                flags.contains(CollisionFlags3D::BELOW),
                "resting walk should stay grounded"
            );
            min_y = min_y.min(new_pos.y);
            max_y = max_y.max(new_pos.y);
            position = new_pos;
        }

        assert!(
            max_y - min_y < 1e-3,
            "resting character pumped vertically: y span {} ({min_y}..{max_y})",
            max_y - min_y
        );
    }

    /// A deep overlap (a box 0.9 m into a solid floor) is resolved to the resting
    /// height, never overshoots above the surface, never moves more than the
    /// per-frame cap in a single step, and produces no NaNs.
    #[test]
    fn deep_overlap_resolves_without_overshoot() {
        let (world, _floor) = make_floor_world();
        let half = Vec3::new(0.4, 0.9, 0.4);
        let controller = CharacterController3D {
            shape: CharacterShape3D::Box { half_extents: half },
            step_height: 0.0,
            ..CharacterController3D::default()
        };
        let rest_y = half.y; // bottom face rests on the floor at y = 0.
        let mut position = Vec3::new(0.0, rest_y - 0.9, 0.0);
        let settle_y = rest_y + controller.skin_width;

        let mut prev_y = position.y;
        let mut settled = false;
        for _ in 0..32 {
            let (new_pos, _flags, _ge, _gn) =
                resolve_motion(&controller, position, Vec3::ZERO, &world);
            assert!(
                new_pos.is_finite(),
                "depenetration produced a non-finite position: {new_pos:?}"
            );
            // Per-frame motion never exceeds the cap (no teleport).
            assert!(
                new_pos.y - prev_y <= MAX_DEPENETRATION_PER_FRAME + 1e-3,
                "depenetration exceeded the per-frame cap: dy = {}",
                new_pos.y - prev_y
            );
            // Never launched above the resting surface.
            assert!(
                new_pos.y <= settle_y + 1e-2,
                "deep overlap overshot above the floor: y = {} (settle {settle_y})",
                new_pos.y
            );
            if (new_pos.y - settle_y).abs() < controller.skin_width + 1e-3 {
                settled = true;
            }
            prev_y = new_pos.y;
            position = new_pos;
        }

        assert!(settled, "deep overlap never reached the resting height");
    }

    /// The depenetration query caps nothing itself, but its push for a very deep
    /// overlap is large enough that the caller's per-frame cap makes it gradual.
    /// This pins that the raw push grows with depth (so deeper overlaps take more
    /// capped frames) and that a shallow resting contact yields no push at all.
    #[test]
    fn depenetration_push_scales_with_depth_and_skips_rest() {
        let (world, _floor) = make_floor_world();
        let half = Vec3::new(0.4, 0.9, 0.4);
        let qs = shape_to_query(&CharacterShape3D::Box { half_extents: half });
        let skin = 0.02;
        let rest_y = half.y; // bottom face on the floor at y = 0.

        // Resting flush (separation within skin): no push.
        let rest_push = world.depenetration(
            &qs,
            Vec3::new(0.0, rest_y + skin, 0.0),
            Quat::IDENTITY,
            skin,
            u32::MAX,
        );
        assert_eq!(rest_push, Vec3::ZERO, "resting contact must not be pushed");

        // A real overlap pushes up, and a deeper overlap pushes further.
        let shallow = world
            .depenetration(
                &qs,
                Vec3::new(0.0, rest_y - 0.3, 0.0),
                Quat::IDENTITY,
                skin,
                u32::MAX,
            )
            .y;
        let deeper = world
            .depenetration(
                &qs,
                Vec3::new(0.0, rest_y - 0.6, 0.0),
                Quat::IDENTITY,
                skin,
                u32::MAX,
            )
            .y;
        assert!(shallow > 0.0, "overlap should push up, got {shallow}");
        assert!(
            deeper > shallow,
            "deeper overlap should push further: {deeper} !> {shallow}"
        );
    }

    /// The shapecast wrapper must return the obstacle's outward normal (pointing
    /// back toward the cast shape), so a downward cast onto a floor classifies as
    /// BELOW (grounded), not ABOVE (a ceiling). Before the fix the wrapper
    /// returned the cast shape's own normal, which points straight down for a
    /// floor cast and misclassified the ground as a ceiling.
    #[test]
    fn downcast_onto_floor_normal_points_up() {
        let (world, _floor) = make_floor_world();
        let controller = CharacterController3D::default();
        let qs = shape_to_query(&controller.shape);
        // Resting above the floor: a clean (non-penetrating) downward cast.
        let start = Vec3::new(0.0, 0.8 + 0.5, 0.0);
        let hit = world
            .shapecast(&qs, start, -Vec3::Y, 2.0, controller.layers)
            .expect("down-cast should hit the floor");
        assert!(
            hit.normal.dot(Vec3::Y) > 0.7,
            "floor normal should point up (BELOW), got {:?}",
            hit.normal
        );
    }

    /// Downward motion still snaps to the floor.
    #[test]
    fn descent_still_snaps_to_ground() {
        let (world, floor) = make_floor_world();
        let controller = CharacterController3D::default();
        let rest_y = 0.8;
        let settle_y = rest_y + controller.skin_width;

        // Start above the snapped resting height and descend a little (within snap
        // distance): the snap path still pulls the character to the floor.
        let start = Vec3::new(0.0, rest_y + 0.05, 0.0);
        let motion = Vec3::new(0.0, -0.02, 0.0);

        let (new_pos, flags, ground_entity, _ground_normal) =
            resolve_motion(&controller, start, motion, &world);

        assert!(
            new_pos.y <= start.y + 1e-4 && (new_pos.y - settle_y).abs() < 1e-2,
            "descent should snap toward ground: y = {}, expected ~{}",
            new_pos.y,
            settle_y
        );
        assert!(flags.contains(CollisionFlags3D::BELOW));
        assert_eq!(ground_entity, Some(floor));
    }
}
