use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Quaternion, Vector3};
use acacia_physics_core::CollisionFlags;
use acacia_physics3d::queries::PhysicsQueryFilter3D;
use acacia_physics3d::systems::character::{MAX_DEPENETRATION_PER_FRAME, resolve_motion, shape_to_query};
use acacia_physics3d::{CharacterController3D, CharacterShape3D, PhysicsWorld3D};

use crate::backend::RapierBackend3D;

fn empty_world() -> PhysicsWorld3D {
    PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new()))
}

#[test]
fn resolve_motion_no_obstacles() {
    let controller = CharacterController3D::default();
    let physics_world = empty_world();
    let motion = Vector3::new(1.0, 0.0, 0.0);
    let start = Vector3::ZERO;

    let (new_pos, flags, ground_entity, _ground_normal) =
        resolve_motion(&controller, start, motion, &physics_world, None);

    assert!((new_pos.x - 1.0).abs() < 1e-5, "x should be 1.0, was {}", new_pos.x);
    assert!(!flags.contains(CollisionFlags::BELOW));
    assert!(ground_entity.is_none());
}

/// A flat cuboid floor at y = 0 (top face), big enough to stand on.
fn make_floor_world() -> (PhysicsWorld3D, Entity) {
    use rapier3d::prelude::*;

    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(5, 1);
    let body = RigidBodyBuilder::fixed()
        .translation(Vector::new(0.0, -1.0, 0.0))
        .build();
    let body_handle = backend.insert_body(entity, body);
    // Half-extents 10 x 1 x 10, centered at y = -1, so the top face is at y = 0.
    let collider = ColliderBuilder::cuboid(10.0, 1.0, 10.0).build();
    backend.insert_collider(entity, collider, body_handle);

    backend.core.integration_parameters.dt = 1.0 / 60.0;
    backend.step_simulation(&Vector::ZERO);
    (PhysicsWorld3D::from_backend(Box::new(backend)), entity)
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
    let start = Vector3::new(0.0, rest_y, 0.0);
    let motion = Vector3::new(0.0, rise, 0.0);

    let (new_pos, flags, _ground_entity, _ground_normal) = resolve_motion(&controller, start, motion, &world, None);

    assert!(
        (new_pos.y - (rest_y + rise)).abs() < 1e-3,
        "slow rise was snapped back: y = {}, expected {}",
        new_pos.y,
        rest_y + rise
    );
    assert!(
        !flags.contains(CollisionFlags::BELOW),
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
    let start = Vector3::new(0.0, rest_y + 0.05, 0.0);
    let motion = Vector3::new(0.1, 0.0, 0.0);

    let (new_pos, flags, ground_entity, _ground_normal) = resolve_motion(&controller, start, motion, &world, None);

    assert!(
        (new_pos.y - settle_y).abs() < 1e-3,
        "lateral motion should snap to ground: y = {}, expected {}",
        new_pos.y,
        settle_y
    );
    assert!(new_pos.x > 0.0, "lateral motion should advance in x");
    assert!(
        flags.contains(CollisionFlags::BELOW),
        "lateral motion over ground must stay grounded"
    );
    assert_eq!(ground_entity, Some(floor));
}

/// A trimesh floor (two triangles) at y = 0, big enough to stand on.
fn make_trimesh_floor_world() -> (PhysicsWorld3D, Entity) {
    use rapier3d::prelude::*;

    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(7, 1);
    let body = RigidBodyBuilder::fixed().build();
    let body_handle = backend.insert_body(entity, body);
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
    backend.insert_collider(entity, collider, body_handle);

    backend.core.integration_parameters.dt = 1.0 / 60.0;
    backend.step_simulation(&Vector::ZERO);
    (PhysicsWorld3D::from_backend(Box::new(backend)), entity)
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
    let half = Vector3::new(0.4, 0.9, 0.4);
    let controller = CharacterController3D {
        shape: CharacterShape3D::Box { half_extents: half },
        // Boxes are not voxel steppers here; keep step disabled so the test
        // isolates depenetration + slide.
        step_height: 0.0,
        ..CharacterController3D::default()
    };
    let rest_y = half.y; // bottom face rests on the floor at y = 0.
    let mut position = Vector3::new(0.0, rest_y - 0.45, 0.0);
    let walk = Vector3::new(0.2, 0.0, 0.0);

    let mut total_x = 0.0;
    let mut escaped_frame = None;
    for frame in 0..16 {
        let (new_pos, _flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world, None);
        total_x += new_pos.x - position.x;
        // Escaped once the bottom face is at/above the floor (within skin).
        if escaped_frame.is_none() && new_pos.y - half.y >= -1e-4 {
            escaped_frame = Some(frame);
        }
        position = new_pos;
    }

    let escaped_frame = escaped_frame.expect("box never escaped the floor overlap");
    assert!(escaped_frame <= 1, "box took too long to escape: frame {escaped_frame}");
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
    let mut position = Vector3::new(0.0, rest_y - 0.45, 0.0);
    let walk = Vector3::new(0.2, 0.0, 0.0);

    let mut total_x = 0.0;
    let mut escaped_frame = None;
    for frame in 0..16 {
        let (new_pos, _flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world, None);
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
    let mut position = Vector3::new(0.0, rest_y + controller.skin_width, 0.0);
    let walk = Vector3::new(0.05, 0.0, 0.0);

    let mut min_y = f32::MAX;
    let mut max_y = f32::MIN;
    for _ in 0..32 {
        let (new_pos, flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world, None);
        assert!(
            flags.contains(CollisionFlags::BELOW),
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
    let half = Vector3::new(0.4, 0.9, 0.4);
    let controller = CharacterController3D {
        shape: CharacterShape3D::Box { half_extents: half },
        step_height: 0.0,
        ..CharacterController3D::default()
    };
    let rest_y = half.y; // bottom face rests on the floor at y = 0.
    let mut position = Vector3::new(0.0, rest_y - 0.9, 0.0);
    let settle_y = rest_y + controller.skin_width;

    let mut prev_y = position.y;
    let mut settled = false;
    for _ in 0..32 {
        let (new_pos, _flags, _ge, _gn) = resolve_motion(&controller, position, Vector3::ZERO, &world, None);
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
    let half = Vector3::new(0.4, 0.9, 0.4);
    let qs = shape_to_query(&CharacterShape3D::Box { half_extents: half });
    let skin = 0.02;
    let rest_y = half.y; // bottom face on the floor at y = 0.

    // Resting flush (separation within skin): no push.
    let all = PhysicsQueryFilter3D::default();
    let rest_push = world.depenetration(
        &qs,
        Vector3::new(0.0, rest_y + skin, 0.0),
        Quaternion::IDENTITY,
        skin,
        all,
    );
    assert_eq!(rest_push, Vector3::ZERO, "resting contact must not be pushed");

    // A real overlap pushes up, and a deeper overlap pushes further.
    let shallow = world
        .depenetration(
            &qs,
            Vector3::new(0.0, rest_y - 0.3, 0.0),
            Quaternion::IDENTITY,
            skin,
            all,
        )
        .y;
    let deeper = world
        .depenetration(
            &qs,
            Vector3::new(0.0, rest_y - 0.6, 0.0),
            Quaternion::IDENTITY,
            skin,
            all,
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
    let start = Vector3::new(0.0, 0.8 + 0.5, 0.0);
    let hit = world
        .shape_cast(
            &qs,
            start,
            Quaternion::IDENTITY,
            -Vector3::UNIT_Y,
            2.0,
            PhysicsQueryFilter3D {
                layers: Some(acacia_physics3d::PhysicsLayerMask::new(controller.layers)),
                ..Default::default()
            },
        )
        .expect("down-cast should hit the floor");
    assert!(
        hit.normal.dot(Vector3::UNIT_Y) > 0.7,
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
    let start = Vector3::new(0.0, rest_y + 0.05, 0.0);
    let motion = Vector3::new(0.0, -0.02, 0.0);

    let (new_pos, flags, ground_entity, _ground_normal) = resolve_motion(&controller, start, motion, &world, None);

    assert!(
        new_pos.y <= start.y + 1e-4 && (new_pos.y - settle_y).abs() < 1e-2,
        "descent should snap toward ground: y = {}, expected ~{}",
        new_pos.y,
        settle_y
    );
    assert!(flags.contains(CollisionFlags::BELOW));
    assert_eq!(ground_entity, Some(floor));
}
