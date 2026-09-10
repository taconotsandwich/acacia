use acacia_ecs::{Entity, World};
use acacia_scripting_core::{
    field_map::{element_fixed_size, FieldBlobEntry, FieldMapResource},
    script_packet::wire::OwnerKey,
    ManagedScriptStore, ScriptFieldSnapshot, ScriptStorageMutation, ScriptTypeId,
};

#[derive(Clone)]
pub(super) struct Storage {
    entity: Entity,
    metadata: FieldBlobEntry,
    owner: OwnerKey,
    fields: ScriptFieldSnapshot,
}

impl Storage {
    pub(super) fn capture(world: &World, entity: Entity, script: u64) -> Result<Self, String> {
        let attachment = super::super::dispatch::attachment_identity(world, entity, script)
            .ok_or("prediction script is detached")?;
        #[cfg(feature = "native-script-replication")]
        if let Some(native) =
            world.get_resource::<crate::replication::script::NativeScriptReplication>()
        {
            if let Some(entry) = native.registry.get(ScriptTypeId(script)) {
                let metadata = native
                    .field_map
                    .get_by_id(script)
                    .ok_or("missing native field metadata")?;
                let owner = OwnerKey::script(
                    ((entity.generation() as u64) << 32) | u64::from(entity.index()),
                    script,
                    native.field_map.script_packet_layout_id(script)?,
                    attachment,
                )
                .map_err(|_| "invalid prediction storage owner")?;
                return Ok(Self {
                    entity,
                    owner,
                    metadata: metadata.clone(),
                    fields: acacia_script_rs::replication::capture_script_fields(
                        world, entity, entry, metadata,
                    )?,
                });
            }
        }
        let map = world
            .get_resource::<FieldMapResource>()
            .ok_or("missing managed field metadata")?;
        let metadata = map
            .get_by_id(script)
            .ok_or("missing managed script metadata")?;
        let owner = OwnerKey::script(
            ((entity.generation() as u64) << 32) | u64::from(entity.index()),
            script,
            map.script_packet_layout_id(script)?,
            attachment,
        )
        .map_err(|_| "invalid prediction storage owner")?;
        let store = world
            .get_resource::<ManagedScriptStore>()
            .ok_or("missing managed script storage")?;
        let entry = store
            .get(entity, ScriptTypeId(script))
            .ok_or("prediction script is detached")?;
        let mut dynamic = acacia_scripting_core::DynamicScriptFields::default();
        if let Some(source) = store.dynamic_fields(entity) {
            for (name, value) in source.iter_script(script) {
                dynamic.set(script, name.to_owned(), value.clone());
            }
        }
        Ok(Self {
            entity,
            owner,
            metadata: metadata.clone(),
            fields: ScriptFieldSnapshot {
                fixed: entry.fixed_fields().to_vec(),
                dynamic,
            },
        })
    }

    pub(super) fn bounded(&self) -> bool {
        self.fields.fixed.len()
            + self
                .fields
                .dynamic
                .iter_script(self.metadata.type_id)
                .map(|(_, field)| field.bytes.len())
                .sum::<usize>()
            <= super::super::MAX_SCRIPT_RPC_PAYLOAD_BYTES
    }

    pub(super) fn has_predicted_fields(&self) -> bool {
        self.metadata
            .fields
            .iter()
            .any(|field| field.replication.predict)
            || self
                .metadata
                .dynamic_fields
                .iter()
                .any(|field| field.replication.predict)
    }

    pub(super) fn keep_predicted(&mut self, after: &Self) -> Result<(), String> {
        if self.metadata != after.metadata || self.owner != after.owner {
            return Err("prediction storage changed during callback".into());
        }
        for field in &self.metadata.fields {
            if !field.replication.predict {
                continue;
            }
            let start = field.ecs_offset as usize;
            let end =
                start + element_fixed_size(field.type_tag).ok_or("invalid predicted field")?;
            self.fields.fixed[start..end].copy_from_slice(&after.fields.fixed[start..end]);
        }
        for field in &self.metadata.dynamic_fields {
            if !field.replication.predict {
                continue;
            }
            let value = after
                .fields
                .dynamic
                .get(self.metadata.type_id, &field.name)
                .ok_or("missing predicted dynamic field")?;
            self.fields
                .dynamic
                .set(self.metadata.type_id, field.name.clone(), value.clone());
        }
        Ok(())
    }

    pub(super) fn apply(self, world: &mut World) -> Result<(), String> {
        #[cfg(feature = "native-script-replication")]
        {
            let prepared = if let Some(native) =
                world.get_resource::<crate::replication::script::NativeScriptReplication>()
            {
                if let Some(entry) = native.registry.get(ScriptTypeId(self.metadata.type_id)) {
                    Some((
                        entry
                            .component_type_id()
                            .ok_or("missing native script column")?,
                        acacia_script_rs::replication::prepare_script_fields(
                            world,
                            Some(self.entity),
                            entry,
                            &self.metadata,
                            &self.fields,
                        )?,
                    ))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((component, instance)) = prepared {
                world
                    .add_boxed_component_by_id(self.entity, component, instance)
                    .map_err(|_| "could not restore predicted script fields")?;
                return Ok(());
            }
        }
        let mutations = [ScriptStorageMutation::updated(self.owner)];
        let publication =
            acacia_scripting_core::begin_script_storage_mutation_publication(world, true)
                .map_err(|_| "prediction storage epoch exhausted")?
                .ok_or("missing prediction storage publication")?;
        publication.invalidate(world, &mutations);
        {
            let store = world
                .get_resource_mut::<ManagedScriptStore>()
                .ok_or("missing managed script storage")?;
            store
                .fixed_fields_mut(self.entity, ScriptTypeId(self.metadata.type_id))
                .ok_or("prediction script is detached")?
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
