use super::*;
use acacia_ffi_abi::Out;
use acacia_tween::TweenBinding;
use acacia_tween_ffi::{acacia_tween_binding_register, acacia_tween_binding_resolve};

#[test]
fn typed_field_wire_uses_registered_native_accessors_and_rejects_forged_types() {
    use acacia_core::ComponentTypeId;
    let mut world = make_world(4);
    let id = ComponentTypeId::of::<Transform3D>();
    acacia_tween::engine::binding_register_native::<_, Transform3D>(
        &mut world,
        "position",
        acacia_ecs::engine::TRANSFORM_3D_POSITION_OFFSET as u32,
        |t| t.local_position(),
        |t, value| t.set_local_position(value),
    )
    .unwrap();
    let e = world.spawn();
    world.add_component(e, Transform3D::default());
    enter_world(&mut world, |scope| {
        let mut offset = u32::MAX;
        // SAFETY: bounded, readable paths and aligned writable output.
        unsafe {
            assert_eq!(
                acacia_tween_binding_resolve(id.value() as u32, b"position".as_ptr(), 8, 4, Out::from(&mut offset)),
                StatusCode::Ok
            );
            assert_eq!(offset as usize, acacia_ecs::engine::TRANSFORM_3D_POSITION_OFFSET);
            assert_eq!(
                acacia_tween_binding_resolve(id.value() as u32, b"position".as_ptr(), 8, 6, Out::from(&mut offset)),
                StatusCode::InvalidArgument
            );
            // Byte metadata cannot overwrite typed accessors.
            assert_eq!(
                acacia_tween_binding_register(id.value() as u32, b"position".as_ptr(), 8, 4, offset),
                StatusCode::InvalidArgument
            );
        }
        let mut wire = position(e);
        wire["nodes"][0]["target"] =
            serde_json::json!({"entity":ffi_entity(e).0, "component":id.value(), "field":"position"});
        let lease = Lease::play(&wire, 81).unwrap();
        assert_eq!(lease.control(5, 0.5), StatusCode::Ok);
        assert_eq!(
            scope.with_mut(|world| world.get_component::<Transform3D>(e).unwrap().local_position().x),
            5.
        );
        wire["nodes"][0]["to"] = serde_json::json!({"quat": [0, 0, 0, 1]});
        assert!(matches!(Lease::play(&wire, 82), Err(StatusCode::InvalidArgument)));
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
                acacia_tween_binding_register(id.value() as u32, b"value".as_ptr(), 5, 2, 4),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_tween_binding_resolve(id.value() as u32, b"value".as_ptr(), 5, 2, Out::from(&mut output)),
                StatusCode::Ok
            );
            assert_eq!(output, 4);
            for (kind, offset) in [(6, 4), (2, 2), (2, 16), (255, 0), (2, u32::MAX)] {
                assert_eq!(
                    acacia_tween_binding_register(id.value() as u32, b"other".as_ptr(), 5, kind, offset),
                    StatusCode::InvalidArgument
                );
            }
            assert_eq!(
                acacia_tween_binding_register(id.value() as u32, [0xff].as_ptr(), 1, 2, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_binding_resolve(id.value() as u32, std::ptr::null(), 5, 2, Out::from(&mut output)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_binding_resolve(id.value() as u32, b"value".as_ptr(), 4097, 2, Out::from(&mut output)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_binding_resolve(id.value() as u32, b"value".as_ptr(), 5, 2, Out::null()),
                StatusCode::InvalidArgument
            );
        }
    })
    .unwrap();
}
