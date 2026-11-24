//! C ABI for immutable definitions, retained playback leases, and callback delivery.
use acacia_scripting_core::{StatusCode, ffi::access::write_world};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TweenCompletedFfi {
    pub tween_id_index: u32,
    pub tween_id_generation: u32,
    pub entity: u64,
    pub callback_id: u64,
    pub invoke: u8,
    pub value_kind: u8,
    pub value_x: f32,
    pub value_y: f32,
    pub value_z: f32,
    pub value_w: f32,
}

mod binding;
#[cfg(all(
    feature = "test-fixtures",
    feature = "camera-2d",
    feature = "camera-3d"
))]
#[path = "../tests/support/camera_fixture.rs"]
pub mod camera_test_fixtures;
mod capacity;
mod completion;
mod control;
mod curve;
mod definition;
pub use definition::{
    acacia_tween_definition_create, acacia_tween_definition_play, acacia_tween_definition_release,
};
mod diagnostics;
mod dispatch;
mod error;
#[cfg(all(feature = "test-fixtures", feature = "material"))]
#[path = "../tests/support/material_fixture.rs"]
pub mod material_test_fixtures;
mod output;
#[cfg(feature = "test-fixtures")]
#[path = "../tests/support/output_fixture.rs"]
pub mod output_test_fixtures;
mod playback;
pub use output::{acacia_tween_output_create, acacia_tween_output_release};
mod preview;
mod session;
mod wait;
pub use wait::acacia_tween_lease_wait;
#[cfg(all(feature = "test-fixtures", feature = "audio"))]
#[path = "../tests/support/audio_fixture.rs"]
pub mod audio_test_fixtures;
#[cfg(all(feature = "test-fixtures", feature = "ui"))]
#[path = "../tests/support/ui_fixture.rs"]
pub mod ui_test_fixtures;
pub use binding::{acacia_tween_binding_register, acacia_tween_binding_resolve};
pub use capacity::{
    TweenCapacityFfi, TweenStatisticsFfi, acacia_tween_get_statistics, acacia_tween_init_capacity,
    acacia_tween_lease_observe,
};
pub use completion::acacia_tween_drain_completions;
pub use control::{acacia_tween_active_count, acacia_tween_kill_all_for_entity};
pub use curve::{
    acacia_tween_curve_create, acacia_tween_curve_evaluate, acacia_tween_curve_release,
    acacia_tween_ease_evaluate,
};
pub use diagnostics::{
    TweenAdvanceDiagnosticFfi, acacia_tween_copy_scheduled_diagnostics, acacia_tween_copy_snapshots,
};
pub use dispatch::{
    TweenCallbackFailureFfi, TweenDispatchReportFfi, acacia_tween_callback_failure,
    acacia_tween_callback_failures_release, acacia_tween_drain_callbacks,
    acacia_tween_reset_dispatch,
};
pub use error::acacia_tween_last_error;
pub use playback::{
    TweenIdFfi, TweenSnapshotFfi, TweenStartFfi, acacia_tween_advance, acacia_tween_advance_manual,
    acacia_tween_clip_play, acacia_tween_clip_validate_definition, acacia_tween_dispatch,
    acacia_tween_lease_control, acacia_tween_lease_release, acacia_tween_lease_snapshot,
    acacia_tween_playback_control, acacia_tween_playback_observe, acacia_tween_playback_snapshot,
    acacia_tween_start,
};
pub use preview::{
    acacia_tween_preview_begin, acacia_tween_preview_release, acacia_tween_preview_restore,
    acacia_tween_preview_seek,
};
pub use session::{acacia_tween_reset_begin, acacia_tween_reset_end};

acacia_scripting_core::domain_ffi_exports! {
    domain: "tween",
    exports: [
        acacia_tween_definition_create, acacia_tween_definition_play, acacia_tween_definition_release,
        acacia_tween_last_error, acacia_tween_output_create, acacia_tween_output_release,
        acacia_tween_init_capacity, acacia_tween_get_statistics, acacia_tween_lease_observe,
        acacia_tween_reset_begin, acacia_tween_reset_end, acacia_tween_reset_dispatch,
        acacia_tween_drain_callbacks, acacia_tween_callback_failure, acacia_tween_callback_failures_release,
        acacia_tween_clip_validate_definition, acacia_tween_copy_snapshots, acacia_tween_copy_scheduled_diagnostics,
        acacia_tween_preview_begin, acacia_tween_preview_seek, acacia_tween_preview_restore, acacia_tween_preview_release,
        acacia_tween_binding_register, acacia_tween_binding_resolve,
        acacia_tween_clip_play, acacia_tween_start, acacia_tween_lease_release, acacia_tween_lease_snapshot, acacia_tween_lease_wait,
        acacia_tween_lease_control, acacia_tween_playback_snapshot, acacia_tween_playback_control,
        acacia_tween_playback_observe, acacia_tween_advance_manual, acacia_tween_advance, acacia_tween_dispatch,
        acacia_tween_curve_create, acacia_tween_curve_release, acacia_tween_curve_evaluate,
        acacia_tween_ease_evaluate, acacia_tween_active_count, acacia_tween_kill_all_for_entity,
        acacia_tween_drain_completions, acacia_tween_init, acacia_tween_reset,
    ],
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_init(capacity: u32) -> StatusCode {
    error::boundary(|| {
        write_world(|world| {
            crate::TweenPlugin::initialize(world, capacity)
                .map_or_else(error::status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset() -> StatusCode {
    error::boundary(|| {
        write_world(|world| {
            if crate::TweenPlugin::reset(world).failures.is_empty() {
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
