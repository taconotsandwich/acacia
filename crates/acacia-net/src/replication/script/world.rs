use acacia_ecs::World;
use acacia_scripting_core::{field_map::FieldMapResource, ScriptTypeMap};

use super::{
    discover_script_replication_catalog, NativeScriptReplication, ScriptReplicationCatalog,
    ScriptReplicationError, ScriptReplicationType, ScriptReplicationTypes,
};

pub(crate) fn script_registration_revision(world: &World) -> Option<u64> {
    let managed = world.get_resource::<ScriptTypeMap>();
    let native = world.get_resource::<NativeScriptReplication>();
    combine_identity(
        managed.as_ref().map(|value| value.active_revision()),
        native.as_ref().map(|value| value.field_map.instance_id()),
    )
}

pub(crate) fn script_field_map_identity(world: &World) -> Option<u64> {
    let managed = world.get_resource::<FieldMapResource>();
    let native = world.get_resource::<NativeScriptReplication>();
    combine_identity(
        managed.as_ref().map(|value| value.instance_id()),
        native.as_ref().map(|value| value.field_map.instance_id()),
    )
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
    native: Option<&'a NativeScriptReplication>,
    revision: u64,
}

impl ScriptReplicationTypes for WorldScriptTypes<'_> {
    fn registration_revision(&self) -> u64 {
        self.revision
    }

    fn replication_types(&self) -> impl Iterator<Item = ScriptReplicationType<'_>> {
        self.managed
            .into_iter()
            .flat_map(|types| types.replication_types())
            .chain(self.native.into_iter().flat_map(|native| {
                native.registry.iter().map(|entry| ScriptReplicationType {
                    type_id: entry.type_id(),
                    layout_fingerprint: native
                        .field_map
                        .get_by_id(entry.type_id().0)
                        .expect("compiled native metadata")
                        .layout_fingerprint,
                    execution_order: entry.execution_order(),
                    required_components: &[],
                })
            }))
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
    let native = world.get_resource::<NativeScriptReplication>();
    let types = WorldScriptTypes {
        managed: managed.as_deref(),
        native: native.as_deref(),
        revision,
    };
    match (field_map.as_deref(), native.as_deref()) {
        (Some(field_map), Some(native)) => {
            let merged = field_map
                .with_script_types(native.field_map.script_types().cloned())
                .map_err(ScriptReplicationError::InvalidMetadata)?;
            discover_script_replication_catalog(&merged, &types)
        }
        (Some(field_map), None) => discover_script_replication_catalog(field_map, &types),
        (None, Some(native)) => discover_script_replication_catalog(&native.field_map, &types),
        (None, None) => Err(ScriptReplicationError::InvalidMetadata(
            "script field metadata is missing".into(),
        )),
    }
}
