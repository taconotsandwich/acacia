mod attach;
mod blob;
mod fatal;
mod fields;
mod lookup;
mod overlay;
mod reference;
mod registry;

pub use attach::{
    acacia_script_attach, acacia_script_attach_to_world, acacia_script_detach,
    acacia_script_detach_for_reload_from_world, acacia_script_set_enabled,
};
pub use blob::{acacia_script_get_blob_ptr, acacia_world_structural_epoch, FfiScriptBlobView};
pub use fatal::acacia_script_report_engine_access_fatal;
pub use fields::{
    acacia_field_map_load, acacia_script_commit_aggregate_root_fields,
    acacia_script_dictionary_clear, acacia_script_dictionary_get_count,
    acacia_script_dictionary_get_entry, acacia_script_dictionary_remove,
    acacia_script_dictionary_try_get, acacia_script_dictionary_upsert,
    acacia_script_get_array_element, acacia_script_get_array_length,
    acacia_script_get_dynamic_field, acacia_script_get_dynamic_field_version,
    acacia_script_hash_set_add, acacia_script_hash_set_clear, acacia_script_hash_set_contains,
    acacia_script_hash_set_get_count, acacia_script_hash_set_get_element,
    acacia_script_hash_set_remove, acacia_script_list_insert_element,
    acacia_script_list_remove_element, acacia_script_register_field_blob,
    acacia_script_set_array_element, acacia_script_set_dynamic_field,
};
#[cfg(test)]
use fields::{align_up, pending_script_blob};
pub use lookup::acacia_script_collect_handles;
pub use overlay::{acacia_script_overlay_begin, acacia_script_overlay_end};
pub use reference::{
    acacia_script_reference_apply_mutation, acacia_script_reference_collect,
    acacia_script_reference_get_blob_ptr, acacia_script_reference_get_dynamic_field,
    acacia_script_reference_get_script_mutation_field, acacia_script_reference_get_table_revision,
    acacia_script_reference_resolve, acacia_script_reference_rollback_mutation,
    acacia_script_reference_set_dynamic_field, acacia_script_reference_try_install_gc_handle,
    collect_deferred_script_references_from_world,
};
pub use registry::{
    acacia_script_register_type, acacia_script_set_disallow_multiple,
    acacia_script_set_execution_order, acacia_script_set_required_components,
};

#[cfg(test)]
mod tests;
