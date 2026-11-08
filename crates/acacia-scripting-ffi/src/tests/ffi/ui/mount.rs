use super::*;

/// [`setup`] with mounts, registered as the UI plugin registers them.
fn mount_world() -> World {
    let mut world = setup();
    acacia_ui::register_canvas_components(&mut world);
    world
}

/// Two canvases on the primary window, a host and one to mount in it.
fn canvases(world: &mut World) -> (acacia_core::Entity, acacia_core::Entity) {
    let host = world.spawn();
    let child = world.spawn();
    for entity in [host, child] {
        let status = cross_world(world, || {
            acacia_ui_canvas_add(FfiEntity::from(entity), Some(&default_ffi_canvas()))
        });
        assert_eq!(status, StatusCode::Ok);
    }
    (host, child)
}

/// What the FFI reports `entity` is mounted at, as host bits, slot and
/// generation.
fn mount_of(entity: acacia_core::Entity) -> (StatusCode, (u64, u64, u32)) {
    let mut out = MaybeUninit::new(FfiUiCanvasMount {
        host: u64::MAX,
        element_slot: u64::MAX,
        element_generation: u32::MAX,
    });
    let status = acacia_ui_canvas_mount_get(FfiEntity::from(entity), Some(&mut out));
    // SAFETY: the slot was initialized above, and the export only ever
    // writes a whole mount into it.
    let out = unsafe { out.assume_init() };
    (status, (out.host, out.element_slot, out.element_generation))
}

fn mount_at(entity: acacia_core::Entity, host: u64, slot: u64, generation: u32) -> StatusCode {
    let data = FfiUiCanvasMount {
        host,
        element_slot: slot,
        element_generation: generation,
    };
    acacia_ui_canvas_mount_set(FfiEntity::from(entity), Some(&data))
}

#[test]
fn canvas_mount_set_get_round_trips_and_unmounts_with_host_zero() {
    let mut world = mount_world();
    enter_world(&mut world, |scope| {
        let (host, child) = scope.with_mut(canvases);
        let host_bits = FfiEntity::from(host).0;
        assert_eq!(
            mount_of(child),
            (StatusCode::Ok, (0, 0, 0)),
            "a canvas starts on its own window"
        );

        assert_eq!(mount_at(child, host_bits, 3, 2), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<acacia_ui::UICanvasMount>(child)
                    .map(|mount| *mount),
                Some(acacia_ui::UICanvasMount {
                    host,
                    element: acacia_ui::UiElementId::new(3, 2),
                })
            );
        });
        assert_eq!(mount_of(child), (StatusCode::Ok, (host_bits, 3, 2)));

        assert_eq!(mount_at(child, 0, 0, 0), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<acacia_ui::UICanvasMount>(child)
                    .is_none()
            );
        });
        assert_eq!(mount_of(child), (StatusCode::Ok, (0, 0, 0)));
    })
    .expect("no world is bound");
}

#[test]
fn canvas_remove_takes_the_mount_with_the_canvas() {
    let mut world = mount_world();
    enter_world(&mut world, |scope| {
        let (host, child) = scope.with_mut(canvases);
        assert_eq!(
            mount_at(child, FfiEntity::from(host).0, 3, 2),
            StatusCode::Ok
        );

        assert_eq!(
            acacia_ui_canvas_remove(FfiEntity::from(child)),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<acacia_ui::UICanvasMount>(child)
                    .is_none()
            );
        });
        let status = acacia_ui_canvas_add(FfiEntity::from(child), Some(&default_ffi_canvas()));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            mount_of(child),
            (StatusCode::Ok, (0, 0, 0)),
            "a canvas added again starts on its own window"
        );
    })
    .expect("no world is bound");
}

#[test]
fn canvas_mount_set_rejects_a_host_that_is_not_a_live_canvas_or_no_element() {
    let mut world = mount_world();
    enter_world(&mut world, |scope| {
        let (host, child) = scope.with_mut(canvases);
        let host_bits = FfiEntity::from(host).0;
        let plain = scope.with_mut(|world| world.spawn());
        let gone = scope.with_mut(|world| world.spawn());
        scope.with_mut(|world| assert!(world.despawn(gone)));

        for (bits, slot, generation, why) in [
            (FfiEntity::from(gone).0, 1, 1, "a host that is gone"),
            (FfiEntity::from(plain).0, 1, 1, "a host that is no canvas"),
            (host_bits, 0, 0, "no element of the host"),
        ] {
            assert_eq!(
                mount_at(child, bits, slot, generation),
                StatusCode::InvalidArgument,
                "{why}"
            );
        }
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<acacia_ui::UICanvasMount>(child)
                    .is_none()
            );
        });

        assert_eq!(
            mount_at(plain, host_bits, 1, 1),
            StatusCode::ComponentNotFound,
            "only a canvas is mounted"
        );
        assert_eq!(mount_at(gone, host_bits, 1, 1), StatusCode::EntityDead);
        assert_eq!(mount_of(plain).0, StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_ui_canvas_mount_set(FfiEntity::from(child), None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_ui_canvas_mount_get(FfiEntity::from(child), None),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn canvas_mount_set_refuses_to_draw_a_canvas_inside_itself() {
    let mut world = mount_world();
    enter_world(&mut world, |scope| {
        let (host, child) = scope.with_mut(canvases);
        let inner = scope.with_mut(|world| world.spawn());
        let status = acacia_ui_canvas_add(FfiEntity::from(inner), Some(&default_ffi_canvas()));
        assert_eq!(status, StatusCode::Ok);
        let host_bits = FfiEntity::from(host).0;
        let child_bits = FfiEntity::from(child).0;
        let inner_bits = FfiEntity::from(inner).0;

        assert_eq!(
            mount_at(child, child_bits, 3, 2),
            StatusCode::InvalidArgument,
            "a canvas mounted in itself"
        );
        assert_eq!(mount_of(child), (StatusCode::Ok, (0, 0, 0)));

        // The host holds the child, which holds the inner canvas.
        assert_eq!(mount_at(child, host_bits, 3, 2), StatusCode::Ok);
        assert_eq!(mount_at(inner, child_bits, 5, 1), StatusCode::Ok);
        for (bits, why) in [
            (child_bits, "a host mounted in the canvas it holds"),
            (
                inner_bits,
                "a host mounted in a canvas the one it holds holds",
            ),
        ] {
            assert_eq!(
                mount_at(host, bits, 1, 1),
                StatusCode::InvalidArgument,
                "{why}"
            );
        }
        assert_eq!(mount_of(host), (StatusCode::Ok, (0, 0, 0)));
        assert_eq!(
            mount_at(child, child_bits, 3, 2),
            StatusCode::InvalidArgument,
            "a mounted canvas moved into itself"
        );
        assert_eq!(
            mount_of(child),
            (StatusCode::Ok, (host_bits, 3, 2)),
            "a refused mount leaves the one the canvas had"
        );
    })
    .expect("no world is bound");
}
