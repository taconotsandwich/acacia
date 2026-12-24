mod methods;
mod rpc;
pub use methods::{acacia_native_script_invoke_method, acacia_native_script_method_lookup};
pub use rpc::{acacia_script_register_network_contract, acacia_script_register_rpc};

mod attach;
mod fatal;
mod fields;
mod fixed_arena;
mod handles;
#[cfg(any(test, feature = "test-fixtures"))]
mod harness;
mod lookup;
mod overlay;
mod packet;
mod quarantine;
mod reference;
mod registry;

pub use attach::{
    acacia_script_attach, acacia_script_attach_batch_to_world, acacia_script_attach_to_world, acacia_script_detach,
    acacia_script_detach_for_reload_from_world, acacia_script_detach_from_world, acacia_script_get_enabled,
    acacia_script_remove_placeholder_from_world, acacia_script_set_enabled, discard_all_managed_script_storage,
};
pub use fatal::acacia_script_report_engine_access_fatal;
pub use fields::acacia_script_field_map_load;
#[cfg(test)]
use fields::{align_up, pending_script_blob, register_field_blob_layout};
pub use fixed_arena::{
    FIXED_FIELD_PUBLISH_RECORD_WORDS, acacia_script_fixed_arena_page_address, acacia_script_fixed_arena_slot_lookup,
    acacia_script_fixed_fields_publish,
};
#[cfg(all(any(test, feature = "test-fixtures"), feature = "authoring"))]
pub use harness::add_script_harness_component;
#[cfg(any(test, feature = "test-fixtures"))]
pub use harness::{
    acacia_script_harness_application_signal, acacia_script_harness_destroy, acacia_script_harness_fixed_update,
    acacia_script_harness_insert_resource, acacia_script_harness_late_update, acacia_script_harness_set_delta_time,
    acacia_script_harness_set_fixed_delta_time, acacia_script_harness_set_unscaled_delta_time,
    acacia_script_harness_uninstall, acacia_script_harness_update, install_script_harness,
};
pub use lookup::acacia_script_collect_handles;
pub use overlay::{acacia_script_overlay_begin, acacia_script_overlay_end};
pub use packet::acacia_script_exchange;
pub use quarantine::{acacia_script_quarantine_count, acacia_script_quarantine_get_name};
pub use reference::{DeferredReferenceCollectionError, collect_deferred_script_references_from_world};
pub use registry::{
    acacia_script_register_type, acacia_script_registration_begin, acacia_script_registration_commit,
    acacia_script_set_execution_order, acacia_script_set_lifecycle_descriptor, acacia_script_set_required_components,
    acacia_script_set_required_native_components,
};

/// Failure returned by script packet storage operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScriptPacketStorageError {
    /// The monotonic storage epoch space was exhausted while updating storage.
    #[error("script storage epoch exhausted during {operation}: {source}")]
    EpochExhausted {
        operation: &'static str,
        source: acacia_scripting_core::script_packet::RevisionExhausted,
    },
}

pub(crate) fn remove_script_packet_entity(
    world: &mut acacia_ecs::World,
    entity_bits: u64,
) -> Result<(), ScriptPacketStorageError> {
    packet::script_entity_removed(world, entity_bits)
        .map(|_| ())
        .map_err(|error| report_packet_epoch_exhaustion(entity_bits, 0, "entity removal", error))
}

pub(crate) fn abort_expired_script_transactions(world: &mut acacia_ecs::World, serial: u64) {
    packet::abort_expired_transactions(world, serial);
}

pub(crate) fn install_script_storage_mutation_observer(world: &mut acacia_ecs::World) {
    packet::install_script_storage_mutation_observer(world);
}

pub fn reset_script_packet_storage(world: &mut acacia_ecs::World) -> Result<(), ScriptPacketStorageError> {
    packet::script_storage_reset(world)
        .map(|_| ())
        .map_err(|error| report_packet_epoch_exhaustion(0, 0, "play exit", error))
}

fn report_packet_epoch_exhaustion(
    entity_bits: u64,
    script_type_id: u64,
    operation: &'static str,
    source: acacia_scripting_core::script_packet::RevisionExhausted,
) -> ScriptPacketStorageError {
    let error = ScriptPacketStorageError::EpochExhausted { operation, source };
    acacia_scripting_core::script_fatal::report(acacia_scripting_core::script_fatal::EngineAccessFatal {
        violation: acacia_scripting_core::script_fatal::EngineAccessViolation::Unknown,
        entity_bits,
        script_type_id,
        message: error.to_string(),
    });
    error
}

#[cfg(test)]
#[path = "../tests/ffi/script/mod.rs"]
mod tests;
