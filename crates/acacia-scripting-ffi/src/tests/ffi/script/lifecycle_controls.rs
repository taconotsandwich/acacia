use super::support::*;

#[test]
fn set_enabled_false_fires_on_disable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();

        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            DISABLE_COUNT.with(|c| c.get()),
            1,
            "on_disable must fire on enabled->disabled"
        );
        assert_eq!(
            ENABLE_COUNT.with(|c| c.get()),
            0,
            "on_enable must not fire on enabled->disabled"
        );
    })
    .expect("no world is bound");
}

#[test]
fn phase_callback_defers_script_originated_lifecycle_controls() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();
        PHASE_HOOK.with(|hook| hook.set(Some(mock_phase_disables_script)));

        scope.with_mut(|world| {
            assert!(acacia_scripting_core::managed_dispatch::dispatch_phase(
                world,
                ScriptDispatchPhase::Update,
                0.016,
                &[DispatchPhaseEntry {
                    gc_handle: GC_HANDLE.0,
                    entity_bits: entity.0,
                    script_type_id: TYPE_ID.0,
                    flags: PHASE_ENTRY_FLAG_INVOKE,
                    fixed_blob: Default::default(),
                }],
            ));
        });

        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        scope.with_mut(|world| {
            let entry = script_entry(world, acacia_core::Entity::from(entity), TYPE_ID);
            {
                assert!(!acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity.into(),
                    ScriptTypeId::from(TYPE_ID)
                ));
            };
            assert!(!entry.is_lifecycle_active());
            assert_eq!(
                BIND_ATTACHMENTS.with(|entries| entries.borrow().last().copied()),
                Some(DispatchAttachmentEntry {
                    gc_handle: GC_HANDLE.0,
                    entity_bits: entity.0,
                    script_type_id: TYPE_ID.0,
                    attachment_identity: entry.attachment_identity(),
                    enabled: 0,
                })
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_enabled_true_fires_on_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
        reset_lifecycle_counts();

        let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            ENABLE_COUNT.with(|c| c.get()),
            1,
            "on_enable must fire on disabled->enabled"
        );
        assert_eq!(
            DISABLE_COUNT.with(|c| c.get()),
            0,
            "on_disable must not fire on disabled->enabled"
        );
    })
    .expect("no world is bound");
}

#[test]
fn lifecycle_state_controls_do_not_depend_on_callback_mask() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(
            register_default_type_with_callback_mask(TYPE_ID, 0),
            StatusCode::Ok
        );
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        assert_eq!(ENABLE_COUNT.with(Cell::get), 1);

        assert_eq!(
            acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);

        assert_eq!(
            acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(ENABLE_COUNT.with(Cell::get), 2);

        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
        assert_eq!(DISABLE_COUNT.with(Cell::get), 2);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
    })
    .expect("no world is bound");
}

#[test]
fn attach_to_inactive_entity_defers_on_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        scope.with_mut(|world| world.set_active(acacia_core::Entity::from(entity), false));
        let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(AWAKE_COUNT.with(Cell::get), 1);
        assert_eq!(ENABLE_COUNT.with(Cell::get), 0);
        scope.with_mut(|world| {
            let entry = script_entry(world, acacia_core::Entity::from(entity), TYPE_ID);
            {
                assert!(acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity.into(),
                    ScriptTypeId::from(TYPE_ID)
                ));
            };
            assert!(!entry.is_lifecycle_active());
        });
    })
    .expect("no world is bound");
}

#[test]
fn authored_enable_while_hierarchy_inactive_defers_on_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        assert_eq!(
            acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE),
            StatusCode::Ok
        );
        scope.with_mut(|world| world.set_active(acacia_core::Entity::from(entity), false));
        reset_lifecycle_counts();

        assert_eq!(
            acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(ENABLE_COUNT.with(Cell::get), 0);
        scope.with_mut(|world| {
            let entry = script_entry(world, acacia_core::Entity::from(entity), TYPE_ID);
            {
                assert!(acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity.into(),
                    ScriptTypeId::from(TYPE_ID)
                ));
            };
            assert!(!entry.is_lifecycle_active());
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_enabled_same_state_no_callback() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();

        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            ENABLE_COUNT.with(|c| c.get()),
            0,
            "on_enable must not fire when already enabled"
        );
        assert_eq!(
            DISABLE_COUNT.with(|c| c.get()),
            0,
            "on_disable must not fire when already enabled"
        );
    })
    .expect("no world is bound");
}

