use super::support::*;

thread_local! {
    static REENTRANT_ATTACH_REQUEST: Cell<Option<(FfiEntity, FfiScriptTypeId, FfiGCHandle)>> = const { Cell::new(None) };
    static REENTRANT_ATTACH_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static REENTRANT_ATTACH_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn attach_from_phase_callback(_gc_handle: u64, _entity_bits: u64) {
    let Some((entity, type_id, gc_handle)) = REENTRANT_ATTACH_REQUEST.with(Cell::take) else {
        return;
    };
    let status = acacia_script_attach(entity, type_id, gc_handle);
    REENTRANT_ATTACH_STATUS.with(|captured| captured.set(Some(status)));
    REENTRANT_ATTACH_ERROR.with(|captured| {
        *captured.borrow_mut() = Some(acacia_scripting_core::error_buffer::peek_last_error());
    });
}

#[test]
fn reentrant_attach_is_rejected_atomically_and_handle_remains_owned_by_caller() {
    const TARGET_HANDLE: FfiGCHandle = FfiGCHandle(0xBEEF);

    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let source = acacia_entity_create();
        let target = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(source, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();

        REENTRANT_ATTACH_REQUEST.with(|request| {
            request.set(Some((target, TYPE_ID, TARGET_HANDLE)));
        });
        REENTRANT_ATTACH_STATUS.with(|status| status.set(None));
        REENTRANT_ATTACH_ERROR.with(|error| *error.borrow_mut() = None);
        PHASE_HOOK.with(|hook| hook.set(Some(attach_from_phase_callback)));

        scope.with_mut(|world| {
            assert!(acacia_scripting_core::managed_dispatch::dispatch_phase(
                world,
                ScriptDispatchPhase::Update,
                0.016,
                &[DispatchPhaseEntry {
                    gc_handle: GC_HANDLE.0,
                    entity_bits: source.0,
                    script_type_id: TYPE_ID.0,
                    flags: PHASE_ENTRY_FLAG_INVOKE,
                    fixed_blob: Default::default(),
                }],
            ));
        });

        assert_eq!(
            REENTRANT_ATTACH_STATUS.with(Cell::get),
            Some(StatusCode::InternalError)
        );
        assert_eq!(
            REENTRANT_ATTACH_ERROR.with(|error| error.borrow().clone()),
            Some("script attach cannot run during a managed callback dispatch".to_owned())
        );
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ManagedScriptStore>()
                    .get(
                        acacia_core::Entity::from(target),
                        ScriptTypeId::from(TYPE_ID)
                    )
                    .is_none()
            );
        });
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<crate::systems::ScriptDispatchIndex>()
                    .len(),
                1
            );
        });
        scope.with_mut(|world| {
            assert!(
                !crate::ffi::script::packet::script_owner_revision_exists_for_test(
                    world, target.0, TYPE_ID.0,
                )
            );
        });
        assert!(BIND_ATTACHMENTS.with(|entries| entries.borrow().is_empty()));
        assert_eq!(AWAKE_COUNT.with(Cell::get), 0);
        assert_eq!(ENABLE_COUNT.with(Cell::get), 0);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 0);

        PHASE_HOOK.with(|hook| hook.set(None));
        assert_eq!(
            acacia_script_attach(target, TYPE_ID, TARGET_HANDLE),
            StatusCode::Ok
        );
        assert_eq!(BIND_ATTACHMENTS.with(|entries| entries.borrow().len()), 1);
        assert_eq!(AWAKE_COUNT.with(Cell::get), 1);
        assert_eq!(ENABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 0);
        assert_eq!(
            CALLBACK_ORDER.with(|order| order.borrow().clone()),
            vec!["bind", "awake", "enable"]
        );

        assert_eq!(acacia_script_detach(target, TYPE_ID), StatusCode::Ok);
        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ManagedScriptStore>()
                    .get(
                        acacia_core::Entity::from(target),
                        ScriptTypeId::from(TYPE_ID)
                    )
                    .is_none()
            );
        });
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<crate::systems::ScriptDispatchIndex>()
                    .len(),
                1
            );
        });
        scope.with_mut(|world| {
            assert!(
                !crate::ffi::script::packet::script_owner_revision_exists_for_test(
                    world, target.0, TYPE_ID.0,
                )
            );
        });
    })
    .expect("no world is bound");
}
