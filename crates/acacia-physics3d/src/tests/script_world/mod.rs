use acacia_core::engine::EntityBits;
use acacia_core::{CombineMode, Entity, Quaternion, Vector3};
use acacia_ecs::PhysicsLayerMask;
use acacia_physics_core::{JointMotor, PhysicsError};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::test_harness::ScriptHarness;

use super::Physics3D;
use crate::test_support::{PUSH, Queries, Query, TestBackend, far_hit, hit, overlap};
use crate::{
    Collider3D, ColliderShape3D, Joint3D, JointKind3D, PhysicsDebugConfig, PhysicsDebugFlags, PhysicsHit3D,
    PhysicsOverlap3D, PhysicsQueryFilter3D, PhysicsSettings3D, PhysicsWorld3D, QueryTriggerMode3D,
};

mod declared;

const ORIGIN: Vector3 = Vector3::new(1.0, 2.0, 3.0);
const DIRECTION: Vector3 = Vector3::new(0.0, 0.0, 1.0);

/// A rotation that is not the identity, so a test sees it forwarded.
fn rotation() -> Quaternion {
    Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.5)
}

/// A filter with every field set; with an explicit trigger mode a query
/// forwards it as it is.
fn filter(trigger_mode: QueryTriggerMode3D) -> PhysicsQueryFilter3D {
    PhysicsQueryFilter3D {
        layers: Some(PhysicsLayerMask::new(0b110)),
        trigger_mode,
        hit_backfaces: true,
        ignore: Some(Entity::new(9, 4)),
    }
}

fn settings(queries_hit_triggers: bool) -> PhysicsSettings3D {
    PhysicsSettings3D {
        queries_hit_triggers,
        ..PhysicsSettings3D::default()
    }
}

/// A harness whose physics world runs on a recording backend, the node a
/// script context runs on, and the queries the backend records.
fn harness_with_world() -> (ScriptHarness, Entity, Queries) {
    let queries = Queries::default();
    let mut harness = ScriptHarness::new();
    harness.insert_resource(PhysicsWorld3D::from_backend(Box::new(TestBackend::recording(&queries))));
    let node = harness.spawn();
    (harness, node, queries)
}

