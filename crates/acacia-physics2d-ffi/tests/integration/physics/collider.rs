//! `Collider2D` properties and shapes through the collider exports, in both
//! the immediate and the deferred path.

use acacia_core::{CombineMode, Entity, Vector2};
use acacia_ecs::{CollisionFilter, World};
use acacia_ffi_abi::Out;
use acacia_physics2d::{Collider2D, ColliderShape2D};
use acacia_physics2d_ffi::collider::{
    acacia_collider2d_get_props, acacia_collider2d_get_shape, acacia_collider2d_get_shape_points,
    acacia_collider2d_set_props, acacia_collider2d_set_shape,
};
use acacia_physics2d_ffi::ffi_types::{FfiColliderProps2D, FfiColliderShape2D, FfiColliderShapeKind2D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{reset_dispatch_state, setup_world};

/// A shape of `kind` with every scalar field zero.
pub(super) fn shape(kind: FfiColliderShapeKind2D) -> FfiColliderShape2D {
    FfiColliderShape2D {
        kind,
        pad0: 0,
        pad1: 0,
        pad2: 0,
        radius: 0.0,
        half_height: 0.0,
        half_extents: Vector2::ZERO,
    }
}

pub(super) fn circle(radius: f32) -> FfiColliderShape2D {
    FfiColliderShape2D {
        radius,
        ..shape(FfiColliderShapeKind2D::CIRCLE)
    }
}

/// Add `collider` to a new entity, as a scene does: scripts do not add one.
pub(super) fn spawn_collider(world: &mut World, collider: Collider2D) -> FfiEntity {
    let entity = world.spawn();
    world.add_component(entity, collider);
    entity.into()
}

pub(super) fn circle_collider(radius: f32) -> Collider2D {
    Collider2D::default().with_shape(ColliderShape2D::Circle { radius })
}

/// The entity's live `Collider2D`.
fn live_collider(world: &World, entity: FfiEntity) -> Collider2D {
    world
        .get_component::<Collider2D>(Entity::from(entity))
        .expect("the entity keeps its collider")
        .clone()
}

/// The entity's live `Collider2D` shape.
pub(super) fn live_shape(world: &World, entity: FfiEntity) -> ColliderShape2D {
    live_collider(world, entity).shape().clone()
}

pub(super) fn set_shape(entity: FfiEntity, shape: &FfiColliderShape2D, points: &[Vector2]) -> StatusCode {
    let count = i32::try_from(points.len()).expect("the points fit an i32 count");
    // SAFETY: `points` holds `count` values.
    unsafe { acacia_collider2d_set_shape(entity, Some(shape), points.as_ptr(), count) }
}

/// The entity's shape and the point count `acacia_collider2d_get_shape`
/// reports.
pub(super) fn get_shape(entity: FfiEntity) -> Result<(FfiColliderShape2D, i32), StatusCode> {
    let mut out = shape(FfiColliderShapeKind2D(u8::MAX));
    let mut count = -1;
    match acacia_collider2d_get_shape(entity, Out::from(&mut out), Out::from(&mut count)) {
        StatusCode::Ok => Ok((out, count)),
        status => Err(status),
    }
}

/// The entity's shape points, read with the count `get_shape` reports.
pub(super) fn get_points(entity: FfiEntity) -> Result<Vec<Vector2>, StatusCode> {
    let (_, count) = get_shape(entity)?;
    let mut out = vec![Vector2::splat(f32::NAN); usize::try_from(count).expect("a point count is not negative")];
    // SAFETY: `out` holds `count` writable slots.
    match unsafe { acacia_collider2d_get_shape_points(entity, out.as_mut_ptr(), count) } {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn props() -> FfiColliderProps2D {
    FfiColliderProps2D {
        collision_membership: 0x8000_0002,
        collision_mask: 0x8000_0004,
        offset: Vector2::new(1.0, -2.0),
        friction: 0.3,
        restitution: 0.8,
        density: 3.0,
        contact_skin: 0.05,
        is_trigger: 1,
        friction_combine: 2,
        restitution_combine: 3,
        pad0: 0,
    }
}

fn get_props(entity: FfiEntity) -> Result<FfiColliderProps2D, StatusCode> {
    let mut out = FfiColliderProps2D {
        density: f32::NAN,
        ..props()
    };
    match acacia_collider2d_get_props(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// A change to a valid value that makes it one the setter refuses.
type PropsEdit = fn(&mut FfiColliderProps2D);

#[test]
fn collider_null_arguments_report_their_name() {
    let entity = FfiEntity(1);
    assert_eq!(
        acacia_collider2d_get_props(entity, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
    assert_eq!(acacia_collider2d_set_props(entity, None), StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "data: null pointer");

    let mut out = circle(1.0);
    let mut count = 0;
    assert_eq!(
        acacia_collider2d_get_shape(entity, Out::null(), Out::from(&mut count)),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_shape: null pointer");
    assert_eq!(
        acacia_collider2d_get_shape(entity, Out::from(&mut out), Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_point_count: null pointer");
    // SAFETY: a zero count reads no point.
    let status = unsafe { acacia_collider2d_set_shape(entity, None, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "shape: null pointer");
}

#[test]
fn collider_shape_round_trips_every_kind() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider2D::default());
    let square = [
        Vector2::new(-0.5, -0.5),
        Vector2::new(0.5, -0.5),
        Vector2::new(0.5, 0.5),
        Vector2::new(-0.5, 0.5),
    ];
    let polyline = [Vector2::new(-4.0, 3.0), Vector2::ZERO, Vector2::new(4.0, 0.0)];
    let cases: [(FfiColliderShape2D, &[Vector2], ColliderShape2D); 5] = [
        (circle(2.0), &[], ColliderShape2D::Circle { radius: 2.0 }),
        (
            FfiColliderShape2D {
                half_extents: Vector2::new(0.5, 1.5),
                ..shape(FfiColliderShapeKind2D::BOX)
            },
            &[],
            ColliderShape2D::Box {
                half_extents: Vector2::new(0.5, 1.5),
            },
        ),
        (
            FfiColliderShape2D {
                half_height: 1.0,
                radius: 0.25,
                ..shape(FfiColliderShapeKind2D::CAPSULE)
            },
            &[],
            ColliderShape2D::Capsule {
                half_height: 1.0,
                radius: 0.25,
            },
        ),
        (
            shape(FfiColliderShapeKind2D::POLYGON),
            &square,
            ColliderShape2D::Polygon {
                vertices: square.to_vec(),
            },
        ),
        (
            shape(FfiColliderShapeKind2D::EDGE),
            &polyline,
            ColliderShape2D::Edge {
                points: polyline.to_vec(),
            },
        ),
    ];
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_collider2d_set_props(entity, Some(&props())), StatusCode::Ok);
        for (ffi, points, expected) in cases {
            assert_eq!(set_shape(entity, &ffi, points), StatusCode::Ok, "{expected:?}");
            let count = i32::try_from(points.len()).expect("the points fit an i32 count");
            assert_eq!(get_shape(entity), Ok((ffi, count)), "{expected:?}");
            assert_eq!(get_points(entity), Ok(points.to_vec()), "{expected:?}");
            scope.with_mut(|world| assert_eq!(live_shape(world, entity), expected));
        }
        assert_eq!(get_props(entity), Ok(props()), "a shape write keeps the props");
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_round_trip() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_collider2d_set_props(entity, Some(&props())), StatusCode::Ok);
        assert_eq!(get_props(entity), Ok(props()));
        scope.with_mut(|world| {
            let collider = live_collider(world, entity);
            assert_eq!(
                collider.filter(),
                CollisionFilter {
                    membership: 0x8000_0002,
                    mask: 0x8000_0004,
                }
            );
            assert_eq!(collider.offset(), Vector2::new(1.0, -2.0));
            assert_eq!(collider.friction(), 0.3);
            assert_eq!(collider.restitution(), 0.8);
            assert_eq!(collider.density(), 3.0);
            assert_eq!(collider.contact_skin(), 0.05);
            assert!(collider.is_trigger());
            assert_eq!(collider.friction_combine(), CombineMode::Maximum);
            assert_eq!(collider.restitution_combine(), CombineMode::Multiply);
            assert_eq!(
                collider.shape(),
                &ColliderShape2D::Circle { radius: 1.0 },
                "a props write keeps the shape"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn collider_exports_fail_on_an_entity_without_a_collider() {
    reset_dispatch_state();
    let mut world = setup_world();
    let bare = FfiEntity::from(world.spawn());
    let gone = spawn_collider(&mut world, Collider2D::default());
    world.despawn(Entity::from(gone));
    enter_world(&mut world, |scope| {
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            for (entity, status, error) in [
                (bare, StatusCode::ComponentNotFound, "entity has no Collider2D"),
                (gone, StatusCode::EntityDead, "entity is not alive"),
            ] {
                assert_eq!(acacia_collider2d_set_props(entity, Some(&props())), status);
                assert_eq!(peek_last_error(), error);
                assert_eq!(set_shape(entity, &circle(1.0), &[]), status);
                assert_eq!(peek_last_error(), error);
                assert_eq!(get_props(entity), Err(status));
                assert_eq!(get_shape(entity), Err(status));
                // SAFETY: a zero count writes no slot.
                let points = unsafe { acacia_collider2d_get_shape_points(entity, std::ptr::null_mut(), 0) };
                assert_eq!(points, status);
            }
            end_script_overlay();
            exit_deferred();
            assert!(take_commands().is_empty(), "a failed write must not be queued");
        }
        scope.with_mut(|world| {
            assert!(
                world.get_component::<Collider2D>(Entity::from(bare)).is_none(),
                "scripts do not add colliders"
            );
        });
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_reject_invalid_values_and_change_nothing() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    let cases: [(&str, PropsEdit); 8] = [
        ("collider offset", |p| p.offset.x = f32::NAN),
        ("collider friction", |p| p.friction = -1.0),
        ("collider restitution", |p| p.restitution = f32::INFINITY),
        ("collider density", |p| p.density = 0.0),
        ("collider contact skin", |p| p.contact_skin = -0.1),
        ("collider is_trigger", |p| p.is_trigger = 2),
        ("collider friction combine", |p| p.friction_combine = 4),
        ("collider restitution combine", |p| p.restitution_combine = u8::MAX),
    ];
    enter_world(&mut world, |scope| {
        let original = get_props(entity).expect("the entity has a collider");
        let live = scope.with_mut(|world| live_collider(world, entity));
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            for (name, spoil) in cases {
                let mut data = props();
                spoil(&mut data);
                assert_eq!(
                    acacia_collider2d_set_props(entity, Some(&data)),
                    StatusCode::InvalidArgument,
                    "{name}"
                );
                assert!(peek_last_error().starts_with(name), "{name}: {}", peek_last_error());
                assert_eq!(get_props(entity), Ok(original), "{name}");
            }
            end_script_overlay();
            exit_deferred();
            assert!(take_commands().is_empty(), "a rejected write must not be queued");
        }
        scope.with_mut(|world| assert_eq!(live_collider(world, entity), live));
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn collider_shape_rejects_invalid_scalars_and_kinds_and_changes_nothing() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    let capsule = |half_height, radius| FfiColliderShape2D {
        half_height,
        radius,
        ..shape(FfiColliderShapeKind2D::CAPSULE)
    };
    let rect = |half_extents| FfiColliderShape2D {
        half_extents,
        ..shape(FfiColliderShapeKind2D::BOX)
    };
    let cases = [
        ("circle radius", circle(0.0)),
        ("circle radius", circle(f32::NAN)),
        ("box half extents", rect(Vector2::new(1.0, 0.0))),
        ("box half extents", rect(Vector2::new(-1.0, 1.0))),
        ("box half extents", rect(Vector2::new(f32::INFINITY, 1.0))),
        ("capsule half height", capsule(-0.5, 1.0)),
        ("capsule radius", capsule(1.0, 0.0)),
        ("collider shape kind", shape(FfiColliderShapeKind2D(5))),
    ];
    enter_world(&mut world, |scope| {
        let original = get_shape(entity).expect("the entity has a collider");
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            for (name, data) in cases {
                assert_eq!(set_shape(entity, &data, &[]), StatusCode::InvalidArgument, "{name}");
                assert!(peek_last_error().starts_with(name), "{name}: {}", peek_last_error());
                assert_eq!(get_shape(entity), Ok(original), "{name}");
            }
            end_script_overlay();
            exit_deferred();
            assert!(take_commands().is_empty(), "a rejected write must not be queued");
        }
        scope.with_mut(|world| assert_eq!(live_shape(world, entity), ColliderShape2D::Circle { radius: 1.0 }));
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn a_capsule_may_have_no_straight_section() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider2D::default());
    enter_world(&mut world, |scope| {
        let ball = FfiColliderShape2D {
            radius: 0.5,
            ..shape(FfiColliderShapeKind2D::CAPSULE)
        };
        assert_eq!(set_shape(entity, &ball, &[]), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                live_shape(world, entity),
                ColliderShape2D::Capsule {
                    half_height: 0.0,
                    radius: 0.5,
                }
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn deferred_collider_shape_2d_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        let bx = FfiColliderShape2D {
            half_extents: Vector2::new(3.0, 4.0),
            ..shape(FfiColliderShapeKind2D::BOX)
        };
        assert_eq!(set_shape(entity, &bx, &[]), StatusCode::Ok);
        assert_eq!(get_shape(entity), Ok((bx, 0)), "the script reads its own write");
        assert_eq!(acacia_collider2d_set_props(entity, Some(&props())), StatusCode::Ok);
        assert_eq!(get_props(entity), Ok(props()));
        assert_eq!(get_shape(entity), Ok((bx, 0)), "a props write keeps the pending shape");

        scope.with_mut(|world| {
            assert_eq!(
                live_shape(world, entity),
                ColliderShape2D::Circle { radius: 1.0 },
                "deferred 2D collider write must not touch the live world before flush"
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                live_shape(world, entity),
                ColliderShape2D::Box {
                    half_extents: Vector2::new(3.0, 4.0),
                }
            );
        });
        assert_eq!(get_props(entity), Ok(props()));

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn deferred_collider_props_2d_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider2D::default());
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        let layers = FfiColliderProps2D {
            collision_membership: 0x10,
            collision_mask: 0x20,
            ..props()
        };
        assert_eq!(acacia_collider2d_set_props(entity, Some(&layers)), StatusCode::Ok);
        assert_eq!(get_props(entity), Ok(layers), "the script reads its own write");
        assert_eq!(
            scope.with_mut(|world| live_collider(world, entity).filter()),
            CollisionFilter::default(),
            "deferred 2D collider write must not touch the live world before flush"
        );

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(
            scope.with_mut(|world| live_collider(world, entity).filter()),
            CollisionFilter {
                membership: 0x10,
                mask: 0x20,
            }
        );

        reset_dispatch_state();
    })
    .expect("no world is bound");
}
