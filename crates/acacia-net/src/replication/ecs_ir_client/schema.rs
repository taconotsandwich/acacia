use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{ComponentTypeId, DependencyGraph, DependencyGraphError};
use acacia_ecs::World;
use acacia_script_fields::field_map::{FieldBlobEntry, FieldMapResource};
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceTable},
    acacia_scripting_core::{ManagedScriptStore, ScriptTypeId, ScriptTypeMap},
};

use super::super::schema::ScriptSchemaDigest;
use super::super::script::{
    ScriptReplicationCatalog, script_field_map_identity, script_registration_revision,
};
use super::EcsIrClientApplyError;
use super::plan::RemovalPlan;

fn ensure_storage_component<T: 'static>(
    world: &World,
    name: &'static str,
) -> Result<(), EcsIrClientApplyError> {
    let component_id = ComponentTypeId::of::<T>();
    if world
        .component_registry()
        .get(component_id)
        .is_some_and(|component| component.layout == std::alloc::Layout::new::<T>())
    {
        Ok(())
    } else {
        Err(EcsIrClientApplyError::MissingStorageComponent(name))
    }
}

pub(super) struct MetadataSnapshot {
    pub(super) scripts: BTreeMap<u64, ScriptMetadata>,
    pub(super) reference_schema: std::sync::Arc<acacia_script_fields::ReferenceSchema>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct ClientSchemaKey {
    pub(super) registration_revision: u64,
    pub(super) schema_digest: ScriptSchemaDigest,
    pub(super) field_map_instance_id: u64,
}

pub(super) struct CompiledClientSchema {
    pub(super) key: ClientSchemaKey,
    pub(super) metadata: MetadataSnapshot,
    pub(super) requirements: CompiledRequirementPlan,
}

pub(super) struct CompiledRequirementPlan {
    requirements: BTreeMap<u64, Vec<u64>>,
    topological_rank: BTreeMap<u64, usize>,
}

impl CompiledRequirementPlan {
    pub(super) fn compile(metadata: &MetadataSnapshot) -> Result<Self, EcsIrClientApplyError> {
        let script_type_ids = metadata.scripts.keys().copied().collect::<Vec<_>>();
        let indices = script_type_ids
            .iter()
            .copied()
            .enumerate()
            .map(|(index, script_type_id)| (script_type_id, index))
            .collect::<BTreeMap<_, _>>();
        let mut requirements = BTreeMap::new();
        let mut edges = Vec::new();
        for (script_type_id, script) in &metadata.scripts {
            let required = script
                .required
                .iter()
                .map(|required| required.0)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            for required_type_id in &required {
                if !metadata.scripts.contains_key(required_type_id) {
                    return Err(EcsIrClientApplyError::UnknownRequiredScript {
                        script_type_id: *script_type_id,
                        required_type_id: *required_type_id,
                    });
                }
                edges.push((
                    *indices
                        .get(required_type_id)
                        .expect("validated required script exists"),
                    *indices
                        .get(script_type_id)
                        .expect("dependent script came from metadata"),
                ));
            }
            requirements.insert(*script_type_id, required);
        }

        let graph = DependencyGraph::new(script_type_ids.len(), edges)
            .expect("every dependency endpoint index came from metadata scripts");
        let order = match graph.topological_order() {
            Ok(order) => order,
            Err(DependencyGraphError::Cycle { unresolved_nodes }) => {
                let index = unresolved_nodes
                    .first()
                    .expect("a cyclic graph has an unresolved node");
                let script_type_id = script_type_ids[*index];
                return Err(EcsIrClientApplyError::RequiredScriptCycle { script_type_id });
            }
            Err(DependencyGraphError::NodeOutOfBounds { .. }) => {
                unreachable!("topological ordering does not validate node bounds");
            }
        };
        let topological_rank = order
            .into_iter()
            .enumerate()
            .map(|(rank, index)| (script_type_ids[index], rank))
            .collect();
        Ok(Self {
            requirements,
            topological_rank,
        })
    }

    pub(super) fn closure(
        &self,
        seeds: impl IntoIterator<Item = u64>,
    ) -> Result<BTreeSet<u64>, EcsIrClientApplyError> {
        let mut closure = BTreeSet::new();
        let mut pending = seeds.into_iter().collect::<Vec<_>>();
        while let Some(script_type_id) = pending.pop() {
            if !closure.insert(script_type_id) {
                continue;
            }
            let required = self
                .requirements
                .get(&script_type_id)
                .ok_or(EcsIrClientApplyError::MissingScriptMetadata { script_type_id })?;
            pending.extend(required.iter().copied());
        }
        Ok(closure)
    }

    pub(super) fn validate_closure(
        &self,
        post_scripts: &BTreeSet<u64>,
    ) -> Result<(), EcsIrClientApplyError> {
        for script_type_id in post_scripts {
            let required = self.requirements.get(script_type_id).ok_or(
                EcsIrClientApplyError::MissingScriptMetadata {
                    script_type_id: *script_type_id,
                },
            )?;
            if let Some(required_type_id) = required
                .iter()
                .find(|required| !post_scripts.contains(required))
            {
                return Err(EcsIrClientApplyError::MissingRequiredScript {
                    script_type_id: *script_type_id,
                    required_type_id: *required_type_id,
                });
            }
        }
        Ok(())
    }

