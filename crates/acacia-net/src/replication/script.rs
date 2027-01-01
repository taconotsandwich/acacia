mod apply;
mod catalog;
mod error;
mod managed;
#[cfg(feature = "native-script-replication")]
mod native;
mod registration;
mod requirements;
mod snapshot;
mod wire_contract;
mod world;

pub(crate) use apply::encode_stored_script;
pub use apply::{
    DetachedScriptReferences, PreparedScriptApply, PreparedScriptReferenceApply, PreparedScriptStorageApply,
    extract_script_snapshot, prepare_script_snapshot,
};
pub use catalog::{
    ScriptFieldSchema, ScriptFieldStorage, ScriptRecordSchema, ScriptReplicationCatalog,
    discover_script_replication_catalog,
};
pub use error::ScriptReplicationError;
#[cfg(feature = "native-script-replication")]
pub use native::{NativeScriptReplication, NativeScriptReplicationError};
pub use registration::{ScriptReplicationType, ScriptReplicationTypes};
pub(crate) use snapshot::EncodedScript;
pub use snapshot::{
    ScriptFieldRecord, ScriptReferenceAttachment, ScriptSnapshot, decode_script_snapshot, encode_script_snapshot,
};
pub(crate) use wire_contract::LocalSnapshotBatch;
pub use world::discover_world_script_replication_catalog;
pub(crate) use world::{script_field_map_identity, script_registration_revision};

use acacia_scripting_core::script_packet::{MAX_OWNER_PAYLOAD_BYTES, MAX_PACKET_BYTES};

use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;

pub const MAX_SCRIPT_FIELDS_PER_SNAPSHOT: usize = 65_535;
const SINGLE_SCRIPT_ENVELOPE_BYTES: usize = 36;
const MAX_ENVELOPED_SCRIPT_SNAPSHOT_BYTES: usize = MAX_APPLICATION_PAYLOAD_BYTES - SINGLE_SCRIPT_ENVELOPE_BYTES;
pub const MAX_SCRIPT_SNAPSHOT_BYTES: usize = if MAX_PACKET_BYTES < MAX_ENVELOPED_SCRIPT_SNAPSHOT_BYTES {
    MAX_PACKET_BYTES
} else {
    MAX_ENVELOPED_SCRIPT_SNAPSHOT_BYTES
};
pub const MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES: usize = MAX_OWNER_PAYLOAD_BYTES;

#[cfg(test)]
#[path = "../tests/replication/script/mod.rs"]
mod tests;
