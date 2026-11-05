use std::sync::Arc;

use acacia_core::Resource;
use acacia_script_rs::{NativeScriptRegistry, replication::script_field_metadata};
use acacia_scripting_core::field_map::FieldMapResource;

pub struct NativeScriptReplication {
    pub(crate) registry: Arc<NativeScriptRegistry>,
    pub(crate) field_map: FieldMapResource,
}

impl Resource for NativeScriptReplication {}

impl NativeScriptReplication {
    pub fn new(registry: Arc<NativeScriptRegistry>) -> Result<Self, String> {
        let entries = registry
            .iter()
            .map(script_field_metadata)
            .collect::<Result<Vec<_>, _>>()?;
        let field_map = FieldMapResource::from_entries(entries);
        for entry in registry.iter() {
            field_map.script_packet_layout_id(entry.type_id().0)?;
            if entry.component_type_id().is_none() {
                return Err(format!(
                    "native script {} has no registered column",
                    entry.name().as_str()
                ));
            }
        }
        Ok(Self {
            registry,
            field_map,
        })
    }
}