    pub(super) fn order_removals(&self, removals: &mut [RemovalPlan]) {
        removals.sort_unstable_by_key(|removal| {
            std::cmp::Reverse(self.topological_rank[&removal.script_type_id])
        });
    }
}

#[derive(Clone)]
pub(super) struct ScriptMetadata {
    pub(super) type_name: String,
    pub(super) packet_layout_id: u64,
    pub(super) blob_size: usize,
    pub(super) callback_mask: acacia_scripting_core::CallbackMask,
    pub(super) required: Vec<ScriptTypeId>,
    pub(super) field_map: FieldBlobEntry,
    pub(super) native_component: Option<ComponentTypeId>,
}

pub(super) fn validate_cleanup_schema(
    world: &World,
    schema: &CompiledClientSchema,
) -> Result<(), EcsIrClientApplyError> {
    let active_registration =
        script_registration_revision(world).ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    let active_field_map =
        script_field_map_identity(world).ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    if active_registration != schema.key.registration_revision
        || active_field_map != schema.key.field_map_instance_id
    {
        return Err(EcsIrClientApplyError::CleanupSchemaChanged {
            compiled_registration: schema.key.registration_revision,
            active_registration,
            compiled_field_map: schema.key.field_map_instance_id,
            active_field_map,
        });
    }
    Ok(())
}

pub(super) fn snapshot_metadata(
    world: &World,
    catalog: &ScriptReplicationCatalog,
) -> Result<MetadataSnapshot, EcsIrClientApplyError> {
    let active =
        script_registration_revision(world).ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    if active != catalog.registration_revision() {
        return Err(EcsIrClientApplyError::RegistrationRevisionMismatch {
            catalog: catalog.registration_revision(),
            active,
        });
    }
    let script_types = world.get_resource::<ScriptTypeMap>();
    let field_map = world.get_resource::<FieldMapResource>();
    #[cfg(feature = "native-script-replication")]
    let native = world.get_resource::<super::super::script::NativeScriptReplication>();
    if world.get_resource::<ManagedScriptStore>().is_none() {
        return Err(EcsIrClientApplyError::MissingManagedScriptStore);
    }
    ensure_storage_component::<PendingScriptFields>(world, "PendingScriptFields")?;
    ensure_storage_component::<ScriptReferenceTable>(world, "ScriptReferenceTable")?;
    let mut scripts = BTreeMap::new();
    for (script_type_id, info) in script_types.iter().flat_map(|types| {
        types
            .iter_script_types()
            .map(|id| (id, types.active_info(*id)))
    }) {
        let info = info.ok_or(EcsIrClientApplyError::MissingScriptMetadata {
            script_type_id: script_type_id.0,
        })?;
        let field_map = field_map
            .as_ref()
            .ok_or(EcsIrClientApplyError::MissingFieldMap)?;
        let entry = field_map.get_by_id(script_type_id.0).cloned().ok_or(
            EcsIrClientApplyError::MissingScriptFieldMap {
                script_type_id: script_type_id.0,
            },
        )?;
        validate_storage_metadata(script_type_id.0, info, &entry)?;
        let packet_layout_id = field_map
            .script_packet_layout_id(script_type_id.0)
            .map_err(|_| EcsIrClientApplyError::MissingScriptPacketLayout {
                script_type_id: script_type_id.0,
            })?;
        scripts.insert(
            script_type_id.0,
            ScriptMetadata {
                type_name: info.name.clone(),
                packet_layout_id,
                blob_size: info.field_blob_size,
                callback_mask: info.callback_mask,
                required: info.required_components.clone(),
                field_map: entry,
                native_component: None,
            },
        );
    }
    #[cfg(feature = "native-script-replication")]
    if let Some(native) = native.as_ref() {
        for entry in native.registry.iter() {
            let script_type_id = entry.type_id().0;
            let field_map = native
                .field_map
                .get_by_id(script_type_id)
                .expect("compiled native metadata")
                .clone();
            let packet_layout_id = native
                .field_map
                .script_packet_layout_id(script_type_id)
                .map_err(|_| EcsIrClientApplyError::MissingScriptPacketLayout { script_type_id })?;
            scripts.insert(
                script_type_id,
                ScriptMetadata {
                    type_name: entry.name().as_str().to_owned(),
                    packet_layout_id,
                    blob_size: field_map.blob_size as usize,
                    callback_mask: acacia_scripting_core::CallbackMask::NONE,
                    required: Vec::new(),
                    field_map,
                    native_component: entry.component_type_id(),
                },
            );
        }
    }
    let reference_schema = field_map.as_ref().map(|map| map.reference_schema());
    #[cfg(feature = "native-script-replication")]
    let reference_schema = reference_schema.or_else(|| {
        native
            .as_ref()
            .map(|native| native.field_map.reference_schema())
    });
    let reference_schema = reference_schema.ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    Ok(MetadataSnapshot {
        scripts,
        reference_schema,
    })
}

pub(super) fn client_schema_key(
    world: &World,
    catalog: &ScriptReplicationCatalog,
) -> Result<ClientSchemaKey, EcsIrClientApplyError> {
    let active =
        script_registration_revision(world).ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    if active != catalog.registration_revision() {
        return Err(EcsIrClientApplyError::RegistrationRevisionMismatch {
            catalog: catalog.registration_revision(),
            active,
        });
    }
    let field_map_instance_id =
        script_field_map_identity(world).ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    Ok(ClientSchemaKey {
        registration_revision: active,
        schema_digest: catalog.schema().digest(),
        field_map_instance_id,
    })
}

fn validate_storage_metadata(
    script_type_id: u64,
    info: &acacia_scripting_core::script_type_map::ScriptTypeInfo,
    entry: &FieldBlobEntry,
) -> Result<(), EcsIrClientApplyError> {
    let expected = entry.blob_size as usize;
    if info.field_blob_size != expected || entry.default_blob.len() != expected {
        return Err(EcsIrClientApplyError::FixedStorageMetadata { script_type_id });
    }
    Ok(())
}
