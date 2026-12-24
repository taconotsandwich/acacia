use std::collections::{BTreeMap, BTreeSet, HashSet};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Borrow, ChangeRead, ChangeReader, World};
use acacia_script_fields::ScriptReferenceTable;
use acacia_scripting_core::{ManagedScriptStore, ScriptTypeId, ScriptTypeMap};

use crate::authority::NetworkOwner;
use crate::core::net::ConnectionId;

use super::super::entity::{NetworkEntityId, NetworkEntityRegistry};
#[cfg(feature = "native-script-replication")]
use super::super::script::NativeScriptReplication;
use super::super::script::{ScriptReplicationCatalog, script_registration_revision};
use super::super::wire::NetworkScriptKey;
use super::MAX_REPLICATION_SERVER_SCRIPTS;
use super::columns::FollowedColumn;
use super::current::{CurrentEntity, CurrentScripts, RuntimeScriptStorage};
use super::errors::ServerReplicationError;
use super::membership::ServerEmitWork;
use super::nodes::NodeInstances;
use super::ordering::validate_script_dependencies;
use super::roles::NodeRoles;

/// A script of the world, by its type.
type Attachment = (u64, RuntimeScriptStorage);

/// [`CurrentScripts`], and how far each source of it was read.
///
/// An update reads what changed since the one before it, so the first one reads
/// everything. One that fails leaves the state half done: whoever gets the
/// error drops the state, and the next emit starts a new one.
pub(super) struct KeptScripts {
    pub(super) current: CurrentScripts,
    changes: ChangeReader,
    /// The state of the registry after the last update.
    registry: Option<(u64, u64)>,
    /// The state of the managed store that was compared last.
    managed: Option<(u64, u64)>,
    /// The columns of the native script types.
    native: BTreeMap<u64, FollowedColumn>,
    roles: NodeRoles,
    instances: NodeInstances,
    owners: FollowedColumn,
    references: FollowedColumn,
}

/// What an update found.
pub(super) struct ScriptsUpdate {
    /// Whether there are other entities, scripts or node instances than before.
    pub(super) membership: bool,
    /// The entities whose reference table may have been added, written or removed.
    pub(super) reference_tables: Vec<Entity>,
}

#[derive(Default)]
struct ScriptChanges {
    /// The scripts that are new or were attached again.
    attached: Vec<Attachment>,
    removed: Vec<(Entity, u64)>,
}

impl KeptScripts {
    pub(super) fn new(world: &World, catalog: &ScriptReplicationCatalog) -> Result<Self, ServerReplicationError> {
        let dependencies = catalog
            .records()
            .map(|schema| {
                let script_type_id = schema.script_type_id().get();
                (script_type_id, catalog.replicated_requirements(script_type_id).to_vec())
            })
            .collect();
        Ok(Self {
            current: CurrentScripts::new(dependencies)?,
            changes: ChangeReader::from_start(),
            registry: None,
            managed: None,
            native: native_columns(world, catalog),
            roles: NodeRoles::new(),
            instances: NodeInstances::new(),
            owners: FollowedColumn::new(ComponentTypeId::of::<NetworkOwner>()),
            references: FollowedColumn::new(ComponentTypeId::of::<ScriptReferenceTable>()),
        })
    }

    /// Whether `registry` still has the entities that the last update gave it.
    pub(super) fn follows(&self, registry: &NetworkEntityRegistry) -> bool {
        self.registry == Some(registry.state())
    }

    /// Makes the state equal to the world.
    pub(super) fn update(
        &mut self,
        world: &mut World,
        catalog: &ScriptReplicationCatalog,
        work: &mut ServerEmitWork,
    ) -> Result<ScriptsUpdate, ServerReplicationError> {
        self.check_runtime_types(world, catalog)?;
        let first = self.registry.is_none();
        let read = world.change_read(&self.changes);
        let moved = self.roles.follow(world, read, work);
        let scripts = self.follow_scripts(world, catalog, &moved, read, work)?;
        work.script_changes += scripts.attached.len() + scripts.removed.len();
        let membership = self.apply_scripts(world, scripts, &moved, read, work)?;
        self.follow_owners(world, read, work);
        let mut reference_tables = self.references.follow(world, read, true, work);
        if first {
            // The reference identities can be older than this state, so any
            // entity can have lost its table since they were read.
            reference_tables = self.current.entities.values().map(|current| current.entity).collect();
        }
        self.changes.commit(read);
        Ok(ScriptsUpdate {
            membership,
            reference_tables,
        })
    }

