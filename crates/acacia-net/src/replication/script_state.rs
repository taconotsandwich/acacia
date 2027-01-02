use acacia_core::engine::EntityBits;
use acacia_ecs::{Entity, World};
use {
    acacia_script_fields::{
        DynamicScriptFields, ScriptFieldSnapshot,
        field_map::{FieldBlobEntry, FieldMapResource, element_fixed_size},
    },
    acacia_scripting_core::{ManagedScriptStore, ScriptStorageMutation, ScriptTypeId, script_packet::wire::OwnerKey},
};

#[derive(Clone)]
pub(crate) struct ScriptState {
    entity: Entity,
    metadata: FieldBlobEntry,
    owner: OwnerKey,
    fields: ScriptFieldSnapshot,
    storage_identity: u64,
}

mod interpolation;
pub(crate) use interpolation::interpolate_fields;

/// Scripts with the same identity lay out their fields alike.
pub(crate) fn schema_identity(metadata: &FieldBlobEntry) -> (u64, u64) {
    (metadata.layout_fingerprint, metadata.network_schema_id)
}

impl ScriptState {
    pub(crate) fn storage_identity(&self) -> u64 {
        self.storage_identity
    }

    pub(crate) fn schema_identity(&self) -> (u64, u64) {
        schema_identity(&self.metadata)
    }

    pub(crate) fn capture(world: &World, entity: Entity, script: u64) -> Result<Self, String> {
        #[cfg(feature = "native-script-replication")]
        if let Some(native) = world.get_resource::<crate::replication::script::NativeScriptReplication>()
            && let Some(entry) = native.registry.get(ScriptTypeId::from_raw_unchecked(script))
        {
            let metadata = native
                .field_map
                .get_by_id(script)
                .ok_or("missing native field metadata")?;
            let component = entry.component_type_id().ok_or("missing native script column")?;
            let attachment = world
                .component_added_at(entity, component)
                .ok_or("script is detached")?
                .value();
            let owner = OwnerKey::script(
                ((entity.generation() as u64) << 32) | u64::from(entity.index()),
                script,
                native
                    .field_map
                    .script_packet_layout_id(script)
                    .map_err(|error| error.to_string())?,
                attachment,
            )
            .map_err(|_| "invalid script storage owner")?;
            return Ok(Self {
                entity,
                owner,
                storage_identity: attachment,
                metadata: metadata.clone(),
                fields: acacia_script_host::replication::capture_script_fields(world, entity, entry, metadata)
                    .map_err(|error| error.to_string())?,
            });
        }
        let map = world
            .get_resource::<FieldMapResource>()
            .ok_or("missing managed field metadata")?;
        let metadata = map.get_by_id(script).ok_or("missing managed script metadata")?;
        let store = world
            .get_resource::<ManagedScriptStore>()
            .ok_or("missing managed script storage")?;
        let entry = store
            .get(entity, ScriptTypeId::from_raw_unchecked(script))
            .ok_or("script is detached")?;
        let owner = OwnerKey::script(
            ((entity.generation() as u64) << 32) | u64::from(entity.index()),
            script,
            map.script_packet_layout_id(script).map_err(|error| error.to_string())?,
            if entry.attachment_identity() == 0 {
                entry.insertion_sequence()
            } else {
                entry.attachment_identity()
            },
        )
        .map_err(|_| "invalid script storage owner")?;
        let mut dynamic = DynamicScriptFields::default();
        if let Some(source) = store.dynamic_fields(entity) {
            for (name, value) in source.iter_script(script) {
                dynamic.set(script, name.to_owned(), value.clone());
            }
        }
        Ok(Self {
            entity,
            owner,
            storage_identity: entry.insertion_sequence(),
            metadata: metadata.clone(),
            fields: ScriptFieldSnapshot {
                fixed: entry.fixed_fields().to_vec(),
                dynamic,
            },
        })
    }

    pub(crate) fn bounded(&self) -> bool {
        self.fields.fixed.len()
            + self
                .fields
                .dynamic
                .iter_script(self.metadata.type_id)
                .map(|(_, field)| field.bytes.len())
                .sum::<usize>()
            <= crate::rpc::MAX_SCRIPT_RPC_PAYLOAD_BYTES
    }

    pub(crate) fn has_predicted_fields(&self) -> bool {
        self.metadata.fields.iter().any(|field| field.replication.predict)
            || self
                .metadata
                .dynamic_fields
                .iter()
                .any(|field| field.replication.predict)
    }

    pub(crate) fn keep_predicted(&mut self, after: &Self) -> Result<(), String> {
        if self.metadata != after.metadata
            || self.owner != after.owner
            || self.storage_identity != after.storage_identity
        {
            return Err("script storage changed during callback".into());
        }
        after.write_predicted(&mut self.fields.fixed, &mut self.fields.dynamic)
    }

    /// Writes the predicted fields into the storage of a script of the same schema.
    pub(crate) fn write_predicted(&self, fixed: &mut [u8], dynamic: &mut DynamicScriptFields) -> Result<(), String> {
        for field in &self.metadata.fields {
            if !field.replication.predict {
                continue;
            }
            let start = field.ecs_offset as usize;
            let end = start + element_fixed_size(field.type_tag).ok_or("invalid predicted field")?;
            fixed[start..end].copy_from_slice(&self.fields.fixed[start..end]);
        }
        for field in &self.metadata.dynamic_fields {
            if !field.replication.predict {
                continue;
            }
            let value = self
                .fields
                .dynamic
                .get(self.metadata.type_id, &field.name)
                .ok_or("missing predicted dynamic field")?;
            dynamic.set(self.metadata.type_id, field.name.clone(), value.clone());
        }
        Ok(())
    }

    pub(crate) fn apply(self, world: &mut World) -> Result<(), String> {
        #[cfg(feature = "native-script-replication")]
        {
            let prepared = match world.get_resource::<crate::replication::script::NativeScriptReplication>() {
                Some(native) => {
                    if let Some(entry) = native
                        .registry
                        .get(ScriptTypeId::from_raw_unchecked(self.metadata.type_id))
                    {
                        Some((
                            entry.component_type_id().ok_or("missing native script column")?,
                            acacia_script_host::replication::prepare_script_fields(
                                world,
                                Some(self.entity),
                                entry,
                                &self.metadata,
                                &self.fields,
                            )
                            .map_err(|error| error.to_string())?,
                        ))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some((component, instance)) = prepared {
                world
                    .add_boxed_component_by_id(self.entity, component, instance)
                    .map_err(|_| "could not restore script fields")?;
                return Ok(());
            }
        }
        let mutations = [ScriptStorageMutation::updated(self.owner)];
        let publication = acacia_scripting_core::begin_script_storage_mutation_publication(world, true)
            .map_err(|_| "script storage epoch exhausted")?
            .ok_or("missing script storage publication")?;
        publication.invalidate(world, &mutations);
        {
            let mut store = world
                .get_resource_mut::<ManagedScriptStore>()
                .ok_or("missing managed script storage")?;
            store
                .fixed_fields_mut(self.entity, ScriptTypeId::from_raw_unchecked(self.metadata.type_id))
                .ok_or("script is detached")?
                .copy_from_slice(&self.fields.fixed);
            let dynamic = store
                .dynamic_fields_mut(self.entity)
                .ok_or("missing managed dynamic storage")?;
            dynamic.remove_script(self.metadata.type_id);
            for (name, value) in self.fields.dynamic.iter_script(self.metadata.type_id) {
                dynamic.set(self.metadata.type_id, name.to_owned(), value.clone());
            }
        }
        publication.finish(world, &mutations);
        Ok(())
    }
}