#[test]
fn ray_queries_forward_their_arguments_and_return_the_world_hits() {
    let (mut harness, node, queries) = harness_with_world();
    let filter = filter(QueryTriggerMode3D::Only);
    let (closest, all) = harness.ctx(node, |ctx| {
        (
            Physics3D::raycast(ctx, ORIGIN, DIRECTION, 12.0, filter),
            Physics3D::raycast_all(ctx, ORIGIN, DIRECTION, 30.0, filter),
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
    let filter = filter(QueryTriggerMode3D::Ignore);
    let hull = ColliderShape3D::ConvexHull {
        points: vec![Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z],
    };
    let half_extents = Vector3::new(0.5, 1.0, 1.5);
    let hits = harness.ctx(node, |ctx| {
        [
            Physics3D::sphere_cast(ctx, ORIGIN, 0.5, DIRECTION, 4.0, filter),
            Physics3D::capsule_cast(ctx, ORIGIN, 0.75, 0.25, rotation(), DIRECTION, 5.0, filter),
            Physics3D::box_cast(ctx, ORIGIN, half_extents, rotation(), DIRECTION, 6.0, filter),
            Physics3D::shape_cast(ctx, &hull, ORIGIN, rotation(), DIRECTION, 7.0, filter),
        ]
    });
    assert_eq!(hits, [Some(hit()); 4]);
    let cast = |shape: ColliderShape3D, rotation: Quaternion, max_distance: f32| Query::ShapeCast {
        shape,
        origin: ORIGIN,
        rotation,
        direction: DIRECTION,
        max_distance,
        filter,
    };
    assert_eq!(
        queries.take(),
        vec![
            cast(ColliderShape3D::Sphere { radius: 0.5 }, Quaternion::IDENTITY, 4.0),
            cast(
                ColliderShape3D::Capsule {
                    half_height: 0.75,
                    radius: 0.25,
                },
                rotation(),
                5.0,
            ),
            cast(ColliderShape3D::Box { half_extents }, rotation(), 6.0),
            cast(hull, rotation(), 7.0),
        ]
    );
}

#[test]
fn overlap_queries_forward_their_arguments_and_return_the_world_overlaps() {
    let (mut harness, node, queries) = harness_with_world();
    let filter = filter(QueryTriggerMode3D::Collide);
    let half_extents = Vector3::new(1.0, 2.0, 0.5);
    let (checks, overlaps) = harness.ctx(node, |ctx| {
        (
            [
                Physics3D::check_sphere(ctx, ORIGIN, 1.5, filter),
                Physics3D::check_capsule(ctx, ORIGIN, 0.75, 0.25, rotation(), filter),
                Physics3D::check_box(ctx, ORIGIN, half_extents, rotation(), filter),
                Physics3D::check_point(ctx, ORIGIN, filter),
            ],
            [
                Physics3D::overlap_sphere(ctx, ORIGIN, 1.5, filter),
                Physics3D::overlap_capsule(ctx, ORIGIN, 0.75, 0.25, rotation(), filter),
                Physics3D::overlap_box(ctx, ORIGIN, half_extents, rotation(), filter),
                Physics3D::point_inside(ctx, ORIGIN, filter),
            ],
        )
    });
    assert_eq!(checks, [true; 4]);
    assert_eq!(
        overlaps,
        [vec![overlap()], vec![overlap()], vec![overlap()], vec![overlap()]]
    );
    let asked = [
        Query::OverlapSphere {
            center: ORIGIN,
            radius: 1.5,
            filter,
        },
        Query::OverlapCapsule {
            center: ORIGIN,
            half_height: 0.75,
            radius: 0.25,
            rotation: rotation(),
            filter,
        },
        Query::OverlapBox {
            center: ORIGIN,
            half_extents,
            rotation: rotation(),
            filter,
        },
        Query::PointInside { point: ORIGIN, filter },
    ];
    assert_eq!(queries.take(), [asked.clone(), asked].concat());
}

#[test]
fn depenetration_forwards_its_arguments_and_returns_the_world_push() {
    let (mut harness, node, queries) = harness_with_world();
    let filter = filter(QueryTriggerMode3D::Only);
    let shape = ColliderShape3D::Sphere { radius: 0.4 };
    let push = harness.ctx(node, |ctx| {
        Physics3D::depenetration(ctx, &shape, ORIGIN, rotation(), 0.05, filter)
    });
    assert_eq!(push, Some(PUSH));
    assert_eq!(
        queries.take(),
        vec![Query::Depenetration {
            shape,
            origin: ORIGIN,
            rotation: rotation(),
            skin_width: 0.05,
            filter,
        }]
    );
}

/// The filter the backend gets for a `UseGlobal` raycast under `settings`.
fn resolved_use_global(settings: Option<PhysicsSettings3D>) -> PhysicsQueryFilter3D {
    let (mut harness, node, queries) = harness_with_world();
    if let Some(settings) = settings {
        harness.insert_resource(settings);
    }
    harness.ctx(node, |ctx| {
        Physics3D::raycast(ctx, ORIGIN, DIRECTION, 5.0, filter(QueryTriggerMode3D::UseGlobal))
    });
    match queries.take().as_slice() {
        [Query::Raycast { filter, .. }] => *filter,
        asked => panic!("one raycast reaches the backend, not {asked:?}"),
    }
}

#[test]
fn use_global_collides_with_triggers_when_the_settings_hit_triggers() {
    assert_eq!(
        resolved_use_global(Some(settings(true))),
        filter(QueryTriggerMode3D::Collide)
    );
}

#[test]
fn use_global_ignores_triggers_when_the_settings_do_not_hit_triggers() {
    assert_eq!(
        resolved_use_global(Some(settings(false))),
        filter(QueryTriggerMode3D::Ignore)
    );
}

#[test]
fn use_global_collides_with_triggers_without_settings() {
    assert_eq!(resolved_use_global(None), filter(QueryTriggerMode3D::Collide));
}

/// What every query answers: the casts, `raycast_all`, the checks, the
/// overlaps and the depenetration, in that order.
type Answers = (
    [Option<PhysicsHit3D>; 5],
    Vec<PhysicsHit3D>,
    [bool; 4],
    [Vec<PhysicsOverlap3D>; 4],
    Option<Vector3>,
);

/// Ask every query with `filter` from `ctx`.
fn ask_every_query(ctx: &ScriptCtx<'_>, filter: PhysicsQueryFilter3D) -> Answers {
    let shape = ColliderShape3D::Sphere { radius: 0.4 };
    (
        [
            Physics3D::raycast(ctx, ORIGIN, DIRECTION, 12.0, filter),
            Physics3D::sphere_cast(ctx, ORIGIN, 0.5, DIRECTION, 4.0, filter),
            Physics3D::capsule_cast(ctx, ORIGIN, 0.75, 0.25, rotation(), DIRECTION, 5.0, filter),
            Physics3D::box_cast(ctx, ORIGIN, Vector3::ONE, rotation(), DIRECTION, 6.0, filter),
            Physics3D::shape_cast(ctx, &shape, ORIGIN, rotation(), DIRECTION, 7.0, filter),
        ],
        Physics3D::raycast_all(ctx, ORIGIN, DIRECTION, 30.0, filter),
        [
            Physics3D::check_sphere(ctx, ORIGIN, 1.5, filter),
            Physics3D::check_capsule(ctx, ORIGIN, 0.75, 0.25, rotation(), filter),
            Physics3D::check_box(ctx, ORIGIN, Vector3::ONE, rotation(), filter),
            Physics3D::check_point(ctx, ORIGIN, filter),
        ],
        [
            Physics3D::overlap_sphere(ctx, ORIGIN, 1.5, filter),
            Physics3D::overlap_capsule(ctx, ORIGIN, 0.75, 0.25, rotation(), filter),
            Physics3D::overlap_box(ctx, ORIGIN, Vector3::ONE, rotation(), filter),
            Physics3D::point_inside(ctx, ORIGIN, filter),
        ],
        Physics3D::depenetration(ctx, &shape, ORIGIN, rotation(), 0.05, filter),
    )
}

#[test]
fn without_a_physics_world_queries_find_nothing() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(settings(true));
    let node = harness.spawn();
    let answers = harness.ctx(node, |ctx| ask_every_query(ctx, filter(QueryTriggerMode3D::UseGlobal)));
    assert_eq!(answers, ([None; 5], Vec::new(), [false; 4], Default::default(), None));
}

#[test]
fn gravity_round_trips_through_the_physics_settings() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(PhysicsSettings3D::default());
    let node = harness.spawn();
    let gravity = Vector3::new(0.5, -3.5, 1.25);
    let before = harness.ctx(node, |ctx| {
        let before = Physics3D::gravity(ctx);
        Physics3D::set_gravity(ctx, gravity).unwrap();
        before
    });
    let after = harness.ctx(node, |ctx| Physics3D::gravity(ctx));
    assert_eq!(before, Some(PhysicsSettings3D::default().gravity));
    assert_eq!(after, Some(gravity));
}

#[test]
fn a_gravity_that_is_not_finite_is_refused() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(PhysicsSettings3D::default());
    let node = harness.spawn();
    let gravity = harness.ctx(node, |ctx| {
        let refused = Err(PhysicsError::NotFinite("gravity"));
        assert_eq!(Physics3D::set_gravity(ctx, Vector3::new(f32::NAN, -1.0, 0.0)), refused);
        assert_eq!(
            Physics3D::set_gravity(ctx, Vector3::new(0.0, f32::NEG_INFINITY, 0.0)),
            refused
        );
        Physics3D::gravity(ctx)
    });
    assert_eq!(gravity, Some(PhysicsSettings3D::default().gravity));
}