    fn check_runtime_types(
        &self,
        world: &World,
        catalog: &ScriptReplicationCatalog,
    ) -> Result<(), ServerReplicationError> {
        let revision = script_registration_revision(world)
            .ok_or(ServerReplicationError::MissingResource("script registration"))?;
        if revision != catalog.registration_revision() {
            return Err(ServerReplicationError::CatalogRevisionMismatch {
                catalog: catalog.registration_revision(),
                runtime: revision,
            });
        }
        let runtime_types = world.get_resource::<ScriptTypeMap>();
        for schema in catalog.records() {
            let script_type_id = schema.script_type_id().get();
            if self.native.contains_key(&script_type_id) {
                continue;
            }
            let runtime = runtime_types
                .as_ref()
                .and_then(|types| types.active_info(ScriptTypeId::from_raw_unchecked(script_type_id)))
                .ok_or(ServerReplicationError::MissingRuntimeScript { script_type_id })?;
            if runtime.field_blob_size != schema.fixed_blob_size() {
                return Err(ServerReplicationError::RuntimeBlobSizeMismatch {
                    script_type_id,
                    expected: schema.fixed_blob_size(),
                    actual: runtime.field_blob_size,
                });
            }
        }
        Ok(())
    }

    /// The scripts that changed. Those of a node that is limited to one role
    /// count as removed, so they also change with the nodes in `moved`, which
    /// became limited or are not any more.
    fn follow_scripts(
        &mut self,
        world: &World,
        catalog: &ScriptReplicationCatalog,
        moved: &HashSet<Entity>,
        read: ChangeRead,
        work: &mut ServerEmitWork,
    ) -> Result<ScriptChanges, ServerReplicationError> {
        let mut changes = ScriptChanges::default();
        let store = world.get_resource::<ManagedScriptStore>();
        let managed = store.as_ref().map(|store| {
            let revisions = store.revisions();
            (revisions.instance(), revisions.topology())
        });
        // The store tells that its attachments changed, but not which of them.
        if self.managed != managed || !moved.is_empty() {
            self.managed = managed;
            self.compare_managed(world, catalog, store.as_deref(), &mut changes, work)?;
        }
        let ids = identities(world)?;
        for (script_type_id, column) in &mut self.native {
            let mut touched = column.follow(world, read, false, work);
            touched.retain(|entity| !moved.contains(entity));
            for entity in touched.into_iter().chain(moved.iter().copied()) {
                let added = world.component_added_at(entity, column.component());
                match added.filter(|_| !self.roles.is_limited(entity)) {
                    Some(added) => {
                        let runtime = RuntimeScriptStorage {
                            entity,
                            attachment_identity: added.value(),
                            insertion: added.value(),
                        };
                        changes.attached.push((*script_type_id, runtime));
                    }
                    None if self.current.script_on(&ids, entity, *script_type_id).is_some() => {
                        changes.removed.push((entity, *script_type_id));
                    }
                    None => {}
                }
            }
        }
        Ok(changes)
    }

    fn compare_managed(
        &self,
        world: &World,
        catalog: &ScriptReplicationCatalog,
        store: Option<&ManagedScriptStore>,
        changes: &mut ScriptChanges,
        work: &mut ServerEmitWork,
    ) -> Result<(), ServerReplicationError> {
        let mut found = Vec::new();
        for (entity, script_type_id, entry) in store.into_iter().flat_map(|store| store.iter()) {
            let script_type_id = script_type_id.value();
            let Some(schema) = catalog.record(script_type_id) else {
                continue;
            };
            if self.roles.is_limited(entity) {
                continue;
            }
            if self.native.contains_key(&script_type_id) {
                return Err(ServerReplicationError::DuplicateAttachedScript { entity, script_type_id });
            }
            if entry.fixed_fields().len() != schema.fixed_blob_size() {
                return Err(ServerReplicationError::RuntimeBlobSizeMismatch {
                    script_type_id,
                    expected: schema.fixed_blob_size(),
                    actual: entry.fixed_fields().len(),
                });
            }
            let runtime = RuntimeScriptStorage {
                entity,
                attachment_identity: entry.attachment_identity(),
                insertion: entry.insertion_sequence(),
            };
            found.push((script_type_id, runtime));
        }
        if let (Some(runtime_types), Some(store)) = (world.get_resource::<ScriptTypeMap>(), store) {
            validate_live_required_script_storage(&runtime_types, store, &found)?;
        }
        work.managed_scripts_compared += found.len();

        for (key, runtime) in &self.current.scripts {
            let script_type_id = key.script_type_id();
            let attached = !self.roles.is_limited(runtime.entity)
                && store.is_some_and(|store| {
                    store.contains(runtime.entity, ScriptTypeId::from_raw_unchecked(script_type_id))
                });
            if !attached && !self.native.contains_key(&script_type_id) {
                changes.removed.push((runtime.entity, script_type_id));
            }
        }
        let ids = identities(world)?;
        changes
            .attached
            .extend(found.into_iter().filter(|(script_type_id, runtime)| {
                self.current
                    .script_on(&ids, runtime.entity, *script_type_id)
                    .is_none_or(|(_, kept)| kept != *runtime)
            }));
        Ok(())
    }

