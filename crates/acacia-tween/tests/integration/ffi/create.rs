//! The create entry points other than position, which the parent module
//! covers. Each one gets a tween that the system drives from the target's
//! current value to the requested end value, and the statuses it reports
//! for a dead entity and a missing target.
//!
//! Float and color target what the managed `TweenBinding` path targets: a
//! byte-registered component named by its raw type id, at the field's byte
//! offset inside it.

use super::*;
use acacia_core::ComponentTypeId;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tween::ffi::{
    acacia_tween_create_color, acacia_tween_create_float, acacia_tween_create_rotation,
    acacia_tween_create_scale, acacia_tween_create_uniform_scale,
};
use glam::{Quat, Vec4};
use std::alloc::Layout;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

fn transform(world: &World, entity: Entity) -> LocalTransform3D {
    *world.get_component::<LocalTransform3D>(entity).unwrap()
}

/// Registers a byte component of `size` bytes, as the managed side's
/// unmanaged components are, and returns its raw id for the FFI.
fn register_bytes(world: &mut World, size: usize) -> (ComponentTypeId, u32) {
    let layout = Layout::from_size_align(size, 4).unwrap();
    let id = world.component_registry_mut().register_by_id(
        ComponentTypeId::next_dynamic(),
        layout,
        None,
        None,
        "FfiTweenTarget",
    );
    (id, u32::try_from(id.0).unwrap())
}

fn floats(world: &World, entity: Entity, id: ComponentTypeId) -> Vec<f32> {
    let bytes = world.get_component_bytes_by_id(entity, id).unwrap();
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_ne_bytes(*chunk))
        .collect()
}

fn bytes_of(floats: &[f32]) -> Vec<u8> {
    floats.iter().copied().flat_map(f32::to_ne_bytes).collect()
}

#[test]
fn create_rotation_drives_rotation_to_target() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |scope| {
        let to = Quat::from_rotation_y(FRAC_PI_2);
        let status = create(|i, g| {
            acacia_tween_create_rotation(ffi_entity(entity), to.x, to.y, to.z, to.w, 1.0, i, g)
        });
        assert!(status.is_ok(), "got {status:?}");

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        let half = scope.with_mut(|world| transform(world, entity).rotation);
        let expected = Quat::from_rotation_y(FRAC_PI_4);
        assert!(
            half.abs_diff_eq(expected, EPS),
            "got {half:?} want {expected:?}"
        );

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        let end = scope.with_mut(|world| transform(world, entity).rotation);
        assert!(end.abs_diff_eq(to, EPS), "got {end:?} want {to:?}");
    })
    .expect("no world is bound");
}

#[test]
fn create_rotation_reports_dead_entity_and_missing_transform() {
    let mut world = make_world(4);
    let dead = spawn_with_transform(&mut world);
    assert!(world.despawn(dead));
    let bare = world.spawn();
    enter_world(&mut world, |_| {
        for (entity, want) in [
            (dead, StatusCode::EntityDead),
            (bare, StatusCode::ComponentNotFound),
        ] {
            let status = create(|i, g| {
                acacia_tween_create_rotation(ffi_entity(entity), 0.0, 0.0, 0.0, 1.0, 1.0, i, g)
            });
            assert_eq!(status, Err(want));
        }
    })
    .expect("no world is bound");
}

#[test]
fn create_scale_drives_scale_to_target() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |scope| {
        let to = Vec3::new(2.0, 4.0, 0.5);
        let status = create(|i, g| {
            acacia_tween_create_scale(ffi_entity(entity), to.x, to.y, to.z, 1.0, i, g)
        });
        assert!(status.is_ok(), "got {status:?}");

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        let half = scope.with_mut(|world| transform(world, entity).scale);
        let expected = Vec3::new(1.5, 2.5, 0.75);
        assert!(
            half.abs_diff_eq(expected, EPS),
            "got {half:?} want {expected:?}"
        );

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        let end = scope.with_mut(|world| transform(world, entity).scale);
        assert!(end.abs_diff_eq(to, EPS), "got {end:?} want {to:?}");
    })
    .expect("no world is bound");
}

#[test]
fn create_scale_reports_dead_entity_and_missing_transform() {
    let mut world = make_world(4);
    let dead = spawn_with_transform(&mut world);
    assert!(world.despawn(dead));
    let bare = world.spawn();
    enter_world(&mut world, |_| {
        for (entity, want) in [
            (dead, StatusCode::EntityDead),
            (bare, StatusCode::ComponentNotFound),
        ] {
            let status = create(|i, g| {
                acacia_tween_create_scale(ffi_entity(entity), 2.0, 2.0, 2.0, 1.0, i, g)
            });
            assert_eq!(status, Err(want));
        }
    })
    .expect("no world is bound");
}

