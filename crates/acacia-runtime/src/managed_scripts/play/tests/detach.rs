use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ScriptTypeMap};

use crate::managed_scripts::play::detach::{
    collect_managed_detach_intents, detach_all_managed_scripts,
};

use super::{entity_bits, exit_calls, install_exit_dispatcher, reset_exit_calls};

#[test]
fn detach_all_intents_keep_registration_type_order() {
    const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
    let mut world = acacia_ecs::World::new();
    let first_entity = world.spawn();
    let second_entity = world.spawn();
    let first_registered = ScriptTypeId(20);
    let second_registered = ScriptTypeId(10);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        first_registered,
        "Game.First".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    script_types.register(
        second_registered,
        "Game.Second".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    let mut store = ManagedScriptStore::new();
    for (entity, script_type_id, handle) in [
        (first_entity, second_registered, 11),
        (second_entity, first_registered, 22),
        (first_entity, first_registered, 12),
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

    let intents = collect_managed_detach_intents(&world).expect("managed detach intents");
    assert_eq!(
        intents
            .iter()
            .map(|intent| (intent.script_type_id, intent.entity))
            .collect::<Vec<_>>(),
        [
            (first_registered, second_entity),
            (first_registered, first_entity),
            (second_registered, first_entity),
        ]
    );
}

#[test]
fn detach_all_releases_unregistered_live_entries_and_placeholders() {
    const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
    reset_exit_calls();
    let mut world = acacia_ecs::World::new();
    let placeholder_entity = world.spawn();
    let live_entity = world.spawn();
    let placeholder_type = ScriptTypeId(1);
    let unregistered_live_type = ScriptTypeId(2);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        placeholder_type,
        "Game.Placeholder".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            placeholder_entity,
            placeholder_type,
            ManagedScriptEntry::new(
                ScriptSlot::new(
                    GCHandle(0),
                    entity_bits(placeholder_entity),
                    CallbackMask::NONE,
                ),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    store
        .insert(
            live_entity,
            unregistered_live_type,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(22), entity_bits(live_entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(script_types);
    world.insert_resource(store);
    install_exit_dispatcher(&mut world);

    let detached = detach_all_managed_scripts(&mut world)
        .expect("unregistered live storage uses its stored callback mask");
    assert_eq!(detached, 2);
    let store = world.resource::<ManagedScriptStore>();
    assert!(!store.contains(placeholder_entity, placeholder_type));
    assert!(!store.contains(live_entity, unregistered_live_type));
    assert_eq!(exit_calls(), 1);
}

#[test]
fn detach_all_cleans_failed_reload_placeholders_and_live_scripts() {
    const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
    reset_exit_calls();
    let mut world = acacia_ecs::World::new();
    let live_entity = world.spawn();
    let neutralized_entity = world.spawn();
    let live_type_id = ScriptTypeId(1);
    let removed_type_id = ScriptTypeId(2);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        live_type_id,
        "Game.Live".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            live_entity,
            live_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(live_entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    store
        .insert(
            neutralized_entity,
            removed_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(
                    GCHandle(0),
                    entity_bits(neutralized_entity),
                    CallbackMask::NONE,
                ),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(script_types);
    world.insert_resource(store);
    install_exit_dispatcher(&mut world);

    assert_eq!(
        detach_all_managed_scripts(&mut world).expect("detach all after failed reload"),
        2
    );
    assert!(world.resource::<ManagedScriptStore>().is_empty());
    assert_eq!(exit_calls(), 1);
}
