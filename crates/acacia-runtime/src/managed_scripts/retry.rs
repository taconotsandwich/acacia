use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::IncludeInactive;
use {
    acacia_script_fields::managed_script_fields::{ManagedScriptFieldReaders, ScriptFieldSnapshotError},
    acacia_script_fields::{PendingScriptFieldOrigin, PendingScriptFields},
    acacia_scripting_core::ManagedScriptStore,
};

#[derive(Clone)]
pub(super) struct ManagedScriptRetrySnapshot {
    store: Option<ManagedScriptStore>,
    pending: Vec<(Entity, PendingScriptFields)>,
    enabled: Vec<(Entity, acacia_scripting_core::ScriptTypeId, bool)>,
}

impl ManagedScriptRetrySnapshot {
    pub(super) fn capture(world: &acacia_ecs::World) -> Self {
        let mut pending = Vec::new();
        world.for_each_component::<PendingScriptFields>(IncludeInactive, |entity, fields| {
            pending.push((entity, fields.clone()));
        });
        let enabled = world
            .get_resource::<ManagedScriptStore>()
            .map(|store| {
                store
                    .iter()
                    .map(|(entity, script_type, _)| {
                        (
                            entity,
                            script_type,
                            acacia_scripting_core::managed_component::is_enabled(world, entity, script_type),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            enabled,
            store: world.get_resource::<ManagedScriptStore>().map(|store| store.clone()),
            pending,
        }
    }

    /// Captures the world a reload is about to change. `live` names its live
    /// scripts, each with its enabled flag. They, and the scripts that wait for
    /// their native storage, are saved as records of their fields by name: the
    /// layout that storage has may be gone by the time they are put back.
    pub(super) fn capture_for_reload<'a>(
        world: &acacia_ecs::World,
        live: impl IntoIterator<Item = (Entity, &'a str, bool)>,
    ) -> Result<Self, ScriptFieldSnapshotError> {
        let mut snapshot = Self::capture(world);
        snapshot.enabled.clear();
        let Some(store) = &mut snapshot.store else {
            return Ok(snapshot);
        };
        let stored = std::mem::replace(store, ManagedScriptStore::new());
        let live: HashMap<_, _> = live
            .into_iter()
            .map(|(entity, script, enabled)| ((entity, script), enabled))
            .collect();
        let field_map = world.get_resource::<acacia_script_fields::field_map::FieldMapResource>();
        let entities: HashSet<_> = stored.iter().map(|(entity, _, _)| entity).collect();
        for entity in entities {
            let readers = world
                .get_resource::<ManagedScriptFieldReaders>()
                .expect("a world with script storage has its field readers");
            for (script, fields) in (readers.collect)(world, entity)? {
                let records = snapshot.pending_of(entity);
                let waits_for_storage = matches!(
                    records.origin(&script),
                    Some(PendingScriptFieldOrigin::ExistingNativeStorage | PendingScriptFieldOrigin::MaterializedBlob)
                );
                let enabled = match live.get(&(entity, script.as_str())) {
                    Some(&enabled) => enabled,
                    None if waits_for_storage => records.is_enabled(&script).unwrap_or(true),
                    None => continue,
                };
                let field_types = field_map
                    .as_deref()
                    .and_then(|field_map| field_map.live_field_types_for_script_name(&script))
                    .ok_or_else(|| ScriptFieldSnapshotError {
                        script: script.clone(),
                        message: "the active field map has no entry for the script".to_string(),
                    })?;
                let acacia_binary::Value::Table(mut fields) = fields else {
                    unreachable!("the field readers give a table for each script");
                };
                acacia_node::set_component_table_enabled(&mut fields, true);
                let fields =
                    acacia_binary::binary_value::encode_table(&fields).map_err(|error| ScriptFieldSnapshotError {
                        script: script.clone(),
                        message: error.to_string(),
                    })?;
                records.insert_live_fields_with_enabled(script, fields, enabled, field_types);
            }
        }
        snapshot.pending.retain(|(_, records)| !records.is_empty());
        Ok(snapshot)
    }

    fn pending_of(&mut self, entity: Entity) -> &mut PendingScriptFields {
        let index = self
            .pending
            .iter()
            .position(|(pending_entity, _)| *pending_entity == entity)
            .unwrap_or_else(|| {
                self.pending.push((entity, PendingScriptFields::default()));
                self.pending.len() - 1
            });
        &mut self.pending[index].1
    }

    /// Puts the saved scripts back, in a world whose teardown left no live
    /// script: as records, and as placeholders where the storage was saved.
    pub(super) fn restore(&self, world: &mut acacia_ecs::World) {
        let current = world
            .get_resource::<ManagedScriptStore>()
            .map(|store| {
                store
                    .iter()
                    .map(|(entity, script_type, _)| (entity, script_type))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for (entity, script_type) in current {
            if !self
                .enabled
                .iter()
                .any(|&(saved_entity, saved_type, _)| saved_entity == entity && saved_type == script_type)
            {
                acacia_scripting_core::managed_component::remove(world, entity, script_type);
            }
        }
        for &(entity, script_type, enabled) in &self.enabled {
            if world.is_alive(entity) {
                acacia_scripting_core::managed_component::attach(world, entity, script_type, enabled);
            }
        }
        match self.store.clone() {
            Some(mut snapshot) => {
                let dead_entities = snapshot
                    .iter()
                    .map(|(entity, _, _)| entity)
                    .filter(|entity| !world.is_alive(*entity))
                    .collect::<std::collections::HashSet<_>>();
                for entity in dead_entities {
                    snapshot.remove_entity(entity);
                }
                let mut restored = ManagedScriptStore::new();
                restored.reconcile_reload_snapshot(&snapshot);
                world.insert_resource(restored);
            }
            None => {
                world.remove_resource::<ManagedScriptStore>();
            }
        }

        if self.pending.iter().any(|(entity, _)| world.is_alive(*entity)) {
            PendingScriptFields::register(world);
        }
        for (entity, saved) in &self.pending {
            if !world.is_alive(*entity) {
                continue;
            }
            if let Some(mut current) = world.get_component_mut::<PendingScriptFields>(*entity) {
                merge_pending_fields(&mut current, saved);
            } else {
                world.add_component(*entity, saved.clone());
            }
        }
    }
}

fn merge_pending_fields(current: &mut PendingScriptFields, saved: &PendingScriptFields) {
    let records = saved
        .scripts
        .iter()
        .map(|(name, bytes)| {
            (
                name.clone(),
                bytes.clone(),
                saved.origin(name).unwrap_or(PendingScriptFieldOrigin::AuthoredFields),
                saved.is_enabled(name).unwrap_or(true),
                saved.live_field_types(name).cloned(),
            )
        })
        .collect::<Vec<_>>();
    for (name, bytes, origin, enabled, live_types) in records {
        match origin {
            PendingScriptFieldOrigin::AuthoredFields => match live_types {
                Some(field_types) => current.insert_live_fields_with_enabled(name, bytes, enabled, field_types),
                None => current.insert_authored_fields_with_enabled(name, bytes, enabled),
            },
            PendingScriptFieldOrigin::MaterializedBlob => {
                current.insert_materialized_with_enabled(name, bytes, enabled);
            }
            PendingScriptFieldOrigin::ExistingNativeStorage => {
                current.insert_existing_native(name.clone());
                current.set_enabled(&name, enabled);
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/managed_scripts/retry/mod.rs"]
mod tests;
