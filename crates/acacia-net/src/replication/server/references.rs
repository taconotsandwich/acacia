use std::collections::BTreeMap;
use std::num::NonZeroU64;

use acacia_ecs::World;
use acacia_script_fields::field_map::FieldMapResource;
#[cfg(feature = "native-script-replication")]
use acacia_script_host::replication::capture_script_fields;
use {
    acacia_script_fields::{
        DynamicFieldEncoding, DynamicScriptFields, ReferenceId, ReferenceOwnerId, ScriptReferenceTable,
    },
    acacia_scripting_core::{ManagedScriptStore, ScriptTypeId},
};

use super::super::entity::{NetworkEntityId, NetworkEntityRegistry};
#[cfg(feature = "native-script-replication")]
use super::super::script::NativeScriptReplication;
use super::super::script::{
    EncodedScript, ScriptFieldRecord, ScriptFieldStorage, ScriptRecordSchema, ScriptReplicationCatalog,
    extract_script_snapshot,
};
use super::super::script_reference::{
    MAX_NETWORK_REFERENCE_ID, MAX_NETWORK_REFERENCES_PER_ENTITY, NetworkReferenceId, detach_script_reference_fields,
};
use super::super::wire::NetworkScriptKey;
use super::MAX_REPLICATION_SERVER_REFERENCE_IDENTITIES;
use super::current::{CurrentScripts, RuntimeScriptStorage};
use super::errors::ServerReplicationError;
use super::kept::ScriptsUpdate;

#[derive(Default)]
pub(super) struct ServerReferenceIdentities {
    pub(super) entities: BTreeMap<NetworkEntityId, EntityReferenceIdentities>,
    pub(super) total_assignments: usize,
}

impl ServerReferenceIdentities {
    pub(super) fn clear(&mut self) {
        self.entities.clear();
        self.total_assignments = 0;
    }

    /// Drops the identities of the entities that left and of the references
    /// that the changed tables no longer hold.
    pub(super) fn reconcile(&mut self, world: &World, current: &CurrentScripts, update: &ScriptsUpdate) {
        if update.membership {
            self.retain_entities(|entity| current.entities.contains_key(&entity));
        }
        let registry = world.resource::<NetworkEntityRegistry>();
        for entity in &update.reference_tables {
            let Some(identities) = registry.id_for(*entity).and_then(|id| self.entities.get_mut(&id)) else {
                continue;
            };
            match world.get_component::<ScriptReferenceTable>(*entity) {
                Some(table) => {
                    let removed = identities.reconcile_table(&table);
                    self.total_assignments -= removed;
                }
                _ => {
                    let removed = identities.clear_owner();
                    self.total_assignments -= removed;
                }
            }
        }
    }

    pub(super) fn retain_entities(&mut self, present: impl Fn(NetworkEntityId) -> bool) {
        let mut removed = 0usize;
        self.entities.retain(|network_entity, identities| {
            let retained = present(*network_entity);
            if !retained {
                removed += identities.assignments.len();
            }
            retained
        });
        self.total_assignments -= removed;
    }

    pub(super) fn network_id_for(
        &mut self,
        network_entity: NetworkEntityId,
        owner: ReferenceOwnerId,
        source_id: ReferenceId,
    ) -> Result<NetworkReferenceId, ServerReplicationError> {
        let identities = self.entities.entry(network_entity).or_default();
        let removed = identities.select_owner(owner);
        self.total_assignments -= removed;
        let key = (owner, source_id);
        if let Some(network_id) = identities.assignments.get(&key) {
            return Ok(*network_id);
        }
        if identities.assignments.len() >= MAX_NETWORK_REFERENCES_PER_ENTITY {
            return Err(ServerReplicationError::ReferenceIdentityCapacity {
                entity: network_entity,
                limit: MAX_NETWORK_REFERENCES_PER_ENTITY,
            });
        }
        if self.total_assignments >= MAX_REPLICATION_SERVER_REFERENCE_IDENTITIES {
            return Err(ServerReplicationError::AggregateReferenceIdentityLimit {
                limit: MAX_REPLICATION_SERVER_REFERENCE_IDENTITIES,
            });
        }
        let network_id = identities.allocate_network_id(network_entity)?;
        identities.assignments.insert(key, network_id);
        self.total_assignments += 1;
        Ok(network_id)
    }
}

