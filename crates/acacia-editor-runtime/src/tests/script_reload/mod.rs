use acacia_script_fields::reference_table::GCHandle;
use acacia_scripting_core::{CallbackMask, FfiEntity, ManagedScriptEntry, ScriptSlot, ScriptTypeId};

use super::*;

mod live_scripts;

/// Live scripts and waiting ones both count. A native script never does, and
/// neither does storage without an instance.
#[test]
fn a_reload_counts_the_managed_scripts_of_the_game() {
    let mut world = World::new();
    PendingScriptFields::register(&mut world);
    assert_eq!(count_managed_scripts(&world), 0);

    let [first, second] = [world.spawn(), world.spawn()];
    let mut store = ManagedScriptStore::new();
    for (entity, type_id, gc_handle) in [(first, 1, 11), (first, 2, 12), (second, 1, 0)] {
        let slot = ScriptSlot::new(GCHandle(gc_handle), FfiEntity::from(entity).0, CallbackMask::NONE);
        store
            .insert(
                entity,
                ScriptTypeId::from_raw_unchecked(type_id),
                ManagedScriptEntry::new(slot, Vec::new()),
                0,
            )
            .expect("the script attaches");
    }
    world.insert_resource(store);
    let mut pending = PendingScriptFields::default();
    for name in ["Game.Waiting", "game::Native"] {
        pending.insert_authored_fields_with_enabled(name.to_owned(), Vec::new(), true);
    }
    world.add_component(second, pending);

    assert_eq!(count_managed_scripts(&world), 3);
    assert_eq!(count_waiting_scripts(&world), 1);
}

#[test]
fn a_reload_finds_the_entities_the_game_gave_an_id() {
    let mut world = World::new();
    let identified = world.spawn();
    world.assign_id(identified);
    let _unidentified = world.spawn();

    assert_eq!(identified_entities(&world, &[]), vec![identified]);
    assert_eq!(identified_entities(&world, &[identified]), vec![identified]);
}