#[test]
fn without_physics_settings_there_is_no_gravity_to_read_or_write() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    let gravity = harness.ctx(node, |ctx| {
        assert_eq!(
            Physics3D::set_gravity(ctx, Vector3::new(0.0, -1.0, 0.0)),
            Err(PhysicsError::MissingPhysicsWorld)
        );
        Physics3D::gravity(ctx)
    });
    assert_eq!(gravity, None);
}

#[test]
fn debug_drawing_round_trips_through_the_debug_configuration() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(PhysicsDebugConfig::default());
    let node = harness.spawn();
    let flags = PhysicsDebugFlags::CONTACT_POINTS | PhysicsDebugFlags::JOINT_LIMITS;
    let before = harness.ctx(node, |ctx| {
        let before = (Physics3D::debug_draw(ctx), Physics3D::debug_flags(ctx));
        Physics3D::set_debug_draw(ctx, true);
        Physics3D::set_debug_flags(ctx, flags);
        before
    });
    let after = harness.ctx(node, |ctx| (Physics3D::debug_draw(ctx), Physics3D::debug_flags(ctx)));
    assert_eq!(before, (false, PhysicsDebugFlags::COLLIDER_SHAPES));
    assert_eq!(after, (true, flags));
}

#[test]
fn without_a_debug_configuration_debug_drawing_reads_the_defaults() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    let read = harness.ctx(node, |ctx| {
        Physics3D::set_debug_draw(ctx, true);
        Physics3D::set_debug_flags(ctx, PhysicsDebugFlags::CENTER_OF_MASS);
        (Physics3D::debug_draw(ctx), Physics3D::debug_flags(ctx))
    });
    assert_eq!(read, (false, PhysicsDebugConfig::default().flags));
}

