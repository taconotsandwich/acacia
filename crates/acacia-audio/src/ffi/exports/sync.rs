macro_rules! with_sync_exports {
    ($($exports:tt)*) => {
        use acacia_audio_event::ffi::exports::sync::{
            acacia_audio_sync_clear_owner_parameter, acacia_audio_sync_get_bus_binding_error,
            acacia_audio_sync_get_bus_meter_error, acacia_audio_sync_get_owner_parameter,
            acacia_audio_sync_get_state,
            acacia_audio_sync_get_state_error, acacia_audio_sync_owner_live,
            acacia_audio_sync_register_owner, acacia_audio_sync_register_state_group,
            acacia_audio_sync_release_owner, acacia_audio_sync_set_bus_bindings,
            acacia_audio_sync_set_event_owner, acacia_audio_sync_set_owner_budget,
            acacia_audio_sync_set_owner_parameter, acacia_audio_sync_set_state,
            acacia_audio_sync_unregister_state_group,
        };
        mix::with_mix_exports! {
            acacia_audio_sync_clear_owner_parameter,
            acacia_audio_sync_get_bus_binding_error,
            acacia_audio_sync_get_bus_meter_error,
            acacia_audio_sync_get_owner_parameter,
            acacia_audio_sync_get_state,
            acacia_audio_sync_get_state_error,
            acacia_audio_sync_owner_live,
            acacia_audio_sync_register_owner,
            acacia_audio_sync_register_state_group,
            acacia_audio_sync_release_owner,
            acacia_audio_sync_set_bus_bindings,
            acacia_audio_sync_set_event_owner,
            acacia_audio_sync_set_owner_budget,
            acacia_audio_sync_set_owner_parameter,
            acacia_audio_sync_set_state,
            acacia_audio_sync_unregister_state_group,
            $($exports)*
        }
    };
}
pub(super) use with_sync_exports;
