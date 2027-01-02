use acacia_core::engine::EntityBits;
use std::cell::Cell;

use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

mod cleanup;
mod detach;
mod refused_teardown;
mod reload;
mod session;
mod shutdown;
mod waiting_scripts;

fn immediate_dispatch_scope(world: &mut acacia_ecs::World, callback: &mut dyn FnMut(&mut acacia_ecs::World)) -> bool {
    callback(world);
    true
}

thread_local! {
    static SCOPE_REPLACEMENT: Cell<Option<(acacia_core::Entity, ScriptTypeId, u64)>> =
        const { Cell::new(None) };
}

fn replace_before_dispatch_scope(
    world: &mut acacia_ecs::World,
    callback: &mut dyn FnMut(&mut acacia_ecs::World),
) -> bool {
    if let Some((entity, script_type_id, gc_handle)) = SCOPE_REPLACEMENT.with(Cell::take) {
        let mut store = world.resource_mut::<ManagedScriptStore>();
        store
            .remove(entity, script_type_id)
            .expect("replace existing managed script");
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(gc_handle), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .expect("insert replacement managed script");
    }
    callback(world);
    true
}

fn install_test_dispatch(world: &mut acacia_ecs::World) {
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        immediate_dispatch_scope,
    ));
    let mut dispatcher = acacia_scripting_core::ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(crate::managed_scripts::test_support::accept_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
}

fn rollback_test_reload(
    world: &mut acacia_ecs::World,
    retry_snapshot: &super::ManagedScriptRetrySnapshot,
) -> Result<(), String> {
    acacia_script_cs::ffi::script::discard_all_managed_script_storage(world);
    acacia_script_cs::ffi::script::reset_script_packet_storage(world).map_err(|error| error.to_string())?;
    retry_snapshot.restore(world);
    Ok(())
}

fn entity_bits(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

/// The play host reports the managed load failure the reload bridge handed it,
/// once, and falls back to the status error when there is none.
#[test]
fn play_load_error_reports_the_managed_message_once() {
    use acacia_script_cs::hosting::runtime::ScriptingError;
    use acacia_script_cs::play_load_error;

    play_load_error::take();
    assert_eq!(
        super::managed_load_error(ScriptingError::LoadFailed(-2)).to_string(),
        ScriptingError::LoadFailed(-2).to_string()
    );

    let message = "System.BadImageFormatException: Moment.Gameplay.dll\n";
    // SAFETY: `message` is a live UTF-8 buffer of its length.
    unsafe { play_load_error::acacia_managed_report_play_load_error(message.as_ptr(), message.len() as i32) };
    assert_eq!(
        super::managed_load_error(ScriptingError::LoadFailed(-2)).to_string(),
        ScriptingError::ManagedLoadFailed("System.BadImageFormatException: Moment.Gameplay.dll".to_owned()).to_string()
    );
    assert_eq!(
        super::managed_load_error(ScriptingError::LoadFailed(-2)).to_string(),
        ScriptingError::LoadFailed(-2).to_string()
    );
}
