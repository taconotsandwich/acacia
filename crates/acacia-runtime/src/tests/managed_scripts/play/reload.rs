use acacia_scripting_core::script_slot::ScriptSlot;
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};
use {
    acacia_script_fields::{PendingScriptFieldOrigin, PendingScriptFields},
    acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ScriptTypeMap},
};

use crate::managed_scripts::play::reload::{
    ManagedReloadIntent, begin_reload_shutdown, collect_managed_reload_intents, detach_managed_scripts_for_reload,
    install_reload_pending_fields, rollback_failed_managed_reload_preserving_retry, stage_managed_scripts_for_reload,
};
use crate::managed_scripts::play::{ManagedPlayError, ManagedPlaySessionOwner, ManagedScriptRetrySnapshot};

use super::{SCOPE_REPLACEMENT, entity_bits, install_test_dispatch, replace_before_dispatch_scope};
use acacia_ecs::IncludeInactive;

#[test]
fn reload_staging_is_empty_without_live_scripts() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(ManagedScriptStore::new());

    assert!(
        stage_managed_scripts_for_reload(&mut world)
            .expect("empty reload staging")
            .is_empty()
    );
    let mut pending_count = 0;
    world.for_each_component::<PendingScriptFields>(IncludeInactive, |_, _| pending_count += 1);
    assert_eq!(pending_count, 0);
}

#[test]
fn reload_staging_rejects_live_storage_without_type_registry() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(77);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(store);

    let error = match stage_managed_scripts_for_reload(&mut world) {
        Ok(_) => panic!("live storage without a type registry must reject reload staging"),
        Err(error) => error,
    };

    assert!(matches!(
        error,
        crate::ManagedScriptDetachError::MissingScriptTypeRegistry
    ));
    assert!(world.get_component::<PendingScriptFields>(entity).is_none());
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type_id)
            .unwrap()
            .slot()
            .gc_handle,
        11
    );
}

#[test]
fn reload_intent_collection_is_read_only_until_staging_is_committed() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(1);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "Game.Script".to_string(),
        0x889b_f4eb_3dbf_c7f3,
        CallbackMask::NONE,
    );
    let mut store = ManagedScriptStore::new();
    let slot = ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE);
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, false);
    store
        .insert(entity, script_type_id, ManagedScriptEntry::new(slot, Vec::new()), 0)
        .unwrap();
    world.insert_resource(script_types);
    world.insert_resource(store);

    let intents = collect_managed_reload_intents(&world).expect("reload intent collection");
    assert_eq!(intents.len(), 1);
    assert!(!intents[0].enabled);
    assert!(world.get_component::<PendingScriptFields>(entity).is_none());

    install_reload_pending_fields(&mut world, &intents);
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("reload pending fields");
    assert!(pending.scripts.contains_key("Game.Script"));
    assert_eq!(pending.is_enabled("Game.Script"), Some(false));
}

#[test]
fn reload_staging_rejects_live_unregistered_storage() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(77);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(store);

    let error = match stage_managed_scripts_for_reload(&mut world) {
        Ok(_) => panic!("live unregistered storage must reject reload staging"),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        crate::ManagedScriptDetachError::UnregisteredScriptType { script_type_id: 77 }
    ));
    assert!(world.resource::<ManagedScriptStore>().contains(entity, script_type_id));
}