#[test]
fn create_uniform_scale_drives_every_axis_to_target() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |scope| {
        let status =
            create(|i, g| acacia_tween_create_uniform_scale(ffi_entity(entity), 3.0, 1.0, i, g));
        assert!(status.is_ok(), "got {status:?}");

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        let half = scope.with_mut(|world| transform(world, entity).scale);
        assert!(half.abs_diff_eq(Vec3::splat(2.0), EPS), "got {half:?}");

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        let end = scope.with_mut(|world| transform(world, entity).scale);
        assert!(end.abs_diff_eq(Vec3::splat(3.0), EPS), "got {end:?}");
    })
    .expect("no world is bound");
}

#[test]
fn create_uniform_scale_reports_dead_entity_and_missing_transform() {
    let mut world = make_world(4);
    let dead = spawn_with_transform(&mut world);
    assert!(world.despawn(dead));
    let bare = world.spawn();
    enter_world(&mut world, |_| {
        for (entity, want) in [
            (dead, StatusCode::EntityDead),
            (bare, StatusCode::ComponentNotFound),
        ] {
            let status = create(|i, g| {
                acacia_tween_create_uniform_scale(ffi_entity(entity), 2.0, 1.0, i, g)
            });
            assert_eq!(status, Err(want));
        }
    })
    .expect("no world is bound");
}

#[test]
fn create_float_drives_field_at_byte_offset_to_target() {
    let mut world = make_world(4);
    let (id, raw) = register_bytes(&mut world, 12);
    let entity = world.spawn();
    world
        .add_component_by_id(entity, id, &bytes_of(&[-1.0, 2.0, -1.0]))
        .unwrap();
    enter_world(&mut world, |scope| {
        let status =
            create(|i, g| acacia_tween_create_float(ffi_entity(entity), raw, 4, 6.0, 1.0, i, g));
        assert!(status.is_ok(), "got {status:?}");

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        scope.with_mut(|world| assert_eq!(floats(world, entity, id), [-1.0, 4.0, -1.0]));

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        scope.with_mut(|world| assert_eq!(floats(world, entity, id), [-1.0, 6.0, -1.0]));
    })
    .expect("no world is bound");
}