#[test]
fn a_script_changes_a_joint_kind_and_a_collider_shape_and_property_the_world_keeps() {
    let mut harness = ScriptHarness::new();
    let body = harness.spawn();
    let node = harness.spawn();
    harness.add_component(node, Joint3D::default().with_body_b(body));
    harness.add_component(node, Collider3D::default());
    let revolute = JointKind3D::Revolute {
        axis: Vector3::UNIT_X,
        limits: Some((-0.5, 1.5)),
        motor: Some(JointMotor::default().with_target_velocity(2.0)),
    };
    let sphere = ColliderShape3D::Sphere { radius: 0.75 };

    let read = harness.ctx(node, |ctx| joint_and_collider(ctx, node));
    assert_eq!(
        read,
        (
            JointKind3D::Fixed,
            body,
            ColliderShape3D::default(),
            CombineMode::Average,
        )
    );

    harness.ctx(node, |ctx| {
        let joint = ctx.get_on_mut::<Joint3D>(node).expect("the node's Joint3D");
        joint.set_kind(revolute.clone()).unwrap();
        let collider = ctx.get_on_mut::<Collider3D>(node).expect("the node's Collider3D");
        collider.set_friction_combine(CombineMode::Maximum);
        collider.set_shape(sphere.clone()).unwrap();
    });

    let kept = harness.ctx(node, |ctx| joint_and_collider(ctx, node));
    assert_eq!(kept, (revolute, body, sphere, CombineMode::Maximum));
}

/// The joint kind and second body of `node`'s `Joint3D`, and the shape and
/// friction rule of its `Collider3D`, read as a script reads them.
fn joint_and_collider(ctx: &ScriptCtx<'_>, node: Entity) -> (JointKind3D, Entity, ColliderShape3D, CombineMode) {
    let joint = ctx.get_on::<Joint3D>(node).expect("the node's Joint3D");
    let collider = ctx.get_on::<Collider3D>(node).expect("the node's Collider3D");
    (
        joint.kind().clone(),
        joint.body_b(),
        collider.shape().clone(),
        collider.friction_combine(),
    )
}
