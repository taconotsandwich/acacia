use super::*;
#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
use acacia_tween::{
    TweenBinding,
    ffi::{acacia_tween_binding_register, acacia_tween_binding_resolve},
};

#[test]
fn typed_field_wire_uses_registered_native_accessors_and_rejects_forged_types() {
    use acacia_core::ComponentTypeId;
    let mut world = make_world(4);
    let id = ComponentTypeId::of::<LocalTransform3D>();
    TweenBinding::register_native::<LocalTransform3D>(
        &mut world,
        "position",
        core::mem::offset_of!(LocalTransform3D, position) as u32,
        |t| t.position,
        |t, value| t.position = value,
    )
    .unwrap();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::default());
    enter_world(&mut world, |scope| {
        let mut offset = u32::MAX;
        // SAFETY: bounded, readable paths and aligned writable output.
        unsafe {
            assert_eq!(
                acacia_tween_binding_resolve(
                    id.0 as u32,
                    b"position".as_ptr(),
                    8,
                    2,
                    Out::from(&mut offset)
                ),
                StatusCode::Ok
            );
            assert_eq!(
                offset as usize,
                core::mem::offset_of!(LocalTransform3D, position)
            );
            assert_eq!(
                acacia_tween_binding_resolve(
                    id.0 as u32,
                    b"position".as_ptr(),
                    8,
                    4,
                    Out::from(&mut offset)
                ),
                StatusCode::InvalidArgument
            );
            // Byte metadata cannot overwrite typed accessors.
            assert_eq!(
                acacia_tween_binding_register(id.0 as u32, b"position".as_ptr(), 8, 2, offset),
                StatusCode::InvalidArgument
            );
        }
        let mut wire = position(e);
        wire["nodes"][0]["target"] =
            serde_json::json!({"entity":ffi_entity(e).0, "component":id.0, "field":"position"});
        let lease = Lease::play(&wire, 81).unwrap();
        assert_eq!(lease.control(5, 0.5), StatusCode::Ok);
        assert_eq!(
            scope.with_mut(|world| world
                .get_component::<LocalTransform3D>(e)
                .unwrap()
                .position
                .x),
            5.
        );
        wire["nodes"][0]["value_kind"] = serde_json::json!(4);
        wire["nodes"][0]["to"] = serde_json::json!([0, 0, 0, 1]);
        assert!(matches!(
            Lease::play(&wire, 82),
            Err(StatusCode::InvalidArgument)
        ));
        assert_eq!(lease.control(2, 0.), StatusCode::Ok);
        assert_eq!(drain().iter().filter(|r| r.callback_id == 81).count(), 1);
    })
    .unwrap();
}

#[test]
fn direct_field_registration_checks_boundaries_and_metadata() {
    use acacia_core::ComponentTypeId;
    let mut world = make_world(4);
    let id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        id,
        std::alloc::Layout::from_size_align(16, 4).unwrap(),
        None,
        None,
        "Bytes",
    );
    enter_world(&mut world, |_scope| {
        let mut output = u32::MAX;
        // SAFETY: all nonnull pointers refer to the indicated readable/writable buffers.
        unsafe {
            assert_eq!(
                acacia_tween_binding_register(id.0 as u32, b"value".as_ptr(), 5, 0, 4),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_tween_binding_resolve(
                    id.0 as u32,
                    b"value".as_ptr(),
                    5,
                    0,
                    Out::from(&mut output)
                ),
                StatusCode::Ok
            );
            assert_eq!(output, 4);
            for (kind, offset) in [(4, 4), (0, 2), (0, 16), (255, 0), (0, u32::MAX)] {
                assert_eq!(
                    acacia_tween_binding_register(id.0 as u32, b"other".as_ptr(), 5, kind, offset),
                    StatusCode::InvalidArgument
                );
            }
            assert_eq!(
                acacia_tween_binding_register(id.0 as u32, [0xff].as_ptr(), 1, 0, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_binding_resolve(
                    id.0 as u32,
                    std::ptr::null(),
                    5,
                    0,
                    Out::from(&mut output)
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_binding_resolve(
                    id.0 as u32,
                    b"value".as_ptr(),
                    4097,
                    0,
                    Out::from(&mut output)
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_binding_resolve(id.0 as u32, b"value".as_ptr(), 5, 0, Out::null()),
                StatusCode::InvalidArgument
            );
        }
    })
    .unwrap();
}
