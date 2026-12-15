// --- Core re-exports (explicit to avoid module name conflicts) ---
pub use acacia_script_time::time;
pub use acacia_scripting_core::bootstrap_error;
pub use acacia_scripting_core::data_dispatch;
pub use acacia_scripting_core::data_store;
pub use acacia_scripting_core::dispatch;
pub use acacia_scripting_core::error_buffer;
pub use acacia_scripting_core::generated;
pub use acacia_scripting_core::host_marker;
pub use acacia_scripting_core::play_load_error;
pub use acacia_scripting_core::script_commands;
pub use acacia_scripting_core::status;
pub use acacia_scripting_core::types;

// Key type re-exports (these were in the old lib.rs)
pub use acacia_scripting_core::ScriptDispatcher;
pub use acacia_scripting_core::StatusCode;
pub use acacia_scripting_core::acacia_ffi_main_program_marker;
pub use acacia_scripting_core::types::{
    FfiBodyType, FfiBool, FfiClockState, FfiColor, FfiComponentTypeId, FfiCurveInterpolation, FfiEaseDirection,
    FfiEntity, FfiGCHandle, FfiHandleState, FfiNavMeshBakeSettings2DFfi, FfiNavMeshBakeSettingsFfi, FfiNavMeshHit2DFfi,
    FfiNavMeshHitFfi, FfiNavMeshStats3DFfi, FfiNodeSpawnOptions, FfiOffMeshLinkDataFfi, FfiParticle,
    FfiParticleEmitParams, FfiParticleParameterValue, FfiParticleSystem, FfiParticleSystemStatus, FfiPlaybackHandle,
    FfiPlaybackStatus, FfiQuat, FfiScriptTypeId, FfiStepPosition, FfiTransform2D, FfiTransform3D, FfiValueShape,
    FfiVec2, FfiVec3, FfiZone2D, FfiZone3D, FfiZoneBounds2D, FfiZoneBounds3D, FfiZoneContributionHeader,
    FfiZoneProjection2D, FfiZoneProjection3D, FfiZoneQuery2DInfo, FfiZoneQuery3DInfo, FfiZoneShape2D, FfiZoneShape3D,
    FfiZoneSnapshotInfo,
};
pub use acacia_scripting_core::{acacia_error_clear, acacia_error_get_last};

// --- Domain FFI re-exports ---
pub use acacia_scripting_ffi::domain_commands;
pub use acacia_scripting_ffi::package_hooks::{AdministrativeResetError, reset_administrative_state};
pub use acacia_scripting_ffi::plugin;
pub use acacia_scripting_ffi::reconcile_managed_lifecycle_graph;
pub use acacia_scripting_ffi::systems;

// --- Unified ffi module merging all 3 sub-crates ---
pub mod ffi {
    #[cfg(feature = "dimension-2d")]
    pub use acacia_scripting_core::ffi::transform2d;
    #[cfg(feature = "dimension-3d")]
    pub use acacia_scripting_core::ffi::transform3d;
    pub use acacia_scripting_core::ffi::{
        access, active, binary_codec, clock, component, entity, events, find, hierarchy, name, time, validation,
        world_ptr,
    };
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub use acacia_scripting_ffi::ffi::zone;
    pub use acacia_scripting_ffi::ffi::{
        application, asset, component_probe, curve, data_asset, debug, entity_ext, layer, node, node_asset, profiler,
        script, zone_queries, zone_schema,
    };
}

pub mod ffi_inspection;
// --- Hosting (stays in this crate, feature-gated) ---
pub mod hosting;

pub mod package_ffi;

pub(crate) fn register_feature_packages() {
    #[cfg(feature = "acacia-graph")]
    {
        struct GraphPackage;
        acacia_scripting_core::requested_assets::register::<GraphPackage>(&["acacia.graphview.graphview"]);
    }
}

pub struct ScriptingPlugin;

impl acacia_app::plugin::Plugin for ScriptingPlugin {
    fn build(&self, app: &mut acacia_app::App) {
        package_ffi::register();
        acacia_inspection::register_provider(
            &mut app.world,
            acacia_inspection::InspectionProviderFactory(ffi_inspection::ffi_metrics_inspection_provider),
        );
        acacia_app::plugin::Plugin::build(&acacia_scripting_ffi::ScriptingPlugin, app);
    }
}
