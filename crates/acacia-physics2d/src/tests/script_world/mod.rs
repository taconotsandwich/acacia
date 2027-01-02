use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector2};
use acacia_ecs::PhysicsLayerMask;
use acacia_physics_core::PhysicsError;
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::test_harness::ScriptHarness;

use super::Physics2D;
use crate::test_support::{PUSH, Queries, Query, far_hit, hit, overlap, recording_worlds};
use crate::{
    ColliderShape2D, PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D, PhysicsSettings2D, PhysicsWorlds2D,
    QueryTriggerMode2D, WorldId2D,
};

mod declared;

/// The world the queries run in, which is not the default world.
const WORLD: u32 = 2;
/// A world no test creates.
const MISSING: u32 = 7;
const DEFAULT_GRAVITY: Vector2 = Vector2::new(0.0, -4.0);
const ORIGIN: Vector2 = Vector2::new(1.0, 2.0);
const DIRECTION: Vector2 = Vector2::new(0.0, 1.0);
const ANGLE: f32 = 0.5;

/// A filter with every field set, which a query forwards as it is.
fn filter() -> PhysicsQueryFilter2D {
    PhysicsQueryFilter2D {
        layers: Some(PhysicsLayerMask::new(0b110)),
        trigger_mode: QueryTriggerMode2D::Only,
        ignore: Some(Entity::new(9, 4)),
    }
}

/// A harness whose world [`WORLD`] runs on a recording backend, the node a
/// script context runs on, and the queries the backend records.
fn harness_with_world() -> (ScriptHarness, Entity, Queries) {
    let queries = Queries::default();
    let mut worlds = recording_worlds(&queries, DEFAULT_GRAVITY);
    worlds.get_or_default(WorldId2D(WORLD));
    let mut harness = ScriptHarness::new();
    harness.insert_resource(worlds);
    let node = harness.spawn();
    (harness, node, queries)
}

#[test]
fn ray_queries_forward_their_arguments_and_return_the_world_hits() {
    let (mut harness, node, queries) = harness_with_world();
    let filter = filter();
    let (closest, all) = harness.ctx(node, |ctx| {
        (
            Physics2D::raycast(ctx, WORLD, ORIGIN, DIRECTION, 12.0, filter),
            Physics2D::raycast_all(ctx, WORLD, ORIGIN, DIRECTION, 30.0, filter),
        )
    });
    assert_eq!(closest, Some(hit()));
    assert_eq!(all, vec![hit(), far_hit()]);
    assert_eq!(
        queries.take(),
        vec![
            Query::Raycast {
                origin: ORIGIN,
                direction: DIRECTION,
                max_distance: 12.0,
                filter,
            },
            Query::RaycastAll {
                origin: ORIGIN,
                direction: DIRECTION,
                max_distance: 30.0,
                filter,
            },
        ]
    );
}

#[test]
fn shape_casts_cast_their_shape_and_return_the_world_hit() {
    let (mut harness, node, queries) = harness_with_world();
    let filter = filter();
    let polygon = ColliderShape2D::Polygon {
        vertices: vec![Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y],
    };
    let half_extents = Vector2::new(0.5, 1.5);
    let hits = harness.ctx(node, |ctx| {
        [
            Physics2D::circle_cast(ctx, WORLD, ORIGIN, 0.5, DIRECTION, 4.0, filter),
            Physics2D::box_cast(ctx, WORLD, ORIGIN, half_extents, ANGLE, DIRECTION, 6.0, filter),
            Physics2D::shape_cast(ctx, WORLD, &polygon, ORIGIN, ANGLE, DIRECTION, 7.0, filter),
        ]
    });
    assert_eq!(hits, [Some(hit()); 3]);
    let cast = |shape: ColliderShape2D, angle: f32, max_distance: f32| Query::ShapeCast {
        shape,
        origin: ORIGIN,
        angle,
        direction: DIRECTION,
        max_distance,
        filter,
    };
    assert_eq!(
        queries.take(),
        vec![
            cast(ColliderShape2D::Circle { radius: 0.5 }, 0.0, 4.0),
            cast(ColliderShape2D::Box { half_extents }, ANGLE, 6.0),
            cast(polygon, ANGLE, 7.0),
        ]
    );
}

