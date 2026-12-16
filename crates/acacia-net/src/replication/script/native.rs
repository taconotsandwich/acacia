use std::sync::Arc;

use acacia_core::Resource;
use acacia_script_fields::field_map::{FieldMapLookupError, FieldMapResource};
use acacia_script_host::{
    registry::NativeScriptRegistry, replication::ScriptFieldReplicationError, replication::script_field_metadata,
};

/// Error returned when initializing [`NativeScriptReplication`].
#[derive(Debug)]
pub enum NativeScriptReplicationError {
    Metadata(ScriptFieldReplicationError),
    LayoutLookup(FieldMapLookupError),
    MissingColumn { script: String },
}

impl std::fmt::Display for NativeScriptReplicationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Metadata(source) => write!(f, "{source}"),
            Self::LayoutLookup(source) => write!(f, "{source}"),
            Self::MissingColumn { script } => write!(f, "native script {script} has no registered column"),
        }
    }
}

impl std::error::Error for NativeScriptReplicationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Metadata(source) => Some(source),
            Self::LayoutLookup(source) => Some(source),
            Self::MissingColumn { .. } => None,
        }
    }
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
