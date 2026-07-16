use std::collections::{BTreeMap, BTreeSet};

use acacia_core::ComponentTypeId;
use acacia_ecs::World;
use acacia_scripting_core::field_map::{FieldBlobEntry, FieldMapResource};
use acacia_scripting_core::{
    ManagedScriptStore, PendingScriptFields, ScriptReferenceTable, ScriptTypeId, ScriptTypeMap,
};

use super::super::schema::ScriptSchemaDigest;
use super::super::script::ScriptReplicationCatalog;
use super::plan::RemovalPlan;
use super::EcsIrClientApplyError;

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
    pub(super) reference_schema: std::sync::Arc<acacia_scripting_core::ReferenceSchema>,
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
        let mut requirements = BTreeMap::new();
        let mut dependents = BTreeMap::<u64, Vec<u64>>::new();
        let mut indegree = BTreeMap::<u64, usize>::new();
        for script_type_id in metadata.scripts.keys() {
            dependents.insert(*script_type_id, Vec::new());
            indegree.insert(*script_type_id, 0);
        }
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
                dependents
                    .get_mut(required_type_id)
                    .expect("validated required script exists")
                    .push(*script_type_id);
            }
            indegree.insert(*script_type_id, required.len());
            requirements.insert(*script_type_id, required);
        }
        for values in dependents.values_mut() {
            values.sort_unstable();
        }
        let mut ready = indegree
            .iter()
            .filter_map(|(script_type_id, degree)| (*degree == 0).then_some(*script_type_id))
            .collect::<BTreeSet<_>>();
        let mut topological_rank = BTreeMap::new();
        while let Some(script_type_id) = ready.pop_first() {
            let rank = topological_rank.len();
            topological_rank.insert(script_type_id, rank);
            for dependent in &dependents[&script_type_id] {
                let degree = indegree
                    .get_mut(dependent)
                    .expect("compiled dependent exists");
                *degree -= 1;
                if *degree == 0 {
                    ready.insert(*dependent);
                }
            }
        }
        if topological_rank.len() != metadata.scripts.len() {
            let script_type_id = indegree
                .into_iter()
                .find_map(|(script_type_id, degree)| (degree != 0).then_some(script_type_id))
                .expect("a short topological order has a cyclic node");
            return Err(EcsIrClientApplyError::RequiredScriptCycle { script_type_id });
        }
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
}

pub(super) fn validate_cleanup_schema(
    world: &World,
    schema: &CompiledClientSchema,
) -> Result<(), EcsIrClientApplyError> {
    let active_registration = world
        .get_resource::<ScriptTypeMap>()
        .ok_or(EcsIrClientApplyError::MissingScriptTypes)?
        .active_revision();
    let active_field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(EcsIrClientApplyError::MissingFieldMap)?
        .instance_id();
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
    let script_types = world
        .get_resource::<ScriptTypeMap>()
        .ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    if script_types.active_revision() != catalog.registration_revision() {
        return Err(EcsIrClientApplyError::RegistrationRevisionMismatch {
            catalog: catalog.registration_revision(),
            active: script_types.active_revision(),
        });
    }
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    if world.get_resource::<ManagedScriptStore>().is_none() {
        return Err(EcsIrClientApplyError::MissingManagedScriptStore);
    }
    ensure_storage_component::<PendingScriptFields>(world, "PendingScriptFields")?;
    ensure_storage_component::<ScriptReferenceTable>(world, "ScriptReferenceTable")?;
    let mut scripts = BTreeMap::new();
    for script_type_id in script_types.iter_script_types() {
        let info = script_types.active_info(*script_type_id).ok_or(
            EcsIrClientApplyError::MissingScriptMetadata {
                script_type_id: script_type_id.0,
            },
        )?;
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
            },
        );
    }
    Ok(MetadataSnapshot {
        scripts,
        reference_schema: field_map.reference_schema(),
    })
}

pub(super) fn client_schema_key(
    world: &World,
    catalog: &ScriptReplicationCatalog,
) -> Result<ClientSchemaKey, EcsIrClientApplyError> {
    let script_types = world
        .get_resource::<ScriptTypeMap>()
        .ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    let active = script_types.active_revision();
    if active != catalog.registration_revision() {
        return Err(EcsIrClientApplyError::RegistrationRevisionMismatch {
            catalog: catalog.registration_revision(),
            active,
        });
    }
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    Ok(ClientSchemaKey {
        registration_revision: active,
        schema_digest: catalog.schema().digest(),
        field_map_instance_id: field_map.instance_id(),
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