pub(super) struct EntityReferenceIdentities {
    pub(super) active_owner: Option<ReferenceOwnerId>,
    pub(super) next_network_id: Option<NonZeroU64>,
    pub(super) assignments: BTreeMap<(ReferenceOwnerId, ReferenceId), NetworkReferenceId>,
}

impl Default for EntityReferenceIdentities {
    fn default() -> Self {
        Self {
            active_owner: None,
            next_network_id: Some(NonZeroU64::MIN),
            assignments: BTreeMap::new(),
        }
    }
}

impl EntityReferenceIdentities {
    fn allocate_network_id(
        &mut self,
        network_entity: NetworkEntityId,
    ) -> Result<NetworkReferenceId, ServerReplicationError> {
        let raw = self
            .next_network_id
            .ok_or(ServerReplicationError::ReferenceIdentityExhausted { entity: network_entity })?;
        let network_id = NetworkReferenceId::new(raw.get())
            .ok_or(ServerReplicationError::ReferenceIdentityExhausted { entity: network_entity })?;
        self.next_network_id = raw
            .get()
            .checked_add(1)
            .filter(|next| *next <= MAX_NETWORK_REFERENCE_ID)
            .and_then(NonZeroU64::new);
        Ok(network_id)
    }

    fn reconcile_table(&mut self, table: &ScriptReferenceTable) -> usize {
        let owner = table.owner();
        let mut removed = self.select_owner(owner);
        let before = self.assignments.len();
        self.assignments
            .retain(|(entry_owner, source_id), _| *entry_owner == owner && table.get(*source_id).is_some());
        removed += before - self.assignments.len();
        removed
    }

    fn select_owner(&mut self, owner: ReferenceOwnerId) -> usize {
        if self.active_owner != Some(owner) {
            let removed = self.assignments.len();
            self.assignments.clear();
            self.active_owner = Some(owner);
            removed
        } else {
            0
        }
    }

    fn clear_owner(&mut self) -> usize {
        let removed = self.assignments.len();
        self.assignments.clear();
        self.active_owner = None;
        removed
    }
}