    /// Applies the changed scripts and node instances and the nodes in `moved`,
    /// whose role changed, and lets the entities that they make or no longer
    /// make replicated join or leave. Returns whether there are other members
    /// than before.
    fn apply_scripts(
        &mut self,
        world: &mut World,
        changes: ScriptChanges,
        moved: &HashSet<Entity>,
        read: ChangeRead,
        work: &mut ServerEmitWork,
    ) -> Result<bool, ServerReplicationError> {
        let first = self.registry.is_none();
        let mut membership = first || !changes.removed.is_empty();
        let ids = identities(world)?;
        let mut touched = moved.iter().copied().collect::<BTreeSet<_>>();
        for (entity, script_type_id) in changes.removed {
            let key = NetworkScriptKey::new(id_of(&ids, entity)?, script_type_id)?;
            self.current.scripts.remove(&key);
            self.current.unsent_scripts.remove(&key);
            touched.insert(entity);
        }
        let attached = changes
            .attached
            .iter()
            .map(|(_, runtime)| runtime.entity)
            .collect::<HashSet<_>>();
        touched.extend(&attached);
        let current = &self.current;
        let has_script = |entity: Entity| {
            attached.contains(&entity)
                || ids
                    .id_for(entity)
                    .is_some_and(|id| current.scripts_of(id).next().is_some())
        };

        let mut roots = self.instances.follow(world, read, work);
        roots.extend(touched.iter().filter_map(|entity| self.instances.root_of(*entity)));
        let mut replicated_roots = HashSet::new();
        let mut old_groups = BTreeMap::new();
        for root in &roots {
            if self.instances.is_replicated(world, *root, has_script)? {
                replicated_roots.insert(*root);
            }
            touched.extend(self.instances.members(*root));
            if let Some(members) = current.node_groups.get(root) {
                touched.extend(members.iter().map(|member| current.entities[member].entity));
                old_groups.insert(*root, members.clone());
            }
        }
        let mut joined = Vec::new();
        let mut left = Vec::new();
        for entity in &touched {
            let in_replicated = |root| replicated_roots.contains(&root);
            let replicated = !self.roles.is_limited(*entity)
                && (has_script(*entity) || self.instances.root_of(*entity).is_some_and(in_replicated));
            let kept = ids.id_for(*entity).filter(|id| current.entities.contains_key(id));
            match kept {
                None if replicated => joined.push(*entity),
                Some(id) if !replicated => left.push((*entity, id)),
                _ => {}
            }
        }
        membership |= !joined.is_empty() || !left.is_empty();
        drop(ids);

        for root in old_groups.keys() {
            self.current.node_groups.remove(root);
        }
        for member in old_groups.values().flatten() {
            self.current
                .entities
                .get_mut(member)
                .expect("a member is replicated")
                .group = None;
        }
        for (_, id) in &left {
            self.current.entities.remove(id);
            self.current.unsent_owners.remove(id);
        }
        let mut ids = world
            .get_resource_mut::<NetworkEntityRegistry>()
            .expect("the registry was read above");
        if first {
            ids.reconcile(joined.iter().copied())?;
        } else {
            let left = left.iter().map(|(entity, _)| *entity).collect::<Vec<_>>();
            ids.update(joined.clone(), &left)?;
        }
        self.registry = Some(ids.state());

        let ids = identities(world)?;
        for entity in joined {
            let id = id_of(&ids, entity)?;
            let joined = CurrentEntity {
                entity,
                owner: owner_of(world, entity),
                group: None,
            };
            self.current.entities.insert(id, joined);
            self.current.unsent_owners.insert(id);
        }
        for (script_type_id, runtime) in changes.attached {
            let key = NetworkScriptKey::new(id_of(&ids, runtime.entity)?, script_type_id)?;
            membership |= self.current.scripts.insert(key, runtime).is_none();
            self.current.unsent_scripts.insert(key);
        }
        if self.current.scripts.len() > MAX_REPLICATION_SERVER_SCRIPTS {
            return Err(ServerReplicationError::CurrentScriptLimit {
                actual: self.current.scripts.len(),
            });
        }
        let mut groups = BTreeMap::new();
        for root in replicated_roots {
            let members = self
                .instances
                .members(root)
                .filter(|member| !self.roles.is_limited(*member))
                .map(|member| id_of(&ids, member))
                .collect::<Result<BTreeSet<_>, _>>()?;
            for member in &members {
                self.current
                    .entities
                    .get_mut(member)
                    .expect("a member is replicated")
                    .group = Some(root);
            }
            groups.insert(root, members);
        }
        membership |= groups != old_groups;
        self.current.node_groups.append(&mut groups);
        let changed = touched
            .iter()
            .filter_map(|entity| ids.id_for(*entity))
            .collect::<BTreeSet<_>>();
        validate_script_dependencies(&self.current, changed)?;
        Ok(membership)
    }