#[test]
fn reload_staging_preserves_multiple_scripts_on_one_entity() {
    const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut script_types = ScriptTypeMap::new();
    let mut store = ManagedScriptStore::new();
    for (type_id, name, handle) in [(2, "Game.Beta", 22), (1, "Game.Alpha", 11)] {
        let script_type_id = ScriptTypeId::from_raw_unchecked(type_id);
        script_types.register(
            script_type_id,
            name.to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        let slot = ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE);
        store
            .insert(entity, script_type_id, ManagedScriptEntry::new(slot, Vec::new()), 0)
            .unwrap();
    }
    world.insert_resource(script_types);
    world.insert_resource(store);

    let intents = stage_managed_scripts_for_reload(&mut world).expect("reload staging");
    assert_eq!(
        intents
            .iter()
            .map(|intent| intent.script_type_name.as_str())
            .collect::<Vec<_>>(),
        ["Game.Alpha", "Game.Beta"]
    );
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("pending reload intents");
    assert_eq!(pending.scripts.len(), 2);
    assert_eq!(
        pending.origin("Game.Alpha"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
    assert_eq!(
        pending.origin("Game.Beta"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
}

#[test]
fn reload_staging_orders_entities_then_canonical_script_names() {
    const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
    let mut world = acacia_ecs::World::new();
    let first_entity = world.spawn();
    let second_entity = world.spawn();
    let alpha = ScriptTypeId::from_raw_unchecked(1);
    let beta = ScriptTypeId::from_raw_unchecked(2);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        beta,
        "Game.Beta".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    script_types.register(
        alpha,
        "Game.Alpha".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    let mut store = ManagedScriptStore::new();
    for (entity, script_type_id, handle) in [
        (second_entity, beta, 22),
        (first_entity, beta, 12),
        (second_entity, alpha, 21),
        (first_entity, alpha, 11),
    ] {
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
    }
    world.insert_resource(script_types);
    world.insert_resource(store);

    let intents = stage_managed_scripts_for_reload(&mut world).expect("reload staging");
    assert_eq!(
        intents
            .iter()
            .map(|intent| (intent.entity, intent.script_type_name.as_str()))
            .collect::<Vec<_>>(),
        [
            (first_entity, "Game.Alpha"),
            (first_entity, "Game.Beta"),
            (second_entity, "Game.Alpha"),
            (second_entity, "Game.Beta"),
        ]
    );
}

#[test]
fn reload_detach_preflight_rejects_stale_intent_before_mutation() {
    const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let attached = ScriptTypeId::from_raw_unchecked(1);
    let missing = ScriptTypeId::from_raw_unchecked(2);
    let mut script_types = ScriptTypeMap::new();
    for (script_type_id, name) in [(attached, "Game.Attached"), (missing, "Game.Missing")] {
        script_types.register(
            script_type_id,
            name.to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
    }
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            attached,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(script_types);
    world.insert_resource(store);
    install_test_dispatch(&mut world);
    let attached_identity = world
        .resource::<ManagedScriptStore>()
        .get(entity, attached)
        .expect("attached script")
        .attachment_identity();
    let intents = [
        ManagedReloadIntent {
            entity,
            entity_bits: entity_bits(entity),
            script_type_id: attached.value(),
            attachment_identity: attached_identity,
            script_type_name: "Game.Attached".to_string(),
            enabled: true,
        },
        ManagedReloadIntent {
            entity,
            entity_bits: entity_bits(entity),
            script_type_id: missing.value(),
            attachment_identity: 1,
            script_type_name: "Game.Missing".to_string(),
            enabled: true,
        },
    ];

    let error =
        detach_managed_scripts_for_reload(&mut world, &intents).expect_err("stale reload intent must fail preflight");
    assert!(matches!(
        error,
        crate::ManagedScriptDetachError::DisappearedBeforeDetach {
            entity_bits: err_entity_bits,
            script_type_id: err_type_id,
        } if err_entity_bits == entity_bits(entity) && err_type_id == missing.value()
    ));
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .get(entity, attached)
            .unwrap()
            .slot()
            .gc_handle,
        11
    );
}

#[test]
fn reload_detach_rejects_same_key_attachment_replacement_inside_dispatch_scope() {
    const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(1);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "Game.Script".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(script_types);
    world.insert_resource(store);
    let intents = collect_managed_reload_intents(&world).expect("reload intents");
    let original_identity = intents[0].attachment_identity;
    install_test_dispatch(&mut world);
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        replace_before_dispatch_scope,
    ));
    SCOPE_REPLACEMENT.with(|replacement| {
        replacement.set(Some((entity, script_type_id, 22)));
    });

    let error = detach_managed_scripts_for_reload(&mut world, &intents)
        .expect_err("same-key attachment replacement must fail frozen topology");

    assert!(matches!(
        error,
        crate::ManagedScriptDetachError::AttachmentIdentityChanged {
            entity_bits: err_entity_bits,
            script_type_id: err_type_id,
        } if err_entity_bits == entity_bits(entity) && err_type_id == script_type_id.value()
    ));
    let store = world.resource::<ManagedScriptStore>();
    let replacement = store.get(entity, script_type_id).expect("replacement script");
    assert_eq!(replacement.slot().gc_handle, 22);
    assert_ne!(replacement.attachment_identity(), original_identity);
}

#[test]
fn rollback_failed_managed_reload_preserves_error_and_restores_retry_fields() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    super::session::reset_generation_test_callbacks();

    let mut world = acacia_ecs::World::new();
    super::session::start_test_generation(&mut world);
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(41);
    super::session::register_generation_test_script(&mut world, script_type_id);
    super::session::attach_generation_test_script(&mut world, entity, script_type_id, 505);

    PendingScriptFields::register(&mut world);
    let mut pending = PendingScriptFields::default();
    pending.insert_existing_native("Game.GenerationScript".to_string());
    world.add_component(entity, pending);
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);

    let message = rollback_failed_managed_reload_preserving_retry(
        &mut world,
        crate::ManagedPlayReloadError::SerializeFailed { code: 7 },
        &retry_snapshot,
    );

    assert!(matches!(
        message,
        ManagedPlayError::ReloadStage(crate::ManagedPlayReloadError::SerializeFailed { code: 7 })
    ));
    assert!(std::error::Error::source(&message).is_some());
    assert!(world.get_resource::<ManagedPlaySessionOwner>().is_none());
    assert_eq!(
        world
            .get_component::<PendingScriptFields>(entity)
            .expect("retry snapshot must restore pending script fields")
            .is_enabled("Game.GenerationScript"),
        Some(true)
    );

    let failed_message = rollback_failed_managed_reload_preserving_retry(
        &mut world,
        crate::ManagedPlayReloadError::SerializeFailed { code: 9 },
        &retry_snapshot,
    );
    assert!(matches!(
        failed_message,
        ManagedPlayError::ReloadRollbackFailed {
            ref error,
            ref rollback,
        } if matches!(**error, crate::ManagedPlayReloadError::SerializeFailed { code: 9 })
            && matches!(
                **rollback,
                ManagedPlayError::InvalidPlayOwner(crate::ManagedPlayOwnerError::NoSessionOwned)
            )
    ));
    assert!(std::error::Error::source(&failed_message).is_some());
}

#[test]
fn begin_reload_shutdown_reopens_services_on_refusal_and_keeps_closed_when_cancel_fails() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    super::session::reset_generation_test_callbacks();

    let mut world = acacia_ecs::World::new();
    super::session::start_test_generation(&mut world);
    super::session::set_begin_exit_status(-1);

    let mut cancel_calls = 0usize;
    let error = begin_reload_shutdown(&mut world, || {
        cancel_calls += 1;
        0
    })
    .expect_err("begin-exit refusal");
    assert!(matches!(
        error,
        crate::ManagedPlayShutdownError::BeginExitFailed { code: -1 }
    ));
    assert_eq!(cancel_calls, 1);
    assert!(
        !acacia_scripting_core::dispatch::managed_play_service_starts_blocked(),
        "successful cancel reopens native service starts"
    );

    let error = begin_reload_shutdown(&mut world, || {
        cancel_calls += 1;
        -2
    })
    .expect_err("begin-exit refusal with failed cancel");
    assert!(matches!(
        error,
        crate::ManagedPlayShutdownError::BeginExitFailed { code: -1 }
    ));
    assert_eq!(cancel_calls, 2);
    assert!(
        acacia_scripting_core::dispatch::managed_play_service_starts_blocked(),
        "failed cancel leaves native service starts blocked"
    );

    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
    super::session::set_begin_exit_status(0);
    assert!(begin_reload_shutdown(&mut world, || panic!("must not cancel on success")).is_ok());
    assert!(acacia_scripting_core::dispatch::managed_play_service_starts_blocked());

    let mut unowned = acacia_ecs::World::new();
    let error = begin_reload_shutdown(&mut unowned, || panic!("must not cancel when unowned"))
        .expect_err("unowned world refuses reload shutdown");
    assert!(matches!(error, crate::ManagedPlayShutdownError::Owner(_)));
    assert!(
        acacia_scripting_core::dispatch::managed_play_service_starts_blocked(),
        "unowned world refusal does not touch another session's service gate"
    );

    crate::managed_scripts::play::teardown_managed_play(&mut world).expect("teardown");
}
