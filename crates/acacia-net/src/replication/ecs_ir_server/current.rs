use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
#[cfg(feature = "native-script-replication")]
use acacia_ecs::{ChangeRead, ChangeReader};
use acacia_scripting_core::script_packet::wire::{OwnerKey, OwnerKind};
use acacia_scripting_core::{ManagedScriptStore, ScriptMutationBatch, ScriptTypeId, ScriptTypeMap};

use super::super::ecs_ir_wire::EcsIrScriptKey;
use super::super::entity::{NetworkEntityId, NetworkEntityRegistry, NetworkEntityRegistryDomain};
#[cfg(feature = "native-script-replication")]
use super::super::script::NativeScriptReplication;
use super::super::script::{script_registration_revision, ScriptReplicationCatalog};
use super::errors::EcsIrServerError;
use super::MAX_ECS_IR_SERVER_SCRIPTS;

#[derive(Clone, Copy)]
pub(super) struct RuntimeScriptStorage {
    pub(super) entity: Entity,
    pub(super) attachment_identity: u64,
}

pub(super) struct CurrentScripts {
    pub(super) node_groups: BTreeMap<NetworkEntityId, BTreeSet<NetworkEntityId>>,
    pub(super) group_roots: BTreeMap<NetworkEntityId, NetworkEntityId>,
    pub(super) scripts: BTreeMap<EcsIrScriptKey, RuntimeScriptStorage>,
    pub(super) dependencies: BTreeMap<u64, Vec<u64>>,
    pub(super) local_keys: HashMap<(Entity, u64), EcsIrScriptKey>,
    pub(super) entity_scripts: HashMap<Entity, Vec<EcsIrScriptKey>>,
    #[cfg(feature = "interest")]
    pub(super) network_entities: HashMap<Entity, NetworkEntityId>,
    pub(super) local_entities: BTreeMap<NetworkEntityId, Entity>,
    pub(super) entities: BTreeSet<NetworkEntityId>,
    pub(super) owners: BTreeMap<NetworkEntityId, Option<crate::core::net::ConnectionId>>,
}

pub(super) fn validate_live_required_script_storage(
    runtime_types: &ScriptTypeMap,
    scripts: &ManagedScriptStore,
    attached: &[(Entity, u64, u64)],
) -> Result<(), EcsIrServerError> {
    let mut checked = HashSet::<(Entity, u64)>::new();
    let mut pending = Vec::new();
    for (entity, script_type_id, _) in attached {
        pending.push((*entity, *script_type_id, *script_type_id));
    }

    while let Some((entity, root_script_type_id, script_type_id)) = pending.pop() {
        if !checked.insert((entity, script_type_id)) {
            continue;
        }
        let info = runtime_types
            .active_info(ScriptTypeId(script_type_id))
            .ok_or(EcsIrServerError::MissingRuntimeScript { script_type_id })?;
        for required in &info.required_components {
            runtime_types
                .active_info(*required)
                .ok_or(EcsIrServerError::MissingRuntimeScript {
                    script_type_id: required.0,
                })?;
            if !scripts.contains(entity, *required) {
                return Err(EcsIrServerError::MissingLiveRequiredScript {
                    entity,
                    script_type_id: root_script_type_id,
                    required_type_id: required.0,
                });
            }
            pending.push((entity, root_script_type_id, required.0));
        }
    }
    Ok(())
}