pub(super) fn materialize_script_snapshot(
    world: &World,
    catalog: &ScriptReplicationCatalog,
    key: NetworkScriptKey,
    runtime: RuntimeScriptStorage,
    reference_identities: &mut ServerReferenceIdentities,
) -> Result<EncodedScript, ServerReplicationError> {
    let schema = catalog
        .record(key.script_type_id())
        .ok_or(ServerReplicationError::MissingCatalogScript {
            script_type_id: key.script_type_id(),
        })?;
    let scripts = world.get_resource::<ManagedScriptStore>();
    #[cfg(feature = "native-script-replication")]
    let native = world.get_resource::<NativeScriptReplication>();
    #[cfg(feature = "native-script-replication")]
    let native_snapshot = native
        .as_ref()
        .and_then(|native| {
            native
                .registry
                .get(ScriptTypeId::from_raw_unchecked(key.script_type_id()))
                .map(|entry| {
                    let metadata = native
                        .field_map
                        .get_by_id(key.script_type_id())
                        .expect("compiled native metadata");
                    capture_script_fields(world, runtime.entity, entry, metadata)
                })
        })
        .transpose()
        .map_err(|error| ServerReplicationError::NativeStorage(error.to_string()))?
        .map(|snapshot| (snapshot.fixed, snapshot.dynamic));
    #[cfg(not(feature = "native-script-replication"))]
    let native_snapshot: Option<(Vec<u8>, DynamicScriptFields)> = None;
    let (fixed_fields, dynamic_fields) = if let Some((fixed, dynamic)) = native_snapshot.as_ref() {
        (fixed.as_slice(), Some(dynamic))
    } else {
        let scripts = scripts
            .as_ref()
            .ok_or(ServerReplicationError::MissingResource("ManagedScriptStore"))?;
        let entry = scripts
            .get(runtime.entity, ScriptTypeId::from_raw_unchecked(key.script_type_id()))
            .ok_or(ServerReplicationError::MissingManagedScript {
                entity: runtime.entity,
                script_type_id: key.script_type_id(),
            })?;
        (entry.fixed_fields(), scripts.dynamic_fields(runtime.entity))
    };
    if fixed_fields.len() != schema.fixed_blob_size() {
        return Err(ServerReplicationError::RuntimeBlobSizeMismatch {
            script_type_id: key.script_type_id(),
            expected: schema.fixed_blob_size(),
            actual: fixed_fields.len(),
        });
    }
    let needs_fixed = schema
        .fields()
        .iter()
        .any(|field| field.storage() == ScriptFieldStorage::Fixed);
    let fixed_blob = needs_fixed.then_some(fixed_fields);
    let reference_fields = collect_reference_field_records(schema, fixed_blob, dynamic_fields, key.script_type_id())?;
    let detached = if reference_fields.is_empty() {
        None
    } else {
        let reference_schema = world
            .get_resource::<FieldMapResource>()
            .ok_or(ServerReplicationError::MissingResource("FieldMapResource"))?
            .reference_schema();
        let mut identity_error = None;
        let mut detach = |table: &ScriptReferenceTable| {
            detach_script_reference_fields(
                schema,
                &reference_fields,
                reference_schema.as_ref(),
                table,
                |source_id| match reference_identities.network_id_for(key.entity(), table.owner(), source_id) {
                    Ok(network_id) => Some(network_id),
                    Err(error) => {
                        identity_error = Some(error);
                        None
                    }
                },
            )
        };
        let result = match world.get_component::<ScriptReferenceTable>(runtime.entity) {
            Some(table) => detach(&table),
            None => {
                let empty_table = ScriptReferenceTable::new(reference_schema.clone());
                detach(&empty_table)
            }
        };
        if let Some(error) = identity_error {
            return Err(error);
        }
        Some(result?)
    };
    let snapshot = extract_script_snapshot(
        catalog,
        key.entity(),
        key.script_type_id(),
        fixed_blob,
        dynamic_fields,
        detached,
    )?;
    Ok(EncodedScript::encode(catalog, &snapshot)?)
}

fn collect_reference_field_records(
    schema: &ScriptRecordSchema,
    fixed_blob: Option<&[u8]>,
    dynamic_fields: Option<&DynamicScriptFields>,
    script_type_id: u64,
) -> Result<Vec<ScriptFieldRecord>, ServerReplicationError> {
    let mut records = Vec::new();
    for field in schema
        .fields()
        .iter()
        .filter(|field| field.contains_reference_ordinals())
    {
        let bytes = match field.storage() {
            ScriptFieldStorage::Fixed => {
                let blob = fixed_blob.ok_or(ServerReplicationError::MissingFixedStorage { script_type_id })?;
                let offset = field.fixed_offset().expect("fixed field offset");
                let size = field.fixed_size().expect("fixed field size");
                blob[offset..offset + size].to_vec()
            }
            ScriptFieldStorage::Dynamic => {
                let storage = dynamic_fields.ok_or(ServerReplicationError::MissingDynamicStorage { script_type_id })?;
                let metadata = field.dynamic_entry().expect("dynamic field metadata");
                let value = storage.get(script_type_id, &metadata.name).ok_or_else(|| {
                    ServerReplicationError::MissingDynamicField {
                        script_type_id,
                        field_name: metadata.name.clone(),
                    }
                })?;
                if value.encoding != DynamicFieldEncoding::Binary {
                    return Err(ServerReplicationError::NonCanonicalDynamicEncoding {
                        script_type_id,
                        field_name: metadata.name.clone(),
                    });
                }
                value.bytes.clone()
            }
        };
        records.push(ScriptFieldRecord::try_new(
            field.field_id().get(),
            field.storage(),
            field.policy(),
            bytes,
        )?);
    }
    Ok(records)
}
