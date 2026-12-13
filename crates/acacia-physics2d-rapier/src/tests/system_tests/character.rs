//! Live-world character-controller tests relocated from
//! `acacia_physics2d::systems::character`. They resolve motion against a real
//! rapier floor built in a `RapierBackend2D`, so they belong to the backend
//! crate. The pure buffer / shape-mapping tests stay in the API crate.

use acacia_core::Entity;
use glam::Vec2;

use acacia_physics_core::CollisionFlags;
use acacia_physics2d::systems::character::resolve_motion;
use acacia_physics2d::{CharacterController2D, CharacterShape2D, PhysicsWorld2D};

use crate::backend::RapierBackend2D;

#[test]
fn resolve_motion_no_obstacles() {
    let controller = CharacterController2D::default();
    let physics_world = PhysicsWorld2D::from_backend(Box::new(RapierBackend2D::new()), Vec2::new(0.0, -9.81));
    let motion = Vec2::new(1.0, 0.0);
    let start = Vec2::ZERO;

    let (new_pos, flags, ground_entity, _ground_normal) =
        resolve_motion(&controller, start, motion, &physics_world, None);

    assert!((new_pos.x - 1.0).abs() < 1e-5, "x should be 1.0, was {}", new_pos.x);
    assert!(!flags.contains(CollisionFlags::BELOW));
    assert!(ground_entity.is_none());
}

/// A flat box floor whose top edge is at y = 0.
fn make_floor_world() -> (PhysicsWorld2D, Entity) {
    use rapier2d::prelude::*;

    let mut backend = RapierBackend2D::new();
    let entity = Entity::new(5, 1);
    let body = RigidBodyBuilder::fixed().translation(Vec2::new(0.0, -1.0)).build();
    let body_handle = backend.core.rigid_body_set.insert(body);
    // Half-extents 10 x 1, centered at y = -1, so the top edge is at y = 0.
    let collider = ColliderBuilder::cuboid(10.0, 1.0).build();
    let ch = backend
        .core
        .collider_set
        .insert_with_parent(collider, body_handle, &mut backend.core.rigid_body_set);
    backend.core.collider_to_entity.insert(ch, entity);
    // `Vec2` in this function resolves to rapier's glam (via the `use
    // rapier2d::prelude::*` above); these two calls take the engine's glam
    // type, so qualify them explicitly.
    backend.step_simulation(1.0 / 60.0, glam::Vec2::ZERO);
    (
        PhysicsWorld2D::from_backend(Box::new(backend), glam::Vec2::ZERO),
        entity,
    )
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
        let (new_pos, _flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world, None);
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
        let (new_pos, _flags, _ge, _gn) = resolve_motion(&controller, position, walk, &world, None);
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

#[test]
fn slow_rise_is_not_snapped_to_ground_2d() {
    let (world, _floor) = make_floor_world();
    let controller = CharacterController2D::default();
    let rest_y = 0.8;
    let start = Vec2::new(0.0, rest_y + controller.skin_width);
    let motion = Vec2::new(0.0, 0.03);

    let (new_pos, flags, ground_entity, _ground_normal) = resolve_motion(&controller, start, motion, &world, None);

    assert!(
        new_pos.y > start.y + 0.02,
        "upward jump must not snap back to ground: start={}, new={}",
        start.y,
        new_pos.y
    );
    assert!(!flags.contains(CollisionFlags::BELOW));
    assert!(ground_entity.is_none());
}

#[test]
fn lateral_motion_still_snaps_to_ground_2d() {
    let (world, floor) = make_floor_world();
    let controller = CharacterController2D::default();
    let rest_y = 0.8;
    let settle_y = rest_y + controller.skin_width;
    let start = Vec2::new(0.0, rest_y + 0.05);
    let motion = Vec2::new(0.1, 0.0);

    let (new_pos, flags, ground_entity, _ground_normal) = resolve_motion(&controller, start, motion, &world, None);

    assert!(
        (new_pos.y - settle_y).abs() < 1e-3,
        "lateral motion should snap to ground: y = {}, expected {}",
        new_pos.y,
        settle_y
    );
    assert!(new_pos.x > 0.0);
    assert!(flags.contains(CollisionFlags::BELOW));
    assert_eq!(ground_entity, Some(floor));
}

#[test]
fn descent_still_snaps_to_ground_2d() {
    let (world, floor) = make_floor_world();
    let controller = CharacterController2D::default();
    let rest_y = 0.8;
    let settle_y = rest_y + controller.skin_width;
    let start = Vec2::new(0.0, rest_y + 0.05);
    let motion = Vec2::new(0.0, -0.02);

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