#[test]
fn detach_fires_on_disable_then_on_destroy() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();

        let status = acacia_script_detach(entity, TYPE_ID);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            DISABLE_COUNT.with(|c| c.get()),
            1,
            "on_disable must fire on detach of enabled script"
        );
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            1,
            "on_destroy must fire on detach"
        );
    })
    .expect("no world is bound");
}

#[test]
fn detach_disabled_only_fires_on_destroy() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
        reset_lifecycle_counts();

        let status = acacia_script_detach(entity, TYPE_ID);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            DISABLE_COUNT.with(|c| c.get()),
            0,
            "on_disable must not fire on detach of disabled script"
        );
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            1,
            "on_destroy must fire on detach regardless of enabled state"
        );
    })
    .expect("no world is bound");
}

#[test]
fn detach_releases_managed_handle_without_on_destroy_callback() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |_| {
        assert_eq!(
            register_default_type_with_callback_mask(TYPE_ID, CallbackMask::NONE.0),
            StatusCode::Ok
        );
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();

        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
    })
    .expect("no world is bound");
}

#[test]
fn detach_uses_stored_disable_mask_when_type_registration_is_absent() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        scope.with_mut(|world| world.insert_resource(ScriptTypeMap::new()));
        reset_lifecycle_counts();

        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
        scope.with_mut(|world| {
            assert!(!world.resource::<ManagedScriptStore>().contains(
                acacia_core::Entity::from(entity),
                ScriptTypeId::from(TYPE_ID)
            ));
        });
    })
    .expect("no world is bound");
}

#[test]
fn detach_uses_stored_disable_mask_when_type_map_is_absent() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        scope.with_mut(|world| world.remove_resource::<ScriptTypeMap>());
        reset_lifecycle_counts();

        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
        scope.with_mut(|world| {
            assert!(!world.resource::<ManagedScriptStore>().contains(
                acacia_core::Entity::from(entity),
                ScriptTypeId::from(TYPE_ID)
            ));
        });
    })
    .expect("no world is bound");
}

// --- Despawn teardown tests ---

#[test]
fn get_enabled_reads_ecs_state_and_rejects_replaced_attachment() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        let mut enabled = FfiBool::FALSE;
        assert_eq!(
            // SAFETY: `out_enabled` is `&mut enabled`, a live, writable `FfiBool` local on this
            // frame, which the `# Safety` contract accepts.
            unsafe { acacia_script_get_enabled(entity, TYPE_ID, identity, &mut enabled) },
            StatusCode::Ok
        );
        assert!(bool::from(enabled));
        let id = scope.with_mut(|world| {
            acacia_scripting_core::managed_component::component_id(world, TYPE_ID.into()).unwrap()
        });
        scope.with_mut(|world| world.set_instance_enabled_by_id(entity.into(), id, 0, false));
        assert_eq!(
            // SAFETY: `&mut enabled` again names the same live `FfiBool` local, writable for the
            // whole call, as the `# Safety` contract requires.
            unsafe { acacia_script_get_enabled(entity, TYPE_ID, identity, &mut enabled) },
            StatusCode::Ok
        );
        assert!(!bool::from(enabled));
        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.has_component_by_id(entity.into(), id)));
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `&mut enabled` is still the live `FfiBool` local; the stale `identity` is
            // only compared against the store and never dereferenced, so the output pointer is the
            // only memory the call may touch.
            unsafe { acacia_script_get_enabled(entity, TYPE_ID, identity, &mut enabled) },
            StatusCode::InvalidHandle
        );
        assert!(
            !bool::from(enabled),
            "failed reads must leave the output untouched"
        );
        let replacement =
            scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        assert_ne!(replacement, identity);
        assert_eq!(
            // SAFETY: `&mut enabled` is the live, writable `FfiBool` local on this frame, and
            // `replacement` is a plain identity value, so the call meets the `# Safety` contract.
            unsafe { acacia_script_get_enabled(entity, TYPE_ID, replacement, &mut enabled) },
            StatusCode::Ok
        );
        assert!(bool::from(enabled));
    })
    .expect("no world is bound");
}
