use acacia_ecs::World;
use {acacia_script_fields::field_map::FieldMapResource, acacia_scripting_core::ScriptTypeMap};

#[cfg(feature = "native-script-replication")]
use super::NativeScriptReplication;
use super::{
    ScriptReplicationCatalog, ScriptReplicationError, ScriptReplicationType,
    ScriptReplicationTypes, discover_script_replication_catalog,
};

pub(crate) fn script_registration_revision(world: &World) -> Option<u64> {
    let managed = world.get_resource::<ScriptTypeMap>();
    combine_identity(
        managed.as_ref().map(|value| value.active_revision()),
        native_field_map_identity(world),
    )
}

pub(crate) fn script_field_map_identity(world: &World) -> Option<u64> {
    let managed = world.get_resource::<FieldMapResource>();
    combine_identity(
        managed.as_ref().map(|value| value.instance_id()),
        native_field_map_identity(world),
    )
}

fn native_field_map_identity(world: &World) -> Option<u64> {
    #[cfg(feature = "native-script-replication")]
    {
        world
            .get_resource::<NativeScriptReplication>()
            .map(|value| value.field_map.instance_id())
    }
    #[cfg(not(feature = "native-script-replication"))]
    {
        let _ = world;
        None
    }
}

fn combine_identity(managed: Option<u64>, native: Option<u64>) -> Option<u64> {
    match native {
        None => managed,
        Some(native) => {
            let mut bytes = [0; 16];
            bytes[..8].copy_from_slice(&managed.unwrap_or_default().to_le_bytes());
            bytes[8..].copy_from_slice(&native.to_le_bytes());
            Some(xxhash_rust::xxh3::xxh3_64(&bytes))
        }
    }
}

struct WorldScriptTypes<'a> {
    managed: Option<&'a ScriptTypeMap>,
    #[cfg(feature = "native-script-replication")]
    native: Option<&'a NativeScriptReplication>,
    revision: u64,
    rpc_types: std::collections::HashSet<u64>,
}

impl ScriptReplicationTypes for WorldScriptTypes<'_> {
    fn registration_revision(&self) -> u64 {
        self.revision
    }

    fn replication_types(&self) -> impl Iterator<Item = ScriptReplicationType<'_>> {
        let managed = self
            .managed
            .into_iter()
            .flat_map(|types| types.replication_types());
        #[cfg(feature = "native-script-replication")]
        let managed = managed.chain(self.native.into_iter().flat_map(|native| {
            native.registry.iter().map(|entry| ScriptReplicationType {
                type_id: entry.type_id(),
                network_type_id: entry.network_type_id(),
                has_rpc_methods: !entry.rpc_methods().is_empty(),
                layout_fingerprint: native
                    .field_map
                    .get_by_id(entry.type_id().0)
                    .expect("compiled native metadata")
                    .layout_fingerprint,
                execution_order: entry.execution_order(),
                required_components: &[],
            })
        }));
        managed.map(|mut entry| {
            entry.has_rpc_methods |= self.rpc_types.contains(&entry.type_id.0);
            entry
        })
    }
}

pub fn discover_world_script_replication_catalog(
    world: &World,
) -> Result<ScriptReplicationCatalog, ScriptReplicationError> {
    let revision = script_registration_revision(world).ok_or_else(|| {
        ScriptReplicationError::InvalidMetadata("script registration is missing".into())
    })?;
    let managed = world.get_resource::<ScriptTypeMap>();
    let field_map = world.get_resource::<FieldMapResource>();
    #[cfg(feature = "native-script-replication")]
    let native = world.get_resource::<NativeScriptReplication>();
    let types = WorldScriptTypes {
        managed: managed.as_deref(),
        #[cfg(feature = "native-script-replication")]
        native: native.as_deref(),
        revision,
        rpc_types: world
            .get_resource::<crate::rpc::ScriptRpcInbox>()
            .map(|inbox| inbox.registered_script_types().collect())
            .unwrap_or_default(),
    };
    #[cfg(feature = "native-script-replication")]
    if let Some(native) = native.as_deref() {
        return if let Some(field_map) = field_map.as_deref() {
            let merged = field_map
                .with_script_types(native.field_map.script_types().cloned())
                .map_err(ScriptReplicationError::InvalidMetadata)?;
            discover_script_replication_catalog(&merged, &types)
        } else {
            discover_script_replication_catalog(&native.field_map, &types)
        };
    }
    let field_map = field_map.as_deref().ok_or_else(|| {
        ScriptReplicationError::InvalidMetadata("script field metadata is missing".into())
    })?;
    discover_script_replication_catalog(field_map, &types)
}
