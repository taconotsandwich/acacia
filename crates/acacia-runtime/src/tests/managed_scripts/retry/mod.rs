use acacia_scripting_core::dynamic_script_fields::DynamicFieldValue;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, PendingScriptFieldOrigin};

use super::*;

fn integer_fields(name: &str, value: i64) -> Vec<u8> {
    acacia_scripting_core::field_tlv::encode_fields(&[(
        name.to_owned(),
        acacia_scripting_core::field_tlv::AuthoredValue::Integer(value),
    )])
}

#[test]
fn restore_preserves_retry_data_and_neutralizes_handles() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let script_type = ScriptTypeId(7);
    let mut slot = ScriptSlot::new(GCHandle(41), entity_bits, CallbackMask::NONE);
    slot.enabled = 0;
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type,
            ManagedScriptEntry::new(slot, vec![1, 2, 3]),
            3,
        )
        .unwrap();
    store.dynamic_fields_mut(entity).unwrap().set(
        script_type.0,
        "Label".to_string(),
        DynamicFieldValue::binary(vec![9, 8]),
    );
    world.insert_resource(store);

    PendingScriptFields::register(&mut world);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        "Game.Authored".to_string(),
        integer_fields("Speed", 3),
        true,
    );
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
    assert!(!restored.slot().is_enabled());
    assert_eq!(restored.fixed_fields(), [1, 2, 3]);
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .unwrap()
            .get(script_type.0, "Label")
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

    let mut replacement = ScriptSlot::new(GCHandle(99), entity_bits, CallbackMask::NONE);
    replacement.enabled = 1;
    assert!(world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(entity, script_type, replacement, 3)
        .unwrap());
    assert!(!world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type)
        .unwrap()
        .slot()
        .is_enabled());
}

#[test]
fn restore_prunes_retry_state_for_dead_entities() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type = ScriptTypeId(9);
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
        acacia_scripting_core::field_tlv::encode_fields(&[]),
    );
    world.add_component(entity, pending);
    let snapshot = ManagedScriptRetrySnapshot::capture(&world);

    assert!(world.despawn(entity));
    snapshot.restore(&mut world);

    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity, script_type));
}
