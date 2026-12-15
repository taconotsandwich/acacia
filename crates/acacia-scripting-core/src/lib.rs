#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![cfg_attr(
    any(feature = "managed-data", feature = "assets"),
    allow(
        clippy::std_instead_of_core,
        clippy::std_instead_of_alloc,
        clippy::alloc_instead_of_core
    )
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

#[cfg(feature = "assets")]
pub mod assets;

pub const DOTNET_HOSTFXR_MARKER_FILE: &str = ".acacia-hostfxr-path";
#[cfg(feature = "managed")]
pub mod bootstrap_error;
#[cfg(feature = "managed")]
pub mod conversions;
#[cfg(feature = "managed")]
pub mod data_dispatch;
#[cfg(feature = "managed")]
pub mod data_store;
#[cfg(feature = "managed")]
pub mod dispatch;
#[cfg(feature = "managed")]
pub mod domain_ffi;
pub mod error_buffer;
#[cfg(feature = "managed")]
pub mod ffi;
#[cfg(feature = "managed")]
pub mod generated;
pub mod handle_ids;
#[cfg(feature = "std")]
pub mod handle_tables;
#[cfg(feature = "managed")]
pub mod host_marker;
#[cfg(feature = "managed")]
pub mod managed_component;
#[cfg(feature = "managed")]
pub mod managed_control_dispatch;
#[cfg(feature = "managed")]
pub mod managed_dispatch;
#[cfg(feature = "managed")]
pub mod managed_lifecycle;
#[cfg(feature = "managed")]
mod managed_packet_identity;
#[cfg(feature = "managed")]
pub mod managed_phase_dispatch;
#[cfg(feature = "managed")]
pub mod managed_script_store;
pub mod native_script_claims;
pub mod native_script_methods;
#[cfg(feature = "managed")]
pub mod play_load_error;
#[cfg(feature = "managed")]
mod report_slot;
#[cfg(feature = "managed")]
pub mod requested_assets;
pub mod script_commands;
pub mod script_reload;
pub mod zone_schema_records;
pub use script_reload::ScriptReloadMode;
#[cfg(feature = "managed")]
pub mod script_fatal;
pub mod script_host;
#[cfg(feature = "managed")]
pub mod script_mutation;
#[cfg(feature = "managed-data")]
pub mod script_packet;
pub mod script_quarantine;
pub mod script_rpc;
#[cfg(feature = "managed")]
pub mod script_slot;
pub mod script_teardown;
#[cfg(feature = "managed-data")]
pub mod script_type_map;
#[cfg(feature = "managed")]
pub mod scripted_component;
pub mod spawn;
pub mod status;
#[cfg(feature = "managed")]
pub mod types;

#[cfg(feature = "managed")]
pub use dispatch::{ManagedPlayError, ScriptDispatchScope, ScriptDispatchScopeFn, ScriptDispatcher};
#[cfg(feature = "managed")]
pub use domain_ffi::{
    DomainFfiExports, DomainFfiScanError, DomainFfiSymbol, no_mangle_exports_in_source,
    unregistered_domain_ffi_exports, unregistered_domain_ffi_exports_excluding,
};

// Re-exported so FFI crates that already link this crate read their pointer
// arguments through `acacia_scripting_core::abi` without a second dependency.
pub use acacia_ffi_abi as abi;
pub use error_buffer::report;
#[cfg(feature = "managed")]
pub use error_buffer::{acacia_error_clear, acacia_error_get_last};
#[cfg(feature = "managed")]
pub use ffi::events::acacia_events_drain;
// Re-exported so leaf script crates (e.g. `acacia-script-rs`) can name the
// vector/quat types that authored `#[field]` values deserialize into without
// taking a second, direct `glam` dependency. Because `glam` is workspace-pinned
// to one version, the type a downstream crate reaches through here is the very
// same type its own `glam` dependency names.
pub use glam;
#[cfg(feature = "managed")]
pub use host_marker::acacia_ffi_main_program_marker;
#[cfg(feature = "managed")]
pub use managed_lifecycle::{
    MANAGED_SCRIPT_STATE_DOMAIN, ManagedLifecycleAccessMode, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
    ManagedLifecycleRegistryError,
};
#[cfg(feature = "managed")]
pub use managed_script_store::{
    ClonedManagedScript, ManagedScriptEntry, ManagedScriptStore, ManagedScriptStoreError, ManagedScriptStoreRevisions,
};
pub use native_script_claims::NativeScriptClaims;
pub use script_host::{CallbackMask, ScriptTypeId};
#[cfg(feature = "managed")]
pub use script_mutation::{
    DEFAULT_SCRIPT_MUTATION_CAPACITY, ScriptFieldMutation, ScriptMutationBatch, ScriptMutationJournal,
    ScriptMutationRecordOutcome, ScriptStorageMutation, ScriptStorageMutationObserver, ScriptStorageMutationObserverFn,
    ScriptStorageMutationPublication, advance_or_join_script_storage_mutation_publication,
    advance_script_storage_mutation_publication, begin_script_storage_mutation_publication,
    publish_script_storage_mutations,
};
pub use script_quarantine::ScriptQuarantine;
#[cfg(feature = "managed")]
pub use script_slot::ScriptSlot;
#[cfg(feature = "managed-data")]
pub use script_type_map::{NetworkContractError, ScriptRpcRegistrationError, ScriptTypeMap};
pub use status::StatusCode;
#[cfg(feature = "managed")]
pub use types::{
    FfiBodyType, FfiBool, FfiClockState, FfiColor, FfiComponentTypeId, FfiCurveInterpolation, FfiEaseDirection,
    FfiEntity, FfiGCHandle, FfiHandleState, FfiNavMeshBakeSettings2DFfi, FfiNavMeshBakeSettingsFfi, FfiNavMeshHit2DFfi,
    FfiNavMeshHitFfi, FfiNavMeshStats3DFfi, FfiNodeSpawnOptions, FfiOffMeshLinkDataFfi, FfiParticle,
    FfiParticleEmitParams, FfiParticleParameterValue, FfiParticleSystem, FfiParticleSystemStatus, FfiPlaybackHandle,
    FfiPlaybackStatus, FfiQuat, FfiScriptTypeId, FfiStepPosition, FfiTransform2D, FfiTransform3D, FfiValueShape,
    FfiVec2, FfiVec3, FfiZone2D, FfiZone3D, FfiZoneBounds2D, FfiZoneBounds3D, FfiZoneContributionHeader,
    FfiZoneProjection2D, FfiZoneProjection3D, FfiZoneQuery2DInfo, FfiZoneQuery3DInfo, FfiZoneShape2D, FfiZoneShape3D,
    FfiZoneSnapshotInfo,
};

#[cfg(all(test, feature = "managed"))]
#[path = "tests/node_guard.rs"]
mod node_guard_tests;
