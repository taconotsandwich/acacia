#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![cfg_attr(
    feature = "managed-data",
    allow(
        clippy::std_instead_of_core,
        clippy::std_instead_of_alloc,
        clippy::alloc_instead_of_core
    )
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub mod authored_fields;
#[cfg(feature = "managed-data")]
pub mod dynamic_script_fields;
pub mod field_map;
#[cfg(feature = "managed")]
pub mod fixed_field_arena;
#[cfg(feature = "managed")]
pub mod managed_script_fields;
#[doc(hidden)]
pub mod native_script_fields;
pub mod node_guard;
pub mod pending_script_fields;
#[cfg(feature = "managed-data")]
pub mod reference_table;
mod replication_policy;
#[cfg(feature = "managed-data")]
pub mod script_field_snapshot;
pub mod script_reference_fields;

pub use authored_fields::{AuthoredElement, AuthoredFieldError, AuthoredScriptFields};
#[cfg(feature = "managed-data")]
pub use dynamic_script_fields::{DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields};
pub use field_map::QuarantinedScript;
#[cfg(feature = "managed-data")]
pub use field_map::{
    AuthoredNormalizationError, DictionaryUpsertOutcome, FieldMapLayoutError, FieldMapLookupError, FixedBlobApplyError,
    HashCollectionError, LiveAggregateLeafType, LiveFieldFallback, LiveFieldType, LiveRoleType, LiveScriptFieldTypes,
};
pub use native_script_fields::ScriptFieldAccessError;
#[cfg(feature = "managed-data")]
pub use pending_script_fields::PendingScriptFieldOrigin;
pub use pending_script_fields::{PENDING_SCRIPT_FIELDS_COMPONENT_NAME, PendingScriptFields};
#[cfg(feature = "managed-data")]
pub use reference_table::GCHandle;
#[cfg(feature = "managed-data")]
pub use reference_table::mutation::{
    AdoptedReference, DetachedReferenceNode, ReferenceEntry, ReferenceMutation, ReferenceMutationPatch,
    ReferenceMutationRollback, ReferenceMutationSource, ReferencePayloadFingerprint,
};
#[cfg(feature = "managed-data")]
pub use reference_table::schema_types::{ReferenceRoleContract, ReferenceSchema};
#[cfg(feature = "managed-data")]
pub use reference_table::table_tail::ReferenceTableError;
#[cfg(feature = "managed-data")]
pub use reference_table::table_types::{ReferenceTableTransaction, ScriptReferenceTable};
#[cfg(feature = "managed-data")]
pub use reference_table::types::{
    CollectedReference, DETACHED_REFERENCE_EXTERNAL_FLAG, DrainedReferenceHandle, MAX_REFERENCE_ID,
    OwnerPayloadEncodeError, ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceId, ReferenceImplementation,
    ReferenceLayoutId, ReferenceLink, ReferenceMark, ReferenceOwnerId, ReferenceOwnerRoleContract, ReferencePayload,
    ReferencePayloadRole, ReferenceRoleReplacement, ReferenceRoot, ReferenceSchemaDigest,
    encode_owner_payload_from_value,
};
pub use replication_policy::ReplicationPolicy;
#[cfg(feature = "managed-data")]
pub use script_field_snapshot::ScriptFieldSnapshot;
pub use script_reference_fields::{
    ScriptReferenceField, ScriptReferenceFieldRegistry, ScriptReferenceFieldShape, ScriptReferenceRegistryError,
    ScriptReferenceValueShape,
};
