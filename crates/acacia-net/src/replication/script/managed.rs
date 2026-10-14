use acacia_scripting_core::ScriptTypeMap;

use super::registration::{ScriptReplicationType, ScriptReplicationTypes};

impl ScriptReplicationTypes for ScriptTypeMap {
    fn registration_revision(&self) -> u64 {
        self.active_revision()
    }

    fn replication_types(&self) -> impl Iterator<Item = ScriptReplicationType<'_>> {
        self.iter_script_types().map(|type_id| {
            let info = self
                .active_info(*type_id)
                .expect("registered script type has committed metadata");
            ScriptReplicationType {
                type_id: *type_id,
                network_type_id: info.network_type_id,
                has_rpc_methods: !info.rpc_methods.is_empty(),
                layout_fingerprint: info.layout_fingerprint,
                execution_order: info.execution_order,
                required_components: &info.required_components,
            }
        })
    }
}
