//! WASM-specific FFI wiring.
//!
//! When compiled for `wasm32`, the engine's FFI functions are exported as
//! WASM exports and the managed callbacks are imported. This module provides
//! the glue between the two.

/// Marker that the WASM FFI module is available.
pub const WASM_FFI_AVAILABLE: bool = cfg!(target_arch = "wasm32");

/// Describes the WASM export surface for parity testing.
/// Each entry is a function name that must be exported from the WASM module.
pub const EXPECTED_EXPORTS: &[&str] = &[
    "acacia_entity_create",
    "acacia_entity_destroy",
    "acacia_entity_is_alive",
    "acacia_entity_get_transform",
    "acacia_entity_set_transform",
    "acacia_entity_get_position",
    "acacia_entity_set_position",
    "acacia_entity_has_component",
    "acacia_entity_add_component",
    "acacia_entity_remove_component",
    "acacia_script_register_type",
    "acacia_script_attach",
    "acacia_script_detach",
    "acacia_script_set_enabled",
    "acacia_script_set_execution_order",
    "acacia_node_create",
    "acacia_node_is_node",
    "acacia_node_is_loaded_root",
    "acacia_node_get_loaded_root_id",
    "acacia_node_destroy",
    "acacia_node_destroy_deferred",
    "acacia_node_find_by_name",
    "acacia_node_find_by_tag",
    "acacia_node_load",
    "acacia_node_load_async",
    "acacia_node_unload",
    "acacia_node_get_loaded_count",
    "acacia_node_get_loaded_ids",
    "acacia_node_load_progress",
    "acacia_node_load_is_ready",
    "acacia_node_load_is_complete",
    "acacia_node_load_allow_activation",
    "acacia_node_load_cancel",
    "acacia_node_load_dispose",
    "acacia_node_load_get_node_id",
    "acacia_node_load_get_root",
    "acacia_node_asset_load_ref",
    "acacia_node_asset_unload",
    "acacia_node_asset_instantiate",
    "acacia_node_asset_instantiate_with_overrides",
    "acacia_node_asset_validate_overrides",
    "acacia_rigidbody_get",
    "acacia_rigidbody_set",
    "acacia_audio_play",
    "acacia_audio_play_at",
    "acacia_audio_get_master_volume",
    "acacia_audio_set_master_volume",
    "acacia_audio_get_paused",
    "acacia_audio_set_paused",
    "acacia_audio_get_speed_of_sound",
    "acacia_audio_set_speed_of_sound",
    "acacia_audio_get_dsp_time",
    "acacia_audio_voice_stop",
    "acacia_audio_voice_pause",
    "acacia_audio_voice_resume",
    "acacia_audio_voice_set_volume",
    "acacia_audio_voice_set_pitch",
    "acacia_audio_voice_set_pan",
    "acacia_audio_voice_get_volume",
    "acacia_audio_voice_get_pitch",
    "acacia_audio_voice_get_pan",
    "acacia_audio_voice_get_state",
    "acacia_audio_voice_is_finished",
    "acacia_audio_mixer_set_bus_volume",
    "acacia_audio_mixer_get_bus_volume",
    "acacia_audio_mixer_set_bus_muted",
    "acacia_audio_mixer_get_bus_muted",
    "acacia_audio_mixer_set_bus_paused",
    "acacia_audio_mixer_get_bus_paused",
    "acacia_audio_component_add",
    "acacia_audio_component_play",
    "acacia_audio_component_set_sound",
    "acacia_audio_component_clear_sound",
    "acacia_audio_component_has_sound",
    "acacia_audio_component_stop_all",
    "acacia_audio_component_pause_all",
    "acacia_audio_component_resume_all",
    "acacia_audio_component_get",
    "acacia_audio_component_set",
    "acacia_audio_listener_get_volume",
    "acacia_audio_listener_set_volume",
    "acacia_get_last_error",
    "acacia_clear_error",
    "acacia_query_begin",
    "acacia_query_next_archetype",
    "acacia_query_end",
];

/// Describes the WASM import surface (callbacks from engine into managed code).
pub const EXPECTED_IMPORTS: &[&str] = &[
    "managed_on_start",
    "managed_on_update",
    "managed_on_fixed_update",
    "managed_on_late_update",
    "managed_on_destroy",
    "managed_on_awake",
    "managed_on_enable",
    "managed_on_disable",
];

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "acacia_managed")]
extern "C" {
    fn managed_on_start(gc_handle: u64, entity_bits: u64);
    fn managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32);
    fn managed_on_fixed_update(gc_handle: u64, entity_bits: u64, fixed_delta_time: f32);
    fn managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32);
    fn managed_on_destroy(gc_handle: u64, entity_bits: u64);
    fn managed_on_awake(gc_handle: u64, entity_bits: u64);
    fn managed_on_enable(gc_handle: u64, entity_bits: u64);
    fn managed_on_disable(gc_handle: u64, entity_bits: u64);
}

#[cfg(target_arch = "wasm32")]
pub fn wasm_dispatcher() -> crate::dispatch::ScriptDispatcher {
    crate::dispatch::ScriptDispatcher {
        on_start: Some(managed_on_start),
        on_update: Some(managed_on_update),
        on_fixed_update: Some(managed_on_fixed_update),
        on_late_update: Some(managed_on_late_update),
        on_destroy: Some(managed_on_destroy),
        on_awake: Some(managed_on_awake),
        on_enable: Some(managed_on_enable),
        on_disable: Some(managed_on_disable),
        on_collision: None,
        on_trigger: None,
        on_sync_from_ecs: None,
        on_sync_to_ecs: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_exports_not_empty() {
        assert!(!EXPECTED_EXPORTS.is_empty());
    }

    #[test]
    fn expected_imports_not_empty() {
        assert!(!EXPECTED_IMPORTS.is_empty());
    }

    #[test]
    fn no_duplicate_exports() {
        let mut seen = std::collections::HashSet::new();
        for name in EXPECTED_EXPORTS {
            assert!(seen.insert(name), "duplicate export: {}", name);
        }
    }

    #[test]
    fn no_duplicate_imports() {
        let mut seen = std::collections::HashSet::new();
        for name in EXPECTED_IMPORTS {
            assert!(seen.insert(name), "duplicate import: {}", name);
        }
    }

    #[test]
    fn wasm_ffi_available_matches_target() {
        #[cfg(not(target_arch = "wasm32"))]
        const {
            assert!(!WASM_FFI_AVAILABLE)
        };
        #[cfg(target_arch = "wasm32")]
        const {
            assert!(WASM_FFI_AVAILABLE)
        };
    }

    #[test]
    fn expected_exports_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for name in EXPECTED_EXPORTS {
            assert!(seen.insert(name), "duplicate export: {}", name);
        }
    }

    #[test]
    fn expected_imports_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for name in EXPECTED_IMPORTS {
            assert!(seen.insert(name), "duplicate import: {}", name);
        }
    }

    #[test]
    fn expected_exports_count() {
        assert_eq!(EXPECTED_EXPORTS.len(), 86, "export count mismatch");
    }

    #[test]
    fn expected_imports_count() {
        assert_eq!(EXPECTED_IMPORTS.len(), 8, "import count mismatch");
    }
}
