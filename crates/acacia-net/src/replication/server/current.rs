use acacia_core::engine::EntityBits;
use std::collections::{BTreeMap, BTreeSet};

use acacia_core::Entity;
#[cfg(feature = "native-script-replication")]
use acacia_ecs::{ChangeRead, World};
use acacia_scripting_core::ScriptMutationBatch;
use acacia_scripting_core::script_packet::wire::{OwnerKey, OwnerKind};

use crate::core::net::ConnectionId;

use super::super::entity::{NetworkEntityId, NetworkEntityRegistry};
#[cfg(feature = "native-script-replication")]
use super::super::script::NativeScriptReplication;
use super::super::script::ScriptReplicationCatalog;
use super::super::wire::NetworkScriptKey;
use super::errors::ServerReplicationError;
use super::ordering::rank_script_types;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RuntimeScriptStorage {
    pub(super) entity: Entity,
    /// Another one means another script object. It can have taken over the
    /// values that were there.
    pub(super) attachment_identity: u64,
    /// Another one means that the script was removed and attached again.
    pub(super) insertion: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct CurrentEntity {
    pub(super) entity: Entity,
    pub(super) owner: Option<ConnectionId>,
    /// The root of the node instance that the entity is replicated with. The
    /// nodes of an instance can outlive it.
    pub(super) group: Option<Entity>,
}

/// The replicated entities of the world and their scripts.
#[derive(Default)]
pub(super) struct CurrentScripts {
    pub(super) entities: BTreeMap<NetworkEntityId, CurrentEntity>,
    pub(super) scripts: BTreeMap<NetworkScriptKey, RuntimeScriptStorage>,
    /// The members of each replicated node instance by its root. The root is one
    /// of them while it is alive, unless only one role has it.
    pub(super) node_groups: BTreeMap<Entity, BTreeSet<NetworkEntityId>>,
    /// The replicated types that each script type requires.
    pub(super) dependencies: BTreeMap<u64, Vec<u64>>,
    type_ranks: BTreeMap<u64, usize>,
    /// The entities whose owner a ready client may not have yet.
    pub(super) unsent_owners: BTreeSet<NetworkEntityId>,
    /// The scripts that a ready client may not have, or may have from before
    /// they were removed and attached again.
    pub(super) unsent_scripts: BTreeSet<NetworkScriptKey>,
}

impl CurrentScripts {
    pub(super) fn new(dependencies: BTreeMap<u64, Vec<u64>>) -> Result<Self, ServerReplicationError> {
        Ok(Self {
            type_ranks: rank_script_types(&dependencies)?,
            dependencies,
            ..Self::default()
        })
    }

    /// Orders scripts by entity, and those of one entity so that each comes
    /// after the scripts it requires.
    pub(super) fn rank(&self, key: NetworkScriptKey) -> (NetworkEntityId, usize) {
        (key.entity(), self.type_ranks[&key.script_type_id()])
    }

    pub(super) fn scripts_of(
        &self,
        entity: NetworkEntityId,
    ) -> impl Iterator<Item = (NetworkScriptKey, RuntimeScriptStorage)> + '_ {
        self.scripts
            .range(NetworkScriptKey::all_of(entity))
            .map(|(key, runtime)| (*key, *runtime))
    }

    /// The root of the entities that `entity` is spawned with. A node that
    /// outlived the root of its instance is spawned alone.
    pub(super) fn spawn_root(&self, registry: &NetworkEntityRegistry, entity: NetworkEntityId) -> NetworkEntityId {
        self.entities[&entity]
            .group
            .and_then(|root| registry.id_for(root))
            .unwrap_or(entity)
    }

    /// The script of a type that `entity` has.
    pub(super) fn script_on(
        &self,
        registry: &NetworkEntityRegistry,
        entity: Entity,
        script_type_id: u64,
    ) -> Option<(NetworkScriptKey, RuntimeScriptStorage)> {
        let key = NetworkScriptKey::new(registry.id_for(entity)?, script_type_id).ok()?;
        self.scripts.get(&key).map(|runtime| (key, *runtime))
    }
}

#[cfg(feature = "native-script-replication")]
pub(super) fn collect_native_dirty_scripts(
    world: &World,
    read: ChangeRead,
    registry: &NetworkEntityRegistry,
    current: &CurrentScripts,
    dirty: &mut BTreeSet<NetworkScriptKey>,
) {
    let Some(native) = world.get_resource::<NativeScriptReplication>() else {
        return;
    };
    for entry in native.registry.iter() {
        let component = entry.component_type_id().expect("registered native column");
        let changed = world
            .iter_component_changes_by_id(component, read)
            .filter_map(|change| current.script_on(registry, change.entity, entry.type_id().value()));
        // A set built whole costs far less than one insert for each script.
        dirty.append(&mut changed.map(|(key, _)| key).collect());
    }
}

pub(super) fn collect_dirty_scripts(
    mutations: &ScriptMutationBatch,
    catalog: &ScriptReplicationCatalog,
    registry: &NetworkEntityRegistry,
    current: &CurrentScripts,
) -> Result<BTreeSet<NetworkScriptKey>, ServerReplicationError> {
    if mutations.full_resync_required {
        return Ok(current.scripts.keys().copied().collect());
    }
    let mut dirty = BTreeSet::new();
    for owner in &mutations.owner_resyncs {
        collect_dirty_owner(owner, catalog, registry, current, &mut dirty)?;
    }
    for mutation in &mutations.fields {
        if mutation.field_id == 0 {
            return Err(ServerReplicationError::ZeroMutationFieldId);
        }
        collect_dirty_owner(&mutation.owner, catalog, registry, current, &mut dirty)?;
    }
    Ok(dirty)
}

fn collect_dirty_owner(
    owner: &OwnerKey,
    catalog: &ScriptReplicationCatalog,
    registry: &NetworkEntityRegistry,
    current: &CurrentScripts,
    dirty: &mut BTreeSet<NetworkScriptKey>,
) -> Result<(), ServerReplicationError> {
    let entity = entity_from_owner(owner)?;
    match owner.owner_kind {
        OwnerKind::Script => {
            if let Some((key, runtime)) = current.script_on(registry, entity, owner.concrete_type_id) {
                if runtime.attachment_identity != owner.table_owner_id {
                    return Ok(());
                }
                let schema =
                    catalog
                        .record(owner.concrete_type_id)
                        .ok_or(ServerReplicationError::MissingCatalogScript {
                            script_type_id: owner.concrete_type_id,
                        })?;
                if owner.layout_id != schema.layout_id().get() {
                    return Err(ServerReplicationError::MutationLayoutMismatch {
                        script_type_id: owner.concrete_type_id,
                        expected: schema.layout_id().get(),
                        actual: owner.layout_id,
                    });
                }
                dirty.insert(key);
            }
        }
        OwnerKind::Reference => {
            if let Some(id) = registry.id_for(entity) {
                dirty.extend(current.scripts_of(id).map(|(key, _)| key));
            }
        }
    }
    Ok(())
}

fn entity_from_owner(owner: &OwnerKey) -> Result<Entity, ServerReplicationError> {
    let entity = Entity::new(owner.entity_bits as u32, (owner.entity_bits >> 32) as u32);
    if entity.generation() == 0 {
        return Err(ServerReplicationError::InvalidMutationEntity {
            entity_bits: owner.entity_bits,
        });
    }
    Ok(entity)
}
