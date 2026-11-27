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
pub mod authored_fields;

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
#[cfg(feature = "managed-data")]
pub mod dynamic_script_fields;
pub mod error_buffer;
#[cfg(feature = "managed")]
pub mod ffi;
#[cfg(feature = "managed-data")]
pub mod field_map;
#[cfg(feature = "managed")]
pub mod fixed_field_blob;
#[cfg(feature = "managed")]
pub mod generated;
pub mod handle_ids;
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
pub mod managed_script_fields;
#[cfg(feature = "managed")]
pub mod managed_script_store;
pub mod native_script_claims;
#[doc(hidden)]
pub mod native_script_fields;
pub mod native_script_methods;
pub mod node_guard;
pub mod pending_script_fields;
#[cfg(feature = "managed")]
pub mod play_load_error;
#[cfg(feature = "managed-data")]
pub mod reference_table;
mod replication_policy;
#[cfg(feature = "managed")]
mod report_slot;
pub mod script_commands;
#[cfg(feature = "managed")]
pub mod script_fatal;
#[cfg(feature = "managed-data")]
pub mod script_field_snapshot;
pub mod script_host;
pub mod script_rpc;
#[cfg(feature = "managed-data")]
pub use script_field_snapshot::ScriptFieldSnapshot;
pub mod spawn;
pub use replication_policy::ReplicationPolicy;
#[cfg(feature = "managed")]
pub mod script_mutation;
#[cfg(feature = "managed-data")]
pub mod script_packet;
pub mod script_quarantine;
pub mod script_reference_fields;
#[cfg(feature = "managed")]
pub mod script_slot;
pub mod script_teardown;
#[cfg(feature = "managed-data")]
pub mod script_type_map;
#[cfg(feature = "managed")]
pub mod scripted_component;
pub mod status;
#[cfg(feature = "managed")]
pub mod types;

pub use authored_fields::{AuthoredElement, AuthoredFieldError, AuthoredScriptFields};
#[cfg(feature = "managed")]
pub use dispatch::{ScriptDispatchScope, ScriptDispatchScopeFn, ScriptDispatcher};
#[cfg(feature = "managed")]
pub use domain_ffi::{
    DomainFfiExports, DomainFfiScanError, DomainFfiSymbol, no_mangle_exports_in_source,
    unregistered_domain_ffi_exports, unregistered_domain_ffi_exports_excluding,
};

// Re-exported so leaf script crates (e.g. `acacia-script-rs`) can name the
// vector/quat types that authored `#[field]` values deserialize into without
// taking a second, direct `glam` dependency. Because `glam` is workspace-pinned
// to one version, the type a downstream crate reaches through here is the very
// same type its own `glam` dependency names.
#[cfg(feature = "managed-data")]
pub use dynamic_script_fields::{DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields};
// Re-exported so FFI crates that already link this crate read their pointer
// arguments through `acacia_scripting_core::abi` without a second dependency.
pub use acacia_ffi_abi as abi;
pub use error_buffer::report;
#[cfg(feature = "managed")]
pub use error_buffer::{acacia_clear_error, acacia_get_last_error};
#[cfg(feature = "managed-data")]
pub use field_map::{DictionaryUpsertOutcome, HashCollectionError};
pub use glam;
#[cfg(feature = "managed")]
pub use host_marker::acacia_ffi_main_program_marker;
#[cfg(feature = "managed")]
pub use managed_lifecycle::{
    MANAGED_SCRIPT_STATE_DOMAIN, ManagedLifecycleAccessMode, ManagedLifecycleDescriptor,
    ManagedLifecycleRegistry, ManagedLifecycleRegistryError,
};
#[cfg(feature = "managed")]
pub use managed_script_store::{
    ClonedManagedScript, ManagedScriptEntry, ManagedScriptStore, ManagedScriptStoreError,
    ManagedScriptStoreRevisions,
};
pub use native_script_claims::NativeScriptClaims;
#[cfg(feature = "managed-data")]
pub use pending_script_fields::PendingScriptFieldOrigin;
pub use pending_script_fields::{PENDING_SCRIPT_FIELDS_COMPONENT_NAME, PendingScriptFields};
#[cfg(feature = "managed-data")]
pub use reference_table::{
    AdoptedReference, CollectedReference, DETACHED_REFERENCE_EXTERNAL_FLAG, DetachedReferenceNode,
    DrainedReferenceHandle, MAX_REFERENCE_ID, ReferenceEdgeSlot, ReferenceEdgeStorage,
    ReferenceEntry, ReferenceId, ReferenceImplementation, ReferenceLayoutId, ReferenceLink,
    ReferenceMark, ReferenceMutation, ReferenceMutationPatch, ReferenceMutationRollback,
    ReferenceMutationSource, ReferenceOwnerId, ReferenceOwnerRoleContract, ReferencePayload,
    ReferencePayloadFingerprint, ReferencePayloadRole, ReferenceRoleContract,
    ReferenceRoleReplacement, ReferenceRoot, ReferenceSchema, ReferenceSchemaDigest,
    ReferenceTableError, ReferenceTableTransaction, ScriptReferenceTable,
    encode_owner_payload_from_value,
};
#[cfg(feature = "managed-data")]
pub use script_host::GCHandle;
pub use script_host::{CallbackMask, ScriptTypeId};
#[cfg(feature = "managed")]
pub use script_mutation::{
    DEFAULT_SCRIPT_MUTATION_CAPACITY, ScriptFieldMutation, ScriptMutationBatch,
    ScriptMutationJournal, ScriptMutationRecordOutcome, ScriptStorageMutation,
    ScriptStorageMutationObserver, ScriptStorageMutationObserverFn,
    ScriptStorageMutationPublication, advance_or_join_script_storage_mutation_publication,
    advance_script_storage_mutation_publication, begin_script_storage_mutation_publication,
    publish_script_storage_mutations,
};
pub use script_quarantine::{QuarantinedScript, ScriptQuarantine};
pub use script_reference_fields::{
    ScriptReferenceField, ScriptReferenceFieldRegistry, ScriptReferenceFieldShape,
    ScriptReferenceValueShape,
};
#[cfg(feature = "managed")]
pub use script_slot::ScriptSlot;
#[cfg(feature = "managed-data")]
pub use script_type_map::ScriptTypeMap;
pub use status::StatusCode;
#[cfg(feature = "managed")]
pub use types::*;