    fn follow_owners(&mut self, world: &World, read: ChangeRead, work: &mut ServerEmitWork) {
        let ids = world.resource::<NetworkEntityRegistry>();
        for entity in self.owners.follow(world, read, true, work) {
            let Some(id) = ids.id_for(entity) else {
                continue;
            };
            let owner = owner_of(world, entity);
            let kept = self
                .current
                .entities
                .get_mut(&id)
                .expect("an entity with an id is replicated");
            if kept.owner != owner {
                kept.owner = owner;
                self.current.unsent_owners.insert(id);
            }
        }
    }
}

fn native_columns(world: &World, catalog: &ScriptReplicationCatalog) -> BTreeMap<u64, FollowedColumn> {
    #[cfg(feature = "native-script-replication")]
    if let Some(native) = world.get_resource::<NativeScriptReplication>() {
        return native
            .registry
            .iter()
            .filter(|entry| catalog.record(entry.type_id().value()).is_some())
            .map(|entry| {
                let component = entry.component_type_id().expect("registered native column");
                (entry.type_id().value(), FollowedColumn::new(component))
            })
            .collect();
    }
    #[cfg(not(feature = "native-script-replication"))]
    let _ = (world, catalog);
    BTreeMap::new()
}

fn identities(world: &World) -> Result<Borrow<'_, NetworkEntityRegistry>, ServerReplicationError> {
    world
        .get_resource::<NetworkEntityRegistry>()
        .ok_or(ServerReplicationError::MissingResource("NetworkEntityRegistry"))
}

fn id_of(ids: &NetworkEntityRegistry, entity: Entity) -> Result<NetworkEntityId, ServerReplicationError> {
    ids.id_for(entity)
        .ok_or(ServerReplicationError::MissingNetworkIdentity { entity })
}

fn owner_of(world: &World, entity: Entity) -> Option<ConnectionId> {
    world.get_component::<NetworkOwner>(entity).map(|owner| owner.0)
}

pub(super) fn validate_live_required_script_storage(
    runtime_types: &ScriptTypeMap,
    scripts: &ManagedScriptStore,
    attached: &[Attachment],
) -> Result<(), ServerReplicationError> {
    let mut checked = HashSet::<(Entity, u64)>::new();
    let mut pending = Vec::new();
    for (script_type_id, runtime) in attached {
        pending.push((runtime.entity, *script_type_id, *script_type_id));
    }

    while let Some((entity, root_script_type_id, script_type_id)) = pending.pop() {
        if !checked.insert((entity, script_type_id)) {
            continue;
        }
        let info = runtime_types
            .active_info(ScriptTypeId::from_raw_unchecked(script_type_id))
            .ok_or(ServerReplicationError::MissingRuntimeScript { script_type_id })?;
        for required in &info.required_components {
            runtime_types
                .active_info(*required)
                .ok_or(ServerReplicationError::MissingRuntimeScript {
                    script_type_id: required.value(),
                })?;
            if !scripts.contains(entity, *required) {
                return Err(ServerReplicationError::MissingLiveRequiredScript {
                    entity,
                    script_type_id: root_script_type_id,
                    required_type_id: required.value(),
                });
            }
            pending.push((entity, root_script_type_id, required.value()));
        }
    }
    Ok(())
}
