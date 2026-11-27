use acacia_core::Entity;
use acacia_ecs::IncludeInactive;
use {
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
                            acacia_scripting_core::managed_component::is_enabled(
                                world,
                                entity,
                                script_type,
                            ),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            enabled,
            store: world
                .get_resource::<ManagedScriptStore>()
                .map(|store| store.clone()),
            pending,
        }
    }

    pub(super) fn stage_existing_native(
        &mut self,
        entity: Entity,
        script_name: String,
        enabled: bool,
    ) {
        let fields = match self
            .pending
            .iter_mut()
            .find(|(pending_entity, _)| *pending_entity == entity)
        {
            Some((_, fields)) => fields,
            None => {
                self.pending.push((entity, PendingScriptFields::default()));
                &mut self.pending.last_mut().expect("pending snapshot entry").1
            }
        };
        fields.insert_existing_native(script_name.clone());
        fields.set_enabled(&script_name, enabled);
    }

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
            if !self.enabled.iter().any(|&(saved_entity, saved_type, _)| {
                saved_entity == entity && saved_type == script_type
            }) {
                acacia_scripting_core::managed_component::remove(world, entity, script_type);
            }
        }
        for &(entity, script_type, enabled) in &self.enabled {
            if world.is_alive(entity) {
                acacia_scripting_core::managed_component::attach(
                    world,
                    entity,
                    script_type,
                    enabled,
                );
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

        if self
            .pending
            .iter()
            .any(|(entity, _)| world.is_alive(*entity))
        {
            PendingScriptFields::register(world);
        }
        for (entity, saved) in &self.pending {
            if !world.is_alive(*entity) {
                continue;
            }
            let replaced_names = pending_retry_names_to_replace(world, *entity, saved);
            if let Some(current) = world.get_component_mut::<PendingScriptFields>(*entity) {
                for name in replaced_names {
                    current.remove(&name);
                }
                merge_pending_fields(current, saved);
            } else {
                world.add_component(*entity, saved.clone());
            }
        }
    }
}

fn pending_retry_names_to_replace(
    world: &acacia_ecs::World,
    entity: Entity,
    saved: &PendingScriptFields,
) -> Vec<String> {
    let Some(current) = world.get_component::<PendingScriptFields>(entity) else {
        return Vec::new();
    };
    current
        .scripts
        .keys()
        .filter(|name| saved.scripts.contains_key(*name))
        .cloned()
        .collect()
}

fn merge_pending_fields(current: &mut PendingScriptFields, saved: &PendingScriptFields) {
    let records = saved
        .scripts
        .iter()
        .map(|(name, bytes)| {
            (
                name.clone(),
                bytes.clone(),
                saved
                    .origin(name)
                    .unwrap_or(PendingScriptFieldOrigin::AuthoredFields),
                saved.is_enabled(name).unwrap_or(true),
            )
        })
        .collect::<Vec<_>>();
    for (name, bytes, origin, enabled) in records {
        match origin {
            PendingScriptFieldOrigin::AuthoredFields => {
                current.insert_authored_fields_with_enabled(name, bytes, enabled);
            }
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
