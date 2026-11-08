use super::support::*;

const RETIRING_ATTACH_TYPE_ID: FfiScriptTypeId = FfiScriptTypeId(43);

thread_local! {
    static RETIRING_ENABLE_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static RETIRING_DETACH_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static RETIRING_ATTACH_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static RETIRING_LOOKUP_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static RETIRING_LOOKUP_HANDLES: RefCell<Option<Vec<u64>>> = const { RefCell::new(None) };
}

fn reset_retirement_state() {
    reset_lifecycle_counts();
    RETIRING_ENABLE_STATUS.with(|status| status.set(None));
    RETIRING_DETACH_STATUS.with(|status| status.set(None));
    RETIRING_ATTACH_STATUS.with(|status| status.set(None));
    RETIRING_LOOKUP_STATUS.with(|status| status.set(None));
    RETIRING_LOOKUP_HANDLES.with(|handles| *handles.borrow_mut() = None);
}

fn mock_destroy_mutates_retiring_owner(gc_handle: u64, entity_bits: u64) {
    mock_destroy(gc_handle, entity_bits);
    let entity = FfiEntity(entity_bits);
    let attachment_identity = acacia_scripting_core::ffi::access::read_world(|world| {
        script_attachment_identity(world, entity, TYPE_ID)
    })
    .expect("destroy callback must retain world access");
    RETIRING_ENABLE_STATUS.with(|status| {
        status.set(Some(acacia_script_set_enabled(
            entity,
            TYPE_ID,
            attachment_identity,
            FfiBool::FALSE,
        )));
    });
    RETIRING_DETACH_STATUS.with(|status| {
        status.set(Some(acacia_script_detach(entity, TYPE_ID)));
    });
    let (status, handles) = collect_handles(entity);
    RETIRING_LOOKUP_STATUS.with(|captured| captured.set(Some(status)));
    RETIRING_LOOKUP_HANDLES.with(|captured| *captured.borrow_mut() = Some(handles));
}

fn mock_destroy_attaches_to_retiring_entity(gc_handle: u64, entity_bits: u64) {
    mock_destroy(gc_handle, entity_bits);
    RETIRING_ATTACH_STATUS.with(|status| {
        status.set(Some(acacia_script_attach(
            FfiEntity(entity_bits),
            RETIRING_ATTACH_TYPE_ID,
            FfiGCHandle(0xA77AC4),
        )));
    });
}

#[test]
fn destroy_callback_cannot_mutate_or_detach_retiring_attachment() {
    reset_retirement_state();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let attachment_identity =
            scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        scope.with_mut(|world| crate::systems::script_update(world, 0.0));
        scope.with_mut(|world| {
            assert!(
                world
                    .get_resource::<crate::systems::ScriptDispatchIndex>()
                    .is_some()
            );
        });
        reset_retirement_state();
        DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_mutates_retiring_owner)));

        assert_eq!(
            scope.with_mut(|world| {
                acacia_script_detach_for_reload_from_world(world, entity, TYPE_ID)
            }),
            StatusCode::Ok
        );

        assert_eq!(
            RETIRING_ENABLE_STATUS.with(Cell::get),
            Some(StatusCode::ScriptNotFound)
        );
        assert_eq!(
            RETIRING_DETACH_STATUS.with(Cell::get),
            Some(StatusCode::ScriptNotFound)
        );
        assert_eq!(RETIRING_LOOKUP_STATUS.with(Cell::get), Some(StatusCode::Ok));
        assert_eq!(
            RETIRING_LOOKUP_HANDLES.with(|handles| handles.borrow().clone()),
            Some(Vec::new())
        );
        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
        BIND_ATTACHMENTS.with(|entries| assert!(entries.borrow().is_empty()));
        scope.with_mut(|world| {
            assert_eq!(
                script_entry(world, native_entity, TYPE_ID).slot().gc_handle,
                0
            );
        });
        scope.with_mut(|world| {
            assert!(
                !acacia_scripting_core::script_teardown::is_script_attachment_retiring(
                    world,
                    native_entity,
                    ScriptTypeId::from(TYPE_ID),
                    attachment_identity,
                )
            );
        });

        let replacement_handle = FfiGCHandle(0xBEEF);
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, replacement_handle),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert_ne!(
                script_attachment_identity(world, entity, TYPE_ID),
                attachment_identity
            );
        });
        assert_eq!(collect_handles(entity), (StatusCode::Ok, vec![0xBEEF]));
    })
    .expect("no world is bound");
}

#[test]
fn timer_destroy_callback_cannot_attach_to_retiring_entity() {
    reset_retirement_state();
    let mut world = setup_world_with_lifecycle();
    let entity = enter_world(&mut world, |_| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        assert_eq!(
            register_type_with_metadata(
                RETIRING_ATTACH_TYPE_ID,
                "RetiringAttach",
                TEST_LAYOUT_FINGERPRINT,
            ),
            StatusCode::Ok
        );
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_retirement_state();
        DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_attaches_to_retiring_entity)));

        assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
        entity
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);

    assert_eq!(
        RETIRING_ATTACH_STATUS.with(Cell::get),
        Some(StatusCode::EntityDead)
    );
    assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
    BIND_ATTACHMENTS.with(|entries| assert!(entries.borrow().is_empty()));
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(RETIRING_ATTACH_TYPE_ID),
    ));
}