#[test]
fn overlap_queries_forward_their_arguments_and_return_the_world_overlaps() {
    let (mut harness, node, queries) = harness_with_world();
    let filter = filter();
    let half_extents = Vector2::new(1.0, 0.5);
    let (checks, overlaps) = harness.ctx(node, |ctx| {
        (
            [
                Physics2D::check_circle(ctx, WORLD, ORIGIN, 1.5, filter),
                Physics2D::check_box(ctx, WORLD, ORIGIN, half_extents, ANGLE, filter),
                Physics2D::check_point(ctx, WORLD, ORIGIN, filter),
            ],
            [
                Physics2D::overlap_circle(ctx, WORLD, ORIGIN, 1.5, filter),
                Physics2D::overlap_box(ctx, WORLD, ORIGIN, half_extents, ANGLE, filter),
                Physics2D::point_inside(ctx, WORLD, ORIGIN, filter),
            ],
        )
    });
    assert_eq!(checks, [true; 3]);
    assert_eq!(overlaps, [vec![overlap()], vec![overlap()], vec![overlap()]]);
    let asked = [
        Query::OverlapCircle {
            center: ORIGIN,
            radius: 1.5,
            filter,
        },
        Query::OverlapBox {
            center: ORIGIN,
            half_extents,
            angle: ANGLE,
            filter,
        },
        Query::PointInside { point: ORIGIN, filter },
    ];
    assert_eq!(queries.take(), [asked.clone(), asked].concat());
}

#[test]
fn depenetration_forwards_its_arguments_and_returns_the_world_push() {
    let (mut harness, node, queries) = harness_with_world();
    let filter = filter();
    let shape = ColliderShape2D::Circle { radius: 0.4 };
    let push = harness.ctx(node, |ctx| {
        Physics2D::depenetration(ctx, WORLD, &shape, ORIGIN, ANGLE, 0.05, filter)
    });
    assert_eq!(push, Some(PUSH));
    assert_eq!(
        queries.take(),
        vec![Query::Depenetration {
            shape,
            origin: ORIGIN,
            angle: ANGLE,
            skin_width: 0.05,
            filter,
        }]
    );
}

/// What every query answers: the casts, `raycast_all`, the checks, the
/// overlaps and the depenetration, in that order.
type Answers = (
    [Option<PhysicsHit2D>; 4],
    Vec<PhysicsHit2D>,
    [bool; 3],
    [Vec<PhysicsOverlap2D>; 3],
    Option<Vector2>,
);

/// Ask every query of world `world_id` from `node`'s script context.
fn ask_every_query(harness: &mut ScriptHarness, node: Entity, world_id: u32) -> Answers {
    harness.ctx(node, |ctx| answers(ctx, world_id))
}

/// What every query of world `world_id` answers `ctx`.
fn answers(ctx: &ScriptCtx<'_>, world_id: u32) -> Answers {
    let filter = filter();
    let shape = ColliderShape2D::Circle { radius: 0.4 };
    (
        [
            Physics2D::raycast(ctx, world_id, ORIGIN, DIRECTION, 12.0, filter),
            Physics2D::circle_cast(ctx, world_id, ORIGIN, 0.5, DIRECTION, 4.0, filter),
            Physics2D::box_cast(ctx, world_id, ORIGIN, Vector2::ONE, ANGLE, DIRECTION, 6.0, filter),
            Physics2D::shape_cast(ctx, world_id, &shape, ORIGIN, ANGLE, DIRECTION, 7.0, filter),
        ],
        Physics2D::raycast_all(ctx, world_id, ORIGIN, DIRECTION, 30.0, filter),
        [
            Physics2D::check_circle(ctx, world_id, ORIGIN, 1.5, filter),
            Physics2D::check_box(ctx, world_id, ORIGIN, Vector2::ONE, ANGLE, filter),
            Physics2D::check_point(ctx, world_id, ORIGIN, filter),
        ],
        [
            Physics2D::overlap_circle(ctx, world_id, ORIGIN, 1.5, filter),
            Physics2D::overlap_box(ctx, world_id, ORIGIN, Vector2::ONE, ANGLE, filter),
            Physics2D::point_inside(ctx, world_id, ORIGIN, filter),
        ],
        Physics2D::depenetration(ctx, world_id, &shape, ORIGIN, ANGLE, 0.05, filter),
    )
}

