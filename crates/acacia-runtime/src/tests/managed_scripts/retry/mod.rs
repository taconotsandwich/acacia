use acacia_script_fields::dynamic_script_fields::DynamicFieldValue;
use acacia_scripting_core::script_slot::ScriptSlot;
use {acacia_script_fields::PendingScriptFieldOrigin, acacia_scripting_core::ManagedScriptEntry};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use super::*;

fn integer_fields(name: &str, value: i64) -> Vec<u8> {
    let table = acacia_binary::Table::from([(name.to_owned(), acacia_binary::Value::Integer(value))]);
    acacia_binary::binary_value::encode_table(&table).unwrap()
}

#[test]
fn restore_preserves_retry_data_and_neutralizes_handles() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let script_type = ScriptTypeId::from_raw_unchecked(7);
    let slot = ScriptSlot::new(GCHandle(41), entity_bits, CallbackMask::NONE);
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type, false);
    let mut store = ManagedScriptStore::new();
    store
        .insert(entity, script_type, ManagedScriptEntry::new(slot, vec![1, 2, 3]), 3)
        .unwrap();
    store.dynamic_fields_mut(entity).unwrap().set(
        script_type.value(),
        "Label".to_string(),
        DynamicFieldValue::binary(vec![9, 8]),
    );
    world.insert_resource(store);

    PendingScriptFields::register(&mut world);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled("Game.Authored".to_string(), integer_fields("Speed", 3), true);
    pending.insert_materialized_with_enabled("Game.Materialized".to_string(), vec![4, 5], false);
    world.add_component(entity, pending);

    let mut snapshot = ManagedScriptRetrySnapshot::capture(&world);
    snapshot.stage_existing_native(entity, "Game.Reload".to_string(), false);

    world.insert_resource(ManagedScriptStore::new());
    world.remove_component::<PendingScriptFields>(entity);
    let mut later = PendingScriptFields::default();
    later.insert_authored_fields("Game.Later".to_string(), integer_fields("Value", 6));
    world.add_component(entity, later);

    snapshot.restore(&mut world);

    let store = world.resource::<ManagedScriptStore>();
    let restored = store.get(entity, script_type).unwrap();
    assert_eq!(restored.slot().gc_handle, 0);
    assert_eq!(restored.attachment_identity(), 0);
    assert!(!acacia_scripting_core::managed_component::is_enabled(
        &world,
        entity,
        script_type
    ));
    assert_eq!(restored.fixed_fields(), [1, 2, 3]);
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .unwrap()
            .get(script_type.value(), "Label")
            .unwrap()
            .bytes,
        [9, 8]
    );

    drop(store);
    {
        let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
        assert_eq!(
            pending.origin("Game.Authored"),
            Some(PendingScriptFieldOrigin::AuthoredFields)
        );
        assert_eq!(pending.scripts["Game.Authored"], integer_fields("Speed", 3));
        assert_eq!(
            pending.origin("Game.Materialized"),
            Some(PendingScriptFieldOrigin::MaterializedBlob)
        );
        assert_eq!(pending.scripts["Game.Materialized"], [4, 5]);
        assert_eq!(pending.is_enabled("Game.Materialized"), Some(false));
        assert_eq!(
            pending.origin("Game.Reload"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert_eq!(pending.is_enabled("Game.Reload"), Some(false));
        assert!(pending.scripts.contains_key("Game.Later"));
    }

    let replacement = ScriptSlot::new(GCHandle(99), entity_bits, CallbackMask::NONE);
    assert!(
        world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(entity, script_type, replacement, 3)
            .unwrap()
    );
    assert!(!acacia_scripting_core::managed_component::is_enabled(
        &world,
        entity,
        script_type
    ));
}

#[test]
fn restore_prunes_retry_state_for_dead_entities() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type = ScriptTypeId::from_raw_unchecked(9);
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(51), entity_bits, CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(store);
    PendingScriptFields::register(&mut world);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        "Game.Dead".to_string(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
    );
    world.add_component(entity, pending);
    let snapshot = ManagedScriptRetrySnapshot::capture(&world);

    assert!(world.despawn(entity));
    snapshot.restore(&mut world);

    assert!(!world.resource::<ManagedScriptStore>().contains(entity, script_type));
}

#[test]
fn restore_reverts_enable_bits_and_removes_new_attachments() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let original = ScriptTypeId::from_raw_unchecked(10);
    let added = ScriptTypeId::from_raw_unchecked(11);
    world.insert_resource(ManagedScriptStore::new());
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            original,
            ManagedScriptEntry::new(ScriptSlot::new(GCHandle(1), bits, CallbackMask::NONE), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, entity, original, false);
    let snapshot = ManagedScriptRetrySnapshot::capture(&world);
    acacia_scripting_core::managed_component::set_enabled(&mut world, entity, original, true).unwrap();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            added,
            ManagedScriptEntry::new(ScriptSlot::new(GCHandle(2), bits, CallbackMask::NONE), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, entity, added, true);
    let added_id = acacia_scripting_core::managed_component::component_id(&world, added).unwrap();

    snapshot.restore(&mut world);

    assert!(!acacia_scripting_core::managed_component::is_enabled(
        &world, entity, original
    ));
    assert!(!world.has_component_by_id(entity, added_id));
    let store = world.resource::<ManagedScriptStore>();
    assert!(store.contains(entity, original));
    assert!(!store.contains(entity, added));
}

#[test]
fn restore_overwrites_overlapping_pending_script_while_preserving_other_scripts() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    PendingScriptFields::register(&mut world);
    let mut saved_pending = PendingScriptFields::default();
    saved_pending.insert_authored_fields_with_enabled("Game.Shared".to_string(), integer_fields("Speed", 3), true);
    world.add_component(entity, saved_pending);

    let snapshot = ManagedScriptRetrySnapshot::capture(&world);

    {
        let mut current = world.get_component_mut::<PendingScriptFields>(entity).unwrap();
        current.insert_materialized_with_enabled("Game.Shared".to_string(), vec![9, 8], false);
        current.insert_authored_fields_with_enabled("Game.Later".to_string(), integer_fields("Value", 6), false);
    }

    snapshot.restore(&mut world);

    let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
    assert_eq!(
        pending.origin("Game.Shared"),
        Some(PendingScriptFieldOrigin::AuthoredFields)
    );
    assert_eq!(pending.scripts["Game.Shared"], integer_fields("Speed", 3));
    assert_eq!(pending.is_enabled("Game.Shared"), Some(true));
    assert_eq!(
        pending.origin("Game.Later"),
        Some(PendingScriptFieldOrigin::AuthoredFields)
    );
    assert_eq!(pending.scripts["Game.Later"], integer_fields("Value", 6));
    assert_eq!(pending.is_enabled("Game.Later"), Some(false));
}