#[test]
fn create_float_reports_dead_entity_and_missing_field() {
    let mut world = make_world(4);
    let (id, raw) = register_bytes(&mut world, 8);
    let dead = world.spawn();
    assert!(world.despawn(dead));
    let target = world.spawn();
    world.add_component_by_id(target, id, &[0; 8]).unwrap();
    let bare = world.spawn();
    enter_world(&mut world, |_| {
        // Type id 0 is the sentinel the managed side passes for an unregistered
        // component type.
        for (entity, component_type, byte_offset, want) in [
            (dead, raw, 0, StatusCode::EntityDead),
            (bare, raw, 0, StatusCode::ComponentNotFound),
            (target, 0, 0, StatusCode::ComponentNotFound),
            (target, raw, 5, StatusCode::ComponentNotFound),
        ] {
            let status = create(|i, g| {
                acacia_tween_create_float(
                    ffi_entity(entity),
                    component_type,
                    byte_offset,
                    1.0,
                    1.0,
                    i,
                    g,
                )
            });
            assert_eq!(
                status,
                Err(want),
                "component {component_type} offset {byte_offset}"
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn create_color_drives_field_at_byte_offset_to_target() {
    let mut world = make_world(4);
    let (id, raw) = register_bytes(&mut world, 20);
    let entity = world.spawn();
    world
        .add_component_by_id(entity, id, &bytes_of(&[-1.0, 1.0, 0.0, 0.0, 1.0]))
        .unwrap();
    enter_world(&mut world, |scope| {
        let to = Vec4::new(0.0, 0.0, 1.0, 0.5);
        let status = create(|i, g| {
            acacia_tween_create_color(
                ffi_entity(entity),
                raw,
                4,
                to.x,
                to.y,
                to.z,
                to.w,
                1.0,
                i,
                g,
            )
        });
        assert!(status.is_ok(), "got {status:?}");

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        scope.with_mut(|world| assert_eq!(floats(world, entity, id), [-1.0, 0.5, 0.0, 0.5, 0.75]));

        scope.with_mut(|world| tween_system_tick(world, 0.5));
        scope.with_mut(|world| assert_eq!(floats(world, entity, id), [-1.0, 0.0, 0.0, 1.0, 0.5]));
    })
    .expect("no world is bound");
}

#[test]
fn create_color_reports_dead_entity_and_missing_field() {
    let mut world = make_world(4);
    let (id, raw) = register_bytes(&mut world, 16);
    let dead = world.spawn();
    assert!(world.despawn(dead));
    let target = world.spawn();
    world.add_component_by_id(target, id, &[0; 16]).unwrap();
    let bare = world.spawn();
    enter_world(&mut world, |_| {
        // Type id 0 is the sentinel the managed side passes for an unregistered
        // component type.
        for (entity, component_type, byte_offset, want) in [
            (dead, raw, 0, StatusCode::EntityDead),
            (bare, raw, 0, StatusCode::ComponentNotFound),
            (target, 0, 0, StatusCode::ComponentNotFound),
            (target, raw, 4, StatusCode::ComponentNotFound),
        ] {
            let status = create(|i, g| {
                acacia_tween_create_color(
                    ffi_entity(entity),
                    component_type,
                    byte_offset,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    i,
                    g,
                )
            });
            assert_eq!(
                status,
                Err(want),
                "component {component_type} offset {byte_offset}"
            );
        }
    })
    .expect("no world is bound");
}

/// One create entry point, called with the given out parameters.
type CreateCall = fn(FfiEntity, u32, Out<'_, u32>, Out<'_, u32>) -> StatusCode;

/// Every create entry point is a safe function, so a caller can pass a
/// missing out parameter without `unsafe`. Each one reports the missing
/// parameter by name and writes nothing, so a null slot from C# is refused
/// rather than written through.
#[test]
fn create_entry_points_refuse_missing_out_params() {
    let mut world = make_world(16);
    let (id, raw) = register_bytes(&mut world, 16);
    let entity = spawn_with_transform(&mut world);
    world.add_component_by_id(entity, id, &[0; 16]).unwrap();
    let entry_points: [(&str, CreateCall); 6] = [
        ("position", |e, _, i, g| {
            acacia_tween_create_position(e, 1.0, 0.0, 0.0, 1.0, i, g)
        }),
        ("rotation", |e, _, i, g| {
            acacia_tween_create_rotation(e, 0.0, 0.0, 0.0, 1.0, 1.0, i, g)
        }),
        ("scale", |e, _, i, g| {
            acacia_tween_create_scale(e, 2.0, 2.0, 2.0, 1.0, i, g)
        }),
        ("uniform scale", |e, _, i, g| {
            acacia_tween_create_uniform_scale(e, 2.0, 1.0, i, g)
        }),
        ("float", |e, raw, i, g| {
            acacia_tween_create_float(e, raw, 0, 1.0, 1.0, i, g)
        }),
        ("color", |e, raw, i, g| {
            acacia_tween_create_color(e, raw, 0, 1.0, 1.0, 1.0, 1.0, 1.0, i, g)
        }),
    ];
    enter_world(&mut world, |scope| {
        for (name, entry_point) in entry_points {
            let mut generation = MaybeUninit::new(u32::MAX);
            assert_eq!(
                entry_point(ffi_entity(entity), raw, None, Some(&mut generation)),
                StatusCode::InvalidArgument,
                "{name}"
            );
            assert_eq!(peek_last_error(), "out_index: null pointer", "{name}");
            // SAFETY: the slot was initialized above and a refused call writes
            // nothing.
            assert_eq!(unsafe { generation.assume_init() }, u32::MAX, "{name}");

            let mut index = MaybeUninit::new(u32::MAX);
            assert_eq!(
                entry_point(ffi_entity(entity), raw, Some(&mut index), None),
                StatusCode::InvalidArgument,
                "{name}"
            );
            assert_eq!(peek_last_error(), "out_generation: null pointer", "{name}");
            // SAFETY: the slot was initialized above and a refused call writes
            // nothing.
            assert_eq!(unsafe { index.assume_init() }, u32::MAX, "{name}");

            assert!(
                create(|i, g| entry_point(ffi_entity(entity), raw, i, g)).is_ok(),
                "{name}"
            );
        }
        scope.with_mut(|world| assert_eq!(world.resource::<TweenPool>().live_count(), 6));
    })
    .expect("no world is bound");
}
