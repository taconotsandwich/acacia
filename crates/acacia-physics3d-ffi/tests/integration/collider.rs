//! The `Collider3D` property exports, and what every collider export shares:
//! the entity must be alive and already have a collider, a world must be bound,
//! and a deferred write reads back at once and lands in the world at the flush.

use acacia_core::{CombineMode, Entity, Vector3};
use acacia_ecs::CollisionFilter;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_physics3d::{Collider3D, ColliderShape3D};
use acacia_physics3d_ffi::collider::{acacia_collider3d_get_props, acacia_collider3d_set_props};
use acacia_physics3d_ffi::ffi_types::{FfiColliderProps3D, FfiColliderShapeKind3D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_destroy;
use acacia_scripting_core::ffi::world_ptr::{WorldScope, enter_world};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::collider_shape::{ShapeData, set_shape, shape_data, shape_of};
use crate::{blank_shape, sphere_shape, written};

/// A props slot no case reads back: its density is zero, which no collider
/// holds.
const UNREAD_PROPS: FfiColliderProps3D = FfiColliderProps3D {
    collision_membership: 0,
    collision_mask: 0,
    offset: Vector3::ZERO,
    friction: 0.0,
    restitution: 0.0,
    density: 0.0,
    contact_skin: 0.0,
    is_trigger: 0,
    friction_combine: 0,
    restitution_combine: 0,
};

pub(crate) fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Collider3D>("Collider3D");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

/// Give a new entity of `world` the collider `collider`.
pub(crate) fn spawn_collider(world: &mut World, collider: Collider3D) -> FfiEntity {
    let entity = world.spawn();
    world.add_component(entity, collider);
    entity.into()
}

/// The collider `entity` holds in the bound world.
pub(crate) fn stored(scope: &mut WorldScope, entity: FfiEntity) -> Option<Collider3D> {
    scope.with_mut(|world| {
        world
            .get_component::<Collider3D>(Entity::from(entity))
            .map(|collider| collider.clone())
    })
}

/// Props whose every field differs from what a default collider holds.
fn props() -> FfiColliderProps3D {
    FfiColliderProps3D {
        collision_membership: 4,
        collision_mask: 6,
        offset: Vector3::new(1.0, 2.0, 3.0),
        friction: 0.3,
        restitution: 0.8,
        density: 5.0,
        contact_skin: 0.01,
        is_trigger: 1,
        friction_combine: 2,
        restitution_combine: 3,
    }
}

/// The collider with `shape` that [`props`] describes.
fn props_collider(shape: ColliderShape3D) -> Collider3D {
    Collider3D::default()
        .with_shape(shape)
        .unwrap()
        .with_filter(CollisionFilter::new(4, 6))
        .with_offset(Vector3::new(1.0, 2.0, 3.0))
        .unwrap()
        .with_friction(0.3)
        .unwrap()
        .with_restitution(0.8)
        .unwrap()
        .with_density(5.0)
        .unwrap()
        .with_contact_skin(0.01)
        .unwrap()
        .with_is_trigger(true)
        .with_friction_combine(CombineMode::Maximum)
        .with_restitution_combine(CombineMode::Multiply)
}

#[test]
fn collider_props_round_trip() {
    let mut world = setup_world();
    let shape = ColliderShape3D::sphere(0.25);
    let entity = spawn_collider(&mut world, Collider3D::default().with_shape(shape.clone()).unwrap());
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_collider3d_set_props(entity, Some(&props())), StatusCode::Ok);
        assert_eq!(
            written(UNREAD_PROPS, |out| acacia_collider3d_get_props(entity, out)),
            Ok(props())
        );
        assert_eq!(
            stored(scope, entity),
            Some(props_collider(shape)),
            "set_props writes every property and keeps the shape"
        );
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_get_reports_a_default_collider() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider3D::default());
    enter_world(&mut world, |_| {
        assert_eq!(
            written(UNREAD_PROPS, |out| acacia_collider3d_get_props(entity, out)),
            Ok(FfiColliderProps3D {
                collision_membership: 1,
                collision_mask: u32::MAX,
                offset: Vector3::ZERO,
                friction: 0.5,
                restitution: 0.0,
                density: 1.0,
                contact_skin: 0.0,
                is_trigger: 0,
                friction_combine: 0,
                restitution_combine: 0,
            })
        );
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_reject_each_invalid_value_and_keep_the_collider() {
    let mut world = setup_world();
    let start = Collider3D::default().with_friction(0.2).unwrap();
    let entity = spawn_collider(&mut world, start.clone());
    let valid = props();
    let cases = [
        (
            FfiColliderProps3D {
                offset: Vector3::new(0.0, f32::NAN, 0.0),
                ..valid
            },
            "offset must contain only finite values",
        ),
        (
            FfiColliderProps3D {
                friction: -0.1,
                ..valid
            },
            "friction must be between 0 and 1, got -0.1",
        ),
        (
            FfiColliderProps3D {
                restitution: -0.1,
                ..valid
            },
            "restitution must be between 0 and 1, got -0.1",
        ),
        (
            FfiColliderProps3D { density: 0.0, ..valid },
            "density must be finite and positive, got 0",
        ),
        (
            FfiColliderProps3D {
                contact_skin: -0.01,
                ..valid
            },
            "contact_skin must be finite and non-negative, got -0.01",
        ),
        (
            FfiColliderProps3D { is_trigger: 2, ..valid },
            "collider is_trigger must be 0 or 1",
        ),
        (
            FfiColliderProps3D {
                friction_combine: 255,
                ..valid
            },
            "collider friction combine must be a CombineMode",
        ),
        (
            FfiColliderProps3D {
                restitution_combine: 4,
                ..valid
            },
            "collider restitution combine must be a CombineMode",
        ),
    ];
    enter_world(&mut world, |scope| {
        for (props, error) in cases {
            assert_eq!(
                acacia_collider3d_set_props(entity, Some(&props)),
                StatusCode::InvalidArgument,
                "{error}"
            );
            assert_eq!(peek_last_error(), error);
            assert_eq!(stored(scope, entity), Some(start.clone()), "{error}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_get_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider3D::default());
    enter_world(&mut world, |_| {
        let status = acacia_collider3d_get_props(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_set_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    let start = Collider3D::default();
    let entity = spawn_collider(&mut world, start.clone());
    enter_world(&mut world, |scope| {
        let status = acacia_collider3d_set_props(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer");
        assert_eq!(stored(scope, entity), Some(start));
    })
    .expect("no world is bound");
}

#[test]
fn collider_exports_need_a_collider_and_never_add_one() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = FfiEntity::from(world.spawn());
    enter_world(&mut world, |scope| {
        assert_eq!(
            written(UNREAD_PROPS, |out| acacia_collider3d_get_props(entity, out)),
            Err(StatusCode::ComponentNotFound)
        );
        assert_eq!(peek_last_error(), "entity has no Collider3D");
        assert_eq!(
            acacia_collider3d_set_props(entity, Some(&props())),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            set_shape(entity, &sphere_shape(0.5), &ShapeData::default()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(shape_of(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(shape_data(entity, 0, 0, 0).0, StatusCode::ComponentNotFound);

        enter_deferred();
        begin_script_overlay();
        assert_eq!(
            acacia_collider3d_set_props(entity, Some(&props())),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            set_shape(entity, &sphere_shape(0.5), &ShapeData::default()),
            StatusCode::ComponentNotFound
        );
        end_script_overlay();
        exit_deferred();
        assert_eq!(scope.with_mut(flush_core_commands), StatusCode::Ok);

        assert_eq!(stored(scope, entity), None, "a script never adds a collider");
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn collider_exports_reject_a_dead_entity() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider3D::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);

        assert_eq!(
            written(UNREAD_PROPS, |out| acacia_collider3d_get_props(entity, out)),
            Err(StatusCode::EntityDead)
        );
        assert_eq!(peek_last_error(), "entity is not alive");
        assert_eq!(
            acacia_collider3d_set_props(entity, Some(&props())),
            StatusCode::EntityDead
        );
        assert_eq!(shape_of(entity), Err(StatusCode::EntityDead));
        assert_eq!(shape_data(entity, 0, 0, 0).0, StatusCode::EntityDead);
        assert_eq!(
            set_shape(entity, &sphere_shape(0.5), &ShapeData::default()),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn collider_exports_without_a_world_return_internal_error() {
    let entity = FfiEntity(1);
    assert_eq!(
        written(UNREAD_PROPS, |out| acacia_collider3d_get_props(entity, out)),
        Err(StatusCode::InternalError)
    );
    assert_eq!(peek_last_error(), "no world pointer set");
    assert_eq!(
        acacia_collider3d_set_props(entity, Some(&props())),
        StatusCode::InternalError
    );
    assert_eq!(shape_of(entity), Err(StatusCode::InternalError));
    assert_eq!(shape_data(entity, 0, 0, 0).0, StatusCode::InternalError);
    assert_eq!(
        set_shape(entity, &sphere_shape(0.5), &ShapeData::default()),
        StatusCode::InternalError
    );
}

#[test]
fn deferred_collider_writes_read_through_and_flush() {
    reset_dispatch_state();
    let mut world = setup_world();
    let start = Collider3D::default().with_shape(ColliderShape3D::sphere(1.0)).unwrap();
    let entity = spawn_collider(&mut world, start.clone());
    let hull = vec![Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z];
    let hull_shape = blank_shape(FfiColliderShapeKind3D::CONVEX_HULL);
    let hull_data = ShapeData {
        points: hull.clone(),
        ..ShapeData::default()
    };
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        assert_eq!(set_shape(entity, &hull_shape, &hull_data), StatusCode::Ok);
        assert_eq!(acacia_collider3d_set_props(entity, Some(&props())), StatusCode::Ok);
        assert_eq!(
            set_shape(entity, &sphere_shape(0.0), &ShapeData::default()),
            StatusCode::InvalidArgument,
            "a refused write leaves the pending collider"
        );

        assert_eq!(
            shape_of(entity),
            Ok((hull_shape, 4, 0)),
            "the script reads its pending shape"
        );
        assert_eq!(shape_data(entity, 4, 0, 0), (StatusCode::Ok, hull_data.clone()));
        assert_eq!(
            written(UNREAD_PROPS, |out| acacia_collider3d_get_props(entity, out)),
            Ok(props()),
            "the script reads its pending props"
        );
        assert_eq!(
            stored(scope, entity),
            Some(start.clone()),
            "a deferred write leaves the live collider until the flush"
        );

        end_script_overlay();
        exit_deferred();
        assert_eq!(scope.with_mut(flush_core_commands), StatusCode::Ok);

        assert_eq!(
            stored(scope, entity),
            Some(props_collider(ColliderShape3D::convex_hull(hull.clone()))),
            "both deferred writes land at the flush"
        );
        reset_dispatch_state();
    })
    .expect("no world is bound");
}