pub(super) fn collect_current_scripts(
    world: &mut World,
    catalog: &ScriptReplicationCatalog,
) -> Result<CurrentScripts, EcsIrServerError> {
    let revision = script_registration_revision(world)
        .ok_or(EcsIrServerError::MissingResource("script registration"))?;
    if revision != catalog.registration_revision() {
        return Err(EcsIrServerError::CatalogRevisionMismatch {
            catalog: catalog.registration_revision(),
            runtime: revision,
        });
    }
    let mut attached = {
        let runtime_types = world.get_resource::<ScriptTypeMap>();
        #[cfg(feature = "native-script-replication")]
        let native = world.get_resource::<NativeScriptReplication>();
        for schema in catalog.records() {
            #[cfg(feature = "native-script-replication")]
            if native.as_ref().is_some_and(|native| {
                native
                    .registry
                    .get(ScriptTypeId(schema.script_type_id().get()))
                    .is_some()
            }) {
                continue;
            }
            let type_id = ScriptTypeId(schema.script_type_id().get());
            let runtime = runtime_types
                .as_ref()
                .and_then(|types| types.active_info(type_id))
                .ok_or(EcsIrServerError::MissingRuntimeScript {
                    script_type_id: type_id.0,
                })?;
            if runtime.field_blob_size != schema.fixed_blob_size() {
                return Err(EcsIrServerError::RuntimeBlobSizeMismatch {
                    script_type_id: type_id.0,
                    expected: schema.fixed_blob_size(),
                    actual: runtime.field_blob_size,
                });
            }
        }
        let scripts = world.get_resource::<ManagedScriptStore>();
        let mut attached = Vec::new();
        for (entity, script_type_id, entry) in scripts.iter().flat_map(|scripts| scripts.iter()) {
            let Some(schema) = catalog.record(script_type_id.0) else {
                continue;
            };
            if entry.fixed_fields().len() != schema.fixed_blob_size() {
                return Err(EcsIrServerError::RuntimeBlobSizeMismatch {
                    script_type_id: script_type_id.0,
                    expected: schema.fixed_blob_size(),
                    actual: entry.fixed_fields().len(),
                });
            }
            attached.push((entity, script_type_id.0, entry.attachment_identity()));
        }
        if let (Some(runtime_types), Some(scripts)) = (runtime_types.as_ref(), scripts.as_ref()) {
            validate_live_required_script_storage(runtime_types, scripts, &attached)?;
        }
        #[cfg(feature = "native-script-replication")]
        if let Some(native) = native.as_ref() {
            let read = world.change_read(&ChangeReader::from_start());
            for entry in native
                .registry
                .iter()
                .filter(|entry| catalog.record(entry.type_id().0).is_some())
            {
                let component = entry.component_type_id().expect("registered native column");
                for change in world.iter_component_changes_by_id(component, read) {
                    let identity = world
                        .component_added_at(change.entity, component)
                        .expect("present native column")
                        .get();
                    attached.push((change.entity, entry.type_id().0, identity));
                }
            }
        }
        attached
    };
    if attached.len() > MAX_ECS_IR_SERVER_SCRIPTS {
        return Err(EcsIrServerError::CurrentScriptLimit {
            actual: attached.len(),
        });
    }

    let dependencies = catalog
        .records()
        .map(|schema| {
            let script_type_id = schema.script_type_id().get();
            (
                script_type_id,
                catalog.replicated_requirements(script_type_id).to_vec(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    attached.sort_unstable_by_key(|(entity, script_type_id, _)| {
        (entity.index(), entity.generation(), *script_type_id)
    });

    let mut replicated_entities = attached
        .iter()
        .map(|(entity, _, _)| *entity)
        .collect::<Vec<_>>();
    let local_groups = super::nodes::collect_groups(world, &mut replicated_entities)?;
    world
        .get_resource_mut::<NetworkEntityRegistry>()
        .ok_or(EcsIrServerError::MissingResource("NetworkEntityRegistry"))?
        .reconcile_domain(
            NetworkEntityRegistryDomain::EcsIr,
            replicated_entities.iter().copied(),
        )?;

    let registry = world
        .get_resource::<NetworkEntityRegistry>()
        .expect("network entity registry was checked above");
    let mut scripts = BTreeMap::new();
    let mut local_keys = HashMap::new();
    let mut entity_scripts = HashMap::<Entity, Vec<EcsIrScriptKey>>::new();
    #[cfg(feature = "interest")]
    let mut network_entities = HashMap::new();
    let mut local_entities = BTreeMap::new();
    let mut entities = BTreeSet::new();
    let mut node_groups = BTreeMap::<NetworkEntityId, BTreeSet<NetworkEntityId>>::new();
    let mut group_roots = BTreeMap::new();
    for entity in replicated_entities {
        let network_entity = registry
            .id_for(entity)
            .ok_or(EcsIrServerError::MissingNetworkIdentity { entity })?;
        #[cfg(feature = "interest")]
        network_entities.insert(entity, network_entity);
        local_entities.insert(network_entity, entity);
        entities.insert(network_entity);
        if let Some(root) = local_groups.get(&entity) {
            let root = registry
                .id_for(*root)
                .ok_or(EcsIrServerError::MissingNetworkIdentity { entity: *root })?;
            node_groups.entry(root).or_default().insert(network_entity);
            group_roots.insert(network_entity, root);
        }
    }
    for (entity, script_type_id, attachment_identity) in attached {
        let network_entity = registry
            .id_for(entity)
            .ok_or(EcsIrServerError::MissingNetworkIdentity { entity })?;
        let key = EcsIrScriptKey::new(network_entity, script_type_id)?;
        if scripts
            .insert(
                key,
                RuntimeScriptStorage {
                    entity,
                    attachment_identity,
                },
            )
            .is_some()
        {
            return Err(EcsIrServerError::DuplicateAttachedScript {
                entity,
                script_type_id,
            });
        }
        local_keys.insert((entity, script_type_id), key);
        entity_scripts.entry(entity).or_default().push(key);
    }
    for keys in entity_scripts.values_mut() {
        keys.sort_unstable();
    }
    let owners = local_entities
        .iter()
        .map(|(id, entity)| {
            (
                *id,
                world
                    .get_component::<crate::authority::NetworkOwner>(*entity)
                    .map(|owner| owner.0),
            )
        })
        .collect();
    Ok(CurrentScripts {
        node_groups,
        group_roots,
        scripts,
        dependencies,
        local_keys,
        entity_scripts,
        #[cfg(feature = "interest")]
        network_entities,
        local_entities,
        entities,
        owners,
    })
}

#[cfg(feature = "native-script-replication")]
pub(super) fn collect_native_dirty_scripts(
    world: &World,
    read: ChangeRead,
    current: &CurrentScripts,
    dirty: &mut BTreeSet<EcsIrScriptKey>,
) {
    let Some(native) = world.get_resource::<NativeScriptReplication>() else {
        return;
    };
    for entry in native.registry.iter() {
        let component = entry.component_type_id().expect("registered native column");
        for change in world.iter_component_changes_by_id(component, read) {
            if let Some(key) = current.local_keys.get(&(change.entity, entry.type_id().0)) {
                dirty.insert(*key);
            }
        }
    }
}

pub(super) fn collect_dirty_scripts(
    mutations: &ScriptMutationBatch,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
) -> Result<BTreeSet<EcsIrScriptKey>, EcsIrServerError> {
    if mutations.full_resync_required {
        return Ok(current.scripts.keys().copied().collect());
    }
    let mut dirty = BTreeSet::new();
    for owner in &mutations.owner_resyncs {
        collect_dirty_owner(owner, catalog, current, &mut dirty)?;
    }
    for mutation in &mutations.fields {
        if mutation.field_id == 0 {
            return Err(EcsIrServerError::ZeroMutationFieldId);
        }
        collect_dirty_owner(&mutation.owner, catalog, current, &mut dirty)?;
    }
    Ok(dirty)
}

fn collect_dirty_owner(
    owner: &OwnerKey,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    dirty: &mut BTreeSet<EcsIrScriptKey>,
) -> Result<(), EcsIrServerError> {
    let entity = entity_from_owner(owner)?;
    match owner.owner_kind {
        OwnerKind::Script => {
            if let Some(key) = current.local_keys.get(&(entity, owner.concrete_type_id)) {
                let runtime = current
                    .scripts
                    .get(key)
                    .expect("local script key references current runtime storage");
                if runtime.attachment_identity != owner.table_owner_id {
                    return Ok(());
                }
                let schema = catalog.record(owner.concrete_type_id).ok_or(
                    EcsIrServerError::MissingCatalogScript {
                        script_type_id: owner.concrete_type_id,
                    },
                )?;
                if owner.layout_id != schema.layout_id().get() {
                    return Err(EcsIrServerError::MutationLayoutMismatch {
                        script_type_id: owner.concrete_type_id,
                        expected: schema.layout_id().get(),
                        actual: owner.layout_id,
                    });
                }
                dirty.insert(*key);
            }
        }
        OwnerKind::Reference => {
            if let Some(keys) = current.entity_scripts.get(&entity) {
                dirty.extend(keys.iter().copied());
            }
        }
    }
    Ok(())
}

fn entity_from_owner(owner: &OwnerKey) -> Result<Entity, EcsIrServerError> {
    let entity = Entity::new(owner.entity_bits as u32, (owner.entity_bits >> 32) as u32);
    if entity.generation() == 0 {
        return Err(EcsIrServerError::InvalidMutationEntity {
            entity_bits: owner.entity_bits,
        });
    }
    Ok(entity)
}