/// What every query answers when there is no world to ask.
fn nothing_found() -> Answers {
    ([None; 4], Vec::new(), [false; 3], Default::default(), None)
}

#[test]
fn queries_of_a_world_that_does_not_exist_find_nothing() {
    let (mut harness, node, queries) = harness_with_world();
    assert_eq!(ask_every_query(&mut harness, node, MISSING), nothing_found());
    assert_eq!(queries.take(), Vec::<Query>::new());
}

#[test]
fn without_physics_worlds_queries_find_nothing() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    assert_eq!(ask_every_query(&mut harness, node, WORLD), nothing_found());
}

/// A harness with physics worlds whose default world does not exist yet, and
/// physics settings holding `settings_gravity`.
fn harness_with_settings(settings_gravity: Vector2) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(recording_worlds(&Queries::default(), DEFAULT_GRAVITY));
    harness.insert_resource(PhysicsSettings2D {
        gravity: settings_gravity,
        ..PhysicsSettings2D::default()
    });
    let node = harness.spawn();
    (harness, node)
}

#[test]
fn the_default_world_reads_the_settings_gravity_until_it_exists() {
    let (mut harness, node) = harness_with_settings(Vector2::new(1.0, -7.5));
    let gravity = harness.ctx(node, |ctx| {
        (Physics2D::gravity(ctx, 0), Physics2D::gravity(ctx, MISSING))
    });
    assert_eq!(gravity, (Some(Vector2::new(1.0, -7.5)), None));
}

#[test]
fn default_world_gravity_round_trips_and_reaches_the_settings_and_later_worlds() {
    let (mut harness, node) = harness_with_settings(Vector2::new(1.0, -7.5));
    let gravity = Vector2::new(0.5, -3.5);
    harness
        .ctx(node, |ctx| Physics2D::set_gravity(ctx, 0, gravity))
        .unwrap();
    let read = harness.ctx(node, |ctx| {
        let settings = ctx.resource::<PhysicsSettings2D>().map(|settings| settings.gravity);
        let seeded = ctx.resource::<PhysicsWorlds2D>().map(|worlds| worlds.default_gravity);
        (Physics2D::gravity(ctx, 0), settings, seeded)
    });
    assert_eq!(read, (Some(gravity), Some(gravity), Some(gravity)));
}

#[test]
fn another_world_gravity_round_trips_and_leaves_the_default_world() {
    let (mut harness, node) = harness_with_settings(Vector2::new(1.0, -7.5));
    let gravity = Vector2::new(2.0, 1.0);
    harness
        .ctx(node, |ctx| Physics2D::set_gravity(ctx, WORLD, gravity))
        .unwrap();
    let read = harness.ctx(node, |ctx| (Physics2D::gravity(ctx, WORLD), Physics2D::gravity(ctx, 0)));
    assert_eq!(read, (Some(gravity), Some(Vector2::new(1.0, -7.5))));
}

#[test]
fn a_gravity_that_is_not_finite_is_refused() {
    let (mut harness, node) = harness_with_settings(Vector2::new(1.0, -7.5));
    let read = harness.ctx(node, |ctx| {
        let refused = Err(PhysicsError::NotFinite("gravity"));
        assert_eq!(Physics2D::set_gravity(ctx, 0, Vector2::new(f32::NAN, -1.0)), refused);
        assert_eq!(
            Physics2D::set_gravity(ctx, WORLD, Vector2::new(0.0, f32::INFINITY)),
            refused
        );
        (Physics2D::gravity(ctx, 0), Physics2D::gravity(ctx, WORLD))
    });
    assert_eq!(read, (Some(Vector2::new(1.0, -7.5)), None));
}

#[test]
fn without_physics_worlds_gravity_is_refused() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(PhysicsSettings2D::default());
    let node = harness.spawn();
    let read = harness.ctx(node, |ctx| {
        assert_eq!(
            Physics2D::set_gravity(ctx, 0, Vector2::new(0.5, -3.5)),
            Err(PhysicsError::MissingPhysicsWorld)
        );
        (Physics2D::gravity(ctx, 0), Physics2D::gravity(ctx, WORLD))
    });
    assert_eq!(read, (Some(PhysicsSettings2D::default().gravity), None));
}
