pub mod authored_fields;
pub mod conversions;
pub mod data_dispatch;
pub mod data_store;
pub mod dispatch;
pub mod dynamic_script_fields;
pub mod error_buffer;
pub mod ffi;
pub mod field_map;
pub mod field_tlv;
pub mod generated;
pub mod host_marker;
pub mod managed_control_dispatch;
pub mod managed_dispatch;
pub mod managed_lifecycle;
mod managed_packet_identity;
pub mod managed_phase_dispatch;
pub mod managed_script_store;
pub mod node_guard;
pub mod pending_script_fields;
pub mod reference_table;
pub mod script_commands;
pub mod script_fatal;
pub mod script_host;
pub mod script_mutation;
pub mod script_packet;
pub mod script_slot;
pub mod script_teardown;
pub mod script_type_map;
pub mod status;
pub mod time;
pub mod types;

pub use authored_fields::{AuthoredFieldError, AuthoredScriptFields};
pub use dispatch::{ScriptDispatchScope, ScriptDispatchScopeFn, ScriptDispatcher};
pub use field_tlv::{decode_fields, encode_fields, AuthoredValue, TlvError};

// Re-exported so leaf script crates (e.g. `acacia-script-rs`) can name the
// vector/quat types that authored `#[field]` values deserialize into without
// taking a second, direct `glam` dependency. Because `glam` is workspace-pinned
// to one version, the type a downstream crate reaches through here is the very
// same type its own `glam` dependency names.
pub use dynamic_script_fields::{DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields};
pub use error_buffer::{acacia_clear_error, acacia_get_last_error};
pub use field_map::{DictionaryUpsertOutcome, HashCollectionError};
pub use glam;
pub use host_marker::acacia_ffi_main_program_marker;
pub use managed_lifecycle::{
    ManagedLifecycleAccessMode, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
    ManagedLifecycleRegistryError, MANAGED_SCRIPT_STATE_DOMAIN,
};
pub use managed_script_store::{
    ClonedManagedScript, ManagedScriptEntry, ManagedScriptStore, ManagedScriptStoreError,
    ManagedScriptStoreRevisions,
};
pub use pending_script_fields::{
    PendingScriptFieldOrigin, PendingScriptFields, PENDING_SCRIPT_FIELDS_COMPONENT_NAME,
};
pub use reference_table::{
    encode_owner_payload_from_value, AdoptedReference, CollectedReference, DetachedReferenceNode,
    DrainedReferenceHandle, ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceEntry, ReferenceId,
    ReferenceImplementation, ReferenceLayoutId, ReferenceLink, ReferenceMark, ReferenceMutation,
    ReferenceMutationPatch, ReferenceMutationRollback, ReferenceMutationSource, ReferenceOwnerId,
    ReferenceOwnerRoleContract, ReferencePayload, ReferencePayloadFingerprint,
    ReferencePayloadRole, ReferenceRoleContract, ReferenceRoleReplacement, ReferenceRoot,
    ReferenceSchema, ReferenceSchemaDigest, ReferenceTableError, ReferenceTableTransaction,
    ScriptReferenceTable, DETACHED_REFERENCE_EXTERNAL_FLAG, MAX_REFERENCE_ID,
};
pub use script_host::{CallbackMask, GCHandle, ScriptTypeId};
pub use script_mutation::{
    advance_or_join_script_storage_mutation_publication,
    advance_script_storage_mutation_publication, begin_script_storage_mutation_publication,
    publish_script_storage_mutations, ScriptFieldMutation, ScriptMutationBatch,
    ScriptMutationJournal, ScriptMutationRecordOutcome, ScriptStorageMutation,
    ScriptStorageMutationObserver, ScriptStorageMutationObserverFn,
    ScriptStorageMutationPublication, DEFAULT_SCRIPT_MUTATION_CAPACITY,
};
pub use script_slot::ScriptSlot;
pub use script_type_map::ScriptTypeMap;
pub use status::StatusCode;
pub use types::*;
