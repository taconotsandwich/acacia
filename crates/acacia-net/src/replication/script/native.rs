use std::sync::Arc;

use acacia_core::Resource;
use acacia_script_fields::field_map::{FieldMapLookupError, FieldMapResource};
use acacia_script_host::{
    registry::NativeScriptRegistry, replication::ScriptFieldReplicationError, replication::script_field_metadata,
};

/// Error returned when initializing [`NativeScriptReplication`].
#[derive(Debug, thiserror::Error)]
pub enum NativeScriptReplicationError {
    #[error("{0}")]
    Metadata(#[source] ScriptFieldReplicationError),
    #[error("{0}")]
    LayoutLookup(#[source] FieldMapLookupError),
    #[error("native script {script} has no registered column")]
    MissingColumn { script: String },
}

pub struct NativeScriptReplication {
    pub(crate) registry: Arc<NativeScriptRegistry>,
    pub(crate) field_map: FieldMapResource,
}

impl Resource for NativeScriptReplication {}

impl NativeScriptReplication {
    pub fn new(registry: Arc<NativeScriptRegistry>) -> Result<Self, NativeScriptReplicationError> {
        let entries = registry
            .iter()
            .map(script_field_metadata)
            .collect::<Result<Vec<_>, _>>()
            .map_err(NativeScriptReplicationError::Metadata)?;
        let field_map = FieldMapResource::from_entries(entries);
        for entry in registry.iter() {
            field_map
                .script_packet_layout_id(entry.type_id().value())
                .map_err(NativeScriptReplicationError::LayoutLookup)?;
            if entry.component_type_id().is_none() {
                return Err(NativeScriptReplicationError::MissingColumn {
                    script: entry.name().as_str().to_string(),
                });
            }
        }
        Ok(Self { registry, field_map })
    }
}
